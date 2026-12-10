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
        Box::new(FileSource::new("/etc/shellglow/policies"))
    }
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
}

/// A policy file bigger than this is not read.
const MAX_FILE: u64 = 1024 * 1024;

impl FileSource {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), owner: 0 }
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
        if let Some(reason) = untrusted(&folder, self.owner) {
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
            match read_file(&path, self.owner) {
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
fn untrusted(path: &Path, owner: u32) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::metadata(path).ok()?;
        let mode = metadata.mode();
        if mode & 0o002 != 0 {
            Some("anyone on this computer can change it, so it is not used".to_owned())
        } else if mode & 0o020 != 0 {
            Some("its group can change it, so it is not used".to_owned())
        } else if metadata.uid() != 0 && metadata.uid() != owner {
            Some(format!("it belongs to user {} rather than root, so it is not used", metadata.uid()))
        } else {
            None
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, owner);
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

fn read_file(path: &Path, owner: u32) -> Result<Vec<(String, RawValue)>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("it is not a file".to_owned());
    }
    if metadata.len() > MAX_FILE {
        return Err("the file is larger than 1 MiB".to_owned());
    }
    if let Some(reason) = untrusted(path, owner) {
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
