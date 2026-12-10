// SPDX-License-Identifier: GPL-3.0-only
//! Proton's own installer for Proton Pass's `pass-cli`, as its installation page gives it, run only when the
//! person asks, in a terminal tab they watch (ADR 0025 §A2). Nothing here runs anything: it says what would be run.

use crate::session::local::Program;

/// Proton's installation page for `pass-cli`.
pub const PASS_CLI_PAGE: &str = "https://protonpass.github.io/pass-cli/get-started/installation/";

/// The command Proton's page gives for Windows (PowerShell).
pub const PASS_CLI_WINDOWS: &str = r"Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1";

/// Proton's Windows command as Shellglow runs it: `install.ps1` is downloaded into a new folder of its own with a
/// random name (never one a file of that name may already sit in), run only when the download succeeded, and the
/// folder removed afterwards, whatever happened.
pub const PASS_CLI_WINDOWS_RUN: &str = concat!(
    r"$d = Join-Path ([IO.Path]::GetTempPath()) ('shellglow-pass-' + [IO.Path]::GetRandomFileName()); ",
    r"New-Item -ItemType Directory -Path $d -ErrorAction Stop | Out-Null; ",
    r"Push-Location -LiteralPath $d; ",
    r"try { ",
    r"Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1 -ErrorAction Stop; ",
    r".\install.ps1 ",
    r"} finally { Pop-Location; Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue }",
);

/// The command Proton's page gives for macOS and Linux.
pub const PASS_CLI_UNIX: &str = "curl -fsSL https://proton.me/download/pass-cli/install.sh | bash";

/// Proton's command for this kind of computer, as it is run (and shown): on Windows, Proton's own wrapped so its
/// download lands in a private folder and runs only when it arrived ([`PASS_CLI_WINDOWS_RUN`]).
pub fn pass_cli_command(windows: bool) -> &'static str {
    if windows { PASS_CLI_WINDOWS_RUN } else { PASS_CLI_UNIX }
}

/// Shells that take `-l` (start as a login shell) together with `-c`. csh and tcsh take `-l` only alone.
const LOGIN_SHELLS: &[&str] = &["sh", "bash", "zsh", "fish", "ksh", "mksh", "dash"];

/// The terminal tab that runs Proton's command, as it is shown, and ends with it: Windows PowerShell by its full
/// path in System32 on Windows (its policy for scripts relaxed for this one window only, since Proton's command runs
/// the `install.ps1` it downloads, which Windows refuses by default), else the person's own shell (the first of
/// `shells`, best first). `folder` is where the tab starts. None when there is no shell to run it in.
pub fn pass_cli_install(windows: bool, shells: &[Program], folder: &str) -> Option<Program> {
    let command = pass_cli_command(windows).to_string();
    let label = "Proton Pass".to_string();
    let folder = Some(folder.to_string()).filter(|f| !f.is_empty());
    if windows {
        let ps = crate::session::local::system32(r"WindowsPowerShell\v1.0\powershell.exe");
        let args = ["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"];
        let mut args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        args.push(command);
        return Some(Program {
            label,
            path: ps.to_string_lossy().into_owned(),
            args,
            env: Vec::new(),
            folder,
        });
    }
    let shell = shells.iter().find(|s| s.label != "WSL")?;
    let name = std::path::Path::new(&shell.path).file_name().map(|n| n.to_string_lossy().into_owned());
    let args = match name.as_deref() {
        Some("pwsh") => vec!["-NoLogo".to_string(), "-Command".to_string(), command],
        // A login shell, so the PATH is the person's own, as in a terminal they open themselves.
        Some(n) if LOGIN_SHELLS.contains(&n) => vec!["-l".to_string(), "-c".to_string(), command],
        _ => vec!["-c".to_string(), command],
    };
    Some(Program { label, path: shell.path.clone(), args, env: Vec::new(), folder })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(label: &str, path: &str) -> Program {
        Program { label: label.into(), path: path.into(), ..Program::default() }
    }

    #[test]
    fn the_command_is_proton_s_own_for_each_kind_of_computer() {
        assert_eq!(
            PASS_CLI_WINDOWS,
            r"Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1"
        );
        assert_eq!(
            pass_cli_command(false),
            "curl -fsSL https://proton.me/download/pass-cli/install.sh | bash"
        );
        assert!(PASS_CLI_PAGE.starts_with("https://protonpass.github.io/pass-cli/"));
    }

    #[test]
    fn on_windows_the_download_goes_to_a_private_folder_and_runs_only_when_it_arrived() {
        let c = pass_cli_command(true);
        // Proton's download and run, as its page gives them.
        assert!(c.contains(
            "Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1"
        ));
        // A new folder with a random name, made or nothing runs.
        assert!(c.contains("GetRandomFileName()"));
        assert!(c.contains("New-Item -ItemType Directory -Path $d -ErrorAction Stop"));
        // A failed download stops before the run, never falling through to a stale file as `;` would.
        let download = c.find("-OutFile install.ps1 -ErrorAction Stop;").unwrap();
        assert!(c.find(r".\install.ps1").unwrap() > download);
        assert!(!c.contains(r"install.ps1; .\install.ps1"));
        // Removed afterwards, whatever happened.
        assert!(c.contains("finally { Pop-Location; Remove-Item -LiteralPath $d -Recurse -Force"));
    }

    #[test]
    fn on_windows_it_runs_in_windows_powershell_from_system32_in_the_folder_given() {
        let p = pass_cli_install(true, &[shell("Git Bash", "bash.exe")], r"C:\Temp\x").unwrap();
        let path = p.path.replace('/', "\\").to_lowercase();
        assert!(path.ends_with(r"\system32\windowspowershell\v1.0\powershell.exe"), "{path}");
        assert!(std::path::Path::new(&p.path).is_absolute() || !cfg!(windows), "{}", p.path);
        assert_eq!(p.args.last().map(String::as_str), Some(PASS_CLI_WINDOWS_RUN));
        assert_eq!(p.args.get(p.args.len().saturating_sub(2)).map(String::as_str), Some("-Command"));
        assert!(p.args.iter().any(|a| a == "Bypass"));
        assert_eq!(p.folder.as_deref(), Some(r"C:\Temp\x"));
    }

    #[test]
    fn elsewhere_it_runs_in_the_person_s_own_shell() {
        let shells = [shell("Zsh", "/usr/bin/zsh"), shell("Bash", "bash")];
        let p = pass_cli_install(false, &shells, "/tmp/x").unwrap();
        assert_eq!(p.path, "/usr/bin/zsh");
        assert_eq!(p.args, ["-l", "-c", PASS_CLI_UNIX]);
        let p = pass_cli_install(false, &[shell("PowerShell", "pwsh")], "").unwrap();
        assert_eq!(p.args, ["-NoLogo", "-Command", PASS_CLI_UNIX]);
        assert_eq!(p.folder, None);
        assert!(pass_cli_install(false, &[], "/tmp").is_none());
    }

    #[test]
    fn a_shell_that_can_t_take_l_with_c_isn_t_given_it() {
        for other in ["/bin/csh", "/usr/bin/tcsh", "/opt/bin/nu"] {
            let p = pass_cli_install(false, &[shell("Mine", other)], "").unwrap();
            assert_eq!(p.args, ["-c", PASS_CLI_UNIX], "{other}");
        }
        for login in ["/bin/sh", "/usr/bin/fish", "/bin/ksh", "/bin/dash", "bash"] {
            let p = pass_cli_install(false, &[shell("Mine", login)], "").unwrap();
            assert_eq!(p.args, ["-l", "-c", PASS_CLI_UNIX], "{login}");
        }
    }
}
