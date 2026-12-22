// SPDX-License-Identifier: GPL-3.0-only
//! Moving a shell that already runs to another folder, for the person, by typing `cd` into it: the line each kind
//! of shell is given, and whether the shell can be seen to wait for a command. Pure functions.
//!
//! A folder's name is somebody else's text, and a shell reads what is typed as a command. So a name only ever goes in
//! written so that the shell reads it as plain text, and one that can't be isn't typed at all. A line runs only when
//! the system says that nothing else runs in front of the shell, and what the terminal shows is an empty prompt. What
//! it shows is never enough by itself: anything can show a prompt there.

use crate::assist::screen::prompt_end;
use crate::terminal::InputArea;
use shellglow_osbind::RunningProgram;
use std::time::Duration;

/// How long nothing must have been shown for a line to count as one the shell waits at.
pub const QUIET: Duration = Duration::from_millis(150);

/// How a shell is told to change folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    /// csh, tcsh, Nushell and Elvish: what all the usual shells read alike will do.
    Other,
    /// Not known, or not known to be a shell: the same line, which is never run.
    #[default]
    Unknown,
}

impl Shell {
    /// By its program's name as the system has it (`zsh`, `pwsh.exe`), as a shell of Windows or of another system.
    pub fn named(program: &str, windows: bool) -> Self {
        let name = program.to_lowercase();
        match name.strip_suffix(".exe").unwrap_or(&name) {
            "pwsh" | "powershell" => Self::PowerShell,
            "cmd" if windows => Self::CommandPrompt,
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "ksh93" | "mksh" | "ash" | "yash" if windows => {
                Self::GitBash
            }
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "ksh93" | "mksh" | "ash" | "yash" => Self::Posix,
            "fish" if !windows => Self::Fish,
            "csh" | "tcsh" if !windows => Self::Other,
            "nu" | "elvish" => Self::Other,
            _ => Self::Unknown,
        }
    }
}

/// Why a folder can't be changed to in a terminal at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It isn't a folder, or a link to one.
    NotFolder,
    /// It isn't one of the files of the computer the shell runs on, by a full path there. Nor is a network path
    /// (`//server/share`): a shell that went there would sign in to that computer.
    Elsewhere,
    /// It is on a Windows server, whose shell may be Command Prompt or PowerShell: they need different lines.
    WindowsServer,
    /// Its name has characters that this shell would read otherwise than as part of a name, or that can't be typed.
    Characters,
}

/// A folder a shell can be told to go to: a full path of the computer it runs on, with nothing in it that ends the
/// line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    path: String,
    /// It is on a drive of Windows (`C:/Users/ana`).
    windows: bool,
}

impl Destination {
    /// The folder at `path`, written as Shellglow writes paths (`/var/log`, `C:/Users/ana`). Nothing is looked at.
    pub fn new(path: &str) -> Result<Self, Refused> {
        if path.chars().any(char::is_control) {
            return Err(Refused::Characters);
        }
        if let Some(path) = drive_path(path) {
            return Ok(Self { path, windows: true });
        }
        match path.strip_prefix('/') {
            Some(rest) if drive_path(rest).is_some() => Err(Refused::WindowsServer),
            Some(rest) if !rest.starts_with('/') => Ok(Self { path: path.into(), windows: false }),
            _ => Err(Refused::Elsewhere),
        }
    }
}

/// `C:/Users/ana` as written, `C:` as `C:/`; None for anything else.
fn drive_path(path: &str) -> Option<String> {
    let mut chars = path.chars();
    let (letter, colon) = (chars.next()?, chars.next()?);
    if !letter.is_ascii_alphabetic() || colon != ':' {
        return None;
    }
    match chars.next() {
        None => Some(format!("{letter}:/")),
        Some('/' | '\\') => Some(path.to_string()),
        Some(_) => None,
    }
}

/// The line that takes `shell` to a folder, without its Enter.
///
/// A terminal of Windows hands a shell the characters that were typed. Elsewhere a shell gets their bytes, and which
/// characters they are, or whether they are keys of its line editor's, depends on the locale it was started with. So
/// a name with others than ASCII's is written there with their numbers.
fn line(shell: Shell, to: &Destination) -> Result<String, Refused> {
    let (path, plain) = (to.path.as_str(), to.path.is_ascii());
    match (shell, to.windows) {
        // It takes a backslash for a `/` on any system, and would go to another folder.
        (Shell::PowerShell, false) if path.contains('\\') => Err(Refused::Characters),
        (Shell::PowerShell, windows) => {
            let path = if windows {
                powershell_quoted(&path.replace('/', "\\"))
            } else if plain {
                powershell_quoted(path)
            } else {
                powershell_numbered(path)
            };
            Ok(format!("Set-Location -LiteralPath {path}"))
        }
        (Shell::CommandPrompt, true) => {
            // Inside double quotes Command Prompt still reads %…% and, where it is turned on, !…!.
            if path.contains(['%', '!', '"']) {
                return Err(Refused::Characters);
            }
            Ok(format!("cd /d \"{}\"", path.replace('/', "\\")))
        }
        (Shell::GitBash, true) | (Shell::Posix, false) => {
            Ok(format!("cd {}", if plain { posix_quoted(path) } else { posix_numbered(path) }))
        }
        (Shell::Fish, false) => Ok(format!("cd {}", fish_quoted(path))),
        (Shell::Other, windows) => {
            let quoted = if windows || plain { quoted_for_all(path) } else { None };
            Ok(format!("cd {}", quoted.ok_or(Refused::Characters)?))
        }
        // Most likely one of sh's kin; any other makes an error of what they read, whatever the name.
        (Shell::Unknown, _) => {
            let quoted = if plain { quoted_for_all(path) } else { None };
            Ok(format!("cd {}", quoted.unwrap_or_else(|| posix_numbered(path))))
        }
        (Shell::CommandPrompt | Shell::GitBash, false) | (Shell::Posix | Shell::Fish, true) => {
            Err(Refused::Elsewhere)
        }
    }
}

/// In single quotes, which a POSIX shell reads as plain text; a single quote ends them, is given escaped, and
/// they start again.
fn posix_quoted(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

/// As what the shell's own `printf` makes of it, every byte but the plainest by its number: `$'…'` isn't in all of
/// them.
fn posix_numbered(path: &str) -> String {
    let mut out = String::from("\"$(printf '");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b" /:._-".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("\\{b:03o}"));
        }
    }
    out.push_str("')\"");
    out
}

/// In single quotes, where Fish still reads a backslash; a byte by its number goes outside them.
fn fish_quoted(path: &str) -> String {
    let mut out = String::from("'");
    for c in path.chars() {
        match c {
            '\\' | '\'' => out.extend(['\\', c]),
            _ if c.is_ascii() => out.push(c),
            _ => {
                out.push('\'');
                for b in c.encode_utf8(&mut [0; 4]).bytes() {
                    out.push_str(&format!("\\X{b:02x}"));
                }
                out.push('\'');
            }
        }
    }
    out.push('\'');
    out
}

/// The quotes PowerShell takes for a single one: any of them ends a text in single quotes, unless it is doubled.
const POWERSHELL_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];

fn powershell_quoted(path: &str) -> String {
    let mut out = String::from("'");
    for c in path.chars() {
        out.push(c);
        if POWERSHELL_QUOTES.contains(&c) {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// In double quotes, where a backtick writes any character by its number. PowerShell 5 can't, but it is only on
/// Windows.
fn powershell_numbered(path: &str) -> String {
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '$' | '`' => out.extend(['`', c]),
            _ if c.is_ascii() => out.push(c),
            _ => out.push_str(&format!("`u{{{:x}}}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// In quotes that all the usual shells read as plain text for this name (sh and its kin, Fish, csh and tcsh,
/// PowerShell, Nushell, Elvish), if there are any.
fn quoted_for_all(path: &str) -> Option<String> {
    // Single quotes hold everything but these: their own end, a backslash in Fish, a `!` in csh.
    if !path.contains(['\'', '\\', '!']) {
        return Some(format!("'{path}'"));
    }
    // Double quotes hold everything but what starts a variable, a command or an escape, in one shell or another.
    (!path.contains(['"', '$', '`', '\\', '!'])).then(|| format!("\"{path}\""))
}

/// The bytes that type a line: as a paste where the terminal was asked to mark pastes (so no line editor helps with
/// its quotes or completes a word), then Enter when it is to run.
fn bytes(line: &str, marked: bool, enter: bool) -> Vec<u8> {
    let (start, end) = if marked { ("\x1b[200~", "\x1b[201~") } else { ("", "") };
    let enter = if enter { "\r" } else { "" };
    [start, line, end, enter].concat().into_bytes()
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

/// Why nothing was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Something may be typed on the line already: it is the person's, and stays.
    Typed,
    /// A program runs in the terminal, or something was just sent or shown there.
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

/// What the system says of the shell of a terminal, nothing being typed to find out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub shell: Shell,
    /// Whether nothing it started runs in front of it. None when that isn't known.
    pub alone: Option<bool>,
}

/// What a server is asked for [`Probe::of_server`]: the lines `/proc` has of the programs that the connection the
/// question comes over started, a terminal's shell among them. For `sh`, whichever shell the account has.
pub const ASK_SERVER: &str = "exec sh -c 'grep -h \") [A-Za-z] $PPID \" /proc/[0-9]*/stat 2>/dev/null'";

impl Probe {
    /// From the program of a process of Linux or macOS, its group, and the group its terminal listens to (0 or less
    /// when it has none).
    pub fn of_group(program: &str, group: i64, front: i64) -> Self {
        Self { shell: Shell::named(program, false), alone: (front > 0).then_some(group == front) }
    }

    /// From the line that `/proc/…/stat` has of a process.
    pub fn of_stat(stat: &str) -> Self {
        // pid (name) state ppid pgrp session tty_nr tpgid …; the name may hold spaces and brackets.
        let read = || {
            let (start, rest) = stat.rsplit_once(')')?;
            let (_, name) = start.split_once('(')?;
            let mut numbers = rest.split_whitespace().skip(2).map_while(|n| n.parse().ok());
            Some(Self::of_group(name, numbers.next()?, numbers.nth(2)?))
        };
        read().unwrap_or_default()
    }

    /// From what a server said to [`ASK_SERVER`]: the one program that has a terminal. With more than one on the
    /// connection, which is the terminal's isn't known.
    pub fn of_server(answer: &str) -> Self {
        let mut shells = answer.lines().map(Self::of_stat).filter(|p| p.alone.is_some());
        match (shells.next(), shells.next()) {
            (Some(shell), None) => shell,
            _ => Self::default(),
        }
    }

    /// From the programs that run on Windows, `shell` being the id of the terminal's. Windows doesn't say which of
    /// them a terminal listens to, so a shell that started nothing is alone, and of any other that isn't known: it
    /// doesn't wait for a program with a window of its own. A launcher (Git's `bash.exe`) starts the real shell, of
    /// the same name, and waits for it.
    pub fn of_windows(all: &[RunningProgram], shell: u32) -> Self {
        let started_by = |id: u32| {
            let mut found = all.iter().filter(move |p| p.parent == id);
            (found.next(), found.next())
        };
        let Some(own) = all.iter().find(|p| p.id == shell) else { return Self::default() };
        let alone = match started_by(shell) {
            (None, _) => true,
            (Some(real), None) => {
                real.name.eq_ignore_ascii_case(&own.name) && started_by(real.id).0.is_none()
            }
            _ => false,
        };
        Self { shell: Shell::named(&own.name, true), alone: alone.then_some(true) }
    }
}

/// What is known of a terminal at the moment of typing.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub probe: Probe,
    /// The line being typed at; None for a full-screen program.
    pub area: Option<&'a InputArea>,
    /// It asks for a password.
    pub secret: bool,
    /// The host is still typing what it types when it connects.
    pub setting_up: bool,
    /// The shell marked that a command runs (OSC 133;C): one of its own too, which the system knows nothing of.
    pub running: bool,
    /// Something was typed on the line since it was last sent or cleared.
    pub typed: bool,
    /// Something was shown since anything was last sent, and nothing for [`QUIET`], nor since the system was asked.
    pub resting: bool,
}

/// What to type now to take the shell to a folder, or what came of it instead. `marked`: the terminal was asked to
/// mark pastes.
pub fn to_type(to: &Destination, how: How, seen: &Seen, marked: bool) -> Result<Vec<u8>, Outcome> {
    let line = line(seen.probe.shell, to).map_err(Outcome::Refused)?;
    let may = match how {
        How::Run => ready(seen),
        How::Type => may_type(seen),
    };
    match may {
        Ok(()) => Ok(bytes(&line, marked, how == How::Run)),
        Err(why) => Err(Outcome::Waits { why, line: Some(line) }),
    }
}

/// Whether a line may be typed and run now: only at an empty prompt of a shell that has its terminal to itself.
fn ready(s: &Seen) -> Result<(), Wait> {
    let area = s.area.ok_or(Wait::FullScreen)?;
    if s.secret {
        return Err(Wait::Secret);
    }
    if s.setting_up || s.running || s.probe.alone == Some(false) {
        return Err(Wait::Busy);
    }
    if s.typed || after_mark(area).is_some_and(|(_, typed)| !typed.trim().is_empty()) {
        return Err(Wait::Typed);
    }
    if !s.resting {
        return Err(Wait::Busy);
    }
    let looks = empty_prompt(s.probe.shell, area);
    if looks && s.probe.alone == Some(true) && s.probe.shell != Shell::Unknown {
        return Ok(());
    }
    Err(Wait::Unsure { looks })
}

/// Whether a line may be typed without its Enter, for the person to look at and send: anything [`ready`] allows,
/// and a line that looks like an empty prompt though nothing else shows that it is one.
fn may_type(s: &Seen) -> Result<(), Wait> {
    match ready(s) {
        Err(Wait::Unsure { looks: true }) => Ok(()),
        other => other,
    }
}

/// The prompt and what is typed after it, where the shell marked its end (OSC 133;B).
fn after_mark(area: &InputArea) -> Option<(&str, &str)> {
    let at = area.before.char_indices().nth(area.input_at?).map_or(area.before.len(), |(i, _)| i);
    area.before.split_at_checked(at)
}

/// Whether the line is a prompt with nothing after it, as this shell shows one.
fn empty_prompt(shell: Shell, area: &InputArea) -> bool {
    let before = area.before.as_str();
    // Text after the cursor or under its line may be typed, or what some shells show there by themselves.
    let clear = area.after_blank && area.below_blank;
    match shell {
        // It shows its prompt before each line of a batch file too, so the line must be the folder, `>` and no more.
        Shell::CommandPrompt => {
            clear
                && before
                    .split_once('>')
                    .is_some_and(|(folder, rest)| drive_path(folder).is_some() && rest.trim().is_empty())
        }
        // `[web]: PS C:\>`: a session on another computer, or in another program. No program here shows it.
        Shell::PowerShell if before.starts_with('[') && before.contains("]: ") => false,
        _ => {
            let by_looks = || {
                let at = prompt_end(before, false).filter(|_| clear)?;
                before.split_at_checked(at)
            };
            after_mark(area)
                .or_else(by_looks)
                .is_some_and(|(prompt, rest)| rest.trim().is_empty() && !goes_on(prompt))
        }
    }
}

/// What Zsh says is still open in a command that goes on over more lines.
const ZSH_OPEN: &str = "always array bquote brace braceparam case cmdand cmdor cmdsubst cond cursh dquote elif \
    elif-then else errpipe for foreach function heredoc heredocd if math mathsubst pipe quote repeat select subsh \
    then until while";

/// Whether a prompt asks for the rest of a command: `>` in sh and its kin, `>>` in PowerShell, what is open and `>`
/// in Zsh (`for then>`), or its `?#` for a choice.
fn goes_on(prompt: &str) -> bool {
    let prompt = prompt.trim();
    let open = |rest: &str| rest.split_whitespace().all(|word| ZSH_OPEN.split(' ').any(|o| o == word));
    matches!(prompt, ">>" | "?#") || prompt.strip_suffix('>').is_some_and(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line for a folder, as [`Core::change_folder`](crate::engine::Core::change_folder) makes it.
    fn to(shell: Shell, folder: &str) -> Result<String, Refused> {
        line(shell, &Destination::new(folder)?)
    }

    const SHELLS: [Shell; 7] = [
        Shell::Posix,
        Shell::Fish,
        Shell::PowerShell,
        Shell::CommandPrompt,
        Shell::GitBash,
        Shell::Other,
        Shell::Unknown,
    ];

    #[test]
    fn shells_are_known_by_their_programs() {
        for (name, shell) in [
            ("bash", Shell::Posix),
            ("sh", Shell::Posix),
            ("zsh", Shell::Posix),
            ("fish", Shell::Fish),
            ("pwsh", Shell::PowerShell),
            ("tcsh", Shell::Other),
            ("nu", Shell::Other),
        ] {
            assert_eq!(Shell::named(name, false), shell, "{name}");
        }
        for (name, shell) in [
            ("powershell.exe", Shell::PowerShell),
            ("PWSH.EXE", Shell::PowerShell),
            ("cmd.exe", Shell::CommandPrompt),
            ("bash.exe", Shell::GitBash),
            ("nu.exe", Shell::Other),
        ] {
            assert_eq!(Shell::named(name, true), shell, "{name}");
        }
        for other in ["xonsh", "python3", "tmux: client", "my bash", "cmd", ""] {
            assert_eq!(Shell::named(other, false), Shell::Unknown, "{other}");
        }
    }

    #[test]
    fn posix_shells_get_the_name_in_single_quotes() {
        let l = |f: &str| to(Shell::Posix, f);
        assert_eq!(l("/var/log"), Ok("cd '/var/log'".into()));
        assert_eq!(l("/"), Ok("cd '/'".into()));
        assert_eq!(l("/srv/my files"), Ok("cd '/srv/my files'".into()));
        assert_eq!(l("/tmp/John's"), Ok(r"cd '/tmp/John'\''s'".into()));
        // What a shell would run or expand stays a name.
        assert_eq!(
            l("/tmp/$(rm -rf ~);`id`&|<>*?[x]{a,b}~!#\"\\"),
            Ok("cd '/tmp/$(rm -rf ~);`id`&|<>*?[x]{a,b}~!#\"\\'".into())
        );
        assert_eq!(l("/tmp/'; rm -rf ~; '"), Ok(r"cd '/tmp/'\''; rm -rf ~; '\'''".into()));
    }

    #[test]
    fn a_name_beyond_ascii_is_written_in_ascii_where_a_shell_reads_bytes() {
        assert_eq!(
            to(Shell::Posix, "/home/ana/Área de trabalho"),
            Ok(r#"cd "$(printf '/home/ana/\303\201rea de trabalho')""#.into())
        );
        // What `printf` or the shell would read otherwise goes by its number too.
        assert_eq!(
            to(Shell::Posix, "/é/100% 'a' $b !c \\n"),
            Ok(r#"cd "$(printf '/\303\251/100\045 \047a\047 \044b \041c \134n')""#.into())
        );
        assert_eq!(
            to(Shell::GitBash, "C:/Users/ana/Música"),
            Ok(r#"cd "$(printf 'C:/Users/ana/M\303\272sica')""#.into())
        );
        assert_eq!(
            to(Shell::Fish, "/é's/日本"),
            Ok(r"cd '/'\Xc3\Xa9'\'s/'\Xe6\X97\Xa5''\Xe6\X9c\Xac''".into())
        );
        assert_eq!(
            to(Shell::PowerShell, "/é/😀 \"$a\" `b`"),
            Ok("Set-Location -LiteralPath \"/`u{e9}/`u{1f600} `\"`$a`\" ``b``\"".into())
        );
        assert_eq!(to(Shell::Other, "/é"), Err(Refused::Characters));
        assert_eq!(to(Shell::Unknown, "/é"), Ok(r#"cd "$(printf '/\303\251')""#.into()));
        // The shells of Windows get characters.
        assert_eq!(to(Shell::PowerShell, "C:/é"), Ok(r"Set-Location -LiteralPath 'C:\é'".into()));
        assert_eq!(to(Shell::CommandPrompt, "C:/é"), Ok(r#"cd /d "C:\é""#.into()));
        assert_eq!(to(Shell::Other, "C:/é"), Ok("cd 'C:/é'".into()));
    }

    #[test]
    fn fish_reads_backslashes_in_single_quotes() {
        assert_eq!(to(Shell::Fish, "/tmp/a\\'b c"), Ok(r"cd '/tmp/a\\\'b c'".into()));
        assert_eq!(to(Shell::Fish, "/tmp/x\\"), Ok(r"cd '/tmp/x\\'".into()));
    }

    #[test]
    fn powershell_takes_the_path_literally_and_changes_drive() {
        let l = |f: &str| to(Shell::PowerShell, f);
        assert_eq!(l("C:/Users/ana"), Ok(r"Set-Location -LiteralPath 'C:\Users\ana'".into()));
        assert_eq!(l("D:"), Ok(r"Set-Location -LiteralPath 'D:\'".into()));
        assert_eq!(l("d:/"), Ok(r"Set-Location -LiteralPath 'd:\'".into()));
        // Each of the quotes PowerShell takes for a single one, doubled; wildcards and variables stay names.
        assert_eq!(
            l("C:/a'b\u{2019}c\u{2018}d/[x]*$env:PATH`"),
            Ok("Set-Location -LiteralPath 'C:\\a''b\u{2019}\u{2019}c\u{2018}\u{2018}d\\[x]*$env:PATH`'"
                .into())
        );
        assert_eq!(l("/var/it's $x"), Ok("Set-Location -LiteralPath '/var/it''s $x'".into()));
        assert_eq!(l("/var/a\\b"), Err(Refused::Characters));
    }

    #[test]
    fn command_prompt_changes_drive_and_refuses_what_it_would_expand() {
        let l = |f: &str| to(Shell::CommandPrompt, f);
        assert_eq!(l("D:/My Files/a&b|c^d(e)"), Ok(r#"cd /d "D:\My Files\a&b|c^d(e)""#.into()));
        assert_eq!(l("C:"), Ok(r#"cd /d "C:\""#.into()));
        assert_eq!(l("C:/100%PATH%"), Err(Refused::Characters));
        assert_eq!(l("C:/wow!"), Err(Refused::Characters));
    }

    #[test]
    fn git_bash_takes_windows_paths() {
        assert_eq!(to(Shell::GitBash, "C:/Program Files/it's"), Ok(r"cd 'C:/Program Files/it'\''s'".into()));
        assert_eq!(to(Shell::GitBash, "E:"), Ok("cd 'E:/'".into()));
    }

    #[test]
    fn other_shells_get_only_what_every_shell_reads_alike() {
        for shell in [Shell::Other, Shell::Unknown] {
            let l = |f: &str| to(shell, f);
            assert_eq!(l("/var/log"), Ok("cd '/var/log'".into()));
            assert_eq!(l("C:/Users/ana"), Ok("cd 'C:/Users/ana'".into()));
            assert_eq!(l("/srv/a $b `c` \"d\" ;&|"), Ok("cd '/srv/a $b `c` \"d\" ;&|'".into()));
            assert_eq!(l("/home/ana/John's files"), Ok("cd \"/home/ana/John's files\"".into()));
        }
        // No quotes do for these. One that isn't known may be PowerShell, where a POSIX shell's `\'` ends the text:
        // what it gets instead is an error at worst.
        for no in ["/x/it's $HOME", "/x/a\\b", "/x/wow!", "/x/'; id; '\"", "/x/'`id`"] {
            assert_eq!(to(Shell::Other, no), Err(Refused::Characters), "{no}");
            let numbered = to(Shell::Unknown, no).unwrap();
            let name = numbered.strip_prefix("cd \"$(printf '").and_then(|l| l.strip_suffix("')\"")).unwrap();
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || " /:._-\\".contains(c)), "{name}");
        }
    }

    #[test]
    fn only_a_full_path_of_the_shell_s_own_computer_is_typed() {
        for shell in SHELLS {
            for no in ["relative/path", "", "//server/share/x", r"\\server\share", "C:relative", "~"] {
                assert_eq!(to(shell, no), Err(Refused::Elsewhere), "{shell:?} {no:?}");
            }
            for no in ["/C:/Users/ana", "/C:"] {
                assert_eq!(to(shell, no), Err(Refused::WindowsServer), "{shell:?} {no:?}");
            }
        }
        for (shell, no) in [
            (Shell::CommandPrompt, "/var/log"),
            (Shell::GitBash, "/c/Users"),
            (Shell::Posix, "C:/Users"),
            (Shell::Fish, "C:/Users"),
        ] {
            assert_eq!(to(shell, no), Err(Refused::Elsewhere), "{shell:?} {no:?}");
        }
    }

    #[test]
    fn nothing_that_can_end_the_line_is_typed() {
        for shell in SHELLS {
            for no in
                ["/tmp/a\nrm -rf ~", "/tmp/a\rb", "/tmp/\x1b[200~", "/tmp/\x03", "/tmp/\u{9b}x", "C:/a\tb"]
            {
                assert_eq!(to(shell, no), Err(Refused::Characters), "{shell:?} {no:?}");
            }
        }
        // Nor anything a line editor could take for a key: outside Windows' own shells only ASCII is typed.
        for name in ["é", "\u{202e}", "ã touch x #", "日本", "\u{2019}; id; \u{2019}", "a\u{301}"] {
            for shell in SHELLS {
                for path in [format!("/srv/{name}"), format!("C:/{name}")] {
                    let Ok(line) = to(shell, &path) else { continue };
                    let windows = path.starts_with('C')
                        && matches!(shell, Shell::PowerShell | Shell::CommandPrompt | Shell::Other);
                    assert!(!line.chars().any(char::is_control), "{shell:?} {line}");
                    assert_eq!(line.is_ascii(), !windows, "{shell:?} {line}");
                }
            }
        }
    }

    #[test]
    fn a_line_is_typed_as_a_paste_where_that_is_asked_for_and_runs_only_with_its_enter() {
        assert_eq!(bytes("cd '/x'", false, true), b"cd '/x'\r");
        assert_eq!(bytes("cd '/x'", false, false), b"cd '/x'");
        assert_eq!(bytes("cd '/x'", true, true), b"\x1b[200~cd '/x'\x1b[201~\r");
    }

    fn area(before: &str) -> InputArea {
        InputArea { before: before.into(), after_blank: true, below_blank: true, ..InputArea::default() }
    }
    /// The same, `prompt` being what the shell marked as its prompt.
    fn marked(prompt: &str, typed: &str) -> InputArea {
        InputArea { input_at: Some(prompt.chars().count()), ..area(&format!("{prompt}{typed}")) }
    }
    /// At rest, in a shell that has its terminal to itself.
    fn seen(shell: Shell, area: &InputArea) -> Seen<'_> {
        Seen {
            probe: Probe { shell, alone: Some(true) },
            area: Some(area),
            secret: false,
            setting_up: false,
            running: false,
            typed: false,
            resting: true,
        }
    }

    #[test]
    fn it_runs_only_at_an_empty_prompt_of_a_shell_that_has_its_terminal_to_itself() {
        for (shell, prompt) in [
            (Shell::Posix, "ana@web:~$ "),
            (Shell::Posix, "[root@web log]# "),
            (Shell::Posix, "web% "),
            (Shell::Fish, "ana@web ~> "),
            (Shell::PowerShell, r"PS C:\Users\ana> "),
            (Shell::PowerShell, "~\u{276f} "),
            (Shell::CommandPrompt, r"C:\Users\ana>"),
            (Shell::CommandPrompt, r"D:\>"),
            (Shell::Other, "web> "),
        ] {
            let a = area(prompt);
            let s = seen(shell, &a);
            assert_eq!(ready(&s), Ok(()), "{prompt}");
            // Without the system's word it may be anything that shows the same: typed for the person, never run.
            let unknown = Seen { probe: Probe { shell, alone: None }, ..s };
            assert_eq!(ready(&unknown), Err(Wait::Unsure { looks: true }), "{prompt}");
            assert_eq!(may_type(&unknown), Ok(()), "{prompt}");
            let busy = Seen { probe: Probe { shell, alone: Some(false) }, ..s };
            assert_eq!((ready(&busy), may_type(&busy)), (Err(Wait::Busy), Err(Wait::Busy)), "{prompt}");
        }
        // Nor is it run in a program that isn't known to be a shell.
        for prompt in ["$ ", ">>> ", "mysql> "] {
            let a = area(prompt);
            assert_eq!(ready(&seen(Shell::Unknown, &a)), Err(Wait::Unsure { looks: true }), "{prompt}");
        }
    }

    #[test]
    fn a_line_that_is_not_an_empty_prompt_is_left_alone() {
        for (shell, before) in [
            // Text a tool put there: the person sent nothing after their last Enter.
            (Shell::Posix, "ana@web:~$ rm -r "),
            (Shell::Posix, "$ echo a > "),
            // The rest of a command is asked for, or a choice.
            (Shell::Posix, "> "),
            (Shell::Posix, "quote> "),
            (Shell::Posix, "for then cmdsubst dquote> "),
            (Shell::Posix, "?# "),
            (Shell::PowerShell, ">> "),
            // A session on another computer.
            (Shell::PowerShell, r"[web]: PS C:\Users\ana> "),
            // The line of a batch file that waits for an answer, or what such a line shows.
            (Shell::CommandPrompt, r"C:\Users\ana>set /p x=Name: "),
            (Shell::CommandPrompt, "Name: "),
            (Shell::CommandPrompt, "More? "),
            (Shell::CommandPrompt, "a>"),
            (Shell::Posix, "Name: "),
            (Shell::Posix, "\u{279c}  ~ "),
            (Shell::Posix, ""),
        ] {
            let a = area(before);
            let s = seen(shell, &a);
            assert_eq!(ready(&s), Err(Wait::Unsure { looks: false }), "{before:?}");
            assert_eq!(may_type(&s), Err(Wait::Unsure { looks: false }), "{before:?}");
        }
        for (shell, before) in [(Shell::Posix, "$ "), (Shell::CommandPrompt, r"C:\>")] {
            // Something is shown after the prompt or under it.
            let a = InputArea { after_blank: false, ..area(before) };
            assert_eq!(ready(&seen(shell, &a)), Err(Wait::Unsure { looks: false }));
            let a = InputArea { below_blank: false, ..area(before) };
            assert_eq!(ready(&seen(shell, &a)), Err(Wait::Unsure { looks: false }));
        }
    }

    #[test]
    fn a_prompt_the_shell_marks_can_look_like_anything() {
        let a = InputArea { after_blank: false, ..marked("\u{279c}  ~ ", "") };
        assert_eq!(ready(&seen(Shell::Posix, &a)), Ok(()));
        // What is typed after it is seen, whoever put it there.
        let a = marked("\u{279c}  ~ ", "git st");
        assert_eq!(ready(&seen(Shell::Posix, &a)), Err(Wait::Typed));
        assert_eq!(may_type(&seen(Shell::Posix, &a)), Err(Wait::Typed));
        // Anything can send the mark: by itself it runs nothing.
        let a = marked("$ ", "");
        let s = seen(Shell::Posix, &a);
        assert_eq!(ready(&Seen { probe: Probe::default(), ..s }), Err(Wait::Unsure { looks: true }));
        assert_eq!(ready(&Seen { probe: Probe { alone: Some(false), ..s.probe }, ..s }), Err(Wait::Busy));
        let a = marked("> ", "");
        assert_eq!(ready(&seen(Shell::Posix, &a)), Err(Wait::Unsure { looks: false }));
    }

    #[test]
    fn it_never_runs_over_a_program_a_question_or_the_person_s_typing() {
        let a = area("ana@web:~$ ");
        let ok = seen(Shell::Posix, &a);
        for (s, why) in [
            (Seen { area: None, ..ok }, Wait::FullScreen),
            (Seen { secret: true, ..ok }, Wait::Secret),
            (Seen { setting_up: true, ..ok }, Wait::Busy),
            // A function of the shell's own that asks something: nothing else runs in front of it.
            (Seen { running: true, ..ok }, Wait::Busy),
            (Seen { typed: true, ..ok }, Wait::Typed),
            (Seen { resting: false, ..ok }, Wait::Busy),
        ] {
            assert_eq!((ready(&s), may_type(&s)), (Err(why), Err(why)));
        }
    }

    #[test]
    fn linux_says_whether_a_shell_has_its_terminal() {
        let idle = "4242 (bash) S 4200 4242 4242 34816 4242 4194560 0 0";
        let busy = "4242 (zsh) S 4200 4242 4242 34816 5000 4194560";
        assert_eq!(Probe::of_stat(idle), Probe { shell: Shell::Posix, alone: Some(true) });
        assert_eq!(Probe::of_stat(busy), Probe { shell: Shell::Posix, alone: Some(false) });
        // A name with spaces and brackets.
        let odd = "7 (my (odd) sh) S 1 7 7 34816 7 0";
        assert_eq!(Probe::of_stat(odd), Probe { shell: Shell::Unknown, alone: Some(true) });
        // One without a terminal.
        assert_eq!(Probe::of_stat("1 (bash) S 1 1 1 0 -1 0").alone, None);
        for nothing in ["", "1 (bash)", "1 (bash) S 1 1", "garbage", "1 (bash) S 1 a b c d"] {
            assert_eq!(Probe::of_stat(nothing), Probe::default(), "{nothing:?}");
        }
        // What a server says of it, beside the question itself and what its start files print.
        let question = "4300 (grep) S 4200 4300 4300 0 -1 4194304 0";
        assert_eq!(Probe::of_server(&format!("Welcome\n{idle}\n{question}\n")), Probe::of_stat(idle));
        assert_eq!(Probe::of_server(&format!("{question}\n{busy}\n")), Probe::of_stat(busy));
        // Two on one connection: which one is the terminal's isn't known.
        assert_eq!(Probe::of_server(&format!("{idle}\n{busy}\n")), Probe::default());
        for nothing in ["", question, "sh: 1: grep: not found\n"] {
            assert_eq!(Probe::of_server(nothing), Probe::default(), "{nothing:?}");
        }
    }

    #[test]
    fn windows_says_what_a_shell_started() {
        let program = |id: u32, parent: u32, name: &str| RunningProgram { id, parent, name: name.into() };
        let probe = |more: &[RunningProgram]| {
            let mut all = vec![program(4, 0, "System"), program(9, 4, "shellglow.exe")];
            all.extend_from_slice(more);
            Probe::of_windows(&all, 20)
        };
        let is = |shell, alone| Probe { shell, alone };
        let cmd = program(20, 9, "cmd.exe");
        assert_eq!(probe(std::slice::from_ref(&cmd)), is(Shell::CommandPrompt, Some(true)));
        // Something it started runs, in its terminal or in a window of its own: which one, Windows doesn't say.
        assert_eq!(probe(&[cmd.clone(), program(21, 20, "ping.exe")]), is(Shell::CommandPrompt, None));
        assert_eq!(probe(&[cmd, program(21, 9, "ping.exe")]), is(Shell::CommandPrompt, Some(true)));
        // Git's `bash.exe` starts the real one, and waits for it.
        let bash = [program(20, 9, "bash.exe"), program(21, 20, "bash.exe")];
        assert_eq!(probe(&bash), is(Shell::GitBash, Some(true)));
        let sleep = [bash[0].clone(), bash[1].clone(), program(22, 21, "sleep.exe")];
        assert_eq!(probe(&sleep), is(Shell::GitBash, None));
        let two = [bash[0].clone(), bash[1].clone(), program(22, 20, "bash.exe")];
        assert_eq!(probe(&two), is(Shell::GitBash, None));
        // It has ended.
        assert_eq!(probe(&[program(21, 20, "ping.exe")]), Probe::default());
    }
}
