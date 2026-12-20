// SPDX-License-Identifier: GPL-3.0-only
//! Runs password managers' own command-line programs. Injected, so tests run nothing.

use crate::secret::Secret;
use crate::{Error, Result};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// What a program said. Wiped when dropped.
pub struct Output {
    pub success: bool,
    pub stdout: Zeroizing<Vec<u8>>,
    pub stderr: Zeroizing<Vec<u8>>,
}

pub trait CommandRunner: Send + Sync {
    /// Run a program without a shell. Arguments can be seen by other programs on the computer, so they
    /// must never hold secrets; `env` and `stdin` may. `env` is added to the program's environment, which
    /// only programs of the same person can read.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output>;
    /// The same, stopped with everything it started as soon as `stop` says so (`Error::Cancelled`). A
    /// runner that runs nothing real may leave that to the next step.
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        let _ = stop;
        self.run(program, args, env, stdin)
    }
}

/// Runs nothing: every program is missing. For pictures and tests, which never touch a real manager.
pub struct NoRunner;

impl CommandRunner for NoRunner {
    fn run(&self, _: &str, _: &[&str], _: &[(&str, &Secret)], _: Option<&Secret>) -> Result<Output> {
        Err(Error::Io(std::io::ErrorKind::NotFound.into()))
    }
}

/// Runs real programs, found on PATH.
pub struct SystemRunner {
    timeout: Duration,
}

impl SystemRunner {
    /// `timeout` should leave time for a fingerprint prompt.
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }
}

impl Default for SystemRunner {
    fn default() -> Self {
        Self::new(Duration::from_secs(90))
    }
}

/// A Bitwarden vault of some thousands of items, listed whole, fits.
const MAX_OUTPUT: usize = 32 << 20;

/// Why a program's output couldn't be had whole.
#[derive(Debug, PartialEq, Eq)]
enum Unread {
    /// More than `MAX_OUTPUT`.
    TooMuch,
    /// The system wouldn't give it.
    Broken,
}

/// Read everything into memory that is wiped, also while it grows.
fn read_all(mut from: impl Read) -> std::result::Result<Zeroizing<Vec<u8>>, Unread> {
    let mut all = Zeroizing::new(Vec::with_capacity(16 * 1024));
    let mut piece = Zeroizing::new([0u8; 4096]);
    loop {
        let n = match from.read(piece.as_mut()) {
            Ok(n) => n,
            // A signal arrived meanwhile: nothing was read, so it is asked again.
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Unread::Broken),
        };
        if n == 0 {
            return Ok(all);
        }
        if !crate::wiped::extend_within(&mut all, piece.get(..n).ok_or(Unread::Broken)?, MAX_OUTPUT) {
            return Err(Unread::TooMuch);
        }
    }
}

/// A name a program's environment can have: capitals, digits and `_`.
fn env_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Where a program is when the PATH Shellglow got doesn't have it: a desktop starts programs with the
/// session's PATH, without what a shell's own settings add, such as where a person's own installs go.
#[cfg(any(unix, test))]
fn locate(
    program: &str,
    path: Option<&std::ffi::OsStr>,
    home: Option<&std::path::Path>,
    more: &[std::path::PathBuf],
    runs: impl Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    if program.is_empty() || program.contains(['/', '\\']) {
        return None;
    }
    let on_path: Vec<PathBuf> = path.map(|p| std::env::split_paths(p).collect()).unwrap_or_default();
    on_path
        .into_iter()
        .chain(after_path(home, more))
        // Never a folder named relative to wherever Shellglow was started.
        .filter(|d| d.has_root())
        .map(|d| d.join(program))
        .find(|p| runs(p))
}

/// Where [`locate`] looks after the PATH: where a person's own installs go, `more`, then the system's own folders.
#[cfg(any(unix, test))]
fn after_path(home: Option<&std::path::Path>, more: &[std::path::PathBuf]) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let own = home.into_iter().flat_map(|h| {
        [
            ".local/bin",
            "bin",
            ".npm-global/bin",
            ".volta/bin",
            ".local/share/pnpm",
            ".local/share/fnm/aliases/default/bin",
            ".asdf/shims",
            ".local/share/mise/shims",
            ".linuxbrew/bin",
            ".bun/bin",
        ]
        .map(|d| h.join(d))
    });
    own.chain(more.iter().cloned())
        .chain(
            // The system's own folders only: Homebrew's shared one belongs to whoever installed it, so on a
            // shared computer it may be another person's (those who use it have it on their PATH).
            ["/snap/bin", "/var/lib/snapd/snap/bin", "/usr/local/bin"].map(PathBuf::from),
        )
        .filter(|d| d.has_root())
        .collect()
}

/// Where own installs go when a person moved them with their settings: `XDG_DATA_HOME` for pnpm, fnm and
/// mise, and nvm's folder (`NVM_DIR`, beside `XDG_CONFIG_HOME`'s settings as its installer puts it there,
/// or `~/.nvm`) with the `bin` folders of the Node versions it installed, newest first. Only folders
/// named in full.
#[cfg(any(unix, test))]
fn moved_installs(
    home: Option<&std::path::Path>,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let set = |name: &str| var(name).map(PathBuf::from).filter(|p| p.has_root());
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(data) = set("XDG_DATA_HOME") {
        dirs.extend(["pnpm", "fnm/aliases/default/bin", "mise/shims"].map(|d| data.join(d)));
    }
    let nvm = [set("NVM_DIR"), set("XDG_CONFIG_HOME").map(|c| c.join("nvm")), home.map(|h| h.join(".nvm"))];
    for at in nvm.into_iter().flatten() {
        dirs.extend(node_versions(&at));
    }
    dirs
}

/// The `bin` folders of the Node versions nvm installed in `nvm`, newest first: an npm-installed `bw` is
/// there.
#[cfg(any(unix, test))]
fn node_versions(nvm: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(listed) = std::fs::read_dir(nvm.join("versions").join("node")) else { return Vec::new() };
    let mut found: Vec<std::path::PathBuf> =
        listed.filter_map(|e| e.ok()).map(|e| e.path().join("bin")).collect();
    // v20.10.0 after v20.9.0: by each number, not letter by letter.
    let numbers = |p: &std::path::Path| -> Vec<u64> {
        let name = p.parent().and_then(|v| v.file_name()).map(|n| n.to_string_lossy().into_owned());
        name.unwrap_or_default().trim_start_matches('v').split('.').map(|n| n.parse().unwrap_or(0)).collect()
    };
    found.sort_by_key(|p| std::cmp::Reverse(numbers(p)));
    found
}

/// Programs that come inside a Microsoft Store app instead of on their own: the program, the start of the app's
/// package name, and the folder in the package that holds it. The Codex app carries the `codex` command line
/// (ADR 0032 §2).
#[cfg(windows)]
const BUNDLED: &[(&str, &str, &str)] = &[("codex", "OpenAI.Codex_", "app\\resources")];

/// The folders inside Store apps that hold `program`, from the packages installed for this person (each its
/// full name and its folder), the newest first. Only folders named in full.
#[cfg(windows)]
fn bundled_dirs(program: &str, packages: &[(String, std::path::PathBuf)]) -> Vec<std::path::PathBuf> {
    let mut found: Vec<(&String, std::path::PathBuf)> = BUNDLED
        .iter()
        .filter(|(p, _, _)| *p == program)
        .flat_map(|(_, prefix, inside)| {
            packages
                .iter()
                .filter(move |(name, root)| name.starts_with(prefix) && root.is_absolute())
                .map(move |(name, root)| (name, root.join(inside)))
        })
        .collect();
    // OpenAI.Codex_26.1120.6357.0_x64__...: by each number of the version, not letter by letter.
    let numbers = |n: &str| -> Vec<u64> {
        n.split('_').nth(1).unwrap_or_default().split('.').map(|x| x.parse().unwrap_or(0)).collect()
    };
    found.sort_by_key(|(name, _)| std::cmp::Reverse(numbers(name)));
    found.into_iter().map(|(_, dir)| dir).collect()
}

/// The Store apps installed for this person that carry a program Shellglow may start ([`BUNDLED`]): each
/// package's full name and folder, as Windows lists them. Read only when `program` is one of them.
#[cfg(windows)]
fn store_packages(program: &str) -> Vec<(String, std::path::PathBuf)> {
    const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let prefixes: Vec<&str> =
        BUNDLED.iter().filter(|(p, _, _)| *p == program).map(|(_, pre, _)| *pre).collect();
    if prefixes.is_empty() {
        return Vec::new();
    }
    let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(PACKAGES) else {
        return Vec::new();
    };
    key.enum_keys()
        .flatten()
        .filter(|name| prefixes.iter().any(|p| name.starts_with(p)))
        .filter_map(|name| {
            let root: String = key.open_subkey(&name).ok()?.get_value("PackageRootFolder").ok()?;
            Some((name, std::path::PathBuf::from(root)))
        })
        .collect()
}

/// Programs whose own installer puts them in a folder of `%LOCALAPPDATA%\Programs` named otherwise: Proton's
/// `install.ps1` puts `pass-cli` in `Programs\ProtonPass` (ADR 0025).
#[cfg(windows)]
const INSTALL_FOLDERS: &[(&str, &str)] = &[("pass-cli", "ProtonPass")];

/// The folders searched on Windows after the PATH: the PATH as the person's account and the computer keep it now
/// (an install made after Shellglow started adds its folder there, not to the PATH Shellglow was given), where npm
/// puts what it installs, the person's own `.local\bin` (Claude Code's own installer),
/// `%LOCALAPPDATA%\Programs\<program>` (or the folder its installer names, [`INSTALL_FOLDERS`]), and the Store
/// apps that carry it.
#[cfg(windows)]
fn windows_more(program: &str) -> Vec<std::path::PathBuf> {
    let var = |name: &str| std::env::var_os(name);
    let mut more = saved_path();
    more.extend(own_installs(program, var));
    more.extend(bundled_dirs(program, &store_packages(program)));
    more
}

/// Where a person's own installs of `program` go on Windows, from the environment `var` reads. Only folders named
/// in full.
#[cfg(windows)]
fn own_installs(program: &str, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let var = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let mut more: Vec<PathBuf> = Vec::new();
    more.extend(var("APPDATA").map(|a| a.join("npm")));
    more.extend(var("USERPROFILE").map(|h| h.join(".local").join("bin")));
    if let Some(local) = var("LOCALAPPDATA") {
        let programs = local.join("Programs");
        for (_, folder) in INSTALL_FOLDERS.iter().filter(|(p, _)| *p == program) {
            more.push(programs.join(folder));
        }
        let own = programs.join(program);
        more.extend([own.join("bin"), own]);
    }
    more
}

/// The PATH the computer and then the person's account (`HKCU\Environment`) keep, as a program started now would
/// get it: the computer's folders first, as Windows joins them. `%NAME%` is filled in from the person's saved
/// variables, then the computer's, then Shellglow's own environment, so a variable saved since Shellglow started
/// counts too.
#[cfg(windows)]
fn saved_path() -> Vec<std::path::PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const MACHINE: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    let user = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment").ok();
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(MACHINE).ok();
    let read = |key: &Option<RegKey>, name: &str| key.as_ref()?.get_value::<String, _>(name).ok();
    let var = |name: &str| {
        read(&user, name)
            .or_else(|| read(&machine, name))
            .map(std::ffi::OsString::from)
            .or_else(|| std::env::var_os(name))
    };
    joined_path(read(&machine, "Path").as_deref(), read(&user, "Path").as_deref(), var)
}

/// The folders of the computer's saved PATH and then the person's, `%NAME%` filled in from `var`.
#[cfg(windows)]
fn joined_path(
    machine: Option<&str>,
    user: Option<&str>,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<std::path::PathBuf> {
    [machine, user].into_iter().flatten().flat_map(|p| path_dirs(p, &var)).collect()
}

/// The folders of a PATH as the registry keeps it, `%NAME%` filled in from `var`; a folder naming something
/// `var` doesn't know, or not named in full, is left out.
#[cfg(windows)]
fn path_dirs(saved: &str, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<std::path::PathBuf> {
    let expand = |d: &str| -> Option<String> {
        let mut out = String::new();
        let mut rest = d;
        while let Some((before, after)) = rest.split_once('%') {
            out.push_str(before);
            let (name, tail) = after.split_once('%')?;
            out.push_str(&var(name)?.into_string().ok()?);
            rest = tail;
        }
        out.push_str(rest);
        Some(out)
    };
    saved
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .filter_map(expand)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .collect()
}

/// Where a program is, found as Shellglow starts it: on the PATH (an `.exe`, `.cmd` or `.bat` on Windows), then
/// where a person's own installs go (npm's folder, `~/.local/bin`, `%LOCALAPPDATA%\Programs`, `/usr/local/bin`
/// and the like) and inside a Store app that carries it. One answer for AI access and AI Assist alike.
pub(crate) fn find_program(program: &str) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        let own = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf));
        locate_windows_then(
            program,
            std::env::var_os("PATH").as_deref(),
            || windows_more(program),
            own.as_deref(),
            std::path::Path::is_file,
        )
    }
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        // In a Flatpak, the computer's programs, found on the computer (ADR 0017, item 7).
        if shellglow_osbind::host::sandboxed() {
            let more = moved_installs(home.as_deref(), shellglow_osbind::host::host_var);
            let folders = after_path(home.as_deref(), &more);
            return shellglow_osbind::host::find(&[program], &folders).into_iter().next().flatten();
        }
        locate(
            program,
            std::env::var_os("PATH").as_deref(),
            home.as_deref(),
            &moved_installs(home.as_deref(), |name| std::env::var_os(name)),
            runs,
        )
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = program;
        None
    }
}

/// [`locate_windows`], with the folders after the PATH (`more`, which reads the registry and the Store's list)
/// worked out only when the PATH doesn't have the program.
#[cfg(windows)]
fn locate_windows_then(
    program: &str,
    path: Option<&std::ffi::OsStr>,
    more: impl FnOnce() -> Vec<std::path::PathBuf>,
    own: Option<&std::path::Path>,
    runs: impl Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    locate_windows(program, path, &[], own, &runs)
        .or_else(|| locate_windows(program, None, &more(), own, &runs))
}

/// Where a program is on Windows: on the PATH, or in `more` (where npm puts what it installs and the like);
/// never beside Shellglow itself (a portable copy may sit among downloads), nor in a folder named relatively.
/// Folder by folder, as Windows looks: in each, `.exe` first, then the small `.cmd` file npm installs, then a
/// `.bat`.
#[cfg(windows)]
fn locate_windows(
    program: &str,
    path: Option<&std::ffi::OsStr>,
    more: &[std::path::PathBuf],
    own: Option<&std::path::Path>,
    runs: impl Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    if program.is_empty() || program.contains(['/', '\\', ':', '.']) {
        return None;
    }
    // Shellglow's own folder however it is written (a short name, `..`, a link): as the system resolves it,
    // or else letter for letter. Resolved only for a folder that holds the program, since resolving a folder
    // on a network share that can't be reached can take a while.
    let own_resolved = own.and_then(|o| std::fs::canonicalize(o).ok());
    let tidy = |p: &std::path::Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let beside_own = |d: &std::path::Path| {
        own.is_some_and(|o| match (&own_resolved, std::fs::canonicalize(d)) {
            (Some(o), Ok(d)) => *o == d,
            _ => tidy(d) == tidy(o),
        })
    };
    path.into_iter()
        .flat_map(std::env::split_paths)
        .chain(more.iter().cloned())
        .filter(|d| d.is_absolute())
        .find_map(|d| {
            let found = ["exe", "cmd", "bat"]
                .iter()
                .map(|ext| d.join(format!("{program}.{ext}")))
                .find(|p| runs(p))?;
            (!beside_own(&d)).then_some(found)
        })
}

/// A file that can be run.
#[cfg(unix)]
fn runs(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// A folder of the system's to start programs in: what they start by a bare name (npm's `bw.cmd` starts
/// `node`) is never taken from the folder Shellglow happened to be started in.
fn quiet_folder() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let dir = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("System32"));
    #[cfg(not(windows))]
    let dir = Some(std::path::PathBuf::from("/"));
    dir.filter(|d| d.is_dir())
}

/// Started in a folder of the system's, and (on Windows) without its command interpreter looking in the
/// current folder first either.
fn settle(command: &mut Command) {
    if let Some(dir) = quiet_folder() {
        command.current_dir(dir);
    }
    #[cfg(windows)]
    command.env("NoDefaultCurrentDirectoryInExePath", "1");
}

/// The program, ready to start: found, in a folder of the system's, with its arguments and settings. `outliving`:
/// it may outlive the thread that starts it (see [`shellglow_osbind::own_session_outliving`]).
fn prepare(
    program: &str,
    args: &[&str],
    env: &[(&str, &Secret)],
    piped: bool,
    outliving: bool,
) -> std::io::Result<Command> {
    #[cfg(unix)]
    if shellglow_osbind::host::sandboxed() {
        return prepare_outside(program, args, env, &[], std::path::Path::new("/"), piped, outliving);
    }
    #[cfg(unix)]
    let found = find_program(program);
    #[cfg(unix)]
    let mut command = match &found {
        Some(at) => {
            let mut c = Command::new(at);
            // What it starts in turn (the `node` of an npm install) is found beside it too.
            if let Some(dir) = at.parent() {
                let mut path = vec![dir.to_path_buf()];
                path.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
                if let Ok(joined) = std::env::join_paths(path) {
                    c.env("PATH", joined);
                }
            }
            c
        }
        None => Command::new(program),
    };
    #[cfg(windows)]
    let mut command = {
        let named = !program.contains(['/', '\\', ':', '.']);
        let own = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf));
        // A PATH given to the program is where it is looked for, as the standard library would.
        let given = env.iter().find(|(name, _)| name.eq_ignore_ascii_case("PATH"));
        let path = given.map_or_else(|| std::env::var_os("PATH"), |(_, p)| Some(p.expose().into()));
        let more = || if named { windows_more(program) } else { Vec::new() };
        let found =
            locate_windows_then(program, path.as_deref(), more, own.as_deref(), std::path::Path::is_file);
        match found {
            Some(at) => Command::new(at),
            // Not left to the standard library's own search, which looks beside Shellglow first.
            None if named => return Err(std::io::ErrorKind::NotFound.into()),
            None => Command::new(program),
        }
    };
    #[cfg(not(any(unix, windows)))]
    let mut command = Command::new(program);
    settle(&mut command);
    command
        .args(args)
        .stdin(if piped { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Handed over as they are. The copies the standard library and the system make to start the program
    // can't be wiped from here (ADR 0015).
    for (name, value) in env {
        command.env(name, value.expose());
    }
    // A session of its own, so whatever it starts can be stopped with it. A program the starting thread waits for
    // also ends with that thread; one that may outlive it doesn't, and is stopped by its group when let go.
    #[cfg(unix)]
    if outliving {
        shellglow_osbind::own_session_outliving(&mut command);
    } else {
        shellglow_osbind::own_session(&mut command);
    }
    #[cfg(not(unix))]
    let _ = outliving;
    Ok(command)
}

/// [`prepare`] in a Flatpak: the computer's program, started on the computer outside it in `folder`, its settings
/// (`env`, and `plain`, which is never secret) handed over in a file only this account can read, never on a
/// command line (ADR 0017, item 7). What `flatpak-spawn` starts there ends when the `flatpak-spawn` here is
/// stopped. Settings or a folder given to the command made are `flatpak-spawn`'s own, not the program's.
#[cfg(unix)]
fn prepare_outside(
    program: &str,
    args: &[&str],
    env: &[(&str, &Secret)],
    plain: &[(&str, &std::ffi::OsStr)],
    folder: &std::path::Path,
    piped: bool,
    outliving: bool,
) -> std::io::Result<Command> {
    use std::ffi::OsString;
    let found = if program.contains('/') {
        Some(std::path::PathBuf::from(program)).filter(|p| shellglow_osbind::host::is_program(p))
    } else {
        find_program(program)
    };
    let found = found.ok_or(std::io::ErrorKind::NotFound)?;
    let mut settings: Vec<(OsString, Option<OsString>)> = Vec::new();
    // What it starts in turn (the `node` of an npm install) is found beside it too.
    if let (Some(dir), Some(path)) = (found.parent(), shellglow_osbind::host::host_path()) {
        let mut all = vec![dir.to_path_buf()];
        all.extend(std::env::split_paths(&path));
        if let Ok(joined) = std::env::join_paths(all) {
            settings.push(("PATH".into(), Some(joined)));
        }
    }
    settings
        .extend(env.iter().map(|(name, value)| (OsString::from(name), Some(OsString::from(value.expose())))));
    settings.extend(plain.iter().map(|(name, value)| (OsString::from(name), Some(value.to_os_string()))));
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let made = shellglow_osbind::host::command(found.as_os_str(), &args, &settings, Some(folder));
    // The copies of the secrets made here are wiped, whatever happened.
    for value in settings.into_iter().filter_map(|(_, value)| value) {
        drop(zeroize::Zeroizing::new(std::os::unix::ffi::OsStringExt::into_vec(value)));
    }
    let mut command = made?;
    settle(&mut command);
    command
        .stdin(if piped { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if outliving {
        shellglow_osbind::own_session_outliving(&mut command);
    } else {
        shellglow_osbind::own_session(&mut command);
    }
    Ok(command)
}

/// An AI app Assist asks (ADR 0032 §2): found as the managers' programs are, started in `folder` (an empty one of
/// Shellglow's), without a console window, its input and output piped, and stopped when it is dropped. It is
/// started from an async task, on whichever of the runtime's threads runs it, and may outlive that thread (the
/// long-lived Claude Code does): on Linux it isn't tied to the thread, and its group is stopped when let go.
/// `env` is added to its environment (never a secret). Both are given here: in a Flatpak they are handed over to
/// the program on the computer, which the command made doesn't run itself.
pub(crate) fn app_command(
    program: &str,
    args: &[&str],
    env: &[(&str, &std::ffi::OsStr)],
    folder: &std::path::Path,
) -> std::io::Result<tokio::process::Command> {
    #[cfg(unix)]
    let made = if shellglow_osbind::host::sandboxed() {
        prepare_outside(program, args, &[], env, folder, true, true)
    } else {
        prepare(program, args, &[], true, true)
    };
    #[cfg(not(unix))]
    let made = prepare(program, args, &[], true, true);
    let mut c = made?;
    if !shellglow_osbind::host::sandboxed() {
        c.envs(env.iter().copied());
        c.current_dir(folder);
    }
    #[cfg(windows)]
    no_window(&mut c);
    let mut c = tokio::process::Command::from(c);
    c.kill_on_drop(true);
    Ok(c)
}

/// Everything an AI app started: the app and what it started in turn (the `node` behind npm's `.cmd` on Windows,
/// a native program behind a launcher script on Linux). Stopped together, when asked or when dropped.
pub(crate) struct AppTree {
    /// Everything it started; closing it stops whatever is left. Always there: an app that couldn't be put in
    /// one is never let run (ADR 0032 §2).
    #[cfg(windows)]
    group: shellglow_osbind::ProgramGroup,
    /// Its session's group has the app's own id (it was started in a session of its own).
    #[cfg(not(windows))]
    id: u32,
    stopped: std::sync::atomic::AtomicBool,
}

impl AppTree {
    /// Stop the app and everything it started, now. Doesn't wait. On Linux, called before the app is waited
    /// for: until then its id is its own, so the group's id can't name another program's.
    pub(crate) fn stop(&self) {
        if self.stopped.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        #[cfg(windows)]
        self.group.stop();
        #[cfg(not(windows))]
        kill_group(self.id);
    }
}

/// The app's end: everything it started is stopped first, while the app isn't yet waited for (so its id is still
/// its own), then the app, which is then waited for. Whether it ended well.
pub(crate) async fn finish(child: &mut tokio::process::Child, tree: &AppTree) -> bool {
    tree.stop();
    let _ = child.start_kill();
    child.wait().await.is_ok_and(|s| s.success())
}

impl Drop for AppTree {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start an AI app made by [`app_command`], with everything it starts kept together so it can be stopped as
/// one. On Windows it starts paused, joins a group of its own, then runs; when the group can't be made or it
/// can't join, it is stopped while still paused and never runs (fail closed).
pub(crate) fn spawn_app(
    command: &mut tokio::process::Command,
) -> std::io::Result<(tokio::process::Child, AppTree)> {
    #[cfg(windows)]
    {
        spawn_app_in(command, shellglow_osbind::ProgramGroup::new, |g, pid| g.adopt_paused(pid))
    }
    #[cfg(not(windows))]
    {
        let child = command.spawn()?;
        let id = child.id().unwrap_or(0);
        Ok((child, AppTree { id, stopped: std::sync::atomic::AtomicBool::new(false) }))
    }
}

/// [`spawn_app`] with how the group is made and joined given, so a failure of either can be tried.
#[cfg(windows)]
fn spawn_app_in(
    command: &mut tokio::process::Command,
    make: impl FnOnce() -> std::io::Result<shellglow_osbind::ProgramGroup>,
    join: impl FnOnce(&shellglow_osbind::ProgramGroup, u32) -> std::io::Result<bool>,
) -> std::io::Result<(tokio::process::Child, AppTree)> {
    let unkept = || std::io::Error::other("the AI app can't be kept with what it starts, so it isn't run");
    let group = make().map_err(|_| unkept())?;
    command.creation_flags(NO_WINDOW | shellglow_osbind::START_PAUSED);
    let mut child = command.spawn()?;
    match child.id().map(|pid| join(&group, pid)) {
        Some(Ok(true)) => Ok((child, AppTree { group, stopped: std::sync::atomic::AtomicBool::new(false) })),
        // Still paused, outside any group, or couldn't be let run: stopped before it runs at all.
        Some(Ok(false) | Err(_)) | None => {
            let _ = child.start_kill();
            Err(unkept())
        }
    }
}

/// Started without a console window.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(NO_WINDOW);
}

/// Stop a program and every program it started, by the program's id, where no group holds them.
#[cfg(windows)]
fn kill_tree(id: u32) {
    let root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let mut tree = Command::new(root.join("System32").join("taskkill.exe"));
    tree.args(["/T", "/F", "/PID", &id.to_string()]);
    tree.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    no_window(&mut tree);
    let _ = tree.status();
}

/// Stop every program in the group a program was started in (it has the program's own id).
#[cfg(not(windows))]
fn kill_group(id: u32) {
    #[cfg(unix)]
    shellglow_osbind::stop_group(id);
    #[cfg(not(unix))]
    let _ = id;
}

/// What a program started that may still run once it has ended, holding its output and its secrets.
struct Helpers {
    #[cfg(not(windows))]
    id: u32,
    /// Everything the program started; closing it stops whatever is left.
    #[cfg(windows)]
    group: Option<shellglow_osbind::ProgramGroup>,
    ended: bool,
}

impl Helpers {
    /// Stop a program that is still running, with every program it started: a helper (such as the `node` a
    /// `.cmd` file starts) holds the same secrets in its environment. Only called before the program was
    /// waited for, so its id can't belong to anything else yet.
    fn stop_all(&mut self, child: &mut Child) {
        #[cfg(windows)]
        match &self.group {
            Some(group) => group.stop(),
            None => kill_tree(child.id()),
        }
        #[cfg(not(windows))]
        kill_group(child.id());
        let _ = child.kill();
        let _ = child.wait();
    }

    /// What the program started, stopped once it has ended. Only called while something still holds its
    /// output open: a group's id isn't given to anything else while a program in it runs.
    fn end(&mut self) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        #[cfg(not(windows))]
        kill_group(self.id);
        #[cfg(windows)]
        drop(self.group.take());
    }

    /// What came out of one pipe. A helper still holding it once `grace` has passed is stopped, which
    /// lets go of it, and it is waited for a moment more.
    fn take(
        &mut self,
        rx: &mpsc::Receiver<std::result::Result<Zeroizing<Vec<u8>>, Unread>>,
        program: &str,
        grace: Instant,
        stop: &dyn Fn() -> bool,
    ) -> Result<Zeroizing<Vec<u8>>> {
        let late = || Error::Protocol(format!("{program} took too long"));
        loop {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(Ok(all)) => return Ok(all),
                // No longer read: whatever writes to it is told so by the pipe, and what is left is stopped
                // by the caller.
                Ok(Err(Unread::TooMuch)) => return Err(Error::Protocol(format!("{program} said too much"))),
                Ok(Err(Unread::Broken)) => {
                    return Err(Error::Protocol(format!("{program} couldn't be read from")));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(late()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            // Still held open, so something the program started still runs.
            if stop() {
                self.end();
                return Err(Error::Cancelled);
            }
            let now = Instant::now();
            if now >= grace + Duration::from_secs(2) {
                self.end();
                return Err(late());
            }
            if now >= grace {
                self.end();
            }
        }
    }
}

impl CommandRunner for SystemRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        self.run_until(program, args, env, stdin, &|| false)
    }
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        if args.iter().any(|a| a.contains('\0')) {
            return Err(Error::Invalid("an argument isn't valid".into()));
        }
        if env.iter().any(|(name, value)| !env_name(name) || value.expose().contains('\0')) {
            return Err(Error::Invalid("a setting for the program isn't valid".into()));
        }
        // Not started at all once it is no longer wanted (the app locked while it waited its turn).
        if stop() {
            return Err(Error::Cancelled);
        }
        // On Windows, what a package manager for scripts (npm) installs is a small command file, found too.
        let mut command = prepare(program, args, env, stdin.is_some(), false)?;
        // On Windows it is started paused, put in a group of its own and only then let run: whatever it starts
        // is in the group too, and stopped with it even once it has ended.
        #[cfg(windows)]
        let (mut child, group) = match shellglow_osbind::ProgramGroup::new() {
            Ok(group) => {
                let (child, joined) = group.start(&mut command, NO_WINDOW)?;
                (child, joined.then_some(group))
            }
            Err(_) => {
                no_window(&mut command);
                (command.spawn()?, None)
            }
        };
        #[cfg(not(windows))]
        let mut child = command.spawn()?;
        let mut helpers = Helpers {
            #[cfg(not(windows))]
            id: child.id(),
            #[cfg(windows)]
            group,
            ended: false,
        };
        if let (Some(mut pipe), Some(text)) = (child.stdin.take(), stdin) {
            // Written on the side: a program that doesn't read it would otherwise hold this up past its
            // time. One that doesn't want it may close the pipe; that is its business.
            let text = text.clone();
            std::thread::spawn(move || {
                let _ = pipe.write_all(text.expose().as_bytes());
            });
        }
        let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
            helpers.stop_all(&mut child);
            return Err(Error::Protocol(format!("{program} couldn't be read from")));
        };
        let (out_tx, out_rx) = mpsc::channel();
        let (err_tx, err_rx) = mpsc::channel();
        std::thread::spawn(move || out_tx.send(read_all(out)));
        std::thread::spawn(move || err_tx.send(read_all(err)));
        let deadline = Instant::now() + self.timeout;
        let late = || Error::Protocol(format!("{program} took too long"));
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {}
                Err(e) => {
                    helpers.stop_all(&mut child);
                    return Err(e.into());
                }
            }
            // Taken back: stopped now, with whatever it started, rather than at its time.
            if stop() {
                helpers.stop_all(&mut child);
                return Err(Error::Cancelled);
            }
            if Instant::now() >= deadline {
                helpers.stop_all(&mut child);
                return Err(late());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // A helper left running in the background may keep the pipes open: given a moment, then stopped,
        // and at once when taken back.
        let grace = Instant::now() + Duration::from_secs(2);
        let taken = match helpers.take(&out_rx, program, grace, stop) {
            Ok(out) => helpers.take(&err_rx, program, grace, stop).map(|err| (out, err)),
            Err(e) => Err(e),
        };
        let (stdout, stderr) = match taken {
            Ok(both) => both,
            Err(e) => {
                // What it said couldn't all be taken: a helper may still hold a pipe and its secrets, so what
                // is left of its group is stopped. A group's id stays its own while anything in it runs.
                helpers.end();
                return Err(e);
            }
        };
        Ok(Output { success: status.success(), stdout, stderr })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reach_the_program_through_its_environment() {
        let runner = SystemRunner::new(Duration::from_secs(20));
        let value = Secret::new("hunter2-from-env");
        let env = [("SHELLGLOW_TEST_VALUE", &value)];
        let out = if cfg!(windows) {
            runner.run("cmd", &["/d", "/c", "echo %SHELLGLOW_TEST_VALUE%"], &env, None)
        } else {
            runner.run("printenv", &["SHELLGLOW_TEST_VALUE"], &env, None)
        }
        .unwrap();
        assert!(out.success);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hunter2-from-env");
    }

    #[test]
    fn a_program_taken_back_is_stopped_at_once() {
        let runner = SystemRunner::new(Duration::from_secs(60));
        let start = Instant::now();
        let stop = || start.elapsed() > Duration::from_millis(300);
        let ran = if cfg!(windows) {
            runner.run_until("ping", &["-n", "30", "127.0.0.1"], &[], None, &stop)
        } else {
            runner.run_until("sleep", &["30"], &[], None, &stop)
        };
        assert!(matches!(ran, Err(Error::Cancelled)), "{:?}", ran.err());
        assert!(start.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn a_program_no_longer_wanted_is_never_started() {
        // Not even looked for: one that is nowhere would otherwise say so.
        let runner = SystemRunner::new(Duration::from_secs(5));
        let out = runner.run_until("sg-nowhere-to-be-found", &[], &[], None, &|| true);
        assert!(matches!(out, Err(Error::Cancelled)), "{:?}", out.err());
    }

    #[test]
    fn a_program_taken_back_while_its_helper_holds_its_output_is_let_go_at_once() {
        let runner = SystemRunner::new(Duration::from_secs(60));
        let start = Instant::now();
        let stop = || start.elapsed() > Duration::from_millis(1500);
        // It ends at once, leaving a helper that holds its output open.
        let ran = if cfg!(windows) {
            runner.run_until("cmd", &["/d", "/c", "start /b ping -n 12 127.0.0.1"], &[], None, &stop)
        } else {
            runner.run_until("sh", &["-c", "sleep 12 &"], &[], None, &stop)
        };
        assert!(matches!(ran, Err(Error::Cancelled)), "{:?}", ran.err());
        assert!(start.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn a_helper_left_running_is_stopped_with_its_program() {
        let runner = SystemRunner::new(Duration::from_secs(60));
        let mark = std::env::temp_dir().join(format!("shellglow-helper-{}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        let at = mark.to_string_lossy().into_owned();
        // It ends at once, leaving a helper that holds its output open and, a while later, leaves a mark.
        let line;
        let ran = if cfg!(windows) {
            line = format!("start /b cmd /d /c ping -n 5 127.0.0.1 ^>nul ^& echo x^> {at}");
            runner.run_until("cmd", &["/d", "/c", &line], &[], None, &|| false)
        } else {
            line = format!("(sleep 4; touch '{at}') &");
            runner.run_until("sh", &["-c", &line], &[], None, &|| false)
        };
        // Its output was had once the helper was stopped, not at the program's time.
        assert!(ran.is_ok_and(|out| out.success));
        std::thread::sleep(Duration::from_secs(6));
        assert!(!mark.exists(), "the helper ran on");
    }

    #[test]
    fn what_a_program_says_can_t_be_more_than_there_is_room_for() {
        struct Endless;
        impl Read for Endless {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                buf.fill(b'x');
                Ok(buf.len())
            }
        }
        struct Interrupted(u8);
        impl Read for Interrupted {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.0 += 1;
                match self.0 {
                    1 => Err(std::io::ErrorKind::Interrupted.into()),
                    2 => {
                        buf[0] = b'k';
                        Ok(1)
                    }
                    3 => Ok(0),
                    _ => Err(std::io::ErrorKind::BrokenPipe.into()),
                }
            }
        }
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        assert_eq!(read_all(Endless).err(), Some(Unread::TooMuch));
        assert_eq!(read_all(Interrupted(0)).map(|all| all.to_vec()), Ok(b"k".to_vec()));
        assert_eq!(read_all(Broken).err(), Some(Unread::Broken));
    }

    #[test]
    fn installs_moved_with_a_person_s_settings_are_found_too() {
        use std::path::PathBuf;
        let root = std::env::temp_dir().join(format!("shellglow-moved-{}", std::process::id()));
        let nvm = root.join("conf").join("nvm");
        for v in ["v9.11.2", "v20.10.0", "v20.9.0"] {
            std::fs::create_dir_all(nvm.join("versions").join("node").join(v)).unwrap();
        }
        let data = root.join("data");
        let conf = root.join("conf");
        let vars = |name: &str| match name {
            "XDG_DATA_HOME" => Some(data.clone().into_os_string()),
            "XDG_CONFIG_HOME" => Some(conf.clone().into_os_string()),
            "NVM_DIR" => Some("relative/nvm".into()),
            _ => None,
        };
        let found = moved_installs(None, vars);
        let node = |v: &str| nvm.join("versions").join("node").join(v).join("bin");
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(
            found,
            [
                data.join("pnpm"),
                data.join("fnm/aliases/default/bin"),
                data.join("mise/shims"),
                node("v20.10.0"),
                node("v20.9.0"),
                node("v9.11.2"),
            ]
        );
        // Named relatively, they are no one's settings.
        let relative = |_: &str| Some(std::ffi::OsString::from("here"));
        assert_eq!(moved_installs(None, relative), Vec::<PathBuf>::new());
    }

    #[test]
    fn programs_start_in_a_folder_of_the_system_s() {
        let runner = SystemRunner::new(Duration::from_secs(20));
        let out = if cfg!(windows) {
            runner.run("cmd", &["/d", "/c", "cd & echo %NoDefaultCurrentDirectoryInExePath%"], &[], None)
        } else {
            runner.run("pwd", &[], &[], None)
        }
        .unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_lowercase();
        let lines: Vec<&str> = said.lines().map(str::trim).collect();
        if cfg!(windows) {
            assert!(lines.first().is_some_and(|l| l.ends_with("\\system32")), "{said}");
            assert_eq!(lines.get(1), Some(&"1"), "{said}");
        } else {
            assert_eq!(lines.first(), Some(&"/"), "{said}");
        }
        // Set for each program, not taken from whatever started Shellglow.
        let mut command = Command::new("x");
        settle(&mut command);
        assert!(command.get_current_dir().is_some());
        let set: Vec<_> = command.get_envs().collect();
        if cfg!(windows) {
            let name = std::ffi::OsStr::new("NoDefaultCurrentDirectoryInExePath");
            assert_eq!(set, [(name, Some(std::ffi::OsStr::new("1")))]);
        } else {
            assert!(set.is_empty());
        }
    }

    #[test]
    fn a_program_a_desktop_s_path_lacks_is_found_where_own_installs_go() {
        use std::path::{Path, PathBuf};
        let home = Path::new("/home/ana");
        let there = |at: &'static str| move |p: &Path| p == Path::new(at);
        let path = std::ffi::OsString::from(if cfg!(windows) { "C:\\nowhere" } else { "/usr/bin" });
        let found = locate("bw", Some(&path), Some(home), &[], there("/home/ana/.local/bin/bw"));
        assert_eq!(found, Some(PathBuf::from("/home/ana/.local/bin/bw")));
        let bun = locate("bw", None, Some(home), &[], there("/home/ana/.bun/bin/bw"));
        assert_eq!(bun, Some(PathBuf::from("/home/ana/.bun/bin/bw")));
        assert_eq!(
            locate("bw", None, Some(home), &[], there("/snap/bin/bw")),
            Some(PathBuf::from("/snap/bin/bw"))
        );
        // Snap's folder on Fedora, Arch and openSUSE; Homebrew's; the newest Node of nvm.
        let snap = there("/var/lib/snapd/snap/bin/bw");
        assert_eq!(locate("bw", None, None, &[], snap), Some(PathBuf::from("/var/lib/snapd/snap/bin/bw")));
        // Homebrew's shared folder may be another person's: not searched unless it is on the PATH.
        assert_eq!(locate("bw", None, None, &[], there("/home/linuxbrew/.linuxbrew/bin/bw")), None);
        let brew = std::ffi::OsString::from("/home/linuxbrew/.linuxbrew/bin");
        let shared = there("/home/linuxbrew/.linuxbrew/bin/bw");
        assert_eq!(
            locate("bw", Some(&brew), None, &[], shared),
            Some(PathBuf::from("/home/linuxbrew/.linuxbrew/bin/bw"))
        );
        let nvm = [PathBuf::from("/home/ana/.nvm/versions/node/v22.1.0/bin")];
        let node = there("/home/ana/.nvm/versions/node/v22.1.0/bin/bw");
        assert_eq!(locate("bw", None, Some(home), &nvm, node), Some(nvm[0].join("bw")));
        // Never from a folder named relative to where Shellglow was started.
        let relative = std::ffi::OsString::from("bin");
        assert_eq!(locate("bw", Some(&relative), None, &[], |p: &Path| p == Path::new("bin/bw")), None);
        assert_eq!(locate("./bw", None, Some(home), &[], |_: &Path| true), None);
        assert_eq!(locate("bw", None, None, &[], |_: &Path| false), None);
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_program_beside_shellglow_is_never_the_one_run() {
        use std::path::{Path, PathBuf};
        let path = std::ffi::OsString::from(r"C:\Shellglow;bin;C:\Tools");
        let own = Path::new(r"c:\shellglow\");
        let appdata = &[PathBuf::from(r"C:\Users\ana\AppData\Roaming\npm")][..];
        let at = |ok: &'static [&'static str]| move |p: &Path| ok.iter().any(|o| p == Path::new(o));
        // Beside Shellglow, and in a folder named relatively: passed over.
        let planted = at(&[r"C:\Shellglow\bw.exe", r"bin\bw.exe", r"C:\Tools\bw.cmd"]);
        let found = locate_windows("bw", Some(&path), appdata, Some(own), planted);
        assert_eq!(found, Some(PathBuf::from(r"C:\Tools\bw.cmd")));
        // Where npm puts it; folder by folder, an .exe before a .cmd in each.
        let npm = at(&[r"C:\Users\ana\AppData\Roaming\npm\bw.cmd"]);
        assert_eq!(
            locate_windows("bw", Some(&path), appdata, Some(own), npm),
            Some(PathBuf::from(r"C:\Users\ana\AppData\Roaming\npm\bw.cmd"))
        );
        let both = at(&[r"C:\Tools\bw.cmd", r"C:\Users\ana\AppData\Roaming\npm\bw.exe"]);
        assert_eq!(
            locate_windows("bw", Some(&path), appdata, Some(own), both),
            Some(PathBuf::from(r"C:\Tools\bw.cmd")),
            "an .exe in a later folder doesn't win over the .cmd found first"
        );
        let one_folder = at(&[r"C:\Tools\bw.cmd", r"C:\Tools\bw.exe"]);
        assert_eq!(
            locate_windows("bw", Some(&path), appdata, Some(own), one_folder),
            Some(PathBuf::from(r"C:\Tools\bw.exe"))
        );
        assert_eq!(locate_windows("bw.exe", Some(&path), &[], None, |_: &Path| true), None);
        // Shellglow's own folder written another way is still its own.
        let own = std::env::temp_dir().join(format!("shellglow-own-{}", std::process::id()));
        std::fs::create_dir_all(own.join("sub")).unwrap();
        let roundabout =
            std::env::join_paths([own.join("sub").join(".."), PathBuf::from(r"C:\Tools")]).unwrap();
        let anywhere = |p: &Path| p.file_name().is_some_and(|n| n == "bw.exe");
        let found = locate_windows("bw", Some(&roundabout), &[], Some(&own), anywhere);
        let _ = std::fs::remove_dir_all(&own);
        assert_eq!(found, Some(PathBuf::from(r"C:\Tools\bw.exe")));
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_codex_is_found_as_npm_s_cmd_a_bat_or_inside_the_codex_app() {
        use std::path::{Path, PathBuf};
        let root = std::env::temp_dir().join(format!("shellglow-find-{}", crate::model::new_id()));
        let npm = root.join("npm");
        let bat = root.join("bat");
        let package = root.join("OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0");
        let resources = package.join("app").join("resources");
        for d in [&npm, &bat, &resources] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(npm.join("codex.cmd"), "@exit /b 0").unwrap();
        std::fs::write(bat.join("gemini.bat"), "@exit /b 0").unwrap();
        std::fs::write(resources.join("codex.exe"), "").unwrap();
        let nowhere = std::ffi::OsString::from(r"C:\nowhere-at-all");
        // Not on the PATH a desktop gave Shellglow: npm's folder, among the others searched.
        let in_npm = locate_windows("codex", Some(&nowhere), std::slice::from_ref(&npm), None, Path::is_file);
        let on_path = std::env::join_paths([&bat]).unwrap();
        let a_bat = locate_windows("gemini", Some(&on_path), &[], None, Path::is_file);
        // Inside the Codex app from the Microsoft Store: the newest of those installed.
        let older = root.join("OpenAI.Codex_26.999.1.0_x64__2p2nqsd0c76g0");
        let packages = [
            ("OpenAI.Codex_26.999.1.0_x64__2p2nqsd0c76g0".to_string(), older),
            ("OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0".to_string(), package.clone()),
            ("Other.App_1.0.0.0_x64__x".to_string(), root.join("other")),
            ("OpenAI.Codex_1.0.0.0_x64__x".to_string(), PathBuf::from(r"relative\folder")),
        ];
        let dirs = bundled_dirs("codex", &packages);
        let bundled = locate_windows("codex", Some(&nowhere), &dirs, None, Path::is_file);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(in_npm, Some(npm.join("codex.cmd")));
        assert_eq!(a_bat, Some(bat.join("gemini.bat")));
        assert_eq!(dirs.first(), Some(&resources), "{dirs:?}");
        assert_eq!(dirs.len(), 2, "only Codex's own packages, named in full: {dirs:?}");
        assert_eq!(bundled, Some(resources.join("codex.exe")));
        // Only the programs a Store app is known to carry.
        assert!(bundled_dirs("bw", &packages).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_proton_pass_is_found_where_its_installer_puts_it_or_on_the_path_saved_since() {
        use std::ffi::OsString;
        use std::path::Path;
        // The person installed pass-cli with Proton's install.ps1 after Shellglow started: it is in
        // %LOCALAPPDATA%\Programs\ProtonPass, and only the PATH kept in the registry names that folder.
        let root = std::env::temp_dir().join(format!("shellglow-pass-{}", crate::model::new_id()));
        let installed = root.join("Local").join("Programs").join("ProtonPass");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::write(installed.join("pass-cli.exe"), "").unwrap();
        let local = root.join("Local");
        let var = |name: &str| (name == "LOCALAPPDATA").then(|| OsString::from(&local));
        let nowhere = OsString::from(r"C:\nowhere-at-all");
        let dirs = own_installs("pass-cli", var);
        let by_folder = locate_windows("pass-cli", Some(&nowhere), &dirs, None, Path::is_file);
        // Another program isn't looked for in Proton's folder.
        let other = own_installs("bw", var);
        let saved = r"%LOCALAPPDATA%\Programs\ProtonPass; relative\bin ;%NOT_SET_HERE%\x;;C:\Tools";
        let from_registry = path_dirs(saved, var);
        let by_path = locate_windows("pass-cli", Some(&nowhere), &from_registry, None, Path::is_file);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(by_folder, Some(installed.join("pass-cli.exe")));
        assert!(!other.contains(&installed), "{other:?}");
        assert_eq!(from_registry, [installed.clone(), std::path::PathBuf::from(r"C:\Tools")]);
        assert_eq!(by_path, Some(installed.join("pass-cli.exe")));
    }

    #[cfg(windows)]
    #[test]
    fn the_saved_path_puts_the_computer_s_folders_first_and_the_extra_folders_are_read_only_when_needed() {
        use std::ffi::OsString;
        use std::path::{Path, PathBuf};
        let var = |name: &str| (name == "TOOLS").then(|| OsString::from(r"C:\Saved"));
        let joined = joined_path(Some(r"C:\Machine;%TOOLS%\bin"), Some(r"C:\User"), var);
        assert_eq!(
            joined,
            [PathBuf::from(r"C:\Machine"), PathBuf::from(r"C:\Saved\bin"), PathBuf::from(r"C:\User")]
        );
        // Found on the PATH: the folders after it are never worked out.
        let path = OsString::from(r"C:\Tools");
        let on_path = |p: &Path| p == Path::new(r"C:\Tools\bw.exe");
        let asked = std::cell::Cell::new(false);
        let more = || {
            asked.set(true);
            vec![PathBuf::from(r"C:\Later")]
        };
        assert_eq!(
            locate_windows_then("bw", Some(&path), more, None, on_path),
            Some(PathBuf::from(r"C:\Tools\bw.exe"))
        );
        assert!(!asked.get());
        let later = |p: &Path| p == Path::new(r"C:\Later\bw.exe");
        let more = || {
            asked.set(true);
            vec![PathBuf::from(r"C:\Later")]
        };
        assert_eq!(
            locate_windows_then("bw", Some(&path), more, None, later),
            Some(PathBuf::from(r"C:\Later\bw.exe"))
        );
        assert!(asked.get());
    }

    #[test]
    fn odd_names_and_values_are_refused_before_anything_runs() {
        let runner = SystemRunner::default();
        let value = Secret::new("x");
        for name in ["", "lower", "A=B", "1A", "A B"] {
            let e = runner.run("shellglow-no-such-program", &[], &[(name, &value)], None);
            assert!(matches!(e, Err(Error::Invalid(_))), "{name:?}");
        }
        let nul = Secret::new("a\0b");
        let e = runner.run("shellglow-no-such-program", &[], &[("A", &nul)], None);
        assert!(matches!(e, Err(Error::Invalid(_))));
        let e = runner.run("shellglow-no-such-program", &[], &[], None);
        assert!(matches!(e, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound));
    }

    /// A program that starts another, which writes a file after a few seconds, and then waits far longer
    /// than it is given, without reading what it is sent.
    fn starts_a_helper(dir: &std::path::Path) -> (String, Vec<String>) {
        let marker = dir.join("marker.txt");
        if cfg!(windows) {
            let inner = dir.join("inner.cmd");
            std::fs::write(
                &inner,
                format!("@ping -n 6 127.0.0.1 >nul\r\n@echo x>\"{}\"\r\n", marker.display()),
            )
            .unwrap();
            let outer = dir.join("outer.cmd");
            let text = format!("@start /b \"\" \"{}\"\r\n@ping -n 30 127.0.0.1 >nul\r\n", inner.display());
            std::fs::write(&outer, text).unwrap();
            (outer.to_string_lossy().into_owned(), Vec::new())
        } else {
            let script = format!("(sleep 5; touch '{}') & sleep 30", marker.display());
            ("sh".into(), vec!["-c".into(), script])
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_ai_app_is_stopped_with_what_it_started() {
        let dir = std::env::temp_dir().join(format!("shellglow-runner-app-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join("marker.txt"));
        let (program, args) = starts_a_helper(&dir);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut c = app_command(&program, &args, &[], &dir).unwrap();
        let (child, tree) = spawn_app(&mut c).unwrap();
        // The helper is running (a `.cmd` file's or a shell's), then the app is stopped while it runs.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        tree.stop();
        drop(child);
        // The helper would have written by now.
        tokio::time::sleep(Duration::from_secs(7)).await;
        let written = dir.join("marker.txt").exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!written, "what the AI app started is still running");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_ai_app_still_running_is_stopped_before_it_is_waited_for() {
        let dir = std::env::temp_dir().join(format!("shellglow-runner-finish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (program, args) = starts_a_helper(&dir);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut c = app_command(&program, &args, &[], &dir).unwrap();
        let (mut child, tree) = spawn_app(&mut c).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let began = Instant::now();
        let ended = tokio::time::timeout(Duration::from_secs(15), finish(&mut child, &tree)).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(ended, Ok(false), "waited for an app that was still running");
        assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
    }

    /// A program that, when it runs at all, leaves a mark at once.
    #[cfg(windows)]
    fn marks(dir: &std::path::Path) -> (tokio::process::Command, std::path::PathBuf) {
        let mark = dir.join("ran.txt");
        let line = format!("echo x> {}", mark.display());
        (app_command("cmd", &["/d", "/c", &line], &[], dir).unwrap(), mark)
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn on_windows_an_ai_app_that_can_t_be_kept_in_a_group_never_runs() {
        let dir = std::env::temp_dir().join(format!("shellglow-runner-unkept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // No group can be made.
        let (mut c, mark) = marks(&dir);
        let no_group =
            spawn_app_in(&mut c, || Err(std::io::Error::other("refused")), |g, pid| g.adopt_paused(pid));
        // A group, which Windows won't let it join (it stays paused).
        let (mut c, _) = marks(&dir);
        let not_joined = spawn_app_in(&mut c, shellglow_osbind::ProgramGroup::new, |_, _| Ok(false));
        let (mut c, _) = marks(&dir);
        let broken = spawn_app_in(&mut c, shellglow_osbind::ProgramGroup::new, |_, _| {
            Err(std::io::Error::other("can't resume"))
        });
        tokio::time::sleep(Duration::from_secs(2)).await;
        let ran = mark.exists();
        // And one that is kept does run.
        let (mut c, _) = marks(&dir);
        let (mut child, tree) = spawn_app(&mut c).unwrap();
        let _ = child.wait().await;
        drop(tree);
        let kept_ran = mark.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(no_group.is_err() && not_joined.is_err() && broken.is_err());
        assert!(!ran, "an app outside any group ran");
        assert!(kept_ran);
    }

    #[test]
    fn a_program_that_takes_too_long_is_stopped_with_what_it_started() {
        let dir = std::env::temp_dir().join(format!("shellglow-runner-late-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join("marker.txt"));
        let (program, args) = starts_a_helper(&dir);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        // More than any pipe holds, to a program that never reads it.
        let sent = Secret::new("x".repeat(4 << 20));
        let started = Instant::now();
        // Long enough for the helper to be started even on a busy machine: one that is being started at the
        // very moment the tree is stopped can slip through on Windows, which this can't help.
        let out = SystemRunner::new(Duration::from_secs(2)).run(&program, &args, &[], Some(&sent));
        assert!(matches!(out, Err(Error::Protocol(_))));
        assert!(started.elapsed() < Duration::from_secs(12), "{:?}", started.elapsed());
        // The helper would have written by now.
        std::thread::sleep(Duration::from_secs(7));
        let written = dir.join("marker.txt").exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!written, "the helper it started is still running");
    }

    #[cfg(windows)]
    #[test]
    fn a_command_file_is_found_when_there_is_no_program() {
        let dir = std::env::temp_dir().join(format!("shellglow-runner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sgfake.cmd"), "@echo %SHELLGLOW_TEST_VALUE% %1\r\n").unwrap();
        // Found by its name alone, in the folders programs are looked for, as a real one would be.
        let mut folders = vec![dir.clone()];
        folders.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        let path = Secret::new(std::env::join_paths(folders).unwrap().to_string_lossy().into_owned());
        let value = Secret::new("from-env");
        let runner = SystemRunner::new(Duration::from_secs(20));
        let out = runner.run("sgfake", &["arg"], &[("PATH", &path), ("SHELLGLOW_TEST_VALUE", &value)], None);
        let _ = std::fs::remove_dir_all(&dir);
        let out = out.unwrap();
        assert!(out.success);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "from-env arg");
    }
}
