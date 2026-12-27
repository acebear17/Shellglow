// SPDX-License-Identifier: GPL-3.0-only
//! Where policy comes from: the Windows registry, or JSON files on Linux.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::policy::stricter;
use crate::schema::{Schema, Tighten, Value};

/// Who set a policy, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    MachineManaged,
    UserManaged,
    MachineRecommended,
    UserRecommended,
}

impl Layer {
    /// Every layer, strongest first.
    pub const ALL: [Self; 4] =
        [Self::MachineManaged, Self::UserManaged, Self::MachineRecommended, Self::UserRecommended];

    /// Whether the layer holds managed (not recommended) policy.
    #[must_use]
    pub const fn is_managed(self) -> bool {
        matches!(self, Self::MachineManaged | Self::UserManaged)
    }
}

/// A policy value before it is checked against the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawValue {
    Bool(bool),
    Int(i64),
    /// A registry number, which may stand for a yes/no setting (1 or 0).
    Dword(u32),
    Str(String),
    List(Vec<String>),
    /// Something that could not be read, with the reason. A broken file uses its path as key.
    Invalid(String),
}

/// Reads the raw values of one layer.
pub trait Source {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue>;
}

/// The policy source of this platform.
#[must_use]
pub fn default_source() -> Box<dyn Source + Send + Sync> {
    #[cfg(windows)]
    {
        Box::new(RegistrySource)
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "linux")]
        if Path::new("/.flatpak-info").is_file() {
            return Box::new(FlatpakSource { host_etc: HOST_ETC.into(), owner: owner_on_the_computer });
        }
        Box::new(FileSource::new("/etc/shellglow/policies"))
    }
}

/// Where a Flatpak sees the `/etc` of the computer it runs on.
#[cfg(target_os = "linux")]
const HOST_ETC: &str = "/run/host/elsewhere";

/// The policy of the computer a Flatpak runs on (ADR 0017, item 9): the same folders, which the sandbox sees at
/// `/run/host/etc`. There every account but the person's own shows one owner, so the real owner of each folder
/// and file is asked of the computer. When the sandbox can't see the computer's `/etc` at all, that is said
/// instead of taking the computer for one without policy.
#[cfg(target_os = "linux")]
struct FlatpakSource {
    /// Where the sandbox sees the computer's `/etc`.
    host_etc: PathBuf,
    /// Who owns a folder or file there, as the computer says: none when it doesn't.
    owner: fn(&Path) -> Option<u32>,
}

#[cfg(target_os = "linux")]
impl Source for FlatpakSource {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        if !self.host_etc.is_dir() {
            let mut values = BTreeMap::new();
            if layer == Layer::MachineManaged {
                let why = "the Flatpak can't see this computer's /etc, so its policy can't be read";
                values.insert("/etc/shellglow/policies".to_owned(), RawValue::Invalid(why.to_owned()));
            }
            return values;
        }
        let kind = match layer {
            Layer::MachineManaged => Some("managed"),
            Layer::MachineRecommended => Some("recommended"),
            Layer::UserManaged | Layer::UserRecommended => None,
        };
        if let Some(kind) = kind
            && let Some(link) = linked_policy(&self.host_etc, kind)
        {
            let why = "it is a link, which the Flatpak can't follow, so its policy can't be read";
            return BTreeMap::from([(link, RawValue::Invalid(why.to_owned()))]);
        }
        let mut files = FileSource::new(self.host_etc.join("shellglow/policies"));
        files.real_owner = Some(self.owner);
        files.read(layer)
    }
}

/// The first link on the way to the policy of one kind (`managed` or `recommended`), or among its files, as the
/// computer names it. The sandbox follows a link to its own files, not the computer's, so what it points to can't
/// be read there (and is never taken for no policy).
#[cfg(target_os = "linux")]
fn linked_policy(host_etc: &Path, kind: &str) -> Option<String> {
    let linked = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
    let folder = host_etc.join("shellglow/policies").join(kind);
    let mut paths = vec![host_etc.join("shellglow"), host_etc.join("shellglow/policies"), folder.clone()];
    if let Ok(all) = std::fs::read_dir(&folder) {
        let mut files: Vec<PathBuf> = all.flatten().map(|entry| entry.path()).collect();
        files.sort();
        paths.extend(files);
    }
    let link = paths.into_iter().find(|p| linked(p))?;
    let there = Path::new("/etc").join(link.strip_prefix(host_etc).ok()?);
    Some(there.display().to_string())
}

/// The owner the computer gives a path the sandbox sees under `/run/host/etc`, asked of it through Flatpak; none
/// when it doesn't say within a few seconds.
#[cfg(target_os = "linux")]
fn owner_on_the_computer(path: &Path) -> Option<u32> {
    // Asked again once: a slow first answer isn't taken for an owner that can't be checked.
    owner_asked(path).or_else(|| owner_asked(path))
}

/// One question for [`owner_on_the_computer`]. What the computer runs for it ends when it is given up.
#[cfg(target_os = "linux")]
fn owner_asked(path: &Path) -> Option<u32> {
    let there = Path::new("/etc").join(path.strip_prefix(HOST_ETC).ok()?);
    let mut child = std::process::Command::new("/usr/bin/flatpak-spawn")
        .args(["--host", "--watch-bus", "/bin/sh", "-c", r#"exec stat -L -c %u "$1""#, "shellglow-owner"])
        .arg(there)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    use std::io::Read;
    let mut said = String::new();
    child.stdout.take()?.take(64).read_to_string(&mut said).ok()?;
    said.trim().parse().ok()
}

/// Reads `managed/*.json` and `recommended/*.json` below a folder, in file name order. Later
/// files win, except that a later file can only make a limit stricter. They are machine policy:
/// there is no per-user file.
///
/// On Unix a folder or file is trusted only when the administrator alone can change it: it belongs
/// to root (or the owner given to [`FileSource::trusting_owner`]) and neither its group nor anyone
/// else may write to it. Anything else is reported and not used.
#[derive(Debug, Clone)]
pub struct FileSource {
    root: PathBuf,
    /// The user, besides root, whose folders and files are trusted.
    owner: u32,
    /// Who owns a path, when the system's answer for it can't be taken as it is (a Flatpak's).
    real_owner: Option<fn(&Path) -> Option<u32>>,
}

/// A policy file bigger than this is not read.
const MAX_FILE: u64 = 1024 * 1024;

impl FileSource {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), owner: 0, real_owner: None }
    }

    /// Also trusts policy that belongs to the user `uid`, such as a test's own files. Never use it
    /// for the system folder: whoever owns the files decides the policy.
    #[must_use]
    pub const fn trusting_owner(mut self, uid: u32) -> Self {
        self.owner = uid;
        self
    }
}

impl Source for FileSource {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        let folder = match layer {
            Layer::MachineManaged => self.root.join("managed"),
            Layer::MachineRecommended => self.root.join("recommended"),
            Layer::UserManaged | Layer::UserRecommended => return BTreeMap::new(),
        };
        let mut values = BTreeMap::new();
        if let Some(reason) = untrusted(&folder, self.owner, self.real_owner) {
            values.insert(folder.display().to_string(), RawValue::Invalid(reason));
            return values;
        }
        let files = match json_files(&folder) {
            Ok(files) => files,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return values,
            Err(error) => {
                values.insert(folder.display().to_string(), RawValue::Invalid(error.to_string()));
                return values;
            }
        };
        for path in files {
            match read_file(&path, self.owner, self.real_owner) {
                Ok(found) => {
                    for (key, value) in found {
                        // A mistake in a later file must not undo an earlier file's policy.
                        let setting = Schema::embedded().setting(&key);
                        match setting.map(|setting| (setting, setting.coerce(&value))) {
                            Some((_, Err(reason))) if values.contains_key(&key) => {
                                let place = format!("{}: {key}", path.display());
                                values.insert(place, RawValue::Invalid(reason));
                            }
                            // Nor may a later file loosen a limit an earlier one set: limits add up.
                            Some((setting, Ok(later))) if setting.tighten != Tighten::None => {
                                let earlier = values.get(&key).and_then(|raw| setting.coerce(raw).ok());
                                let value = earlier.map_or_else(
                                    || later.clone(),
                                    |earlier| stricter(setting, &earlier, &later),
                                );
                                values.insert(key, raw(value));
                            }
                            _ => {
                                values.insert(key, value);
                            }
                        }
                    }
                }
                Err(reason) => {
                    values.insert(path.display().to_string(), RawValue::Invalid(reason));
                }
            }
        }
        values
    }
}

/// Why policy at `path` can't be trusted: someone other than the administrator may change it (or, for a
/// folder, add a file to it). `owner` is the user trusted besides root. A missing path is none of this
/// function's business.
fn untrusted(path: &Path, owner: u32, real_owner: Option<fn(&Path) -> Option<u32>>) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::metadata(path).ok()?;
        let mode = metadata.mode();
        if mode & 0o002 != 0 {
            Some("anyone on this computer can change it, so it is not used".to_owned())
        } else if mode & 0o020 != 0 {
            Some("its group can change it, so it is not used".to_owned())
        } else {
            let uid = match real_owner {
                None => metadata.uid(),
                Some(ask) => match ask(path) {
                    Some(uid) => uid,
                    None => return Some("its owner can't be checked, so it is not used".to_owned()),
                },
            };
            (uid != 0 && uid != owner)
                .then(|| format!("it belongs to user {uid} rather than root, so it is not used"))
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, owner, real_owner);
        None
    }
}

fn json_files(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .collect();
    files.sort();
    Ok(files)
}

fn read_file(
    path: &Path,
    owner: u32,
    real_owner: Option<fn(&Path) -> Option<u32>>,
) -> Result<Vec<(String, RawValue)>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("it is not a file".to_owned());
    }
    if metadata.len() > MAX_FILE {
        return Err("the file is larger than 1 MiB".to_owned());
    }
    if let Some(reason) = untrusted(path, owner, real_owner) {
        return Err(reason);
    }
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let object: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    Ok(object
        .into_iter()
        .filter(|(key, _)| !key.starts_with('$'))
        .map(|(key, value)| (key, from_json(value)))
        .collect())
}

/// A checked value as a raw one again.
fn raw(value: Value) -> RawValue {
    match value {
        Value::Bool(value) => RawValue::Bool(value),
        Value::Int(value) => RawValue::Int(value),
        Value::Str(value) => RawValue::Str(value),
        Value::List(value) => RawValue::List(value),
    }
}

fn from_json(value: serde_json::Value) -> RawValue {
    use serde_json::Value as Json;
    let wrong = || RawValue::Invalid("the value has the wrong type".to_owned());
    match value {
        Json::Bool(value) => RawValue::Bool(value),
        Json::Number(number) => number.as_i64().map_or_else(wrong, RawValue::Int),
        Json::String(text) => RawValue::Str(text),
        Json::Array(items) => items
            .into_iter()
            .map(|item| if let Json::String(text) = item { Some(text) } else { None })
            .collect::<Option<Vec<_>>>()
            .map_or_else(wrong, RawValue::List),
        Json::Null | Json::Object(_) => wrong(),
    }
}

/// Reads `SOFTWARE\Policies\Shellglow` for the machine and for the user.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RegistrySource;

#[cfg(windows)]
impl Source for RegistrySource {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

        let hive = match layer {
            Layer::MachineManaged | Layer::MachineRecommended => HKEY_LOCAL_MACHINE,
            Layer::UserManaged | Layer::UserRecommended => HKEY_CURRENT_USER,
        };
        let path =
            if layer.is_managed() { crate::generate::MANAGED_KEY } else { crate::generate::RECOMMENDED_KEY };
        let key = match RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) {
            Ok(key) => key,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return BTreeMap::new(),
            Err(error) => {
                return BTreeMap::from([(path.to_owned(), RawValue::Invalid(error.to_string()))]);
            }
        };
        // The registry ignores case in names. The limit only stops an endless run of errors.
        key.enum_values()
            .take(10_000)
            .filter_map(Result::ok)
            .map(|(name, value)| (name.to_ascii_lowercase(), from_registry(value.vtype, &value.bytes)))
            .collect()
    }
}

#[cfg(windows)]
fn from_registry(kind: winreg::enums::RegType, bytes: &[u8]) -> RawValue {
    use winreg::enums::{REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ};

    let wrong = || RawValue::Invalid("the registry value has the wrong type".to_owned());
    let words = || -> Vec<u16> { bytes.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect() };
    match kind {
        REG_DWORD => {
            bytes.try_into().map_or_else(|_| wrong(), |bytes| RawValue::Dword(u32::from_le_bytes(bytes)))
        }
        REG_QWORD => {
            bytes.try_into().map_or_else(|_| wrong(), |bytes| RawValue::Int(i64::from_le_bytes(bytes)))
        }
        REG_SZ | REG_EXPAND_SZ => {
            RawValue::Str(String::from_utf16_lossy(&words()).trim_end_matches('\0').to_owned())
        }
        REG_MULTI_SZ => RawValue::List(
            String::from_utf16_lossy(&words())
                .split('\0')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        _ => wrong(),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use winreg::enums::{REG_BINARY, REG_DWORD, REG_MULTI_SZ, REG_QWORD, REG_SZ};

    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn registry_types_become_values() {
        assert_eq!(from_registry(REG_DWORD, &[7, 0, 0, 0]), RawValue::Dword(7));
        assert_eq!(from_registry(REG_QWORD, &[7, 0, 0, 0, 0, 0, 0, 0]), RawValue::Int(7));
        assert_eq!(from_registry(REG_SZ, &wide("dark\0")), RawValue::Str("dark".to_owned()));
        assert_eq!(
            from_registry(REG_MULTI_SZ, &wide("a\0 b \0\0")),
            RawValue::List(vec!["a".to_owned(), "b".to_owned()])
        );
        assert_eq!(from_registry(REG_MULTI_SZ, &[]), RawValue::List(Vec::new()));
    }

    #[test]
    fn broken_registry_values_are_invalid() {
        assert!(matches!(from_registry(REG_DWORD, &[7]), RawValue::Invalid(_)));
        assert!(matches!(from_registry(REG_BINARY, &[1, 2]), RawValue::Invalid(_)));
    }
}

#[cfg(all(test, unix))]
mod owner_tests {
    use super::*;

    #[test]
    fn the_owner_the_computer_gives_decides_where_the_system_s_answer_isnt_taken() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("shellglow-owner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A Flatpak shows another account's file and root's alike: only the computer's answer tells them apart.
        assert_eq!(untrusted(&dir, 0, Some(|_| Some(0))), None);
        assert!(untrusted(&dir, 0, Some(|_| Some(1000))).is_some_and(|why| why.contains("user 1000")));
        assert!(untrusted(&dir, 0, Some(|_| None)).is_some_and(|why| why.contains("can't be checked")));
        // Writable by others: not used, whoever owns it.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o757)).unwrap();
        assert!(untrusted(&dir, 0, Some(|_| Some(0))).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_the_flatpak_cant_follow_is_named_never_read_as_no_policy() {
        let etc = std::env::temp_dir().join(format!("shellglow-links-{}", std::process::id()));
        let folder = etc.join("shellglow/policies/managed");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.json"), "{}").unwrap();
        assert_eq!(linked_policy(&etc, "managed"), None);
        std::os::unix::fs::symlink("/elsewhere/b.json", folder.join("b.json")).unwrap();
        assert_eq!(linked_policy(&etc, "managed").as_deref(), Some("/etc/shellglow/policies/managed/b.json"));
        // Each kind is its own: a link among the managed files is no reason to refuse what is recommended.
        assert_eq!(linked_policy(&etc, "recommended"), None);
        std::os::unix::fs::symlink("/elsewhere", etc.join("shellglow/policies/recommended")).unwrap();
        assert_eq!(
            linked_policy(&etc, "recommended").as_deref(),
            Some("/etc/shellglow/policies/recommended")
        );
        std::fs::remove_dir_all(etc.join("shellglow")).unwrap();
        std::fs::create_dir_all(&etc).unwrap();
        std::os::unix::fs::symlink("/elsewhere", etc.join("shellglow")).unwrap();
        assert_eq!(linked_policy(&etc, "managed").as_deref(), Some("/etc/shellglow"));
        let _ = std::fs::remove_dir_all(&etc);
    }

    /// What a Flatpak reads of one layer, where it sees the computer's `/etc` at `etc` and the computer answers
    /// `owner` when asked who owns a folder or a file.
    #[cfg(target_os = "linux")]
    fn in_a_flatpak(etc: &Path, owner: fn(&Path) -> Option<u32>, layer: Layer) -> BTreeMap<String, RawValue> {
        FlatpakSource { host_etc: etc.to_path_buf(), owner }.read(layer)
    }

    /// Why the policy at `place` wasn't used, or nothing when it was.
    #[cfg(target_os = "linux")]
    fn refused(values: &BTreeMap<String, RawValue>, place: &Path) -> String {
        match values.get(&place.display().to_string()) {
            Some(RawValue::Invalid(why)) => why.clone(),
            _ => String::new(),
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn in_a_flatpak_the_computers_policy_is_read_only_from_root() {
        use std::os::unix::fs::PermissionsExt;
        let etc = std::env::temp_dir().join(format!("shellglow-flatpak-{}", std::process::id()));
        let folder = etc.join("shellglow/policies/managed");
        let file = folder.join("check.json");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&file, r#"{"sessions.disable_local_shell": true}"#).unwrap();
        // As an administrator's are, whatever this account's umask is: a group that may write is refused first.
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let key = "sessions.disable_local_shell";

        // Root's folder and root's file: the value, read from below the folder the Flatpak was given.
        let roots = in_a_flatpak(&etc, |_| Some(0), Layer::MachineManaged);
        assert_eq!(roots, BTreeMap::from([(key.to_owned(), RawValue::Bool(true))]));
        // Root's folder, another account's file: named, and not used.
        let file_of_another = in_a_flatpak(
            &etc,
            |p| Some(if p.extension().is_some() { 1000 } else { 0 }),
            Layer::MachineManaged,
        );
        assert!(!file_of_another.contains_key(key), "{file_of_another:?}");
        assert!(refused(&file_of_another, &file).contains("user 1000"), "{file_of_another:?}");
        // Another account's folder: nothing in it is read.
        let folder_of_another = in_a_flatpak(&etc, |_| Some(1000), Layer::MachineManaged);
        assert!(!folder_of_another.contains_key(key), "{folder_of_another:?}");
        assert!(refused(&folder_of_another, &folder).contains("user 1000"), "{folder_of_another:?}");
        // An owner the computer doesn't give is never taken for root.
        let nobody_says = in_a_flatpak(&etc, |_| None, Layer::MachineManaged);
        assert!(!nobody_says.contains_key(key), "{nobody_says:?}");
        assert!(refused(&nobody_says, &folder).contains("can't be checked"), "{nobody_says:?}");
        // The other layers have nothing here: one account's policy isn't a file.
        for layer in [Layer::UserManaged, Layer::MachineRecommended, Layer::UserRecommended] {
            assert_eq!(in_a_flatpak(&etc, |_| Some(0), layer), BTreeMap::new(), "{layer:?}");
        }
        let _ = std::fs::remove_dir_all(&etc);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn in_a_flatpak_without_the_computers_etc_that_is_said() {
        let etc = std::env::temp_dir().join(format!("shellglow-no-etc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&etc);
        // Said once, for the layer that outranks the rest, under the name the computer has for the folder.
        let managed = in_a_flatpak(&etc, |_| Some(0), Layer::MachineManaged);
        assert_eq!(managed.len(), 1, "{managed:?}");
        let why = refused(&managed, Path::new("/etc/shellglow/policies"));
        assert!(why.contains("can't see this computer's /etc"), "{managed:?}");
        for layer in [Layer::UserManaged, Layer::MachineRecommended, Layer::UserRecommended] {
            assert_eq!(in_a_flatpak(&etc, |_| Some(0), layer), BTreeMap::new(), "{layer:?}");
        }
    }
}
