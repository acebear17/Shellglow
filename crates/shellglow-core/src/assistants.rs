// SPDX-License-Identifier: GPL-3.0-only
//! Telling AI programs on this computer where Shellglow is, by adding one entry to their own settings. Only
//! ever done when the person asks for it, and the settings file is copied first.

use crate::access::programs::KEY_VARIABLE;
use crate::{Error, Result};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

/// The name of our entry in their settings.
const NAME: &str = "shellglow";

/// Where programs keep their settings.
#[derive(Clone, Debug)]
pub struct Places {
    pub home: PathBuf,
    /// `%APPDATA%`, or `~/.config`.
    pub config: PathBuf,
    /// Where Windows keeps the files of programs from the Microsoft Store (`%LOCALAPPDATA%\Packages`).
    pub packages: Option<PathBuf>,
    /// `%LOCALAPPDATA%` on Windows, where newer programs from the Microsoft Store keep their data outside their
    /// package.
    pub local: Option<PathBuf>,
    /// Use a program's own command to change its settings, when it has one.
    pub commands: bool,
}

impl Places {
    pub fn here() -> Option<Self> {
        let local = if cfg!(windows) { dirs::data_local_dir() } else { None };
        let packages = local.as_ref().map(|d| d.join("Packages"));
        let home = dirs::home_dir()?;
        // In a Flatpak, the computer's settings folder, where the AI apps keep theirs, not the app's own.
        let config = if shellglow_osbind::host::sandboxed() {
            shellglow_osbind::host::host_var("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".config"))
        } else {
            dirs::config_dir()?
        };
        Some(Self { home, config, packages, local, commands: true })
    }
    /// Nowhere: for names only.
    fn none() -> Self {
        Self { home: PathBuf::new(), config: PathBuf::new(), packages: None, local: None, commands: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assistant {
    pub id: &'static str,
    pub name: &'static str,
    pub connected: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// JSON, under this key.
    Json(&'static str),
    Toml,
}

/// Id, name, settings file, and how it is written.
fn known(p: &Places) -> Vec<(&'static str, &'static str, PathBuf, Kind)> {
    let servers = Kind::Json("mcpServers");
    vec![
        ("claude-code", "Claude Code", p.home.join(".claude.json"), servers),
        ("claude", "Claude Desktop", claude_desktop(p).0.join("claude_desktop_config.json"), servers),
        ("codex", "Codex", p.home.join(".codex").join("config.toml"), Kind::Toml),
        ("cursor", "Cursor", p.home.join(".cursor").join("mcp.json"), servers),
        ("gemini", "Gemini CLI", p.home.join(".gemini").join("settings.json"), servers),
        // The same folder in the home folder on Windows, Linux and macOS.
        ("lmstudio", "LM Studio", p.home.join(".lmstudio").join("mcp.json"), servers),
        ("vscode", "VS Code", p.config.join("Code").join("User").join("mcp.json"), Kind::Json("servers")),
        // The same folder in the home folder on Windows, Linux and macOS.
        ("windsurf", "Windsurf", p.home.join(".codeium").join("windsurf").join("mcp_config.json"), servers),
    ]
}

/// What a program needs before it uses the entry just written to its settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    /// Quit fully (also from the system tray) and opened again.
    Program,
    /// An editor: its window reloaded.
    Window,
    /// A command-line program: a new session started.
    Session,
}

/// What each program needs before it uses Shellglow, once connected.
pub fn restart(id: &str) -> Restart {
    match id {
        // Reads its settings only when it starts, and keeps running in the system tray when its window closes.
        "claude" => Restart::Program,
        // Editors read their MCP settings when a window opens: reloading the window is enough.
        "cursor" | "windsurf" | "vscode" => Restart::Window,
        // Command-line programs read their settings when a session starts; one already running keeps the old.
        "claude-code" | "codex" | "gemini" => Restart::Session,
        // Reads mcp.json when it starts; to be safe, it is quit and opened again.
        "lmstudio" => Restart::Program,
        // Anything else: the safe answer.
        _ => Restart::Program,
    }
}

/// The AI programs this computer has, and whether each knows this Shellglow.
pub fn list(p: &Places, program: &Path) -> Vec<Assistant> {
    known(p)
        .into_iter()
        .filter(|(id, _, file, _)| {
            let folder = file.parent().is_some_and(|f| f.is_dir());
            match *id {
                // Its settings file is in the home folder, which always exists.
                "claude-code" => file.is_file() || program_found(p, "claude"),
                // Command-line programs: their settings folder, or the program itself, found as AI Assist finds
                // it (a settings folder is made when it is connected).
                "codex" | "gemini" => folder || program_found(p, id),
                // From the Microsoft Store, it is there before it was ever opened.
                "claude" => folder || store_package(p, "Claude_").is_some(),
                _ => folder,
            }
        })
        .map(|(id, name, file, kind)| Assistant { id, name, connected: has(&file, kind, program) })
        .collect()
}

fn has(file: &Path, kind: Kind, program: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else { return false };
    // It may hold keys: wiped when it is let go.
    let text = Zeroizing::new(text);
    let want = program.to_string_lossy();
    match kind {
        Kind::Json(key) => serde_json::from_str::<Value>(&text).is_ok_and(|v| {
            let found = v.pointer(&format!("/{key}/{NAME}/command")).and_then(Value::as_str) == Some(&*want);
            wipe(v);
            found
        }),
        Kind::Toml => {
            let line = format!("command = {}", toml_text(&want));
            section(&text).is_some_and(|(a, b)| text.get(a..b).unwrap_or_default().contains(&line))
        }
    }
}

/// What goes into their settings: the program to start, where this Shellglow keeps its files, and the key
/// that tells Shellglow which program is calling.
struct Entry<'a> {
    program: &'a Path,
    profile: &'a Path,
    key: &'a str,
}
impl Entry<'_> {
    fn args(&self) -> Vec<String> {
        bridge_args(shellglow_osbind::host::app_id().as_deref(), self.profile)
    }
}

/// The arguments an AI app starts the bridge with. From a Flatpak (`app`, its id), the program is Flatpak's own on
/// the computer, told to start the bridge inside the app's sandbox (ADR 0017, item 11).
fn bridge_args(app: Option<&str>, profile: &Path) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(app) = app {
        args.extend(["run".into(), "--command=shellglow-mcp".into(), app.to_string()]);
    }
    args.extend(["--profile".into(), profile.to_string_lossy().into_owned()]);
    args
}

/// The command line an AI app starts the bridge with, for a person who sets it up by hand: `program`, and from a
/// Flatpak what tells Flatpak to start the bridge.
pub fn bridge_line(program: &Path) -> String {
    let program = program.to_string_lossy();
    match shellglow_osbind::host::app_id() {
        Some(app) => format!("{} run --command=shellglow-mcp {app}", quoted(&program)),
        None => program.into_owned(),
    }
}

/// `word` as the shell reads it back: as it is when nothing in it means anything to a shell, else in single quotes.
fn quoted(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The name people see for a program.
pub fn name(id: &str) -> Option<&'static str> {
    known(&Places::none()).into_iter().find(|k| k.0 == id).map(|k| k.1)
}

/// Every program Shellglow knows how to connect, as (id, name).
pub fn names() -> Vec<(&'static str, &'static str)> {
    known(&Places::none()).into_iter().map(|k| (k.0, k.1)).collect()
}

/// Add our entry, replacing an older one.
pub fn connect(p: &Places, id: &str, program: &Path, profile: &Path, key: &str) -> Result<()> {
    change(p, id, Some(&Entry { program, profile, key }))
}
/// Take our entry out again.
pub fn disconnect(p: &Places, id: &str) -> Result<()> {
    change(p, id, None)
}

fn change(p: &Places, id: &str, entry: Option<&Entry<'_>>) -> Result<()> {
    let found = known(p).into_iter().find(|k| k.0 == id);
    let (_, name, file, kind) = found.ok_or_else(|| Error::NotFound(id.into()))?;
    change_file(name, file, kind, entry)?;
    // Where an older version of it read its settings: our entry (and its key) goes from there, since it isn't
    // read any more and would only make it look set up.
    for old in former(p, id) {
        let _ = change_file(name, old, kind, None);
    }
    Ok(())
}

/// Settings files a program read before and doesn't read any more, that are still there. None unless the one
/// written is certainly the one it reads now: an entry is never taken out of settings that may be in use.
fn former(p: &Places, id: &str) -> Vec<PathBuf> {
    if id != "claude" {
        return Vec::new();
    }
    let (now, certain) = claude_desktop(p);
    if !certain {
        return Vec::new();
    }
    let mut old = vec![p.config.join("Claude")];
    old.extend(store_package(p, "Claude_").map(|d| d.join("LocalCache").join("Roaming").join("Claude")));
    old.into_iter()
        .filter(|d| *d != now)
        .map(|d| d.join("claude_desktop_config.json"))
        .filter(|f| f.is_file())
        .collect()
}

fn change_file(name: &str, file: PathBuf, kind: Kind, entry: Option<&Entry<'_>>) -> Result<()> {
    // Claude Code has a command for this, but it takes the key on its command line, where every program on the
    // computer can read it. Its file is written instead, like every other; that it was changed meanwhile is
    // noticed below.
    // A link stays a link: the file it points to is the one that changes.
    let file = std::fs::canonicalize(&file).unwrap_or(file);
    // Their settings hold keys: what was read is wiped when it is let go.
    let text = Zeroizing::new(match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    });
    let new = match kind {
        Kind::Json(key) => json_with(&text, key, entry),
        Kind::Toml => toml_with(&text, entry),
    };
    let new = Zeroizing::new(new.ok_or_else(|| {
        Error::Invalid(format!("the settings of {name} could not be read, so they were left alone"))
    })?);
    if *new == *text {
        return Ok(());
    }
    if let Some(f) = file.parent() {
        std::fs::create_dir_all(f)?;
    }
    // The first copy is the one from before Shellglow, so it is kept.
    let copy = beside(&file, "before-shellglow");
    if !text.is_empty() && !copy.exists() {
        write_private(&copy, &text)?;
    }
    // Written beside and moved over, so a half-written file is never left.
    let fresh = beside(&file, "shellglow-new");
    write_private(&fresh, &new)?;
    put_in_place(&fresh, &file, || {
        let now = Zeroizing::new(std::fs::read_to_string(&file).unwrap_or_default());
        if *now == *text {
            return Ok(());
        }
        Err(Error::Invalid(format!("{name} is changing its settings; try again")))
    })
}

/// Move a freshly written copy over the file, if it is `still` the one the copy was made from. If it can't be
/// moved, the copy (which may hold keys) goes.
fn put_in_place(fresh: &Path, file: &Path, still: impl FnMut() -> Result<()>) -> Result<()> {
    shellglow_osbind::rename_over_while(fresh, file, still).inspect_err(|_| {
        let _ = std::fs::remove_file(fresh);
    })
}

/// Write a new file only its owner can read (on Linux, mode 0600 whatever the file it replaces allowed): settings
/// of AI programs may hold keys.
fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let _ = std::fs::remove_file(path);
    let file = crate::store::create_private(path)?;
    filled(path, file, |f| {
        f.write_all(text.as_bytes())?;
        f.sync_all()
    })
}

/// Fill a file just made. If that fails, the part written goes: a half `.before-shellglow` copy would otherwise
/// stay for good (it is never written again once there), and any copy may hold keys.
fn filled(
    path: &Path,
    mut file: std::fs::File,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<()> {
    let done = fill(&mut file);
    drop(file);
    if done.is_err() {
        let _ = std::fs::remove_file(path);
    }
    Ok(done?)
}

fn beside(file: &Path, ending: &str) -> PathBuf {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    file.with_file_name(format!("{name}.{ending}"))
}

/// Wipe every string of a settings file read into memory: they may be keys.
fn wipe(value: Value) {
    match value {
        Value::String(mut s) => s.zeroize(),
        Value::Array(all) => all.into_iter().for_each(wipe),
        Value::Object(all) => all.into_iter().for_each(|(mut k, v)| {
            k.zeroize();
            wipe(v);
        }),
        _ => {}
    }
}

fn json_with(text: &str, key: &str, entry: Option<&Entry<'_>>) -> Option<String> {
    let mut v: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).ok()? };
    let new = json_into(&mut v, key, entry);
    wipe(v);
    new
}

fn json_into(v: &mut Value, key: &str, entry: Option<&Entry<'_>>) -> Option<String> {
    let all = v.as_object_mut()?;
    let servers = all.entry(key).or_insert_with(|| Value::Object(Map::new())).as_object_mut()?;
    // What the earlier name left behind goes.
    if let Some(old) = servers.remove(crate::legacy::ASSISTANT_ENTRY) {
        wipe(old);
    }
    match entry {
        Some(e) => {
            let mut new = json!({
                "command": e.program.to_string_lossy(),
                "args": e.args(),
                "env": { KEY_VARIABLE: e.key },
            });
            if key == "servers" {
                new.as_object_mut()?.insert("type".into(), "stdio".into());
            }
            if let Some(old) = servers.insert(NAME.into(), new) {
                wipe(old);
            }
        }
        None => {
            if let Some(old) = servers.remove(NAME) {
                wipe(old);
            }
        }
    }
    serde_json::to_string_pretty(&*v).ok().map(|s| s + "\n")
}

fn toml_text(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Where our section starts and ends.
fn section(text: &str) -> Option<(usize, usize)> {
    section_of(text, NAME)
}
fn section_of(text: &str, name: &str) -> Option<(usize, usize)> {
    let head = format!("[mcp_servers.{name}]");
    let mut at = 0;
    let mut start = None;
    for l in text.split_inclusive('\n') {
        let t = l.trim();
        match start {
            None if t == head => start = Some(at),
            Some(s) if t.starts_with('[') && !t.starts_with(&format!("[mcp_servers.{name}.")) => {
                return Some((s, at));
            }
            _ => {}
        }
        at += l.len();
    }
    start.map(|s| (s, text.len()))
}

/// None when our entry is written in a way we don't change.
fn toml_with(text: &str, entry: Option<&Entry<'_>>) -> Option<String> {
    let cut = |text: &str, place: Option<(usize, usize)>| match place {
        Some((a, b)) => format!("{}{}", text.get(..a).unwrap_or_default(), text.get(b..).unwrap_or_default()),
        None => text.to_string(),
    };
    // What the earlier name left behind goes too.
    let text = Zeroizing::new(cut(text, section_of(text, crate::legacy::ASSISTANT_ENTRY)));
    let mut out = cut(&text, section(&text));
    // One more way to name us would make the file have it twice, and then the program can't read it at all.
    let flat: Zeroizing<String> =
        Zeroizing::new(out.chars().filter(|c| !c.is_whitespace() && !"\"'".contains(*c)).collect());
    if flat.contains(&format!("[mcp_servers.{NAME}]"))
        || flat.contains(&format!("mcp_servers.{NAME}."))
        || flat.contains(&format!("mcp_servers.{NAME}="))
        || flat.contains("mcp_servers={")
        || flat.contains(&format!("[mcp_servers]{NAME}="))
    {
        out.zeroize();
        return None;
    }
    if let Some(e) = entry {
        let before = Zeroizing::new(out.trim_end().to_string());
        let gap = if before.is_empty() { "" } else { "\n\n" };
        let key = Zeroizing::new(toml_text(e.key));
        let with = format!(
            "{}{gap}[mcp_servers.{NAME}]\ncommand = {}\nargs = [{}]\nenv = {{ {KEY_VARIABLE} = {} }}\n",
            *before,
            toml_text(&e.program.to_string_lossy()),
            e.args().iter().map(|a| toml_text(a)).collect::<Vec<_>>().join(", "),
            *key
        );
        out.zeroize();
        out = with;
    }
    Some(out)
}

/// The folder of Claude Desktop's settings. Newer versions from the Microsoft Store keep all their data, settings
/// too, in a folder of its own under `%LOCALAPPDATA%\Claude-Data`, named after the package
/// (`claude_pzs8sxrjxfjjc`), and only leave a note where it was. Older ones read them from inside their package
/// (Windows hands it that folder in place of the usual one); the one from its own installer, and on other
/// systems, from the usual folder. `Claude-Data` counts only while the Store's package is there.
///
/// Also whether that is certainly where it reads: not when its folder was only found by looking, nor inside a
/// package that may have moved its data since.
fn claude_desktop(p: &Places) -> (PathBuf, bool) {
    let Some(package) = store_package(p, "Claude_") else { return (p.config.join("Claude"), true) };
    if let Some(data) = p.local.as_ref().map(|l| l.join("Claude-Data")) {
        let named =
            package.file_name().map(|n| data.join(n.to_string_lossy().to_lowercase())).filter(|d| d.is_dir());
        if let Some(d) = named {
            return (d, true);
        }
        if let Some(d) = claude_data(&data) {
            return (d, false);
        }
    }
    (package.join("LocalCache").join("Roaming").join("Claude"), false)
}

/// Claude Desktop's own data folder under `Claude-Data` when its name doesn't follow the package's: the one
/// holding its settings, the newest first.
fn claude_data(data: &Path) -> Option<PathBuf> {
    let all = std::fs::read_dir(data).ok()?;
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = all
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.to_lowercase().starts_with("claude")))
        .map(|e| e.path())
        .filter(|d| d.join("claude_desktop_config.json").is_file())
        .map(|d| (std::fs::metadata(&d).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), d))
        .collect();
    found.sort();
    found.pop().map(|(_, d)| d)
}

/// The folder of a Microsoft Store program whose package name starts with `prefix` (`Claude_` for
/// `Claude_pzs8sxrjxfjjc`).
fn store_package(p: &Places, prefix: &str) -> Option<PathBuf> {
    let all = std::fs::read_dir(p.packages.as_ref()?).ok()?;
    all.flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(prefix)))
        .map(|e| e.path())
        .find(|d| d.is_dir())
}

/// Whether a command-line AI program is on this computer: in the person's own `~/.local/bin`, or found the one
/// way AI Assist finds it too ([`crate::secrets::runner::find_program`]: the PATH, npm's folder, a Store app
/// that carries it...). Only looked for when `commands` is on; nothing is started.
fn program_found(p: &Places, program: &str) -> bool {
    if !p.commands {
        return false;
    }
    let own = p.home.join(".local").join("bin");
    let names: &[&str] = if cfg!(windows) { &["exe", "cmd", "bat"] } else { &[""] };
    let named = |ext: &&str| if ext.is_empty() { program.to_string() } else { format!("{program}.{ext}") };
    names.iter().any(|ext| own.join(named(ext)).is_file())
        || crate::secrets::runner::find_program(program).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_quoted_only_when_a_shell_would_split_it() {
        assert_eq!(quoted("/usr/bin/flatpak"), "/usr/bin/flatpak");
        assert_eq!(quoted("/opt/Flatpak Tools/bin/flatpak"), "'/opt/Flatpak Tools/bin/flatpak'");
        assert_eq!(quoted("/opt/it's/flatpak"), r"'/opt/it'\''s/flatpak'");
    }

    #[test]
    fn policy_can_name_every_program_shellglow_connects_and_those_without_a_key() {
        let schema = shellglow_policy::Schema::embedded();
        let setting = schema.setting("ai_access.allowed_programs").unwrap();
        let mut ids: Vec<&str> = names().into_iter().map(|(id, _)| id).collect();
        ids.push(crate::access::programs::KEYLESS);
        assert_eq!(setting.values, ids);
    }

    fn places(name: &str) -> Places {
        let home = std::env::temp_dir().join(format!("shellglow-assistants-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        Places { config: home.join("config"), home, packages: None, local: None, commands: false }
    }
    fn state(p: &Places, id: &str, program: &Path) -> Option<bool> {
        list(p, program).into_iter().find(|a| a.id == id).map(|a| a.connected)
    }

    #[cfg(unix)]
    #[test]
    fn settings_written_are_readable_by_their_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let home = places("mode").home;
        let file = home.join("settings.json.shellglow-new");
        // Even where a file of that name was readable by everyone.
        std::fs::write(&file, "{}").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&file, "{\"key\":\"x\"}").unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn a_copy_that_fails_half_written_is_not_left_behind() {
        let p = places("half");
        let copy = beside(&p.home.join("settings.json"), "before-shellglow");
        let file = std::fs::File::create_new(&copy).unwrap();
        let r = filled(&copy, file, |f| {
            use std::io::Write;
            f.write_all(b"{\"key\": \"k")?;
            Err(std::io::Error::other("the disk is full"))
        });
        assert!(r.is_err());
        assert!(!copy.exists(), "a half copy would never be written again");
        let file = std::fs::File::create_new(&copy).unwrap();
        assert!(filled(&copy, file, |f| std::io::Write::write_all(f, b"{}")).is_ok());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&p.home);
    }

    #[test]
    fn a_fresh_copy_that_can_t_be_moved_over_is_not_left_behind() {
        let p = places("stuck");
        let file = p.home.join("settings.json");
        // A folder with something in it can't be replaced by a file on any system.
        std::fs::create_dir_all(file.join("inside")).unwrap();
        let fresh = beside(&file, "shellglow-new");
        std::fs::write(&fresh, "{\"key\": \"k\"}").unwrap();
        assert!(put_in_place(&fresh, &file, || Ok(())).is_err());
        assert!(!fresh.exists());
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[cfg(windows)]
    #[test]
    fn settings_held_for_a_moment_are_replaced_and_changed_ones_never() {
        let p = places("held");
        let file = p.home.join("settings.json");
        let fresh = beside(&file, "shellglow-new");
        std::fs::write(&file, "old").unwrap();
        std::fs::write(&fresh, "new").unwrap();
        let held = crate::store::held_for(&file, 100);
        put_in_place(&fresh, &file, || Ok(())).unwrap();
        held.join().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        // The program writes its settings while they are waited for: they are seen to have changed, and stay.
        std::fs::write(&fresh, "newer").unwrap();
        let held = crate::store::held_for(&file, 2_000);
        let mut asked = 0;
        let kept = put_in_place(&fresh, &file, || {
            asked += 1;
            if asked == 2 {
                std::fs::write(&file, "theirs")?;
            }
            if std::fs::read_to_string(&file)? == "new" {
                Ok(())
            } else {
                Err(Error::Invalid("changed".into()))
            }
        });
        assert!(matches!(kept, Err(Error::Invalid(_))));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs");
        assert!(!fresh.exists());
        held.join().unwrap();
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn from_a_flatpak_the_bridge_is_started_through_flatpak() {
        let profile = Path::new("/home/a/.var/app/io.github.acebear17.Shellglow/config/shellglow");
        let shown = profile.to_string_lossy().into_owned();
        assert_eq!(bridge_args(None, profile), ["--profile", shown.as_str()]);
        assert_eq!(
            bridge_args(Some("io.github.acebear17.Shellglow"), profile),
            ["run", "--command=shellglow-mcp", "io.github.acebear17.Shellglow", "--profile", shown.as_str()]
        );
        // Outside a Flatpak the line is the program alone, as before.
        assert_eq!(bridge_line(Path::new("/usr/bin/shellglow-mcp")), "/usr/bin/shellglow-mcp");
    }
    #[test]
    fn only_programs_that_are_here_are_listed() {
        let p = places("list");
        let ids: Vec<_> = list(&p, Path::new("x")).into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["codex", "cursor"]);
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn lm_studio_is_listed_and_connected_like_the_others() {
        let p = places("lmstudio");
        std::fs::create_dir_all(p.home.join(".lmstudio")).unwrap();
        let file = p.home.join(".lmstudio").join("mcp.json");
        std::fs::write(&file, r#"{"mcpServers": {}}"#).unwrap();
        let me = Path::new("/opt/shellglow/shellglow-mcp");
        assert_eq!(state(&p, "lmstudio", me), Some(false));
        assert_eq!(name("lmstudio"), Some("LM Studio"));
        connect(&p, "lmstudio", me, Path::new("/data"), "k1").unwrap();
        assert_eq!(state(&p, "lmstudio", me), Some(true));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k1"));
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn windsurf_is_listed_and_connected_like_the_others() {
        let p = places("windsurf");
        let me = Path::new("/opt/shellglow/shellglow-mcp");
        assert_eq!(state(&p, "windsurf", me), None, "not there until its folder is");
        let folder = p.home.join(".codeium").join("windsurf");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(state(&p, "windsurf", me), Some(false));
        assert_eq!(name("windsurf"), Some("Windsurf"));
        connect(&p, "windsurf", me, Path::new("/data"), "k1").unwrap();
        assert_eq!(state(&p, "windsurf", me), Some(true));
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join("mcp_config.json")).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k1"));
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn each_program_says_what_it_needs_before_it_uses_shellglow() {
        let want = [
            ("claude", Restart::Program),
            ("claude-code", Restart::Session),
            ("codex", Restart::Session),
            ("cursor", Restart::Window),
            ("gemini", Restart::Session),
            ("lmstudio", Restart::Program),
            ("vscode", Restart::Window),
            ("windsurf", Restart::Window),
        ];
        let ids: Vec<&str> = names().into_iter().map(|n| n.0).collect();
        assert_eq!(ids.len(), want.len(), "every program is in this list: {ids:?}");
        for (id, need) in want {
            assert!(ids.contains(&id), "{id}");
            assert_eq!(restart(id), need, "{id}");
        }
        assert_eq!(restart("another"), Restart::Program, "the safe answer");
    }
    #[test]
    fn json_settings_keep_everything_else_and_a_copy() {
        let p = places("json");
        let file = p.home.join(".cursor").join("mcp.json");
        std::fs::write(&file, r#"{"zeta": 1, "mcpServers": {"other": {"command": "x"}}, "alpha": [1.5]}"#)
            .unwrap();
        let me = Path::new(r"C:\Program Files\Shellglow\shellglow-mcp.exe");
        assert_eq!(state(&p, "cursor", me), Some(false));
        connect(&p, "cursor", me, Path::new("C:/data"), "k1").unwrap();
        assert_eq!(state(&p, "cursor", me), Some(true));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!((v["zeta"].as_i64(), v["mcpServers"]["other"]["command"].as_str()), (Some(1), Some("x")));
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k1"));
        assert!(std::fs::read_to_string(beside(&file, "before-shellglow")).unwrap().contains("zeta"));
        // Moved somewhere else: not the same one any more.
        assert_eq!(state(&p, "cursor", Path::new("D:/other.exe")), Some(false));
        disconnect(&p, "cursor").unwrap();
        assert_eq!(state(&p, "cursor", me), Some(false));
        assert!(std::fs::read_to_string(&file).unwrap().contains("other"));
        // Settings we can't read are left alone.
        std::fs::write(&file, "{ // a comment\n}").unwrap();
        assert!(connect(&p, "cursor", me, Path::new("C:/data"), "k1").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ // a comment\n}");
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn a_command_line_program_with_no_settings_yet_is_listed_when_it_is_found() {
        let mut p = places("found");
        std::fs::remove_dir_all(p.home.join(".codex")).unwrap();
        let bin = p.home.join(".local").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // npm's small command file on Windows.
        std::fs::write(bin.join(if cfg!(windows) { "codex.cmd" } else { "codex" }), "").unwrap();
        let me = Path::new(r"C:\a\shellglow-mcp.exe");
        let ids = |p: &Places| list(p, me).into_iter().map(|a| a.id).collect::<Vec<_>>();
        let unlooked = ids(&p);
        p.commands = true;
        let looked = ids(&p);
        let _ = std::fs::remove_dir_all(&p.home);
        assert!(!unlooked.contains(&"codex"), "{unlooked:?}");
        assert!(looked.contains(&"codex"), "{looked:?}");
        assert!(!looked.contains(&"gemini") || crate::secrets::runner::find_program("gemini").is_some());
    }
    #[test]
    fn the_key_for_claude_code_is_never_put_on_a_command_line() {
        let mut p = places("claude-code");
        p.commands = true;
        // Its command is here, but it isn't a program: if it were started, connecting would fail.
        let bin = p.home.join(".local").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(if cfg!(windows) { "claude.exe" } else { "claude" }), "").unwrap();
        let file = p.home.join(".claude.json");
        std::fs::write(&file, r#"{"numStartups": 3, "mcpServers": {"shellyard": {"command": "old"}}}"#)
            .unwrap();
        let me = Path::new(r"C:\a\shellglow-mcp.exe");
        connect(&p, "claude-code", me, Path::new("C:/data"), "k3").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k3"));
        assert_eq!(v["numStartups"].as_i64(), Some(3));
        assert_eq!(state(&p, "claude-code", me), Some(true));
        disconnect(&p, "claude-code").unwrap();
        assert_eq!(state(&p, "claude-code", me), Some(false));
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn claude_desktop_from_the_store_is_found_and_set_up_inside_its_package() {
        let mut p = places("store");
        let package = p.home.join("Packages").join("Claude_pzs8sxrjxfjjc");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::create_dir_all(p.home.join("Packages").join("ClaudeLike.Other_1")).unwrap();
        p.packages = Some(p.home.join("Packages"));
        let me = Path::new(r"C:\a\shellglow-mcp.exe");
        // Never opened yet: it is offered all the same.
        assert_eq!(state(&p, "claude", me), Some(false));
        connect(&p, "claude", me, Path::new("C:/data"), "k4").unwrap();
        let file =
            package.join("LocalCache").join("Roaming").join("Claude").join("claude_desktop_config.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k4"));
        assert_eq!(state(&p, "claude", me), Some(true));
        assert!(!p.config.join("Claude").exists(), "the usual folder isn't the one it reads");
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn claude_desktop_that_moved_its_data_out_of_its_package_is_set_up_where_it_reads() {
        let mut p = places("claude-data");
        let local = p.home.join("Local");
        let package = local.join("Packages").join("Claude_pzs8sxrjxfjjc");
        let old = package.join("LocalCache").join("Roaming").join("Claude");
        std::fs::create_dir_all(&old).unwrap();
        // Set up by an earlier Shellglow where it doesn't read any more.
        std::fs::write(
            old.join("claude_desktop_config.json"),
            r#"{"mcpServers": {"shellglow": {"command": "x"}, "other": {"command": "y"}}}"#,
        )
        .unwrap();
        let data = local.join("Claude-Data").join("claude_pzs8sxrjxfjjc");
        std::fs::create_dir_all(&data).unwrap();
        let file = data.join("claude_desktop_config.json");
        std::fs::write(&file, r#"{"mcpServers": {"blender": {"command": "b"}}, "preferences": {"a": 1}}"#)
            .unwrap();
        (p.packages, p.local) = (Some(local.join("Packages")), Some(local.clone()));
        let me = Path::new(r"C:\a\shellglow-mcp.exe");
        assert_eq!(state(&p, "claude", me), Some(false), "only its own settings count");
        connect(&p, "claude", me, Path::new("C:/data"), "k5").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k5"));
        assert_eq!(
            (v["mcpServers"]["blender"]["command"].as_str(), v["preferences"]["a"].as_i64()),
            (Some("b"), Some(1))
        );
        assert_eq!(state(&p, "claude", me), Some(true));
        // The one it doesn't read keeps everything but ours.
        let before = std::fs::read_to_string(old.join("claude_desktop_config.json")).unwrap();
        assert!(!before.contains("shellglow") && before.contains("other"), "{before}");
        disconnect(&p, "claude").unwrap();
        assert_eq!(state(&p, "claude", me), Some(false));
        // Named another way: the folder that holds its settings.
        std::fs::remove_dir_all(local.join("Claude-Data").join("claude_pzs8sxrjxfjjc")).unwrap();
        let other = local.join("Claude-Data").join("Claude");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("claude_desktop_config.json"), "{}").unwrap();
        assert_eq!(claude_desktop(&p), (other, false), "found by looking: not certainly the one it reads");
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn claude_desktop_from_its_own_installer_is_set_up_where_it_reads_even_beside_store_data() {
        // Claude-Data is there (from a Store version since removed), but no Store package is.
        let mut p = places("claude-own");
        let local = p.home.join("Local");
        let data = local.join("Claude-Data").join("Claude");
        std::fs::create_dir_all(&data).unwrap();
        let unused = data.join("claude_desktop_config.json");
        std::fs::write(&unused, r#"{"mcpServers": {"shellglow": {"command": "old"}}}"#).unwrap();
        let own = p.config.join("Claude");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("claude_desktop_config.json"), r#"{"mcpServers": {}}"#).unwrap();
        std::fs::create_dir_all(local.join("Packages")).unwrap();
        (p.packages, p.local) = (Some(local.join("Packages")), Some(local.clone()));
        assert_eq!(claude_desktop(&p), (own.clone(), true));
        let me = Path::new(r"C:ashellglow-mcp.exe");
        connect(&p, "claude", me, Path::new("C:/data"), "k6").unwrap();
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(own.join("claude_desktop_config.json")).unwrap())
                .unwrap();
        assert_eq!(v["mcpServers"]["shellglow"]["env"]["SHELLGLOW_KEY"].as_str(), Some("k6"));
        assert!(std::fs::read_to_string(&unused).unwrap().contains("old"), "left alone");
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn settings_found_by_looking_never_take_the_entry_out_of_the_others() {
        let mut p = places("claude-unsure");
        let local = p.home.join("Local");
        std::fs::create_dir_all(local.join("Packages").join("Claude_pzs8sxrjxfjjc")).unwrap();
        let found = local.join("Claude-Data").join("Claude");
        std::fs::create_dir_all(&found).unwrap();
        std::fs::write(found.join("claude_desktop_config.json"), "{}").unwrap();
        let own = p.config.join("Claude");
        std::fs::create_dir_all(&own).unwrap();
        let kept = r#"{"mcpServers": {"shellglow": {"command": "x"}}}"#;
        std::fs::write(own.join("claude_desktop_config.json"), kept).unwrap();
        (p.packages, p.local) = (Some(local.join("Packages")), Some(local.clone()));
        connect(&p, "claude", Path::new("x"), Path::new("C:/data"), "k7").unwrap();
        assert!(std::fs::read_to_string(found.join("claude_desktop_config.json")).unwrap().contains("k7"));
        assert_eq!(std::fs::read_to_string(own.join("claude_desktop_config.json")).unwrap(), kept);
        let _ = std::fs::remove_dir_all(&p.home);
    }
    #[test]
    fn toml_settings_keep_everything_else() {
        let p = places("toml");
        let file = p.home.join(".codex").join("config.toml");
        std::fs::write(&file, "model = \"x\"\n\n[mcp_servers.other]\ncommand = \"y\"\n").unwrap();
        let me = Path::new(r"C:\a\shellglow-mcp.exe");
        connect(&p, "codex", me, Path::new("C:/data"), "k2").unwrap();
        connect(&p, "codex", me, Path::new("C:/data"), "k2").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("[mcp_servers.shellglow]").count(), 1);
        assert!(text.contains("[mcp_servers.other]") && text.contains(r#""C:\\a\\shellglow-mcp.exe""#));
        assert_eq!(state(&p, "codex", me), Some(true));
        assert!(text.contains(r#"args = ["--profile", "C:/data"]"#));
        assert!(text.contains(r#"env = { SHELLGLOW_KEY = "k2" }"#));
        disconnect(&p, "codex").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("shellglow") && text.contains("model = \"x\""));
        // Written in another way: left alone rather than named twice.
        for other in
            ["[mcp_servers.\"shellglow\"]\n", "mcp_servers = { a = {} }\n", "[ mcp_servers . shellglow ]\n"]
        {
            std::fs::write(&file, other).unwrap();
            assert!(connect(&p, "codex", me, Path::new("C:/data"), "k2").is_err(), "{other}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
        }
        let _ = std::fs::remove_dir_all(&p.home);
    }
}
