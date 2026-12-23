// SPDX-License-Identifier: GPL-3.0-only
//! Programs on this computer: shells, WSL, and helpers such as a Mosh client.

use super::{FromRemote, Link, ToRemote, link};
use crate::{Error, Result};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::io::{Read, Write};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub label: String,
    pub path: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub folder: Option<String>,
}

/// How [`shells`] starts PowerShell and Git Bash, which [`super::folder`] knows them by.
pub(super) const POWERSHELL_ARGS: &[&str] = &["-NoLogo"];
pub(super) const GIT_BASH_ARGS: &[&str] = &["--login", "-i"];

/// The shells this computer has, best first. `exists` says whether a program can be found.
pub fn shells(exists: &dyn Fn(&str) -> bool) -> Vec<Program> {
    let p = |label: &str, path: &str, args: &[&str]| Program {
        label: label.into(),
        path: path.into(),
        args: args.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    };
    let all = if cfg!(windows) {
        // Windows' own programs by their full path in System32, never a file of the same name elsewhere.
        vec![
            p("PowerShell 7", "pwsh.exe", POWERSHELL_ARGS),
            p("PowerShell", &windows_powershell(), POWERSHELL_ARGS),
            p("Command Prompt", &system32_text("cmd.exe"), &[]),
            p("Git Bash", "C:/Program Files/Git/bin/bash.exe", GIT_BASH_ARGS),
            p("WSL", &system32_text("wsl.exe"), &["~"]),
        ]
    } else {
        let all = vec![
            p("Bash", "bash", &["-l"]),
            p("Zsh", "zsh", &["-l"]),
            p("Fish", "fish", &["-l"]),
            p("PowerShell", "pwsh", POWERSHELL_ARGS),
            p("sh", "sh", &[]),
        ];
        // In a Flatpak `$SHELL` is the sandbox's: the person's own is the computer's.
        if shellglow_osbind::host::sandboxed() {
            return found_on_the_computer(own_first(all, shellglow_osbind::host::own_shell().as_deref()));
        }
        own_first(all, std::env::var("SHELL").ok().as_deref())
    };
    all.into_iter().filter(|s| exists(&s.path)).collect()
}

/// In a Flatpak, the shells there are on the computer, each by where it is found there: asked once for all of them,
/// so starting one asks nothing more (ADR 0017, item 7).
fn found_on_the_computer(all: Vec<Program>) -> Vec<Program> {
    let names: Vec<&str> = all.iter().map(|p| p.path.as_str()).collect();
    let found = shellglow_osbind::host::find(&names, &[]);
    all.into_iter()
        .zip(found)
        .filter_map(|(mut p, at)| {
            if p.path.contains('/') {
                return shellglow_osbind::host::is_program(std::path::Path::new(&p.path)).then_some(p);
            }
            p.path = at?.to_string_lossy().into_owned();
            Some(p)
        })
        .collect()
}

/// The shell the person chose for themselves (`$SHELL`) first, as they set it.
fn own_first(mut all: Vec<Program>, own: Option<&str>) -> Vec<Program> {
    let Some(own) = own.map(str::trim).filter(|s| !s.is_empty()) else { return all };
    let name = std::path::Path::new(own).file_name().map(|n| n.to_string_lossy().into_owned());
    let Some(name) = name else { return all };
    let mine = match all.iter().position(|p| p.path == name) {
        Some(i) => {
            let mut p = all.remove(i);
            p.path = own.to_string();
            p
        }
        None => Program { label: name, path: own.to_string(), args: vec!["-l".into()], ..Program::default() },
    };
    all.insert(0, mine);
    all
}

/// A program in Windows' own System32 folder by its full path, so a file of the same name in the current
/// folder or on the PATH is never started instead.
pub(crate) fn system32(name: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| r"C:\Windows".into());
    root.join("System32").join(name)
}

/// [`system32`] as text, for a [`Program`]'s path.
fn system32_text(name: &str) -> String {
    system32(name).to_string_lossy().into_owned()
}

/// Windows PowerShell by its full path in System32.
fn windows_powershell() -> String {
    system32_text(r"WindowsPowerShell\v1.0\powershell.exe")
}

impl Program {
    /// The folder of this computer it starts in, as Shellglow writes paths. None for WSL, whose files are its
    /// own.
    pub fn starts_in(&self) -> Option<String> {
        if cfg!(windows) && self.name() == "wsl" {
            return None;
        }
        let folder = match &self.folder {
            Some(f) => f.clone(),
            None => dirs::home_dir()?.to_string_lossy().into_owned(),
        };
        Some(crate::transfer::local::with_slashes(&folder))
    }
    /// The name of its file, in small letters and without `.exe`.
    pub(super) fn name(&self) -> String {
        let path = self.path.replace('\\', "/").to_lowercase();
        let name = path.rsplit('/').next().unwrap_or_default();
        name.strip_suffix(".exe").unwrap_or(name).to_string()
    }
    /// Whether a saved local shell's address names this program: by its label, its path, or (on Windows, where
    /// Windows' own programs are named in full) the file name of its path in any capitals. In a Flatpak, where a
    /// shell is kept by its full path on the computer, by that path's file name too.
    pub fn answers_to(&self, address: &str) -> bool {
        if self.label == address || self.path == address {
            return true;
        }
        if shellglow_osbind::host::sandboxed()
            && !address.contains('/')
            && std::path::Path::new(&self.path).file_name().is_some_and(|n| n == address)
        {
            return true;
        }
        cfg!(windows)
            && !address.is_empty()
            && std::path::Path::new(&self.path.replace('\\', "/"))
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(address))
    }
}

/// Whether a program a local host names would be found as it is started ([`open`]): a full path that exists, a
/// name with its ending on the PATH, or a bare name found the way Shellglow finds the programs it runs
/// ([`crate::secrets::runner::find_program`]: the PATH, then where a person's own installs go).
pub fn program_found(name: &str) -> bool {
    if name.contains(['/', '\\', '.']) {
        return on_path(name);
    }
    crate::secrets::runner::find_program(name).is_some()
}

/// Where a program [`open`] starts is: a bare name as [`program_found`] finds it, anything else as given.
fn resolved(path: &str) -> std::ffi::OsString {
    if path.contains(['/', '\\', '.']) {
        return path.into();
    }
    crate::secrets::runner::find_program(path).map_or_else(|| path.into(), std::path::PathBuf::into_os_string)
}

/// Whether a program is on the PATH (or is a full path that exists). In a Flatpak, the computer's PATH and files.
pub fn on_path(name: &str) -> bool {
    if shellglow_osbind::host::sandboxed() {
        return if name.contains('/') {
            shellglow_osbind::host::is_program(std::path::Path::new(name))
        } else {
            shellglow_osbind::host::find(&[name], &[]).into_iter().next().flatten().is_some()
        };
    }
    if name.contains('/') || name.contains('\\') {
        return std::path::Path::new(name).exists();
    }
    std::env::var_os("PATH").is_some_and(|p| in_folders(&p, name))
}

/// Whether `name` is a file in one of the folders listed in `path`. A relative folder (or an empty entry,
/// which means the current one) depends on where Shellglow was started, so it doesn't count.
fn in_folders(path: &std::ffi::OsStr, name: &str) -> bool {
    std::env::split_paths(path).filter(|d| d.is_absolute()).any(|d| d.join(name).is_file())
}

/// The names of the installed WSL systems, from the list Windows keeps. Asking `wsl.exe` would start its
/// service and can take long; reading the list is instant.
pub fn wsl_names() -> Vec<String> {
    #[cfg(windows)]
    {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Lxss");
        let Ok(key) = key else { return Vec::new() };
        let mut v: Vec<String> = key
            .enum_keys()
            .filter_map(|k| key.open_subkey(k.ok()?).ok()?.get_value("DistributionName").ok())
            .collect();
        v.sort();
        v
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// The saved PuTTY sessions of this person, as the text a registry export would have.
pub fn putty_sessions() -> Option<zeroize::Zeroizing<String>> {
    #[cfg(windows)]
    {
        const PATH: &str = "Software\\SimonTatham\\PuTTY\\Sessions";
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(PATH).ok()?;
        let mut out = zeroize::Zeroizing::new(String::from("Windows Registry Editor Version 5.00\n"));
        let mut any = false;
        for name in key.enum_keys().flatten() {
            let Ok(session) = key.open_subkey(&name) else { continue };
            any = true;
            out.push_str(&format!("\n[HKEY_CURRENT_USER\\{PATH}\\{name}]\n"));
            for (k, v) in session.enum_values().flatten() {
                use winreg::types::FromRegValue;
                if let Ok(n) = u32::from_reg_value(&v) {
                    out.push_str(&format!("\"{k}\"=dword:{n:08x}\n"));
                } else if let Ok(t) = String::from_reg_value(&v) {
                    let t = zeroize::Zeroizing::new(t.replace('\\', "\\\\").replace('"', "\\\""));
                    out.push_str(&format!("\"{k}\"=\"{}\"\n", t.as_str()));
                }
            }
        }
        any.then_some(out)
    }
    #[cfg(not(windows))]
    None
}

/// How to open a WSL distribution; an empty name is the default one.
pub fn wsl(distro: &str, user: &str) -> Program {
    let mut args = Vec::new();
    if !distro.is_empty() {
        // Written as Windows has it: a list from another program may use other capitals.
        let known = wsl_names().into_iter().find(|n| n.eq_ignore_ascii_case(distro));
        args.extend(["-d".to_string(), known.unwrap_or_else(|| distro.to_string())]);
    }
    if !user.is_empty() {
        args.extend(["-u".to_string(), user.to_string()]);
    }
    args.extend(["--cd".to_string(), "~".to_string()]);
    Program { label: "WSL".into(), path: system32_text("wsl.exe"), args, ..Default::default() }
}

/// How to start the Mosh client, which must be installed.
pub fn mosh(user: &str, host: &str, port: u16) -> Result<Program> {
    // On Windows this goes through WSL, so nothing a shell would understand may get in.
    if !crate::hosts::is_host_name(host) || !crate::hosts::is_user_name(user) || user.contains([' ', '$']) {
        return Err(Error::Invalid("that isn't a host name".into()));
    }
    let target = if user.is_empty() { host.to_string() } else { format!("{user}@{host}") };
    let args = vec![format!("--ssh=ssh -p {port}"), "--".into(), target];
    Ok(if cfg!(windows) {
        // Started directly, with no shell in between.
        let mut a = vec!["--exec".to_string(), "mosh".to_string()];
        a.extend(args);
        Program { label: "Mosh".into(), path: system32_text("wsl.exe"), args: a, ..Default::default() }
    } else {
        Program { label: "Mosh".into(), path: "mosh".into(), args, ..Default::default() }
    })
}

/// How to run a script file. It is given to the program that understands it as one argument, never typed.
pub fn script(file: &std::path::Path) -> Result<Program> {
    if !file.is_file() {
        return Err(Error::NotFound(file.display().to_string()));
    }
    let full = std::path::absolute(file)?.to_string_lossy().into_owned();
    let ending = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (path, args): (String, Vec<String>) = match ending.as_str() {
        "ps1" if cfg!(windows) => (windows_powershell(), vec!["-NoLogo".into(), "-File".into(), full]),
        "sh" | "" => ("bash".into(), vec![full]),
        _ => return Err(Error::Unsupported("only .sh and .ps1 scripts can be run".into())),
    };
    let label = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Program { label, path, args, ..Program::default() })
}

/// The locale for a shell from the system's language ("pt-PT", "zh-Hans-CN"): `LANG` when the system has it
/// (`has`), else only UTF-8 for its characters, which every macOS has.
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "only macOS leaves the locale unset"))]
fn locale_for(system: &str, has: impl Fn(&str) -> bool) -> (&'static str, String) {
    let parts: Vec<&str> = system.split(['-', '_', '.', '@']).collect();
    let letters = |p: &&str, n: usize| p.len() == n && p.chars().all(|c| c.is_ascii_alphabetic());
    let language = parts.first().filter(|p| letters(p, 2) || letters(p, 3));
    let region = parts.iter().skip(1).find(|p| letters(p, 2));
    if let (Some(language), Some(region)) = (language, region) {
        let name = format!("{}_{}.UTF-8", language.to_ascii_lowercase(), region.to_ascii_uppercase());
        if has(&name) {
            return ("LANG", name);
        }
    }
    ("LC_CTYPE", "UTF-8".into())
}

/// The settings every program in a terminal gets.
const TERMINAL_ENV: [(&str, &str); 3] =
    [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "Shellglow")];

/// In a Flatpak, a terminal's program started on the computer outside it, with its settings and folder handed
/// over (ADR 0017, item 7); `flatpak-spawn` itself starts in the home folder.
fn outside(p: &Program) -> std::io::Result<CommandBuilder> {
    use std::ffi::OsString;
    let env: Vec<(OsString, Option<OsString>)> = TERMINAL_ENV
        .iter()
        .map(|(k, v)| (*k, *v))
        .chain(p.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .map(|(k, v)| (OsString::from(k), Some(OsString::from(v))))
        .collect();
    let folder = p.folder.clone().map(std::path::PathBuf::from).or_else(dirs::home_dir);
    let args: Vec<OsString> = p.args.iter().map(OsString::from).collect();
    let (program, args) =
        shellglow_osbind::host::program_and_args(&resolved(&p.path), &args, &env, folder.as_deref())?;
    let mut cmd = CommandBuilder::new(program);
    cmd.args(args);
    // Flatpak's helper makes the terminal the program's own only if nothing in the sandbox holds it already:
    // otherwise a shell has no job control, and sudo or an editor finds no terminal.
    cmd.set_controlling_tty(false);
    Ok(cmd)
}

/// A program started in a terminal, for as long as it runs.
#[derive(Clone)]
pub(crate) struct Started {
    /// The number of its process.
    pub process: u32,
    /// Its terminal, open only as long as what serves it.
    #[cfg(unix)]
    pub terminal: std::sync::Weak<std::sync::Mutex<Box<dyn portable_pty::MasterPty + Send>>>,
}

impl Started {
    /// Whether its terminal is set as a shell's line editor needs it: it hands on what is typed key by key, and shows
    /// none of it by itself. None where the system doesn't say.
    pub(crate) fn edits(&self) -> Option<bool> {
        #[cfg(unix)]
        {
            let terminal = self.terminal.upgrade()?;
            let settings = crate::live::lock(&terminal).get_termios()?;
            let (input, local) = (settings.input_flags.bits(), settings.local_flags.bits());
            // A question for one key that isn't shown changes no more than that, except in mksh. A line editor also
            // gets Enter as it is, or the keys that are the terminal's own otherwise.
            let enter = input & libc::ICRNL == 0 || input & libc::INLCR != 0;
            let more = enter || local & (libc::ISIG | libc::IEXTEN) != libc::ISIG | libc::IEXTEN;
            Some(local & (libc::ICANON | libc::ECHO) == 0 && more)
        }
        #[cfg(windows)]
        None
    }
}

/// Start a program in a new terminal.
pub fn open(p: &Program, cols: u16, rows: u16) -> Result<Link> {
    start(p, cols, rows).map(|(link, _)| link)
}

/// [`open`], and what was started.
pub(crate) fn start(p: &Program, cols: u16, rows: u16) -> Result<(Link, Option<Started>)> {
    let fail = |e: String| Error::Connect(format!("{} didn't start: {e}", p.label));
    let size = PtySize { rows, cols, pixel_width: 0, pixel_height: 0 };
    let pair = native_pty_system().openpty(size).map_err(|e| fail(e.to_string()))?;
    let mut cmd = if shellglow_osbind::host::sandboxed() {
        outside(p).map_err(|e| fail(e.to_string()))?
    } else {
        let mut cmd = CommandBuilder::new(resolved(&p.path));
        cmd.args(&p.args);
        cmd
    };
    for (k, v) in TERMINAL_ENV {
        cmd.env(k, v);
    }
    // macOS starts an app from Finder or the Dock with no locale set, and a shell would then take its text for
    // ASCII. Like Terminal, Shellglow gives the system's language when nothing says otherwise.
    #[cfg(target_os = "macos")]
    if ["LANG", "LC_ALL", "LC_CTYPE"].iter().all(|k| std::env::var_os(k).is_none()) {
        let system = sys_locale::get_locale().unwrap_or_default();
        let (key, value) =
            locale_for(&system, |name| std::path::Path::new("/usr/share/locale").join(name).is_dir());
        cmd.env(key, value);
    }
    for (k, v) in &p.env {
        cmd.env(k, v);
    }
    match &p.folder {
        // In a Flatpak the folder was handed over: the computer's may not be in the sandbox.
        _ if shellglow_osbind::host::sandboxed() => {
            if let Some(h) = dirs::home_dir() {
                cmd.cwd(h);
            }
        }
        Some(f) => cmd.cwd(f),
        None => {
            if let Some(h) = dirs::home_dir() {
                cmd.cwd(h);
            }
        }
    }
    let mut child = pair.slave.spawn_command(cmd).map_err(|e| fail(e.to_string()))?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| fail(e.to_string()))?;
    let mut writer = pair.master.take_writer().map_err(|e| fail(e.to_string()))?;
    let mut killer = child.clone_killer();
    let master = std::sync::Arc::new(std::sync::Mutex::new(pair.master));
    let started = child.process_id().map(|process| Started {
        process,
        #[cfg(unix)]
        terminal: std::sync::Arc::downgrade(&master),
    });
    let (l, mut end) = link();
    let tx = end.tx.clone();
    // Says the last output has been passed on.
    let (read_all, all_read) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _done = read_all;
        let mut buf = vec![0u8; 65_536];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.blocking_send(FromRemote::Data(buf.get(..n).unwrap_or_default().to_vec())).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        while let Some(m) = end.rx.blocking_recv() {
            match m {
                ToRemote::Data(b) => {
                    if writer.write_all(&b).and_then(|()| writer.flush()).is_err() {
                        return;
                    }
                }
                ToRemote::Resize { cols, rows } => {
                    let size = PtySize { rows, cols, pixel_width: 0, pixel_height: 0 };
                    let _ = crate::live::lock(&master).resize(size);
                }
                ToRemote::Close => break,
            }
        }
        let _ = killer.kill();
    });
    let tx = end.tx;
    std::thread::spawn(move || {
        let code = child.wait().ok().map(|s| s.exit_code() as i32);
        // Let the last output through first. Windows keeps the terminal open after the program ends, so
        // there the reader may never finish; don't wait long for it.
        let _ = all_read.recv_timeout(std::time::Duration::from_millis(150));
        let _ = tx.blocking_send(FromRemote::Closed { code, reason: "the program ended".into() });
    });
    Ok((l, started))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_shell_gets_the_system_s_language_where_the_system_has_it() {
        let has = |name: &str| ["pt_PT.UTF-8", "zh_CN.UTF-8", "en_US.UTF-8"].contains(&name);
        assert_eq!(locale_for("pt-PT", has), ("LANG", "pt_PT.UTF-8".into()));
        assert_eq!(locale_for("zh-Hans-CN", has), ("LANG", "zh_CN.UTF-8".into()));
        assert_eq!(locale_for("en_US", has), ("LANG", "en_US.UTF-8".into()));
        // No region, one the system lacks, or nothing known: the characters are still UTF-8.
        for system in ["de", "xx-YY", "", "C"] {
            assert_eq!(locale_for(system, has), ("LC_CTYPE", "UTF-8".into()), "{system}");
        }
    }
    #[test]
    fn only_absolute_folders_on_the_path_count() {
        // Tests run in the crate's folder, which has this file.
        let here = std::env::current_dir().unwrap();
        assert!(in_folders(here.as_os_str(), "Cargo.toml"));
        let relative = std::env::join_paths([".", ""]).unwrap();
        assert!(!in_folders(&relative, "Cargo.toml"));
    }
    #[tokio::test]
    async fn runs_a_program_and_reports_its_end() {
        let (path, args) =
            if cfg!(windows) { ("cmd.exe", ["/C", "echo hello"]) } else { ("sh", ["-c", "echo hello"]) };
        let p = Program {
            label: "t".into(),
            path: path.into(),
            args: args.map(String::from).to_vec(),
            ..Default::default()
        };
        let mut l = open(&p, 80, 24).unwrap();
        let mut text = Vec::new();
        let code = loop {
            match tokio::time::timeout(std::time::Duration::from_secs(20), l.rx.recv()).await.unwrap() {
                Some(FromRemote::Data(b)) => {
                    // ConPTY asks where the cursor is before it goes on.
                    if b.windows(4).any(|w| w == b"\x1b[6n") {
                        l.tx.send(ToRemote::Data(b"\x1b[1;1R".to_vec())).await.unwrap();
                    }
                    text.extend(b);
                }
                Some(FromRemote::Closed { code, .. }) => break code,
                None => panic!("no end"),
            }
        };
        assert_eq!(code, Some(0));
        assert!(String::from_utf8_lossy(&text).contains("hello"));
    }
    #[test]
    fn helpers_refuse_tricks() {
        assert!(mosh("u", "-oProxyCommand=x", 22).is_err());
        assert!(mosh("u", "web", 22).is_ok());
        for bad in ["web;calc.exe", "web`id`", "$(id)", "a b", "web|x", "web&x"] {
            assert!(mosh("u", bad, 22).is_err() && mosh(bad, "web", 22).is_err(), "{bad}");
        }
        assert_eq!(wsl("Debian", "ana").args, ["-d", "Debian", "-u", "ana", "--cd", "~"]);
        assert!(shells(&|_| false).is_empty());
        assert!(!shells(&|_| true).is_empty());
    }

    #[test]
    fn the_persons_own_shell_comes_first() {
        let p = |path: &str| Program { label: path.into(), path: path.into(), ..Default::default() };
        let all = || vec![p("bash"), p("zsh"), p("sh")];
        let paths = |v: Vec<Program>| v.into_iter().map(|p| p.path).collect::<Vec<_>>();
        assert_eq!(paths(own_first(all(), Some("/usr/bin/zsh"))), ["/usr/bin/zsh", "bash", "sh"]);
        assert_eq!(paths(own_first(all(), Some("/opt/bin/nu"))), ["/opt/bin/nu", "bash", "zsh", "sh"]);
        assert_eq!(paths(own_first(all(), None)), ["bash", "zsh", "sh"]);
        assert_eq!(paths(own_first(all(), Some(" "))), ["bash", "zsh", "sh"]);
    }

    #[test]
    fn system_programs_are_named_in_full() {
        let cmd = system32("cmd.exe");
        assert!(cmd.ends_with("System32/cmd.exe") || cmd.to_string_lossy().ends_with(r"System32\cmd.exe"));
        #[cfg(windows)]
        assert!(cmd.is_absolute() && cmd.is_file(), "{}", cmd.display());
        // Windows' own shells and WSL are started by their full path, never a file of that name elsewhere.
        if cfg!(windows) {
            let all = shells(&|_| true);
            for label in ["PowerShell", "Command Prompt", "WSL"] {
                let s = all.iter().find(|s| s.label == label).unwrap();
                assert!(std::path::Path::new(&s.path).is_absolute(), "{}", s.path);
                assert!(s.path.to_lowercase().contains(r"\system32\"), "{}", s.path);
            }
            assert!(std::path::Path::new(&wsl("", "").path).is_absolute());
            assert!(std::path::Path::new(&mosh("u", "web", 22).unwrap().path).is_absolute());
            // A host saved with the bare name still names it.
            let ps = all.iter().find(|s| s.label == "PowerShell").unwrap();
            assert!(
                ps.answers_to("powershell.exe")
                    && ps.answers_to("PowerShell.EXE")
                    && ps.answers_to("PowerShell")
            );
            assert!(!ps.answers_to("cmd.exe") && !ps.answers_to(""));
        }
    }

    #[test]
    fn a_bare_name_is_found_the_way_it_is_started() {
        let name = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(program_found(name));
        assert_eq!(
            resolved(name),
            std::ffi::OsString::from(crate::secrets::runner::find_program(name).unwrap())
        );
        assert!(!program_found("shellglow-no-such-program-anywhere"));
        assert_eq!(resolved("shellglow-no-such-program-anywhere"), "shellglow-no-such-program-anywhere");
    }
}
