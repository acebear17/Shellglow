// SPDX-License-Identifier: GPL-3.0-only
//! Moving a shell that already runs to another folder, for the person, by typing `cd` into it (ADR 0068): the line
//! each kind of shell is given, and whether the shell can be seen to wait for a command. Pure functions.
//!
//! A folder's name is somebody else's text, and a shell reads what is typed as a command. So the name only ever goes
//! inside quotes that the shell reads as plain text, and a name with characters it would read otherwise isn't typed
//! at all. Nothing runs unless the shell itself, or the system, shows that it waits at an empty prompt.

use crate::assist::screen::prompt_end;
use crate::terminal::{InputArea, ShellMark};
use std::time::Duration;

/// Output must have stopped this long for a line to count as a prompt by its looks.
pub const QUIET: Duration = Duration::from_millis(150);

/// How a shell is told to change folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// sh, Bash, Zsh, Ksh, Dash and the like.
    Posix,
    Fish,
    /// Windows PowerShell and PowerShell 7, on any system.
    PowerShell,
    /// Windows' Command Prompt.
    CommandPrompt,
    /// Git Bash, and the other shells of MSYS2 and Cygwin on Windows, which read Windows' own paths.
    GitBash,
    /// One that isn't known, as a server's when the server doesn't say: only what all the usual shells read alike.
    Unknown,
}

impl Shell {
    /// By the name of its program (`bash`, `C:\…\pwsh.exe`, `-zsh` for a login shell), as a shell of Windows
    /// (`windows`) or of another system.
    pub fn named(name: &str, windows: bool) -> Self {
        let name = name.trim().replace('\\', "/").to_lowercase();
        let name = name.rsplit('/').next().unwrap_or_default().trim_start_matches('-');
        let name = name.strip_suffix(".exe").unwrap_or(name);
        match name {
            "pwsh" | "powershell" => Self::PowerShell,
            "cmd" if windows => Self::CommandPrompt,
            "fish" => Self::Fish,
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "mksh" | "ash" | "yash" if windows => Self::GitBash,
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "ksh93" | "mksh" | "ash" | "yash" => Self::Posix,
            _ => Self::Unknown,
        }
    }
}

/// Why a folder can't be typed into a shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unwritable {
    /// Not a full path of the system the shell runs on.
    NotFull,
    /// A network path (`//server/share`): a shell that went there would sign in to that computer.
    Network,
    /// A folder of a Windows server, whose shell may be Command Prompt or PowerShell: they need different lines.
    WindowsServer,
    /// It has characters this shell would read otherwise than as part of a name, or that can't be typed.
    Characters,
}

/// The single quotes PowerShell reads as one, each ended by itself doubled.
const POWERSHELL_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];

/// The line that takes `shell` to `folder`, written as Shellglow writes paths (`/var/log`, `C:/Users/ana`), without
/// its Enter.
pub fn line(shell: Shell, folder: &str) -> Result<String, Unwritable> {
    if folder.chars().any(char::is_control) {
        return Err(Unwritable::Characters);
    }
    if folder.starts_with("//") || folder.starts_with("\\\\") {
        return Err(Unwritable::Network);
    }
    let drive = drive_path(folder);
    match shell {
        Shell::PowerShell => {
            let path = match &drive {
                Some(d) => d.replace('/', "\\"),
                None if folder.starts_with('/') => folder.to_string(),
                None => return Err(Unwritable::NotFull),
            };
            let mut quoted = String::with_capacity(path.len() + 2);
            for c in path.chars() {
                quoted.push(c);
                if POWERSHELL_QUOTES.contains(&c) {
                    quoted.push(c);
                }
            }
            Ok(format!("Set-Location -LiteralPath '{quoted}'"))
        }
        Shell::CommandPrompt => {
            let path = drive.ok_or(Unwritable::NotFull)?.replace('/', "\\");
            // Inside double quotes Command Prompt still reads %…% and, where it is turned on, !…!.
            if path.contains(['%', '!', '"']) {
                return Err(Unwritable::Characters);
            }
            Ok(format!("cd /d \"{path}\""))
        }
        Shell::GitBash => Ok(format!("cd {}", posix_quoted(&drive.ok_or(Unwritable::NotFull)?))),
        Shell::Posix | Shell::Fish | Shell::Unknown => {
            if !folder.starts_with('/') {
                return Err(Unwritable::NotFull);
            }
            if drive_path(folder.get(1..).unwrap_or_default()).is_some() {
                return Err(Unwritable::WindowsServer);
            }
            match shell {
                Shell::Posix => Ok(format!("cd {}", posix_quoted(folder))),
                Shell::Fish => Ok(format!("cd '{}'", folder.replace('\\', "\\\\").replace('\'', "\\'"))),
                _ => anywhere(folder).ok_or(Unwritable::Characters),
            }
        }
    }
}

/// `C:/Users/ana` as written, `C:` as `C:/`; None for anything else.
fn drive_path(folder: &str) -> Option<String> {
    let mut chars = folder.chars();
    let (letter, colon) = (chars.next()?, chars.next()?);
    if !letter.is_ascii_alphabetic() || colon != ':' {
        return None;
    }
    match chars.next() {
        None => Some(format!("{letter}:/")),
        Some('/' | '\\') => Some(folder.to_string()),
        Some(_) => None,
    }
}

/// In single quotes, which a POSIX shell reads as plain text; a single quote ends them, is given escaped, and
/// they start again.
fn posix_quoted(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

/// The line for a shell that isn't known: in quotes that every usual shell reads as plain text for this name
/// (sh and its kin, Fish, csh and tcsh, PowerShell, Nushell, Elvish, Xonsh), or none.
fn anywhere(path: &str) -> Option<String> {
    // Single quotes hold everything but these: their own end in each of them, a backslash in Fish, a `!` in csh.
    let single = ['\'', '\\', '!', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];
    if !path.contains(single) {
        return Some(format!("cd '{path}'"));
    }
    // Double quotes hold everything but what starts a variable, a command or an escape, in one shell or another.
    let double = ['"', '$', '`', '\\', '!', '\u{201c}', '\u{201d}', '\u{201e}'];
    (!path.contains(double)).then(|| format!("cd \"{path}\""))
}

/// The bytes that type a line: as a paste where the shell asked for pastes to be marked (so no letter of the name
/// is taken for a key of the line editor's), then Enter when it is to run.
pub fn bytes(line: &str, bracketed: bool, enter: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(line.len() + 13);
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
    }
    out.extend_from_slice(line.as_bytes());
    if bracketed {
        out.extend_from_slice(b"\x1b[201~");
    }
    if enter {
        out.push(b'\r');
    }
    out
}

/// What to do with the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Type it and run it, only where the shell can be seen to wait for a command.
    Run,
    /// Type it without its Enter, for the person to look at and send.
    Type,
}

/// What became of changing folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Typed (and, for [`How::Run`], run).
    Done,
    /// Nothing was typed now. `line`: what the person can type themselves, when there is one.
    Waits { why: Wait, line: Option<String> },
    /// It can't be done for this folder in this terminal.
    Refused(Refused),
}

/// Why a folder can't be changed to in a terminal at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It isn't a folder, or a link to one.
    NotFolder,
    /// Its name can't be typed into this shell safely.
    Unwritable(Unwritable),
    /// The terminal isn't one whose files these are.
    Unsupported,
}

/// Why nothing was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Something may be typed on the line already: it is the person's, and stays.
    Typed,
    /// A program runs in the terminal, or the host is still typing what it types when it connects.
    Busy,
    /// A full-screen program is open.
    FullScreen,
    /// It asks for a password.
    Secret,
    /// Nothing shows that the shell waits for a command. `looks`: its line looks like an empty prompt.
    Unsure { looks: bool },
    /// An AI program holds the terminal.
    Held,
    /// It only shows: nothing can be typed there.
    ReadOnly,
    /// Nothing is connected to type into.
    NotConnected,
}

/// What is known of a terminal at the moment of typing.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    /// The line being typed at; None for a full-screen program.
    pub area: Option<&'a InputArea>,
    pub mark: &'a ShellMark,
    /// It asks for a password.
    pub secret: bool,
    /// Output stopped at least [`QUIET`] ago.
    pub quiet: bool,
    /// Something was typed on the line since it was last sent or cleared.
    pub typed: bool,
    /// The shell itself said it shows a prompt (its folder with its code, ADR 0065, or OSC 133;B), and nothing was
    /// sent since.
    pub prompted: bool,
    /// Whether the shell has its terminal to itself, as the system says: false while a program it started runs in
    /// front. None when that can't be asked.
    pub foreground: Option<bool>,
    /// The host is still typing what it types when it connects.
    pub setting_up: bool,
}

/// Whether a line may be typed and run now: only at an empty prompt that the shell, or the system, shows is one.
pub fn ready(s: &Seen) -> Result<(), Wait> {
    let area = s.area.ok_or(Wait::FullScreen)?;
    if s.secret {
        return Err(Wait::Secret);
    }
    if s.setting_up || s.foreground == Some(false) || *s.mark == ShellMark::Running {
        return Err(Wait::Busy);
    }
    if s.typed {
        return Err(Wait::Typed);
    }
    // After where the shell said typing starts.
    if let (ShellMark::Input { .. }, Some(at)) = (s.mark, area.input_at)
        && area.before.chars().skip(at).any(|c| !c.is_whitespace())
    {
        return Err(Wait::Typed);
    }
    let looks = s.quiet && looks_like_prompt(area);
    if s.prompted || (s.foreground == Some(true) && looks) {
        return Ok(());
    }
    Err(Wait::Unsure { looks })
}

/// Whether a line may be typed without its Enter, for the person to look at and send: anything [`ready`] allows,
/// and a line that looks like an empty prompt though nothing shows that it is one.
pub fn may_type(s: &Seen) -> Result<(), Wait> {
    match ready(s) {
        Ok(()) | Err(Wait::Unsure { looks: true }) => Ok(()),
        Err(why) => Err(why),
    }
}

/// A prompt by its looks: it ends as prompts do, nothing follows it, nothing is under it, and it isn't a shell's
/// `> ` for a command that goes on over more lines.
fn looks_like_prompt(area: &InputArea) -> bool {
    let Some(at) = prompt_end(&area.before, false) else { return false };
    let (prompt, rest) =
        (area.before.get(..at).unwrap_or_default(), area.before.get(at..).unwrap_or_default());
    rest.trim().is_empty() && prompt.trim() != ">" && area.after_blank && area.below_blank
}

/// What a server is asked about the shell of a terminal, without typing anything: the line `/proc` has of it.
/// The shell has the same parent as this command, and a terminal for input (as [`crate::engine`] finds its folder).
pub const PROBE: &str = "for p in $(ps -o pid= --ppid \"$PPID\" 2>/dev/null || pgrep -P \"$PPID\" 2>/dev/null); do case \"$(readlink /proc/$p/fd/0 2>/dev/null)\" in /dev/pts/*) echo \"shell $(cat /proc/$p/stat 2>/dev/null)\";; esac; done";

/// What a server said of a terminal's shell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// Whether the shell has its terminal to itself.
    pub foreground: Option<bool>,
    /// Its program's name.
    pub shell: Option<String>,
}

/// Reads the answer to [`PROBE`]. Only one shell counts: with more than one on the connection, which is the
/// terminal's isn't known, and nothing is.
pub fn probe(answer: &str) -> Probe {
    let found: Vec<&str> = answer.lines().filter_map(|l| l.strip_prefix("shell ")).collect();
    let [stat] = found.as_slice() else { return Probe::default() };
    // pid (name) state ppid pgrp session tty_nr tpgid …; the name may hold spaces and brackets.
    let (Some((head, rest)), Some(open)) = (stat.rsplit_once(')'), stat.find('(')) else {
        return Probe::default();
    };
    let name = head.get(open + 1..).unwrap_or_default().to_string();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let number = |i: usize| fields.get(i).and_then(|f| f.parse::<i64>().ok());
    let foreground = match (number(2), number(5)) {
        (Some(group), Some(front)) if front > 0 => Some(group == front),
        _ => None,
    };
    Probe { foreground, shell: Some(name).filter(|n| !n.is_empty()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shells_are_known_by_their_programs() {
        assert_eq!(Shell::named("bash", false), Shell::Posix);
        assert_eq!(Shell::named("-zsh", false), Shell::Posix);
        assert_eq!(Shell::named("/usr/bin/fish", false), Shell::Fish);
        assert_eq!(Shell::named("pwsh", false), Shell::PowerShell);
        assert_eq!(
            Shell::named(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", true),
            Shell::PowerShell
        );
        assert_eq!(Shell::named("PWSH.EXE", true), Shell::PowerShell);
        assert_eq!(Shell::named(r"C:\Windows\System32\cmd.exe", true), Shell::CommandPrompt);
        assert_eq!(Shell::named("C:/Program Files/Git/bin/bash.exe", true), Shell::GitBash);
        for other in ["tcsh", "csh", "nu", "xonsh", "elvish", "python3", "", "cmd"] {
            assert_eq!(Shell::named(other, false), Shell::Unknown, "{other}");
        }
    }

    #[test]
    fn posix_shells_get_the_name_in_single_quotes() {
        let l = |f: &str| line(Shell::Posix, f);
        assert_eq!(l("/var/log"), Ok("cd '/var/log'".into()));
        assert_eq!(l("/"), Ok("cd '/'".into()));
        assert_eq!(l("/srv/my files"), Ok("cd '/srv/my files'".into()));
        assert_eq!(l("/home/ana/Área de trabalho/日本"), Ok("cd '/home/ana/Área de trabalho/日本'".into()));
        assert_eq!(l("/tmp/John's"), Ok(r"cd '/tmp/John'\''s'".into()));
        // What a shell would run or expand stays a name.
        assert_eq!(
            l("/tmp/$(rm -rf ~);`id`&|<>*?[x]{a,b}~!#\"\\"),
            Ok("cd '/tmp/$(rm -rf ~);`id`&|<>*?[x]{a,b}~!#\"\\'".into())
        );
        assert_eq!(l("/tmp/'; rm -rf ~; '"), Ok(r"cd '/tmp/'\''; rm -rf ~; '\'''".into()));
    }

    #[test]
    fn fish_reads_backslashes_in_single_quotes() {
        assert_eq!(line(Shell::Fish, "/tmp/a\\'b c"), Ok(r"cd '/tmp/a\\\'b c'".into()));
        assert_eq!(line(Shell::Fish, "/tmp/x\\"), Ok(r"cd '/tmp/x\\'".into()));
    }

    #[test]
    fn powershell_takes_the_path_literally_and_changes_drive() {
        let l = |f: &str| line(Shell::PowerShell, f);
        assert_eq!(l("C:/Users/ana"), Ok(r"Set-Location -LiteralPath 'C:\Users\ana'".into()));
        assert_eq!(l("D:"), Ok(r"Set-Location -LiteralPath 'D:\'".into()));
        assert_eq!(l("d:/"), Ok(r"Set-Location -LiteralPath 'd:\'".into()));
        // Each of the quotes PowerShell takes for a single one, doubled; wildcards and variables stay names.
        assert_eq!(
            l("C:/a'b\u{2019}c\u{2018}d/[x]*$env:PATH`"),
            Ok("Set-Location -LiteralPath 'C:\\a''b\u{2019}\u{2019}c\u{2018}\u{2018}d\\[x]*$env:PATH`'"
                .into())
        );
        assert_eq!(l("/var/log"), Ok("Set-Location -LiteralPath '/var/log'".into()));
        assert_eq!(l("relative"), Err(Unwritable::NotFull));
        assert_eq!(l("//server/share"), Err(Unwritable::Network));
    }

    #[test]
    fn command_prompt_changes_drive_and_refuses_what_it_would_expand() {
        let l = |f: &str| line(Shell::CommandPrompt, f);
        assert_eq!(l("D:/My Files/a&b|c^d(e)"), Ok(r#"cd /d "D:\My Files\a&b|c^d(e)""#.into()));
        assert_eq!(l("C:"), Ok(r#"cd /d "C:\""#.into()));
        assert_eq!(l("C:/100%PATH%"), Err(Unwritable::Characters));
        assert_eq!(l("C:/wow!"), Err(Unwritable::Characters));
        assert_eq!(l("/var/log"), Err(Unwritable::NotFull));
        assert_eq!(l("//server/share/x"), Err(Unwritable::Network));
        assert_eq!(l(r"\\server\share"), Err(Unwritable::Network));
    }

    #[test]
    fn git_bash_takes_windows_paths() {
        assert_eq!(
            line(Shell::GitBash, "C:/Program Files/it's"),
            Ok(r"cd 'C:/Program Files/it'\''s'".into())
        );
        assert_eq!(line(Shell::GitBash, "E:"), Ok("cd 'E:/'".into()));
        assert_eq!(line(Shell::GitBash, "/c/Users"), Err(Unwritable::NotFull));
    }

    #[test]
    fn an_unknown_shell_gets_only_what_every_shell_reads_alike() {
        let l = |f: &str| line(Shell::Unknown, f);
        assert_eq!(l("/var/log"), Ok("cd '/var/log'".into()));
        assert_eq!(l("/srv/a $b `c` \"d\" ;&|"), Ok("cd '/srv/a $b `c` \"d\" ;&|'".into()));
        assert_eq!(l("/home/ana/John's files"), Ok("cd \"/home/ana/John's files\"".into()));
        // PowerShell ends single quotes at a curly one too; in double quotes it is plain.
        assert_eq!(l("/x/\u{2019}; rm -rf ~; \u{2019}"), Ok("cd \"/x/\u{2019}; rm -rf ~; \u{2019}\"".into()));
        for no in ["/x/it's $HOME", "/x/a\\b", "/x/wow!", "/x/\u{2019}$(id)", "/x/'\"", "/x/'`id`"] {
            assert_eq!(l(no), Err(Unwritable::Characters), "{no}");
        }
    }

    #[test]
    fn nothing_that_can_end_the_line_is_typed() {
        for shell in [Shell::Posix, Shell::Fish, Shell::PowerShell, Shell::Unknown] {
            for no in
                ["/tmp/a\nrm -rf ~", "/tmp/a\rb", "/tmp/\x1b[200~", "/tmp/\x03", "/tmp/\u{9b}x", "/tmp/a\tb"]
            {
                assert_eq!(line(shell, no), Err(Unwritable::Characters), "{shell:?} {no:?}");
            }
        }
        assert_eq!(line(Shell::CommandPrompt, "C:/a\nb"), Err(Unwritable::Characters));
    }

    #[test]
    fn a_windows_server_s_folders_are_left_alone() {
        for shell in [Shell::Posix, Shell::Fish, Shell::Unknown] {
            assert_eq!(line(shell, "/C:/Users/ana"), Err(Unwritable::WindowsServer));
            assert_eq!(line(shell, "/C:"), Err(Unwritable::WindowsServer));
            assert_eq!(line(shell, "relative/path"), Err(Unwritable::NotFull));
        }
    }

    #[test]
    fn a_line_is_typed_as_a_paste_where_the_shell_asks_and_runs_only_with_its_enter() {
        assert_eq!(bytes("cd '/x'", false, true), b"cd '/x'\r");
        assert_eq!(bytes("cd '/x'", false, false), b"cd '/x'");
        assert_eq!(bytes("cd '/x'", true, true), b"\x1b[200~cd '/x'\x1b[201~\r");
    }

    fn area(before: &str) -> InputArea {
        InputArea { before: before.into(), after_blank: true, below_blank: true, ..InputArea::default() }
    }
    fn seen<'a>(area: Option<&'a InputArea>, mark: &'a ShellMark) -> Seen<'a> {
        Seen {
            area,
            mark,
            secret: false,
            quiet: true,
            typed: false,
            prompted: false,
            foreground: None,
            setting_up: false,
        }
    }

    #[test]
    fn it_runs_only_where_the_shell_or_the_system_shows_an_empty_prompt() {
        let none = ShellMark::None;
        let a = area("ana@web:~$ ");
        // Its own shell said so.
        assert_eq!(ready(&Seen { prompted: true, ..seen(Some(&a), &none) }), Ok(()));
        let cmd = area(r"C:\Users\ana>");
        assert_eq!(ready(&Seen { prompted: true, ..seen(Some(&cmd), &none) }), Ok(()));
        // The system says the shell has the terminal, and the line is an empty prompt.
        assert_eq!(ready(&Seen { foreground: Some(true), ..seen(Some(&a), &none) }), Ok(()));
        // Only its looks: not enough to run, enough to type for the person to send.
        assert_eq!(ready(&seen(Some(&a), &none)), Err(Wait::Unsure { looks: true }));
        assert_eq!(may_type(&seen(Some(&a), &none)), Ok(()));
        // Python, mysql and ftp look like prompts too.
        for repl in [">>> ", "mysql> ", "ftp> "] {
            let r = area(repl);
            assert_eq!(ready(&seen(Some(&r), &none)), Err(Wait::Unsure { looks: true }), "{repl}");
        }
        // A command that goes on over more lines.
        let more = area("> ");
        assert_eq!(
            ready(&Seen { foreground: Some(true), ..seen(Some(&more), &none) }),
            Err(Wait::Unsure { looks: false })
        );
        // Still printing.
        assert_eq!(
            ready(&Seen { quiet: false, foreground: Some(true), ..seen(Some(&a), &none) }),
            Err(Wait::Unsure { looks: false })
        );
        assert_eq!(
            may_type(&Seen { quiet: false, ..seen(Some(&a), &none) }),
            Err(Wait::Unsure { looks: false })
        );
        // A question a script asks.
        let q = area("Name: ");
        assert_eq!(
            ready(&Seen { foreground: Some(true), ..seen(Some(&q), &none) }),
            Err(Wait::Unsure { looks: false })
        );
    }

    #[test]
    fn it_never_runs_over_a_program_a_question_or_the_person_s_typing() {
        let none = ShellMark::None;
        let a = area("ana@web:~$ ");
        let ok = Seen { prompted: true, foreground: Some(true), ..seen(Some(&a), &none) };
        assert_eq!(ready(&Seen { area: None, ..ok }), Err(Wait::FullScreen));
        assert_eq!(ready(&Seen { secret: true, ..ok }), Err(Wait::Secret));
        assert_eq!(ready(&Seen { typed: true, ..ok }), Err(Wait::Typed));
        assert_eq!(ready(&Seen { foreground: Some(false), ..ok }), Err(Wait::Busy));
        assert_eq!(ready(&Seen { setting_up: true, ..ok }), Err(Wait::Busy));
        assert_eq!(ready(&Seen { mark: &ShellMark::Running, ..ok }), Err(Wait::Busy));
        for wait in [Wait::FullScreen, Wait::Secret, Wait::Typed, Wait::Busy] {
            let s = match wait {
                Wait::FullScreen => Seen { area: None, ..ok },
                Wait::Secret => Seen { secret: true, ..ok },
                Wait::Typed => Seen { typed: true, ..ok },
                _ => Seen { foreground: Some(false), ..ok },
            };
            assert_eq!(may_type(&s), Err(wait));
        }
        // Text after where the shell said typing starts.
        let mark = ShellMark::Input { prompt: "$ ".into() };
        let mut typed = area("$ git st");
        typed.input_at = Some(2);
        assert_eq!(ready(&Seen { prompted: true, ..seen(Some(&typed), &mark) }), Err(Wait::Typed));
        let mut empty = area("$ ");
        empty.input_at = Some(2);
        assert_eq!(ready(&Seen { prompted: true, ..seen(Some(&empty), &mark) }), Ok(()));
    }

    #[test]
    fn a_server_says_whether_its_shell_has_the_terminal() {
        let idle = "shell 4242 (bash) S 4200 4242 4242 34816 4242 4194560 0 0\n";
        assert_eq!(probe(idle), Probe { foreground: Some(true), shell: Some("bash".into()) });
        let busy = "shell 4242 (zsh) S 4200 4242 4242 34816 5000 4194560\n";
        assert_eq!(probe(busy), Probe { foreground: Some(false), shell: Some("zsh".into()) });
        // A name with spaces and brackets.
        let odd = "shell 7 (my (odd) sh) S 1 7 7 34816 7 0\n";
        assert_eq!(probe(odd), Probe { foreground: Some(true), shell: Some("my (odd) sh".into()) });
        // Two shells on one connection: which one is the terminal's isn't known.
        assert_eq!(probe(&format!("{idle}{busy}")), Probe::default());
        for nothing in ["", "shell \n", "shell 1 (bash)\n", "garbage\n", "shell 1 (bash) S 1 1 1 0 -1 0\n"] {
            assert_eq!(probe(nothing).foreground, None, "{nothing:?}");
        }
    }
}
