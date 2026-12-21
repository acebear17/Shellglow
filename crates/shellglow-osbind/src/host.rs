// SPDX-License-Identifier: GPL-3.0-only
//! The computer outside a Flatpak (ADR 0017 items 7 to 11). In the Flatpak, the programs Shellglow starts for the
//! person (their shell, their password manager's program, their editor) are the computer's, not the runtime's:
//! they are started outside the sandbox through `flatpak-spawn --host`, looked for there, and the system files
//! Shellglow reads are where Flatpak shows the computer's `/etc`. Anywhere else everything here is what it was.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use zeroize::Zeroizing;

/// Flatpak's own program, in the runtime, that asks the computer to start one.
const SPAWN: &str = "/usr/bin/flatpak-spawn";
/// The computer's own shell, outside the sandbox: reads the settings handed over, then becomes the program.
const HOST_SHELL: &str = "/bin/sh";
/// What that shell runs: `$1` is the file of settings, the rest the program and its arguments. The file is opened,
/// then removed before a word of it is read, so it goes whatever is in it; read through what was opened, then
/// closed, so the program doesn't get it. `rm` is looked for on the system's own path, not the program's, which may
/// not have it. A file that can't be removed, or settings that can't be taken: the program isn't started.
const HAND_OVER: &str =
    r#"exec 3<"$1"; command -p rm -f "$1" || exit 127; . /dev/fd/3 || exit 127; exec 3<&-; shift; exec "$@""#;
/// Put before what the computer's shell runs for a program that ends with Shellglow. Stopping it reaches the
/// computer only as SIGTERM, then SIGINT when `flatpak-spawn` is killed, and something it started may ignore both.
/// So a watcher, in the program's process group, ignores them; once the program has ended it kills what is left of
/// the group. Only when the program leads its own group, as Flatpak starts it, so no other group is ever touched.
const WATCHED: &str = r#"g=$(command -p cut -d" " -f5 /proc/$$/stat 2>/dev/null); if [ "$g" = "$$" ]; then ( (trap "" INT TERM HUP; while kill -0 $$ 2>/dev/null; do command -p sleep 1; done; kill -s KILL -- -$$ 2>/dev/null) </dev/null >/dev/null 2>&1 & ); fi; "#;
/// The program alone, when there are no settings to hand over.
const RUN: &str = r#"exec "$@""#;

/// Whether Shellglow runs in a Flatpak.
#[must_use]
pub fn sandboxed() -> bool {
    #[cfg(target_os = "linux")]
    {
        static IN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *IN.get_or_init(|| Path::new("/.flatpak-info").is_file())
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The app's id in the Flatpak (`io.github.acebear17.Shellglow`), which the desktop knows it by; none outside.
#[must_use]
pub fn app_id() -> Option<String> {
    if !sandboxed() {
        return None;
    }
    std::env::var("FLATPAK_ID").ok().filter(|id| valid_app_id(id))
}

/// An app id as Flatpak writes one: two or more parts joined by dots, each of letters, digits, `_` and `-`, so it
/// is never a path of its own (`..`) when it names a folder.
fn valid_app_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() >= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

/// The app's own runtime folder in the Flatpak (`$XDG_RUNTIME_DIR/app/<app id>`), the one part of the runtime
/// folder that the computer and every instance of the app see under the same name. None outside a Flatpak.
#[must_use]
pub fn shared_runtime() -> Option<PathBuf> {
    let id = app_id()?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute())?;
    Some(runtime.join("app").join(id))
}

/// One of the computer's settings as its programs have it. In the Flatpak, the `XDG_…` folders are the app's own
/// (under `~/.var/app`); the computer's are in `HOST_XDG_…`, and none there means the computer has none either.
#[must_use]
pub fn host_var(name: &str) -> Option<OsString> {
    if sandboxed() && name.starts_with("XDG_") {
        return std::env::var_os(format!("HOST_{name}"));
    }
    std::env::var_os(name)
}

/// Where a system file of the computer is: `/etc/…` is at `/run/host/etc/…` in the Flatpak, which sees the
/// computer's `/etc` there, read-only. Anything else, and anywhere else, as given.
#[must_use]
pub fn system_file(path: &Path) -> PathBuf {
    if sandboxed()
        && let Ok(rest) = path.strip_prefix("/etc")
    {
        return Path::new("/run/host/etc").join(rest);
    }
    path.to_path_buf()
}

/// Whether a system file of the computer, as [`system_file`] gives it, is reached through a link: the sandbox
/// follows one to its own files, not the computer's, so what the computer has there can't be read. False outside a
/// Flatpak.
#[must_use]
pub fn through_a_link(path: &Path) -> bool {
    sandboxed() && link_below(Path::new("/run/host/etc"), path)
}

/// Whether `path`, or a folder on its way below `root`, is a link. False for a path not below `root`.
fn link_below(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
        && path
            .ancestors()
            .take_while(|p| *p != root)
            .any(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()))
}

/// A program as Shellglow starts it: on the computer, or, in the Flatpak, on the computer outside it (see the top).
/// `env` is what changes in its settings: a value sets one, none takes it away; the rest are the computer's.
/// `folder` is where it starts. The command has no input or output chosen yet.
///
/// # Errors
/// In the Flatpak, when a setting's name can't be handed over or the file for them can't be written.
pub fn command(
    program: &OsStr,
    args: &[OsString],
    env: &[(OsString, Option<OsString>)],
    folder: Option<&Path>,
) -> std::io::Result<Command> {
    let (program, args, env, folder) = if sandboxed() {
        let (p, a) = outside(program, args, env, folder, Ends::WithShellglow)?;
        (p, a, Vec::new(), None)
    } else {
        (program.to_os_string(), args.to_vec(), env.to_vec(), folder)
    };
    let mut c = Command::new(program);
    c.args(args);
    for (name, value) in env {
        match value {
            Some(v) => c.env(name, v),
            None => c.env_remove(name),
        };
    }
    if let Some(f) = folder {
        c.current_dir(f);
    }
    Ok(c)
}

/// In the Flatpak, `c` (its program, arguments, the settings it changes and its folder) started on the computer
/// outside it, as [`command`] does; its input and output are the caller's to set again. None anywhere else, where
/// `c` stays as it is.
///
/// # Errors
/// As [`command`].
pub fn outside_of(c: &Command) -> std::io::Result<Option<Command>> {
    if !sandboxed() {
        return Ok(None);
    }
    let args: Vec<OsString> = c.get_args().map(OsStr::to_os_string).collect();
    let env: Vec<(OsString, Option<OsString>)> =
        c.get_envs().map(|(k, v)| (k.to_os_string(), v.map(OsStr::to_os_string))).collect();
    command(c.get_program(), &args, &env, c.get_current_dir()).map(Some)
}

/// [`outside_of`] for a program that lives on by itself, such as an editor or a remote-desktop viewer: in the
/// Flatpak it isn't stopped when Shellglow ends. None anywhere else.
///
/// # Errors
/// As [`command`].
pub fn lasting(c: &Command) -> std::io::Result<Option<Command>> {
    if !sandboxed() {
        return Ok(None);
    }
    let args: Vec<OsString> = c.get_args().map(OsStr::to_os_string).collect();
    let env: Vec<(OsString, Option<OsString>)> =
        c.get_envs().map(|(k, v)| (k.to_os_string(), v.map(OsStr::to_os_string))).collect();
    let (program, args) = outside(c.get_program(), &args, &env, c.get_current_dir(), Ends::ByItself)?;
    let mut lasting = Command::new(program);
    lasting.args(args);
    Ok(Some(lasting))
}

/// Whether a program started outside the Flatpak is stopped when Shellglow ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ends {
    WithShellglow,
    ByItself,
}

/// [`command`] as a program and its arguments, for what starts programs its own way (a terminal's). Outside a
/// Flatpak the program and arguments as given, and `env` and `folder` are the caller's to set.
///
/// # Errors
/// As [`command`].
pub fn program_and_args(
    program: &OsStr,
    args: &[OsString],
    env: &[(OsString, Option<OsString>)],
    folder: Option<&Path>,
) -> std::io::Result<(OsString, Vec<OsString>)> {
    if sandboxed() {
        outside(program, args, env, folder, Ends::WithShellglow)
    } else {
        Ok((program.to_os_string(), args.to_vec()))
    }
}

/// `flatpak-spawn` and what it is given to start `program` outside the sandbox.
fn outside(
    program: &OsStr,
    args: &[OsString],
    env: &[(OsString, Option<OsString>)],
    folder: Option<&Path>,
    ends: Ends,
) -> std::io::Result<(OsString, Vec<OsString>)> {
    // What is never secret goes on `flatpak-spawn`'s command line; everything else in a file only this account
    // can read.
    let (plain, kept): (Vec<_>, Vec<_>) =
        env.iter().cloned().partition(|(name, value)| value.is_some() && PLAIN.iter().any(|p| name == p));
    let plain: Vec<(OsString, OsString)> = plain.into_iter().filter_map(|(n, v)| Some((n, v?))).collect();
    let script = settings_script(&kept);
    // The copies of the values made here are wiped, whatever happened.
    for value in kept.into_iter().filter_map(|(_, value)| value) {
        drop(Zeroizing::new(value.into_encoded_bytes()));
    }
    let script = script?;
    let settings = if script.is_empty() { None } else { Some(write_settings(&script)?) };
    Ok((SPAWN.into(), spawn_args(program, args, &plain, settings.as_deref(), folder, ends)))
}

/// Settings that never hold a secret: they may go on a command line, which every account can read.
const PLAIN: [&str; 6] = ["PATH", "TERM", "COLORTERM", "TERM_PROGRAM", "LANG", "LC_ALL"];

/// What `flatpak-spawn` is given: outside the sandbox, stopped when Shellglow lets go of it, in `folder`, and
/// through the computer's shell when there are settings to hand over.
fn spawn_args(
    program: &OsStr,
    args: &[OsString],
    plain: &[(OsString, OsString)],
    settings: Option<&Path>,
    folder: Option<&Path>,
    ends: Ends,
) -> Vec<OsString> {
    let mut all: Vec<OsString> = vec!["--host".into()];
    if ends == Ends::WithShellglow {
        all.push("--watch-bus".into());
    }
    if let Some(f) = folder {
        let mut d = OsString::from("--directory=");
        d.push(f);
        all.push(d);
    }
    for (name, value) in plain {
        let mut e = OsString::from("--env=");
        e.push(name);
        e.push("=");
        e.push(value);
        all.push(e);
    }
    let watched = ends == Ends::WithShellglow;
    let then = if settings.is_some() { HAND_OVER } else { RUN };
    if watched || settings.is_some() {
        let script = if watched { format!("{WATCHED}{then}") } else { then.to_string() };
        all.extend([HOST_SHELL.into(), "-c".into(), script.into(), "shellglow-host".into()]);
    }
    if let Some(file) = settings {
        all.push(file.into());
    }
    all.push(program.to_os_string());
    all.extend(args.iter().cloned());
    all
}

/// The settings as lines the computer's shell reads: `export NAME='value'` or `unset NAME`. Values go in single
/// quotes, a quote in one as `'\''`, so nothing in them is read as the shell's.
fn settings_script(env: &[(OsString, Option<OsString>)]) -> std::io::Result<Zeroizing<Vec<u8>>> {
    // Room for the most it can take (every byte a quote), so it never moves and leaves a copy behind unwiped.
    let most = env.iter().map(|(n, v)| n.len() + v.as_ref().map_or(0, |v| 4 * v.len()) + 16).sum();
    let mut out = Zeroizing::new(Vec::with_capacity(most));
    for (name, value) in env {
        let name = name.to_str().filter(|n| shell_name(n)).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "a setting's name can't be handed over")
        })?;
        match value {
            Some(v) => {
                out.extend_from_slice(b"export ");
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(b"='");
                for &b in bytes(v) {
                    if b == b'\'' {
                        out.extend_from_slice(b"'\\''");
                    } else {
                        out.push(b);
                    }
                }
                out.extend_from_slice(b"'\n");
            }
            None => {
                out.extend_from_slice(b"unset ");
                out.extend_from_slice(name.as_bytes());
                out.push(b'\n');
            }
        }
    }
    Ok(out)
}

/// A name the shell takes for a setting: a letter or `_`, then letters, digits and `_`.
fn shell_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(unix)]
fn bytes(s: &OsStr) -> &[u8] {
    std::os::unix::ffi::OsStrExt::as_bytes(s)
}

#[cfg(not(unix))]
fn bytes(s: &OsStr) -> &[u8] {
    s.as_encoded_bytes()
}

/// Writes the settings to a new file only this account can read, in the app's own runtime folder, which the
/// computer sees under the same name. Never on a command line: every account on the computer can read those.
#[cfg(unix)]
fn write_settings(script: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let folder =
        shared_runtime().ok_or_else(|| std::io::Error::other("the app's runtime folder isn't known"))?;
    let mut tag = [0u8; 12];
    getrandom::fill(&mut tag).map_err(|_| std::io::Error::other("no random numbers available"))?;
    let name: String = tag.iter().map(|b| format!("{b:02x}")).collect();
    clear_left(&folder);
    let path = folder.join(format!("{SETTINGS}{name}"));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
    if let Err(e) = file.write_all(script) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    // A program that couldn't be started never reads it: one thread takes away every such file a minute old.
    static SWEEPER: std::sync::Once = std::sync::Once::new();
    SWEEPER.call_once(|| {
        let _ = std::thread::Builder::new().name("settings".into()).spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(30));
                clear(&folder, a_minute_old);
            }
        });
    });
    Ok(path)
}

/// How the files of settings handed over begin.
#[cfg(unix)]
const SETTINGS: &str = "shellglow-env-";

/// Takes away files of settings a program never read because it couldn't be started: every one the first time
/// (only one Shellglow runs for the account, ADR 0057, so they are all left from an earlier run), then any older
/// than a minute.
#[cfg(unix)]
fn clear_left(folder: &Path) {
    static FIRST: std::sync::Once = std::sync::Once::new();
    // Every one within the `Once`: whoever comes meanwhile waits, so a file written now is never taken for one left.
    FIRST.call_once(|| clear(folder, |_| true));
    clear(folder, a_minute_old);
}

/// Whether a file was last written over a minute ago.
#[cfg(unix)]
fn a_minute_old(m: &std::fs::Metadata) -> bool {
    m.modified().is_ok_and(|at| at.elapsed().is_ok_and(|e| e > std::time::Duration::from_secs(60)))
}

/// Takes away the files of settings in `folder` that are `old`.
#[cfg(unix)]
fn clear(folder: &Path, old: impl Fn(&std::fs::Metadata) -> bool) {
    let Ok(all) = std::fs::read_dir(folder) else { return };
    for entry in all.flatten() {
        if entry.file_name().to_string_lossy().starts_with(SETTINGS)
            && entry.metadata().is_ok_and(|m| old(&m))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(not(unix))]
fn write_settings(_script: &[u8]) -> std::io::Result<PathBuf> {
    Err(std::io::Error::other("only in a Flatpak"))
}

/// How long an answer about the computer's programs is kept: one installed meanwhile is seen soon after.
const KEPT: std::time::Duration = std::time::Duration::from_secs(30);

/// How many answers are kept before the old ones are let go.
const KEPT_MOST: usize = 256;

/// Where each of `names` is on the computer outside the Flatpak: on its PATH, then in `more` (folders given in
/// full). In order, none for one that isn't there. Asked once for all of them, and kept for a while.
#[must_use]
pub fn find(names: &[&str], more: &[PathBuf]) -> Vec<Option<PathBuf>> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Kept = HashMap<String, (std::time::Instant, Option<PathBuf>)>;
    static ANSWERS: Mutex<Option<Kept>> = Mutex::new(None);
    let folders: Vec<&Path> = more.iter().map(PathBuf::as_path).filter(|p| p.is_absolute()).collect();
    let extra = std::env::join_paths(&folders).unwrap_or_default();
    let key = |n: &str| format!("{n}\0{}", extra.to_string_lossy());
    let fresh = |n: &str, kept: &Kept| {
        kept.get(&key(n)).filter(|(at, _)| at.elapsed() < KEPT).map(|(_, p)| p.clone())
    };
    let lock = || ANSWERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let wanted: Vec<&str> = {
        let mut kept = lock();
        let kept = kept.get_or_insert_with(HashMap::new);
        names.iter().copied().filter(|n| program_name(n) && fresh(n, kept).is_none()).collect()
    };
    // Asked without holding the others up: the answer can take a few seconds.
    let asked = if wanted.is_empty() { Some(Vec::new()) } else { ask_where(&wanted, &extra) };
    let mut kept = lock();
    let kept = kept.get_or_insert_with(HashMap::new);
    // When the computer didn't answer, nothing new is kept, so the next time asks again.
    if let Some(answers) = asked {
        if kept.len() > KEPT_MOST {
            kept.retain(|_, (at, _)| at.elapsed() < KEPT);
        }
        let now = std::time::Instant::now();
        for (n, at) in wanted.iter().zip(answers) {
            kept.insert(key(n), (now, at));
        }
    }
    // What the computer said last, however long ago: just now, a moment ago, or before it stopped answering.
    let last = |n: &str| kept.get(&key(n)).and_then(|(_, p)| p.clone());
    names.iter().map(|n| if program_name(n) { last(n) } else { None }).collect()
}

/// A bare program name that can be asked about: no folder, nothing the shell would read as an option.
fn program_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// Asks the computer's shell where each program is (`command -v`), with `extra` after its PATH.
fn ask_where(names: &[&str], extra: &OsStr) -> Option<Vec<Option<PathBuf>>> {
    let script = r#"PATH="$PATH${1:+:$1}"; shift; for p in "$@"; do command -v "$p" || echo; done"#;
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        "--watch-bus".into(),
        HOST_SHELL.into(),
        "-c".into(),
        script.into(),
        "shellglow-find".into(),
        extra.into(),
    ];
    args.extend(names.iter().map(OsString::from));
    let said = answer(SPAWN, &args)?;
    let mut lines = said.lines();
    Some(
        names
            .iter()
            .map(|_| lines.next().map(str::trim).filter(|l| l.starts_with('/')).map(PathBuf::from))
            .collect(),
    )
}

/// The computer's PATH, as the programs started outside the Flatpak get it. None anywhere else, or when the
/// computer didn't say. Kept for a while.
#[must_use]
pub fn host_path() -> Option<OsString> {
    use std::sync::Mutex;
    static KEPT_PATH: Mutex<Option<(std::time::Instant, Option<OsString>)>> = Mutex::new(None);
    if !sandboxed() {
        return None;
    }
    let lock = || KEPT_PATH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, path)) = lock().as_ref().filter(|(at, _)| at.elapsed() < KEPT) {
        return path.clone();
    }
    // Asked without holding the others up, and kept only when the computer answered.
    let args: Vec<OsString> = vec![
        "--host".into(),
        "--watch-bus".into(),
        HOST_SHELL.into(),
        "-c".into(),
        r#"printf '%s\n' "$PATH""#.into(),
    ];
    // The computer didn't answer: what it said last, however long ago, stands meanwhile.
    let Some(said) = answer(SPAWN, &args) else { return lock().as_ref().and_then(|(_, p)| p.clone()) };
    let path = said.lines().next().filter(|p| !p.is_empty()).map(OsString::from);
    *lock() = Some((std::time::Instant::now(), path.clone()));
    path
}

/// The shell the person chose for their account on the computer: in a Flatpak `$SHELL` is the sandbox's own
/// `/bin/sh`. Asked once. None anywhere else, or when the computer didn't say.
#[must_use]
pub fn own_shell() -> Option<String> {
    static OWN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if !sandboxed() {
        return None;
    }
    if let Some(own) = OWN.get() {
        return Some(own.clone());
    }
    // Kept once the computer said: until then, asked again.
    let ask = r#"s=$(getent passwd "$(id -u)" | cut -d: -f7); printf '%s\n' "${s:-$SHELL}""#;
    let args: Vec<OsString> =
        vec!["--host".into(), "--watch-bus".into(), HOST_SHELL.into(), "-c".into(), ask.into()];
    let said = answer(SPAWN, &args)?;
    let own = said.lines().next().map(str::trim).filter(|s| s.starts_with('/'))?;
    Some(OWN.get_or_init(|| own.to_string()).clone())
}

/// The first of `paths` that is a file on the computer that may be run: outside the Flatpak when Shellglow is in
/// one, asked once for all of them.
#[must_use]
pub fn first_program(paths: &[PathBuf]) -> Option<PathBuf> {
    if !sandboxed() {
        return paths.iter().find(|p| p.is_file()).cloned();
    }
    let script =
        r#"for p in "$@"; do if test -f "$p" && test -x "$p"; then printf '%s\n' "$p"; exit 0; fi; done"#;
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        "--watch-bus".into(),
        HOST_SHELL.into(),
        "-c".into(),
        script.into(),
        "shellglow-first".into(),
    ];
    args.extend(paths.iter().map(OsString::from));
    let said = answer(SPAWN, &args)?;
    let found = PathBuf::from(said.lines().next()?);
    paths.contains(&found).then_some(found)
}

/// Whether `path` is a file on the computer that may be run: outside the Flatpak when Shellglow is in one.
#[must_use]
pub fn is_program(path: &Path) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static ANSWERS: Mutex<Option<HashMap<PathBuf, (std::time::Instant, bool)>>> = Mutex::new(None);
    if !sandboxed() {
        return path.is_file();
    }
    let lock = || ANSWERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let last = lock().get_or_insert_with(HashMap::new).get(path).copied();
    if let Some((_, is)) = last.filter(|(at, _)| at.elapsed() < KEPT) {
        return is;
    }
    let args: Vec<OsString> = vec![
        "--host".into(),
        "--watch-bus".into(),
        HOST_SHELL.into(),
        "-c".into(),
        r#"if test -f "$1" && test -x "$1"; then echo yes; else echo no; fi"#.into(),
        "shellglow-test".into(),
        path.into(),
    ];
    // No answer isn't kept, so the next time asks again: what the computer said last stands meanwhile, or no.
    let Some(said) = answer(SPAWN, &args) else { return last.is_some_and(|(_, is)| is) };
    let is = said.trim() == "yes";
    let mut kept = lock();
    let kept = kept.get_or_insert_with(HashMap::new);
    if kept.len() > KEPT_MOST {
        kept.retain(|_, (at, _)| at.elapsed() < KEPT);
    }
    kept.insert(path.to_path_buf(), (std::time::Instant::now(), is));
    is
}

/// What a quick question to the computer printed, when it said yes in time. Asked with `--watch-bus`, so what
/// the computer runs for it ends when the question is given up.
fn answer(program: &str, args: &[OsString]) -> Option<String> {
    use std::io::Read;
    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut said = Vec::new();
        // No answer here is long: a program that says more is cut off, not read to its end.
        let _ = (&mut out).take(64 * 1024).read_to_end(&mut said);
        String::from_utf8_lossy(&said).into_owned()
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let said = reader.join().ok()?;
    status.success().then_some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_program_goes_outside_and_stops_with_shellglow() {
        let got = spawn_args(
            OsStr::new("bash"),
            &os(&["-l"]),
            &[],
            None,
            Some(Path::new("/home/a")),
            Ends::WithShellglow,
        );
        let watched = format!("{WATCHED}{RUN}");
        assert_eq!(
            got,
            os(&[
                "--host",
                "--watch-bus",
                "--directory=/home/a",
                HOST_SHELL,
                "-c",
                &watched,
                "shellglow-host",
                "bash",
                "-l"
            ])
        );
        // An editor outlives Shellglow: started as it is, unwatched.
        let got = spawn_args(OsStr::new("gedit"), &os(&["/home/a/f"]), &[], None, None, Ends::ByItself);
        assert_eq!(got, os(&["--host", "gedit", "/home/a/f"]));
    }

    #[test]
    fn the_flatpak_check_starts_programs_as_shellglow_does() {
        // .github/workflows/packages.yml stops a program started through this script: the same one, or the check
        // proves nothing about Shellglow.
        let check = include_str!("../../../.github/workflows/packages.yml");
        assert!(check.contains(&format!("{WATCHED}{RUN}\n")));
    }

    #[test]
    fn settings_go_through_a_file_never_the_command_line() {
        let file = Some(Path::new("/run/user/1/app/x/f"));
        let plain = [(OsString::from("PATH"), OsString::from("/usr/bin"))];
        let got = spawn_args(OsStr::new("bw"), &os(&["list"]), &plain, file, None, Ends::WithShellglow);
        let watched = format!("{WATCHED}{HAND_OVER}");
        assert_eq!(
            got,
            os(&[
                "--host",
                "--watch-bus",
                "--env=PATH=/usr/bin",
                HOST_SHELL,
                "-c",
                &watched,
                "shellglow-host",
                "/run/user/1/app/x/f",
                "bw",
                "list"
            ])
        );
    }

    #[test]
    fn only_settings_that_are_never_secret_may_go_on_the_command_line() {
        // Without a runtime folder to write to (no Flatpak here), anything that needs the file fails: so a secret
        // is never put on the command line instead.
        let only_plain = [(OsString::from("PATH"), Some(OsString::from("/usr/bin")))];
        let (_, args) = outside(OsStr::new("bw"), &[], &only_plain, None, Ends::WithShellglow).unwrap();
        let watched = format!("{WATCHED}{RUN}");
        assert_eq!(
            args,
            os(&[
                "--host",
                "--watch-bus",
                "--env=PATH=/usr/bin",
                HOST_SHELL,
                "-c",
                &watched,
                "shellglow-host",
                "bw"
            ])
        );
        for kept in
            [(OsString::from("BW_SESSION"), Some(OsString::from("SECRET"))), (OsString::from("PATH"), None)]
        {
            assert!(
                outside(OsStr::new("bw"), &[], std::slice::from_ref(&kept), None, Ends::WithShellglow)
                    .is_err(),
                "{kept:?}"
            );
        }
    }

    #[test]
    fn an_app_id_is_never_a_path_of_its_own() {
        for good in ["io.github.acebear17.Shellglow", "org.example.App-1", "a_b.c"] {
            assert!(valid_app_id(good), "{good}");
        }
        for bad in ["", "..", ".", "a..b", "Shellglow", "a/b.c", "a.b/..", ".a.b", "a.b."] {
            assert!(!valid_app_id(bad), "{bad}");
        }
    }

    #[test]
    fn settings_are_quoted_so_the_shell_reads_nothing_in_them() {
        let env = vec![
            (OsString::from("TERM"), Some(OsString::from("xterm-256color"))),
            (OsString::from("BW_SESSION"), Some(OsString::from("a'b $(rm -rf ~) `x` \"y\"\nz"))),
            (OsString::from("OLD"), None),
        ];
        let got = String::from_utf8(settings_script(&env).unwrap().to_vec()).unwrap();
        assert_eq!(
            got,
            "export TERM='xterm-256color'\nexport BW_SESSION='a'\\''b $(rm -rf ~) `x` \"y\"\nz'\nunset OLD\n"
        );
    }

    #[test]
    fn a_name_the_shell_would_read_otherwise_is_refused() {
        for bad in ["", "1A", "A-B", "A B", "A;rm", "$X", "é"] {
            let env = vec![(OsString::from(bad), Some(OsString::from("v")))];
            assert!(settings_script(&env).is_err(), "{bad}");
        }
        assert!(settings_script(&[(OsString::from("_a1"), None)]).is_ok());
    }

    #[test]
    fn only_bare_program_names_are_asked_about() {
        for good in ["bash", "pwsh", "xfreerdp3", "gnome-text-editor", "c++", "op.exe"] {
            assert!(program_name(good), "{good}");
        }
        for bad in ["", "-c", "a/b", "/bin/sh", "a b", "a;b", "$(x)", "a\nb"] {
            assert!(!program_name(bad), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_computer_s_shell_takes_the_settings_and_removes_them_before_the_program_starts() {
        let env = vec![
            (OsString::from("A"), Some(OsString::from("it's x"))),
            (OsString::from("B"), None),
            // Named as a shell script's own names often are: the file is still the one removed.
            (OsString::from("f"), Some(OsString::from("/nowhere"))),
            (OsString::from("s"), Some(OsString::from("1"))),
        ];
        let file = std::env::temp_dir().join(format!("shellglow-hand-over-{}", std::process::id()));
        std::fs::write(&file, &*settings_script(&env).unwrap()).unwrap();
        // And what was opened to read them is closed.
        let check = r#"test "$A" = "it's x" && test -z "${B+set}" && test "$f" = /nowhere && test ! -e "$1" && ! { true <&3; } 2>/dev/null"#;
        let ran = Command::new(HOST_SHELL)
            .args(["-c", HAND_OVER, "shellglow-host"])
            .arg(&file)
            .args([HOST_SHELL, "-c", check, "check"])
            .arg(&file)
            .env("B", "set")
            .status()
            .unwrap();
        assert!(ran.success());
        assert!(!file.exists());
        // Settings that can't be taken: the program isn't started, and the file goes all the same.
        std::fs::write(&file, b"false\n").unwrap();
        let ran = Command::new(HOST_SHELL)
            .args(["-c", HAND_OVER, "shellglow-host"])
            .arg(&file)
            .arg("true")
            .status();
        assert_eq!(ran.unwrap().code(), Some(127));
        assert!(!file.exists());
        // Nor one the shell can't make sense of.
        std::fs::write(&file, b"if then\n").unwrap();
        let ran = Command::new(HOST_SHELL)
            .args(["-c", HAND_OVER, "shellglow-host"])
            .arg(&file)
            .arg("true")
            .status();
        assert!(!ran.unwrap().success());
        assert!(!file.exists());
        // A program whose path has no `rm`: the file goes all the same.
        std::fs::write(&file, &*settings_script(&env).unwrap()).unwrap();
        let ran = Command::new(HOST_SHELL)
            .args(["-c", HAND_OVER, "shellglow-host"])
            .arg(&file)
            .args([HOST_SHELL, "-c", r#"test ! -e "$1""#, "check"])
            .arg(&file)
            .env("PATH", "/nonexistent")
            .status()
            .unwrap();
        assert!(ran.success());
        assert!(!file.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_a_program_leaves_behind_on_the_computer_ends_with_it() {
        use std::io::BufRead;
        use std::os::unix::process::CommandExt;
        // A program that ends at once, leaving behind something that ignores being asked to end (SIGTERM) and
        // Ctrl+C (SIGINT). Started in a group of its own, as Flatpak starts it.
        let left = r#"(trap "" INT TERM; exec sleep 30) & echo $!"#;
        let mut ran = Command::new(HOST_SHELL)
            .args(["-c", &format!("{WATCHED}{RUN}"), "shellglow-host", HOST_SHELL, "-c", left])
            .process_group(0)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(ran.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let pid: u32 = line.trim().parse().unwrap();
        assert!(ran.wait().unwrap().success());
        // Ended, whether or not anything has collected it yet: in a container nothing may (a zombie, state Z).
        // Only a missing entry means it is gone: any other failure to read it fails the test.
        let stat = || match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(s) => Some(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => panic!("{pid}: {e}"),
        };
        let ended =
            |stat: &str| stat.rsplit_once(')').is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'));
        let gone = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            stat().is_none_or(|s| ended(&s))
        });
        assert!(gone, "{pid} outlived the program that started it: {:?}", stat());
        // A program that isn't a group's leader: nothing is watched, and its exit code comes through.
        let ran = Command::new(HOST_SHELL)
            .args(["-c", &format!("{WATCHED}{RUN}"), "shellglow-host", HOST_SHELL, "-c", "exit 7"])
            .status()
            .unwrap();
        assert_eq!(ran.code(), Some(7));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_on_the_way_to_a_system_file_is_seen() {
        let root = std::env::temp_dir().join(format!("shellglow-etc-{}", std::process::id()));
        std::fs::create_dir_all(root.join("ufw")).unwrap();
        std::fs::write(root.join("ufw/ufw.conf"), "").unwrap();
        assert!(!link_below(&root, &root.join("ufw/ufw.conf")));
        std::os::unix::fs::symlink("/etc/nftables/main.nft", root.join("nftables.conf")).unwrap();
        assert!(link_below(&root, &root.join("nftables.conf")));
        std::os::unix::fs::symlink("/elsewhere", root.join("ssh")).unwrap();
        assert!(link_below(&root, &root.join("ssh/ssh_config")));
        // Only what is below the root counts: the root itself, or a path elsewhere, never.
        assert!(!link_below(&root, Path::new("/proc/self/exe")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn outside_a_flatpak_nothing_changes() {
        // The tests never run in a Flatpak.
        assert!(!sandboxed());
        assert_eq!(app_id(), None);
        assert_eq!(system_file(Path::new("/etc/shellglow/policies")), Path::new("/etc/shellglow/policies"));
        let env = vec![(OsString::from("A"), Some(OsString::from("1")))];
        let (p, a) = program_and_args(OsStr::new("sh"), &os(&["-c", "x"]), &env, None).unwrap();
        assert_eq!((p, a), (OsString::from("sh"), os(&["-c", "x"])));
        let c = command(OsStr::new("sh"), &os(&["-c", "x"]), &env, Some(Path::new("/tmp"))).unwrap();
        assert_eq!(c.get_program(), "sh");
        assert_eq!(c.get_current_dir(), Some(Path::new("/tmp")));
        assert_eq!(c.get_envs().collect::<Vec<_>>(), vec![(OsStr::new("A"), Some(OsStr::new("1")))]);
    }
}
