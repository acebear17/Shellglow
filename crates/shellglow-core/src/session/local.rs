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

/// What PowerShell runs once the person's profile has: their own prompt stays, and each time it is shown the
/// folder is said too (OSC 9;9). Fixed text: nothing from a host, a setting or a path goes in it (ADR 0065).
/// Their prompt runs first, so it still sees how the last command ended; and it has no double quotes, which
/// PowerShell 5 would lose from its command line.
const POWERSHELL_TELLS: &str = "$global:__shellglowPrompt=$function:prompt;\
    function global:prompt{& $global:__shellglowPrompt;\
    $l=$ExecutionContext.SessionState.Path.CurrentLocation;\
    if($l.Provider.Name -eq 'FileSystem'){\
    Write-Host -NoNewline ([string][char]27+']9;9;'+$l.ProviderPath+[char]7)}}";
/// The same at the start of Command Prompt's `PROMPT`.
const CMD_TELLS: &str = r"$e]9;9;$P$e\";
/// The same for Git Bash, which knows how Windows writes its folder.
const GIT_BASH_TELLS: &str = r#"printf '\033]9;9;%s\033\\' "$(pwd -W 2>/dev/null)""#;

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
            p("PowerShell 7", "pwsh.exe", &["-NoLogo"]),
            p("PowerShell", &windows_powershell(), &["-NoLogo"]),
            p("Command Prompt", &system32_text("cmd.exe"), &[]),
            p("Git Bash", "C:/Program Files/Git/bin/bash.exe", &["--login", "-i"]),
            p("WSL", &system32_text("wsl.exe"), &["~"]),
        ]
    } else {
        let all = vec![
            p("Bash", "bash", &["-l"]),
            p("Zsh", "zsh", &["-l"]),
            p("Fish", "fish", &["-l"]),
            p("PowerShell", "pwsh", &["-NoLogo"]),
            p("sh", "sh", &[]),
        ];
        own_first(all, std::env::var("SHELL").ok().as_deref())
    };
    all.into_iter().filter(|s| exists(&s.path)).collect()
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
        let path = self.path.replace('\\', "/");
        let name = path.rsplit('/').next().unwrap_or_default();
        if cfg!(windows) && (name.eq_ignore_ascii_case("wsl.exe") || name.eq_ignore_ascii_case("wsl")) {
            return None;
        }
        let folder = match &self.folder {
            Some(f) => f.clone(),
            None => dirs::home_dir()?.to_string_lossy().into_owned(),
        };
        Some(crate::transfer::local::with_slashes(&folder))
    }
    /// Whether it is a PowerShell, by its file name.
    fn is_powershell(&self) -> bool {
        matches!(self.name().as_str(), "powershell" | "pwsh")
    }
    /// The name of its file, in small letters and without `.exe`.
    fn name(&self) -> String {
        let path = self.path.replace('\\', "/").to_lowercase();
        let name = path.rsplit('/').next().unwrap_or_default();
        name.strip_suffix(".exe").unwrap_or(name).to_string()
    }
    /// The same program, asked to say its folder at each prompt (ADR 0065). Only a shell started just as
    /// [`shells`] lists it: one with arguments of its own, a script or any other program stays as it is.
    pub(crate) fn telling_its_folder(&self) -> Program {
        let mut p = self.clone();
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        match (self.name().as_str(), args.as_slice()) {
            ("powershell" | "pwsh", ["-NoLogo"]) => {
                p.args.extend(["-NoExit", "-Command", POWERSHELL_TELLS].map(String::from));
            }
            ("cmd", []) if cfg!(windows) => p.put_first("PROMPT", |own| {
                format!("{CMD_TELLS}{}", own.unwrap_or("$P$G").trim_start_matches(CMD_TELLS))
            }),
            // The person's own runs first, so it still sees how the last command ended.
            ("bash", ["--login", "-i"]) if cfg!(windows) => p.put_first("PROMPT_COMMAND", |own| match own {
                Some(own) if own.contains(GIT_BASH_TELLS) => own.to_string(),
                Some(own) => format!("{own}\n{GIT_BASH_TELLS}"),
                None => GIT_BASH_TELLS.to_string(),
            }),
            _ => {}
        }
        p
    }
    /// Give it a variable made from the one it would have had: its host's, or else Shellglow's own.
    fn put_first(&mut self, name: &str, make: impl Fn(Option<&str>) -> String) {
        let of_host =
            self.env.iter().rposition(|(k, _)| k.eq_ignore_ascii_case(name)).map(|i| self.env.remove(i));
        let own = of_host.map(|(_, v)| v).or_else(|| std::env::var(name).ok());
        let value = make(own.as_deref().filter(|v| !v.trim().is_empty()));
        self.env.push((name.to_string(), value));
    }
    /// Whether a saved local shell's address names this program: by its label, its path, or (on Windows, where
    /// Windows' own programs are named in full) the file name of its path in any capitals.
    pub fn answers_to(&self, address: &str) -> bool {
        if self.label == address || self.path == address {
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

/// Whether a program is on the PATH (or is a full path that exists).
pub fn on_path(name: &str) -> bool {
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

/// The folder the shell running as this process is in, where the system tells (ADR 0065). PowerShell's process
/// doesn't move with it, so [`start`] doesn't give its number.
pub(crate) fn folder_of(process: u32) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let folder = std::fs::read_link(format!("/proc/{process}/cwd")).ok()?;
    folder.into_os_string().into_string().ok()
}

/// Start a program in a new terminal.
pub fn open(p: &Program, cols: u16, rows: u16) -> Result<Link> {
    start(p, cols, rows).map(|(link, _)| link)
}

/// [`open`], and the number of the process whose folder is the shell's, for [`folder_of`].
pub(crate) fn start(p: &Program, cols: u16, rows: u16) -> Result<(Link, Option<u32>)> {
    let fail = |e: String| Error::Connect(format!("{} didn't start: {e}", p.label));
    let size = PtySize { rows, cols, pixel_width: 0, pixel_height: 0 };
    let pair = native_pty_system().openpty(size).map_err(|e| fail(e.to_string()))?;
    let mut cmd = CommandBuilder::new(resolved(&p.path));
    cmd.args(&p.args);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Shellglow");
    for (k, v) in &p.env {
        cmd.env(k, v);
    }
    match &p.folder {
        Some(f) => cmd.cwd(f),
        None => {
            if let Some(h) = dirs::home_dir() {
                cmd.cwd(h);
            }
        }
    }
    let mut child = pair.slave.spawn_command(cmd).map_err(|e| fail(e.to_string()))?;
    drop(pair.slave);
    let process = child.process_id().filter(|_| !p.is_powershell());
    let mut reader = pair.master.try_clone_reader().map_err(|e| fail(e.to_string()))?;
    let mut writer = pair.master.take_writer().map_err(|e| fail(e.to_string()))?;
    let mut killer = child.clone_killer();
    let master = pair.master;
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
                    let _ = master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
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
    Ok((l, process))
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn only_a_shell_started_as_listed_is_asked_to_say_its_folder() {
        let p = |path: &str, args: &[&str]| Program {
            path: path.into(),
            args: args.iter().map(|a| (*a).to_string()).collect(),
            ..Default::default()
        };
        let ps = p("pwsh", &["-NoLogo"]).telling_its_folder();
        assert_eq!(ps.args, ["-NoLogo", "-NoExit", "-Command", POWERSHELL_TELLS]);
        assert!(!POWERSHELL_TELLS.contains('"'));
        for other in [
            p("pwsh", &["-NoLogo", "-File", "a.ps1"]),
            p("pwsh", &[]),
            p("cmd.exe", &["/C", "dir"]),
            p("bash", &["a.sh"]),
            p("bash", &["-l"]),
            p("wsl.exe", &["~"]),
            p("nu", &[]),
        ] {
            assert_eq!(other.telling_its_folder(), other);
        }
        if cfg!(windows) {
            let mut cmd = p(r"C:\Windows\System32\cmd.exe", &[]);
            cmd.env = vec![("Prompt".into(), "$G".into()), ("A".into(), "b".into())];
            let told = cmd.telling_its_folder();
            assert_eq!(told.env, [("A".into(), "b".into()), ("PROMPT".into(), format!("{CMD_TELLS}$G"))]);
            // Once is enough.
            assert_eq!(told.telling_its_folder(), told);
            let mut bash = p("C:/Program Files/Git/bin/bash.exe", &["--login", "-i"]);
            bash.env = vec![("PROMPT_COMMAND".into(), "mine;".into())];
            let told = bash.telling_its_folder();
            assert_eq!(told.env, [("PROMPT_COMMAND".into(), format!("mine;\n{GIT_BASH_TELLS}"))]);
            assert_eq!(told.telling_its_folder(), told);
        } else {
            assert_eq!(p("cmd", &[]).telling_its_folder(), p("cmd", &[]));
        }
    }

    /// Types the lines into a program one by one, each once the text before it has come, and gives everything
    /// it showed until the last text.
    async fn talk(p: &Program, steps: &[(&str, &str)]) -> String {
        let mut l = open(p, 200, 30).unwrap();
        let mut text = String::new();
        let mut seen = 0;
        for (wait, then) in steps {
            let found = tokio::time::timeout(std::time::Duration::from_secs(60), async {
                loop {
                    if let Some(i) = text.get(seen..).and_then(|t| t.find(wait)) {
                        return Some(seen + i + wait.len());
                    }
                    let Some(FromRemote::Data(b)) = l.rx.recv().await else { return None };
                    if b.windows(4).any(|w| w == b"\x1b[6n") {
                        l.tx.send(ToRemote::Data(b"\x1b[1;1R".to_vec())).await.unwrap();
                    }
                    text.push_str(&String::from_utf8_lossy(&b));
                }
            });
            seen = found.await.ok().flatten().unwrap_or_else(|| panic!("no {wait:?} in {text:?}"));
            l.tx.send(ToRemote::Data(then.as_bytes().to_vec())).await.unwrap();
        }
        let _ = l.tx.send(ToRemote::Close).await;
        text
    }

    /// The person's own prompt keeps working as it did, restricted PowerShell included.
    #[tokio::test]
    async fn powershell_keeps_its_own_prompt_and_says_its_folder() {
        for name in ["powershell.exe", "pwsh"] {
            if !program_found(name) {
                continue;
            }
            for mode in ["FullLanguage", "ConstrainedLanguage"] {
                // As a profile would: a prompt that shows how the last command ended.
                let before = format!(
                    "function global:prompt{{'mine '+$?+'> '}};\
                     $ExecutionContext.SessionState.LanguageMode='{mode}';"
                );
                let p = Program {
                    label: name.into(),
                    path: name.into(),
                    args: ["-NoLogo", "-NoProfile", "-NoExit", "-Command"]
                        .map(String::from)
                        .into_iter()
                        .chain([before + POWERSHELL_TELLS])
                        .collect(),
                    folder: Some(std::env::current_dir().unwrap().to_string_lossy().into_owned()),
                    ..Default::default()
                };
                let text = talk(
                    &p,
                    &[
                        ("mine True> ", "cd src\r"),
                        ("src\u{7}", ""),
                        ("mine True> ", "Get-Item ./no-such-file\r"),
                        ("mine False> ", "cd Env:\r"),
                        ("mine True> ", ""),
                    ],
                )
                .await;
                assert!(!text.contains("9;9;Env"), "{name} {mode}: {text:?}");
            }
        }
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
