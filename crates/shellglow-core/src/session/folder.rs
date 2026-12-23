// SPDX-License-Identifier: GPL-3.0-only
//! Which folder a shell of this computer is in (ADR 0065): the shells that can are asked to say it at each
//! prompt, and on Linux the system is asked.

use super::cd::Probe;
use super::local::{GIT_BASH_ARGS, POWERSHELL_ARGS, Program, Started};
use crate::transfer::local::{native, told_folder};

// What is added to a shell says its folder as OSC 1337;ShellglowFolder=code;folder. The code is random, made for each
// start and known only to the shell and what it starts here: anything shown in a terminal can send a sequence, a server
// someone went on to from here included, but not with the code. The rest is fixed text: nothing from a host, a setting
// or a path goes in it.

/// The variable that gives a shell its code.
const CODE: &str = "SHELLGLOW_TAB_CODE";
/// What PowerShell runs once the person's profile has. Their own prompt runs first, so it still sees how the last
/// command ended. A folder with control characters in its name isn't said: they could end the sequence and start
/// another. Where the prompt can't be replaced, the shell stays as it was. There are no double quotes, which
/// PowerShell 5 would lose from its command line.
const POWERSHELL: &str = "try{$global:__shellglowPrompt=$function:prompt;\
    function global:prompt{& $global:__shellglowPrompt;\
    $l=$ExecutionContext.SessionState.Path.CurrentLocation;\
    if($l.Provider.Name -eq 'FileSystem' -and $l.ProviderPath -notmatch '[\\x00-\\x1f\\x7f-\\x9f]'){\
    Microsoft.PowerShell.Utility\\Write-Host -NoNewline \
    ([string][char]27+']1337;ShellglowFolder='+$env:SHELLGLOW_TAB_CODE+';'+$l.ProviderPath+[char]7)}}\
    }catch{}";
/// What Git Bash runs before each prompt. It knows how Windows writes its folder, but asking starts a process, which
/// takes Windows long, so it asks only when the folder changed.
const GIT_BASH: &str = r#"[ "$PWD" = "${__shellglow_at-}" ]||{ __shellglow_at=$PWD;__shellglow_folder=$(pwd -W 2>/dev/null);};printf '\033]1337;ShellglowFolder=%s;%s\033\\' "${SHELLGLOW_TAB_CODE-}" "$__shellglow_folder""#;
/// What Command Prompt's `PROMPT` starts with, before and after the code: it can't read a variable there.
const COMMAND_PROMPT: (&str, &str) = ("$e]1337;ShellglowFolder=", r";$P$e\");

/// The shells that can be asked to say their folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    PowerShell,
    CommandPrompt,
    GitBash,
}

impl Asked {
    /// Only a shell started just as [`super::local::shells`] lists it: one with arguments of its own, a script or any
    /// other program stays as it is.
    fn of(program: &Program) -> Option<Self> {
        let args: Vec<&str> = program.args.iter().map(String::as_str).collect();
        match program.name().as_str() {
            "powershell" | "pwsh" if args == POWERSHELL_ARGS => Some(Self::PowerShell),
            "cmd" if cfg!(windows) && args.is_empty() => Some(Self::CommandPrompt),
            "bash" if cfg!(windows) && args == GIT_BASH_ARGS => Some(Self::GitBash),
            _ => None,
        }
    }
}

/// The same program, asked to say its folder with this code at each prompt. None for one that can't be.
pub(crate) fn asked(program: &Program, code: &str) -> Option<Program> {
    let mut p = program.clone();
    match Asked::of(program)? {
        Asked::PowerShell => {
            p.args.extend(["-NoExit", "-Command", POWERSHELL].map(String::from));
            change_variable(&mut p, CODE, |_| code.to_string());
        }
        Asked::GitBash => {
            change_variable(&mut p, "PROMPT_COMMAND", |own| match own {
                Some(own) if own.contains(GIT_BASH) => own.to_string(),
                // Their own runs first, so it still sees how the last command ended.
                Some(own) => format!("{own}\n{GIT_BASH}"),
                None => GIT_BASH.to_string(),
            });
            change_variable(&mut p, CODE, |_| code.to_string());
        }
        Asked::CommandPrompt => {
            let (before, after) = COMMAND_PROMPT;
            change_variable(&mut p, "PROMPT", |own| {
                let own = own.unwrap_or("$P$G");
                // Shellglow started from one of its own terminals has that one's.
                let own =
                    own.strip_prefix(before).and_then(|o| o.split_once(after)).map_or(own, |(_, own)| own);
                format!("{before}{code}{after}{own}")
            });
        }
    }
    Some(p)
}

/// Give a program a variable made from the one it would have had: its host's, else Shellglow's own, if that has a
/// value. Windows doesn't tell capitals apart in the names.
fn change_variable(p: &mut Program, name: &str, change: impl Fn(Option<&str>) -> String) {
    let of_host = p.env.iter().rfind(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    let own = of_host.or_else(|| std::env::var(name).ok()).filter(|v| !v.trim().is_empty());
    p.env.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    p.env.push((name.to_string(), change(own.as_deref())));
}

/// Shells whose process goes along on `cd`. Others, PowerShell and Nushell among them, keep theirs where it started.
const MOVING: &[&str] =
    &["ash", "bash", "csh", "dash", "elvish", "fish", "ksh", "mksh", "sh", "tcsh", "xonsh", "yash", "zsh"];

/// Who is believed about where a shell is.
#[derive(Clone, Debug)]
enum Source {
    /// The system, asked about this process.
    System(u32),
    /// The shell itself, which knows this code.
    Shell(String),
    /// Whatever its terminal shows: for a shell Shellglow doesn't know, which may say its folder by itself.
    Terminal,
    /// Nobody: it has ended, or wasn't asked.
    Nobody,
}

/// What is known of where a shell of this computer is.
#[derive(Clone)]
pub(crate) struct Place {
    /// Where it was last found, at first where it starts.
    pub last: String,
    source: Source,
    /// Its process and terminal, while it runs where the system can be asked about them.
    started: Option<Started>,
}

impl Place {
    pub(crate) fn starting_in(folder: String) -> Self {
        Self { last: folder, source: Source::Nobody, started: None }
    }
    /// The program runs now, started like this, with this code if it was asked to say its folder.
    pub(crate) fn runs(&mut self, program: &Program, started: Option<Started>, code: Option<String>) {
        // In a Flatpak the process is `flatpak-spawn`, in the sandbox: where the shell is, on the computer, only the
        // shell can say.
        self.started = started.filter(|_| !shellglow_osbind::host::sandboxed());
        let moving = cfg!(target_os = "linux") && MOVING.contains(&program.name().as_str());
        self.source = match (self.started.as_ref().filter(|_| moving), code) {
            (Some(started), _) => Source::System(started.process),
            (None, Some(code)) => Source::Shell(code),
            (None, None) if Asked::of(program).is_some() => Source::Nobody,
            (None, None) => Source::Terminal,
        };
    }
    pub(crate) fn ended(&mut self) {
        self.started = None;
        if matches!(self.source, Source::System(_)) {
            self.source = Source::Nobody;
        }
    }
    /// Whether a folder said in its terminal, with this code if any, is believed.
    pub(crate) fn believes(&self, code: Option<&str>) -> bool {
        match &self.source {
            Source::Shell(own) => code == Some(own),
            Source::Terminal => code.is_none(),
            Source::System(_) | Source::Nobody => false,
        }
    }
    /// The folder it is in, `told` being the last one believed. Quick, so it isn't checked.
    pub(crate) fn now(&self, told: Option<String>) -> Option<String> {
        match self.source {
            // A name that isn't text becomes one that doesn't exist, which is right: it can't be shown.
            Source::System(process) => std::fs::read_link(format!("/proc/{process}/cwd"))
                .ok()
                .map(|f| f.to_string_lossy().into_owned()),
            Source::Shell(_) | Source::Terminal => told,
            Source::Nobody => None,
        }
    }
    /// The same, if it exists, or where it was last found if nobody says. This looks at the disk, so it may take
    /// long.
    pub(crate) fn find(&self, told: Option<String>) -> Option<String> {
        self.now(told).map_or_else(|| Some(self.last.clone()), |f| existing(&f))
    }
    /// What the system says of its terminal now: which shell reads what is typed there, and whether it alone does. This
    /// goes through every program that runs, so it may take a moment.
    pub(crate) fn probe(&self) -> Probe {
        let Some(started) = &self.started else { return Probe::default() };
        let Ok(reading) = shellglow_osbind::programs_in_terminal(started.process) else {
            return Probe::default();
        };
        Probe { edits: started.edits(), ..Probe::of(started.process, &reading, cfg!(windows)) }
    }
}

/// A folder of this computer, as Shellglow writes it, if it exists here. What can't be a folder of
/// this computer isn't even looked at: on Windows a network path would sign in to whichever computer it names, and
/// a device's name would open the device.
pub fn existing(told: &str) -> Option<String> {
    let folder = told_folder(told)?;
    native(&folder).ok()??.is_dir().then_some(folder)
}

#[cfg(test)]
mod tests {
    use super::super::cd::Kind;
    use super::super::local::{self, program_found, shells};
    use super::super::{FromRemote, ToRemote};
    use super::*;
    use crate::live::{Live, State};
    use crate::model::Protocol;
    use crate::terminal::TermOptions;
    use std::sync::Arc;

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
            assert_eq!(asked(&p, "c").is_some(), can, "{}", p.label);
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
            assert_eq!(asked(&other, "c"), None);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_prompt_of_ones_own_stays() {
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        let with = |mut p: Program, env: Vec<(String, String)>, code: &str| {
            p.env = env;
            asked(&p, code).unwrap().env
        };
        let (before, after) = COMMAND_PROMPT;
        let cmd = || program(r"C:\Windows\System32\cmd.exe", &[]);
        let told = |code: &str, own: &str| pair("PROMPT", &format!("{before}{code}{after}{own}"));
        let first = with(cmd(), vec![pair("Prompt", "$G"), pair("A", "b")], "1");
        assert_eq!(first, [pair("A", "b"), told("1", "$G")]);
        // Shellglow started from one of its own terminals finds its text there already: once is enough.
        assert_eq!(with(cmd(), first, "2"), [pair("A", "b"), told("2", "$G")]);
        // A space at its end is part of it.
        assert_eq!(with(cmd(), vec![pair("PROMPT", "$P$G ")], "1"), [told("1", "$P$G ")]);
        assert_eq!(with(cmd(), vec![pair("PROMPT", " ")], "1"), [told("1", "$P$G")]);

        let bash = || program("C:/Program Files/Git/bin/bash.exe", GIT_BASH_ARGS);
        let told = |code: &str| [pair("PROMPT_COMMAND", &format!("mine;\n{GIT_BASH}")), pair(CODE, code)];
        let first = with(bash(), vec![pair("PROMPT_COMMAND", "mine;")], "1");
        assert_eq!(first, told("1"));
        assert_eq!(with(bash(), first, "2"), told("2"));
    }

    fn started(process: u32) -> Option<Started> {
        Some(Started {
            process,
            #[cfg(unix)]
            terminal: std::sync::Weak::new(),
        })
    }

    #[test]
    fn only_the_shell_itself_is_believed_where_it_can_be_asked() {
        let mut place = Place::starting_in("start".into());
        let believes = |p: &Place| [None, Some("c"), Some("d"), Some("")].map(|c| p.believes(c));
        assert_eq!(believes(&place), [false; 4]);
        let shell = program("pwsh", POWERSHELL_ARGS);
        place.runs(&shell, started(1), Some("c".into()));
        assert_eq!(believes(&place), [false, true, false, false]);
        // Not asked, as when the pane doesn't follow.
        place.runs(&shell, started(1), None);
        assert_eq!(believes(&place), [false; 4]);
        place.runs(&program("nu", &[]), started(1), None);
        assert_eq!(believes(&place), [true, false, false, false]);
    }

    #[test]
    fn what_is_said_counts_only_if_it_exists_here() {
        let dir = crate::transfer::testing::TempDir::new();
        let here = crate::transfer::local::with_slashes(&dir.path());
        let mut place = Place::starting_in("start".into());
        place.runs(&program("nu", &[]), None, None);
        assert_eq!(place.find(None).as_deref(), Some("start"));
        assert_eq!(place.find(Some(here.clone())).as_deref(), Some(here.as_str()));
        assert_eq!(place.find(Some(format!("{here}/gone"))), None);
        let up = format!("{here}/../{}", here.rsplit('/').next().unwrap());
        for no in ["", "relative", up.as_str()] {
            assert_eq!(place.find(Some(no.into())), None, "{no}");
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
            assert_eq!(place.find(Some(no.into())), None, "{no}");
        }
    }

    /// The system's word comes before what a terminal shows, but only for shells whose process goes along.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_system_knows_better_than_the_terminal() {
        let here = std::env::current_dir().unwrap().to_string_lossy().into_owned();
        let mut place = Place::starting_in("start".into());
        place.runs(&program("/usr/bin/bash", &[]), started(std::process::id()), None);
        assert_eq!(place.find(Some("/".into())).as_deref(), Some(here.as_str()));
        // Also when the system won't say, as for a program that became another person's.
        place.last.clone_from(&here);
        place.runs(&program("bash", &[]), started(u32::MAX), None);
        assert_eq!(place.find(Some("/".into())).as_deref(), Some(here.as_str()));
        // Nor does what the terminal showed count once it has ended.
        place.ended();
        assert_eq!(place.find(Some("/".into())).as_deref(), Some(here.as_str()));
        place.last = "start".into();
        for still in ["pwsh", "nu"] {
            place.runs(&program(still, &[]), started(std::process::id()), None);
            assert_eq!(place.find(Some("/".into())).as_deref(), Some("/"), "{still}");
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
        let mut p = asked(&program(name, POWERSHELL_ARGS), "c0de").unwrap();
        let line = p.args.pop().unwrap();
        p.args.push(format!("{profile};{line}"));
        p.args.insert(1, "-NoProfile".into());
        p.folder = Some(env!("CARGO_MANIFEST_DIR").into());
        p
    }

    /// What the system says of a real terminal, on each system.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_shell_is_alone_in_its_terminal_until_a_program_reads_there_too() {
        let p = program(if cfg!(windows) { "cmd.exe" } else { "sh" }, &[]);
        let (link, started) = local::start(&p, 80, 24).unwrap();
        let mut place = Place::starting_in(String::new());
        place.runs(&p, started.clone(), None);
        let live =
            Live::new("1", "t", None, Protocol::Shell, (80, 24), TermOptions::default(), Arc::new(|_, _| ()));
        let l = live.clone();
        let job = tokio::spawn(async move { l.serve(link, &String::new).await });
        let until = async |what: &str, so: &dyn Fn(Probe) -> bool| {
            for _ in 0..600 {
                if live.state() == State::Ready && so(place.probe()) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            panic!("never {what}: {:?} {:?}", place.probe(), live.with(|t| t.all_text()));
        };
        // On macOS `sh` starts another shell, mostly Bash.
        let shells: &[Kind] = if cfg!(windows) { &[Kind::CommandPrompt] } else { &[Kind::Posix, Kind::Bash] };
        let at_rest =
            |p: Probe| shells.contains(&p.shell) && p.alone == Some(true) && p.edits.is_some() == cfg!(unix);
        until("at rest", &at_rest).await;
        let one_of_two = Probe { shell: Kind::CommandPrompt, alone: None, edits: None };
        // Whether a line editor may wait is as the program in front has the terminal set.
        let runs = if cfg!(windows) {
            vec![("cmd\r".to_owned(), "exit\r", one_of_two)]
        } else {
            let set = |flags, edits| {
                let start = format!("(stty {flags}; exec dd bs=1 count=1)\r");
                (start, "\r", Probe { shell: Kind::Unknown, alone: Some(false), edits: Some(edits) })
            };
            // The shell leaves it as it was set last, so each of these changes the answer by what it names.
            vec![
                set("-icanon -echo -iexten", true),
                // As for a question for one key that isn't shown.
                set("iexten", false),
                set("-isig", true),
                set("echo", false),
                set("-echo isig inlcr", true),
                set("icanon", false),
                set("-icanon -inlcr -icrnl", true),
            ]
        };
        for (start, end, is) in runs {
            assert!(live.send(start.as_bytes().to_vec()));
            until(&start, &|p| p == is).await;
            assert!(live.send(end.as_bytes().to_vec()));
            until("at rest again", &at_rest).await;
        }
        // What was started by a program that has ended since reads there all the same.
        #[cfg(windows)]
        {
            assert!(live.send(b"cmd /c start /b ping -n 99 127.0.0.1\r".to_vec()));
            let own = started.unwrap().process;
            let orphan = |_| {
                let all = shellglow_osbind::programs_in_terminal(own).unwrap_or_default();
                all.iter().any(|p| all.iter().all(|other| other.id != p.parent) && p.id != own)
            };
            until("a program whose parent has ended", &orphan).await;
            assert_eq!(place.probe(), one_of_two);
        }
        place.ended();
        assert_eq!(place.probe(), Probe::default());
        live.close();
        let _ = job.await;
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
                // The folder it went to, as this computer writes it.
                let said_src = format!("{}src\u{7}", std::path::MAIN_SEPARATOR);
                let steps = [
                    ("mine True> ", "cd src\r"),
                    (&said_src, ""),
                    ("mine True> ", "Get-Item ./no-such-file\r"),
                    ("mine False> ", "cd Env:\r"),
                    ("mine True> ", ""),
                ];
                let text = talk(&powershell(name, &profile), &steps).await;
                assert!(!text.contains(";Env"), "{name} {mode}: {text:?}");
            }
        }
    }

    #[tokio::test]
    async fn powershell_opens_as_before_where_its_prompt_cannot_be_replaced() {
        for name in ["powershell.exe", "pwsh"].into_iter().filter(|n| program_found(n)) {
            let profile = "function prompt{'mine> '};Set-Item function:prompt -Options ReadOnly -Value $function:prompt";
            let text = talk(&powershell(name, profile), &[("mine> ", "cd src\r"), ("mine> ", "")]).await;
            assert!(!text.contains("ShellglowFolder") && !text.contains("prompt"), "{name}: {text:?}");
        }
    }
}
