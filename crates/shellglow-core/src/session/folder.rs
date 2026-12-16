// SPDX-License-Identifier: GPL-3.0-only
//! Which folder a shell of this computer is in (ADR 0065): the shells that can are asked to say it at each
//! prompt, and on Linux the system is asked.

use super::local::{GIT_BASH_ARGS, POWERSHELL_ARGS, Program};
use crate::transfer::local::{native, told_folder};
use std::path::Path;

// What is added to a shell says its folder as OSC 9;9. It is fixed text: nothing from a host, a setting or a path
// goes in it.

/// What PowerShell runs once the person's profile has. Their own prompt runs first, so it still sees how the last
/// command ended. A folder with control characters in its name isn't said: they could end the sequence and start
/// another. Where the prompt can't be replaced, the shell stays as it was. There are no double quotes, which
/// PowerShell 5 would lose from its command line.
const POWERSHELL: &str = "try{$global:__shellglowPrompt=$function:prompt;\
    function global:prompt{& $global:__shellglowPrompt;\
    $l=$ExecutionContext.SessionState.Path.CurrentLocation;\
    if($l.Provider.Name -eq 'FileSystem' -and $l.ProviderPath -notmatch '[\\x00-\\x1f\\x7f-\\x9f]'){\
    Microsoft.PowerShell.Utility\\Write-Host -NoNewline ([string][char]27+']9;9;'+$l.ProviderPath+[char]7)}}\
    }catch{}";
/// What Command Prompt's `PROMPT` starts with.
const COMMAND_PROMPT: &str = r"$e]9;9;$P$e\";
/// What Git Bash runs before each prompt. It knows how Windows writes its folder, but asking starts a process, which
/// takes Windows long, so it asks only when the folder changed.
const GIT_BASH: &str = r#"[ "$PWD" = "${__shellglow_at-}" ]||{ __shellglow_at=$PWD;__shellglow_folder=$(pwd -W 2>/dev/null);};printf '\033]9;9;%s\033\\' "$__shellglow_folder""#;

/// The same program, asked to say its folder at each prompt. Only a shell started just as
/// [`super::local::shells`] lists it: one with arguments of its own, a script or any other program stays as it is.
pub(crate) fn asked(program: &Program) -> Program {
    let mut p = program.clone();
    let args: Vec<&str> = program.args.iter().map(String::as_str).collect();
    match program.name().as_str() {
        "powershell" | "pwsh" if args == POWERSHELL_ARGS => {
            p.args.extend(["-NoExit", "-Command", POWERSHELL].map(String::from));
        }
        "cmd" if cfg!(windows) && args.is_empty() => add_to(&mut p, "PROMPT", COMMAND_PROMPT, |own| {
            format!("{COMMAND_PROMPT}{}", own.unwrap_or("$P$G"))
        }),
        // Their own runs first, so it still sees how the last command ended.
        "bash" if cfg!(windows) && args == GIT_BASH_ARGS => {
            add_to(&mut p, "PROMPT_COMMAND", GIT_BASH, |own| {
                own.map_or_else(|| GIT_BASH.to_string(), |own| format!("{own}\n{GIT_BASH}"))
            })
        }
        _ => {}
    }
    p
}

/// Join `added` to a variable of a program: to the one its host gives it, else Shellglow's own, if either has a value.
/// Shellglow started from one of its own terminals has it already. Windows doesn't tell capitals apart in the names.
fn add_to(p: &mut Program, name: &str, added: &str, join: impl Fn(Option<&str>) -> String) {
    let of_host = p.env.iter().rfind(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    let own = of_host.or_else(|| std::env::var(name).ok()).filter(|v| !v.trim().is_empty());
    if own.as_ref().is_some_and(|v| v.contains(added)) {
        return;
    }
    p.env.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    p.env.push((name.to_string(), join(own.as_deref())));
}

/// Shells whose process goes along on `cd`. Others, PowerShell and Nushell among them, keep theirs where it started.
const MOVING: &[&str] =
    &["ash", "bash", "csh", "dash", "elvish", "fish", "ksh", "mksh", "sh", "tcsh", "xonsh", "yash", "zsh"];

/// What knows where a shell is.
#[derive(Clone, Copy, Debug)]
enum Source {
    /// What was last said in its terminal. Anything shown there can say a folder, a server someone went on to from
    /// here included.
    Terminal,
    /// The system, which is asked about this process: what the terminal shows isn't used.
    System(u32),
    /// Nobody any more: the process the system was asked about has ended.
    Ended,
}

/// What is known of where a shell of this computer is.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    /// Where it was last found, at first where it starts.
    pub last: String,
    source: Source,
}

impl Place {
    pub(crate) fn starting_in(folder: String) -> Self {
        Self { last: folder, source: Source::Terminal }
    }
    /// The program runs as this process now.
    pub(crate) fn runs(&mut self, program: &Program, process: Option<u32>) {
        let known = cfg!(target_os = "linux") && MOVING.contains(&program.name().as_str());
        self.source = process.filter(|_| known).map_or(Source::Terminal, Source::System);
    }
    pub(crate) fn ended(&mut self) {
        if matches!(self.source, Source::System(_)) {
            self.source = Source::Ended;
        }
    }
    /// The folder it is in, `told` being what was last said in its terminal. None when it can't be told. This looks
    /// at the disk, so it may take long.
    pub(crate) fn find(&self, told: Option<&str>) -> Option<String> {
        match (self.source, told) {
            (Source::Terminal, Some(told)) => existing(told),
            (Source::Terminal, None) | (Source::Ended, _) => Some(self.last.clone()),
            (Source::System(process), _) => match std::fs::read_link(format!("/proc/{process}/cwd")) {
                // A name that isn't text becomes one that doesn't exist, which is right: it can't be shown.
                Ok(folder) => Some(folder.to_string_lossy().into_owned()).filter(|f| Path::new(f).is_dir()),
                Err(_) => Some(self.last.clone()),
            },
        }
    }
}

/// A folder said in a terminal of this computer, as Shellglow writes it, if it exists here. What can't be a folder of
/// this computer isn't even looked at: on Windows a network path would sign in to whichever computer it names, and
/// a device's name would open the device.
pub fn existing(told: &str) -> Option<String> {
    let folder = told_folder(told)?;
    native(&folder).ok()??.is_dir().then_some(folder)
}

#[cfg(test)]
mod tests {
    use super::super::local::{program_found, shells};
    use super::super::{FromRemote, ToRemote};
    use super::*;

    fn program(path: &str, args: &[&str]) -> Program {
        Program {
            path: path.into(),
            args: args.iter().map(|a| (*a).to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_listed_shells_that_can_are_asked_and_nothing_else_is() {
        for p in shells(&|_| true) {
            let can = if cfg!(windows) { p.label != "WSL" } else { p.label == "PowerShell" };
            assert_eq!(asked(&p) != p, can, "{}", p.label);
        }
        assert!(!POWERSHELL.contains('"'));
        for other in [
            program("pwsh", &["-NoLogo", "-File", "a.ps1"]),
            program("pwsh", &[]),
            program("cmd.exe", &["/C", "dir"]),
            program("bash", &["a.sh"]),
            program("bash", &["-l"]),
            program("nu", &[]),
        ] {
            assert_eq!(asked(&other), other);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_prompt_of_ones_own_stays() {
        let env = |p: &Program| p.env.clone();
        let pair = |k: &str, v: String| (k.to_string(), v);
        let mut cmd = program(r"C:\Windows\System32\cmd.exe", &[]);
        cmd.env = vec![pair("Prompt", "$G".into()), pair("A", "b".into())];
        let told = asked(&cmd);
        assert_eq!(env(&told), [pair("A", "b".into()), pair("PROMPT", format!("{COMMAND_PROMPT}$G"))]);
        // Shellglow started from one of its own terminals finds its text there already: once is enough.
        assert_eq!(asked(&told), told);
        // A space at its end is part of it.
        cmd.env = vec![pair("PROMPT", "$P$G ".into())];
        assert_eq!(env(&asked(&cmd)), [pair("PROMPT", format!("{COMMAND_PROMPT}$P$G "))]);
        cmd.env = vec![pair("PROMPT", " ".into())];
        assert_eq!(env(&asked(&cmd)), [pair("PROMPT", format!("{COMMAND_PROMPT}$P$G"))]);

        let mut bash = program("C:/Program Files/Git/bin/bash.exe", GIT_BASH_ARGS);
        bash.env = vec![pair("PROMPT_COMMAND", "mine;".into())];
        let told = asked(&bash);
        assert_eq!(env(&told), [pair("PROMPT_COMMAND", format!("mine;\n{GIT_BASH}"))]);
        assert_eq!(asked(&told), told);
    }

    #[test]
    fn what_is_said_counts_only_if_it_exists_here() {
        let dir = crate::transfer::testing::TempDir::new();
        let here = crate::transfer::local::with_slashes(&dir.path());
        let place = Place::starting_in("start".into());
        assert_eq!(place.find(None).as_deref(), Some("start"));
        assert_eq!(place.find(Some(&here)).as_deref(), Some(here.as_str()));
        assert_eq!(place.find(Some(&format!("{here}/gone"))), None);
        let up = format!("{here}/../{}", here.rsplit('/').next().unwrap());
        for no in ["", "relative", up.as_str()] {
            assert_eq!(place.find(Some(no)), None, "{no}");
        }
        #[cfg(windows)]
        for no in [
            "//localhost/c$",
            r"\\localhost\c$",
            "//?/C:/Windows",
            "//./C:/Windows",
            "C:/Windows/NUL",
            "C:/COM1",
        ] {
            assert_eq!(place.find(Some(no)), None, "{no}");
        }
    }

    /// The system's word comes before what a terminal shows, but only for shells whose process goes along.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_system_knows_better_than_the_terminal() {
        let here = std::env::current_dir().unwrap().to_string_lossy().into_owned();
        let mut place = Place::starting_in("start".into());
        place.runs(&program("/usr/bin/bash", &[]), Some(std::process::id()));
        assert_eq!(place.find(Some("/")).as_deref(), Some(here.as_str()));
        // Also when the system won't say, as for a program that became another person's.
        place.last.clone_from(&here);
        place.runs(&program("bash", &[]), Some(u32::MAX));
        assert_eq!(place.find(Some("/")).as_deref(), Some(here.as_str()));
        // Nor does what the terminal showed count once it has ended.
        place.ended();
        assert_eq!(place.find(Some("/")).as_deref(), Some(here.as_str()));
        place.last = "start".into();
        for still in ["pwsh", "nu"] {
            place.runs(&program(still, &[]), Some(std::process::id()));
            assert_eq!(place.find(Some("/")).as_deref(), Some("/"), "{still}");
            assert_eq!(place.find(None).as_deref(), Some("start"), "{still}");
        }
    }

    /// Types into a program, each text once the one before it has come, and gives everything it showed until the
    /// last one came.
    async fn talk(p: &Program, steps: &[(&str, &str)]) -> String {
        let mut l = super::super::local::open(p, 200, 30).unwrap();
        let mut text = String::new();
        let mut seen = 0;
        for (wait, then) in steps {
            let found = tokio::time::timeout(std::time::Duration::from_secs(60), async {
                loop {
                    if let Some(i) = text.get(seen..).and_then(|t| t.find(wait)) {
                        return Some(seen + i + wait.len());
                    }
                    let Some(FromRemote::Data(b)) = l.rx.recv().await else { return None };
                    // ConPTY asks where the cursor is before it goes on.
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

    /// A PowerShell whose profile would have run this first.
    fn powershell(name: &str, profile: &str) -> Program {
        let mut p = asked(&program(name, POWERSHELL_ARGS));
        let line = p.args.pop().unwrap();
        p.args.push(format!("{profile};{line}"));
        p.args.insert(1, "-NoProfile".into());
        p.folder = Some(env!("CARGO_MANIFEST_DIR").into());
        p
    }

    #[tokio::test]
    async fn powershell_keeps_its_own_prompt_and_says_its_folder() {
        for name in ["powershell.exe", "pwsh"].into_iter().filter(|n| program_found(n)) {
            for mode in ["FullLanguage", "ConstrainedLanguage"] {
                // A prompt that shows how the last command ended.
                let profile = format!(
                    "function global:prompt{{'mine '+$?+'> '}};\
                     $ExecutionContext.SessionState.LanguageMode='{mode}'"
                );
                let steps = [
                    ("mine True> ", "cd src\r"),
                    ("src\u{7}", ""),
                    ("mine True> ", "Get-Item ./no-such-file\r"),
                    ("mine False> ", "cd Env:\r"),
                    ("mine True> ", ""),
                ];
                let text = talk(&powershell(name, &profile), &steps).await;
                assert!(!text.contains("9;9;Env"), "{name} {mode}: {text:?}");
            }
        }
    }

    #[tokio::test]
    async fn powershell_opens_as_before_where_its_prompt_cannot_be_replaced() {
        for name in ["powershell.exe", "pwsh"].into_iter().filter(|n| program_found(n)) {
            let profile = "function prompt{'mine> '};Set-Item function:prompt -Options ReadOnly -Value $function:prompt";
            let text = talk(&powershell(name, profile), &[("mine> ", "cd src\r"), ("mine> ", "")]).await;
            assert!(!text.contains("]9;9;") && !text.contains("prompt"), "{name}: {text:?}");
        }
    }
}
