// SPDX-License-Identifier: GPL-3.0-only
//! Moving a shell that already runs to another folder, for the person, by typing `cd` into it: the line each kind
//! of shell is given, and whether the shell can be seen to wait for a command. Pure functions.
//!
//! A folder's name is somebody else's text, and a shell reads what is typed as a command. So a name only ever goes in
//! written so that the shell reads it as plain text, and one that can't be isn't typed at all. A line runs only when
//! the system says that the shell alone reads what is typed, and the terminal shows what looks like its empty prompt.
//! What it shows is never enough by itself: anything can show a prompt there. Nothing tells a question from a prompt
//! that looks the same where the shell itself asks it with the line editor for its commands, nor the further line of a
//! command where the person has such a prompt for it (ADR 0065).

use super::ssh::Output;
use crate::assist::screen::{QUIET, prompt_end};
use crate::terminal::{InputArea, ShellMark, paste};
use crate::transfer::local::told_folder;
use shellglow_osbind::{TerminalProgram, stat_line};
use std::time::Duration;

/// A kind of shell, which is told to change folder in its own way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// sh, Dash, mksh and the like.
    Posix,
    /// Bash and Zsh: the same, but as long as nobody gives them another prompt, theirs says more than `$`.
    Bash,
    /// The same, but whatever it asks (`read`) is asked by the line editor that reads its commands.
    Ksh,
    Fish,
    /// csh and tcsh.
    Csh,
    Nushell,
    Elvish,
    /// Windows PowerShell and PowerShell 7, on any system.
    PowerShell,
    /// Windows' Command Prompt.
    CommandPrompt,
    /// Git Bash, and the other shells of MSYS2 and Cygwin on Windows, which read Windows' own paths.
    GitBash,
    /// Not known, or not known to be a shell: what all the usual shells read alike will do or, where there is no such
    /// line, what sh and its kin read. It is never run.
    #[default]
    Unknown,
}

impl Kind {
    /// By its program's file as the system has it: the whole path on Windows, elsewhere the name alone (`zsh`).
    fn of(file: &str, windows: bool) -> Self {
        const SH: [&str; 7] = ["sh", "bash", "zsh", "dash", "mksh", "ash", "yash"];
        let file = file.to_lowercase();
        let (folder, name) = if windows { file.rsplit_once('\\').unwrap_or_default() } else { ("", &*file) };
        match name.strip_suffix(".exe").unwrap_or(name) {
            "pwsh" | "powershell" => Self::PowerShell,
            "nu" => Self::Nushell,
            "elvish" => Self::Elvish,
            "cmd" if windows => Self::CommandPrompt,
            // As on Unix they are in a `bin`. The `bash.exe` that comes with Windows isn't: it opens WSL, which has
            // paths of its own.
            sh if windows && SH.contains(&sh) && folder.ends_with(r"\bin") => Self::GitBash,
            "bash" | "zsh" if !windows => Self::Bash,
            sh if !windows && SH.contains(&sh) => Self::Posix,
            "ksh" | "ksh93" if !windows => Self::Ksh,
            "fish" if !windows => Self::Fish,
            "csh" | "tcsh" if !windows => Self::Csh,
            _ => Self::Unknown,
        }
    }
}

/// Why nothing can be typed for a folder in a terminal, whatever its shell does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It isn't a folder, or a link to one.
    NotFolder,
    /// It isn't one of the files of the computer the shell runs on, by a full path there. Nor is a network path
    /// (`//server/share`): a shell that went there would sign in to that computer.
    Elsewhere,
    /// It is on a Windows server, whose shell may be Command Prompt or PowerShell: they need different lines.
    WindowsServer,
    /// Its name has characters that this shell, or any other while a macro is recorded, would read otherwise than as
    /// part of a name, or that can't be typed. Or the line would be longer than this shell may read.
    Characters,
    /// An AI program holds the terminal.
    Held,
    /// It only shows: nothing can be typed there.
    ReadOnly,
    /// Nothing is connected to type into.
    NotConnected,
}

/// A folder a shell can be told to go to: a full path of the computer it runs on, with nothing in it that ends the
/// line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination(String);

impl Destination {
    /// The folder at `path`, as the file pane writes it: of this computer (`here`), or of a server. Nothing is looked
    /// at.
    pub fn new(path: &str, here: bool) -> Result<Self, Refused> {
        if path.chars().any(|c| c.is_control() || paste::is_line_end(c)) {
            return Err(Refused::Characters);
        }
        if !here && on_drive(path.trim_start_matches('/')) {
            return Err(Refused::WindowsServer);
        }
        let on_server = |path: &str| path.starts_with('/') && !path.starts_with("//");
        let path = if here { told_folder(path) } else { on_server(path).then(|| path.to_string()) };
        path.map(Self).ok_or(Refused::Elsewhere)
    }
}

/// Whether a path starts at a drive of Windows: `C:/Users`, `C:\Users` or `C:` alone.
fn on_drive(path: &str) -> bool {
    match path.as_bytes() {
        [letter, b':', rest @ ..] => letter.is_ascii_alphabetic() && matches!(rest, [] | [b'/' | b'\\', ..]),
        _ => false,
    }
}

/// Who reads a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reader {
    /// The shell it is typed into, and no other.
    Shell,
    /// That shell, or something that was started in it.
    Unsure,
    /// Any shell the person takes it to later: it is offered to them, or a macro keeps it. The command is still the
    /// first shell's, and another may not know it.
    Later,
}

/// The line that takes `shell` to a folder, without its Enter. Unless that shell alone reads it, the name is written so
/// that no shell reads more than a name in it.
///
/// A terminal of Windows hands a shell the characters that were typed. Elsewhere a shell gets their bytes, and which
/// characters they are, or whether they are keys of its line editor's, depends on the locale it was started with. So a
/// name with others than ASCII's is typed there with their numbers. Nor is it typed as it is where a shell of Windows
/// may have started one of those (`wsl`, `ssh`). Windows' own shells know no such numbers that others read too: what is
/// offered there, or kept in a macro, has the characters themselves.
fn line(shell: Kind, reader: Reader, to: &Destination) -> Result<String, Refused> {
    let (path, windows) = (to.0.as_str(), on_drive(&to.0));
    let sure = reader == Reader::Shell;
    // As Windows writes it, for its own shells alone: to others `\"`, as after a drive, is a quote within the name.
    let own = if windows && sure { path.replace('/', "\\") } else { path.to_string() };
    let plain = path.is_ascii() || (windows && shell != Kind::GitBash && reader != Reader::Unsure);
    let quoted = || if plain { quoted_for_all(path) } else { None };
    // With vi's keys any shell may take the first letters for commands, and nothing shows that. What is left of the
    // line then ends in an open quote, and waits: unless a `#` before it starts a comment.
    let signs = if sure { SIGNS } else { "#" };
    let has_sign = path.contains(|c| signs.contains(c));
    let name = match shell {
        // Off Windows too it takes a backslash for a `/`, `::` for the end of the name of what holds the folder, and
        // `*` and `?` for any letters, even with `-LiteralPath`.
        Kind::PowerShell if !windows && (path.contains(['\\', '*', '?']) || path.contains("::")) => None,
        Kind::PowerShell if sure => {
            Some(if plain { powershell_quoted(&own) } else { by_numbers(shell, reader, path) })
        }
        // Its own numbers are a command to others. It reads sh's too, but with a program that Windows doesn't have.
        Kind::PowerShell => quoted().or_else(|| (!windows).then(|| by_numbers(Kind::Unknown, reader, path))),
        // Inside double quotes it still reads a variable and, where it is turned on, !…!. Others read more there, and a
        // `#` is for those whose keys are vi's (see below).
        Kind::CommandPrompt => {
            let read =
                |c| matches!(c, '!' | '"') || !sure && matches!(c, '#' | '$' | '`' | '\u{201c}'..='\u{201e}');
            (plain && !has_variable(path) && !path.contains(read)).then(|| format!("\"{own}\""))
        }
        Kind::Posix | Kind::Bash | Kind::Ksh | Kind::GitBash | Kind::Fish if sure => {
            // With vi's keys the line editor may wait for commands of its own. Among those a `/` starts a search, which
            // takes the rest up to Enter: so the quotes come after it. They are always there, as a search for a plain
            // name would bring back an older command. What comes before can start text instead, as `cd` does in Ksh, or
            // a drive's letter: the rest is then read as a path, and ends in a `/`, as only a folder's can.
            // Such quotes are for this shell alone, as Nushell reads them otherwise.
            let (start, rest) = path.split_at(path.find('/').map_or(0, |slash| slash + 1));
            let folder = format!("{rest}/");
            let name = match shell {
                _ if rest.is_empty() => String::new(),
                // A blank stands outside of the quotes, so the name is one word in an open one too: after `msg='` the
                // second would be a command.
                _ if plain && !has_sign => format!("'{}'", folder.replace(' ', r"'\ '")),
                Kind::Fish => fish_quoted(&folder),
                _ => by_numbers(shell, reader, &folder),
            };
            Some(format!("{start}{name}"))
        }
        // It takes these for folders further up in any quotes, and by their numbers too.
        Kind::Nushell if path.split('/').any(many_dots) => None,
        // There too a word would end at the blank in an open quote, and only its number keeps it from that.
        Kind::Nushell if sure && path.contains(' ') => Some(by_numbers(shell, reader, path)),
        _ => quoted().filter(|_| !has_sign).or_else(|| Some(by_numbers(shell, reader, path))),
    };
    let command = match shell {
        Kind::PowerShell => "Set-Location -LiteralPath",
        // Without the space before it, it could be a macro of the person's (`doskey`) that adds the `/d` itself.
        Kind::CommandPrompt => " cd /d",
        _ => "cd",
    };
    let line = format!("{command} {}", name.ok_or(Refused::Characters)?);
    // What is left of a longer line than a line editor keeps ends in an open quote.
    match shell {
        // As many as BusyBox's keeps.
        Kind::Posix if line.len() > 1022 => Err(Refused::Characters),
        // Ksh's keeps 1021 with vi's keys, and up to 254 of them are the prompt's.
        Kind::Ksh if line.len() > 767 => Err(Refused::Characters),
        _ => Ok(line),
    }
}

/// What does more outside of quotes than make words, in one shell or another. In a line that runs by itself it goes by
/// its number, though quotes hold it too: should the line come into a command that goes on, its own first quote can end
/// one that is still open. PowerShell has a way of its own ([`powershell_quoted`]).
const SIGNS: &str = r#"'"`$\;&|<>(){}!#"#;

/// Whether Command Prompt would read a variable in it, in any quotes: `%…%`. One `%` alone is text.
fn has_variable(path: &str) -> bool {
    path.matches('%').count() > 1
}

/// Whether a part of a path is dots alone, and more than `..` has.
fn many_dots(part: &str) -> bool {
    part.len() > 2 && part.bytes().all(|b| b == b'.')
}

/// With every character but the plainest by its number, as this shell writes one. A `-` isn't plain, as what starts
/// with it is an option, nor is a blank, as in an open quote a word ends there.
///
/// `$'…'` stays text where a quote that is still open goes to a shell again, as that of `ssh web "` does. But not all
/// of sh's kin know it, and all have `printf`.
///
/// One that isn't known is most likely of sh's kin. Any other, Fish before 3.4 too, makes an error of that or goes
/// elsewhere; none runs what is in the name.
fn by_numbers(shell: Kind, reader: Reader, path: &str) -> String {
    let (open, close) = match shell {
        Kind::PowerShell | Kind::Nushell | Kind::Elvish => ("\"", "\""),
        Kind::Csh => ("\"`printf '", "'`\""),
        Kind::Bash | Kind::Ksh | Kind::GitBash if reader == Reader::Shell => ("$'", "'"),
        _ => ("\"$(printf '", "')\""),
    };
    let mut out = String::from(open);
    for c in path.chars() {
        let number = u32::from(c);
        match shell {
            _ if c.is_ascii_alphanumeric() || "/:._".contains(c) => out.push(c),
            Kind::PowerShell => out.push_str(&format!("`u{{{number:x}}}")),
            Kind::Nushell => out.push_str(&format!("\\u{{{number:x}}}")),
            Kind::Elvish => out.push_str(&format!("\\U{number:08x}")),
            _ => c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| out.push_str(&format!("\\{b:03o}"))),
        }
    }
    out.push_str(close);
    out
}

/// In single quotes, with what goes by its number outside of them, byte by byte. So does a blank, as in an open quote a
/// word ends there.
fn fish_quoted(path: &str) -> String {
    let mut out = String::from("'");
    for c in path.chars() {
        if c.is_ascii() && c != ' ' && !SIGNS.contains(c) {
            out.push(c);
            continue;
        }
        out.push('\'');
        for b in c.encode_utf8(&mut [0; 4]).bytes() {
            out.push_str(&format!("\\X{b:02x}"));
        }
        out.push('\'');
    }
    out.push('\'');
    out
}

/// In single quotes, if the name has none and nothing that does more outside of quotes than make words (see [`SIGNS`]).
/// Or else in double ones, with a `` ` `` before that, which PowerShell reads alike in and outside of them. It takes
/// several characters for each kind of quote.
///
/// A `|` goes by its number, as after `--%` it ends what is only text there, whatever stands before it. So do double
/// quotes: PowerShell itself would read a doubled one as part of the name, but it never asks for pastes to be marked.
/// Its line editor gets the line key by key, and many have it add the second quote of a pair by itself.
fn powershell_quoted(path: &str) -> String {
    let signs = "`$;&|<>(){}#";
    if !path.contains(|c| matches!(c, '\'' | '\u{2018}'..='\u{201b}') || signs.contains(c)) {
        return format!("'{path}'");
    }
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            // PowerShell 5 has no `` `u{…} ``.
            '|' | '"' | '\u{201c}'..='\u{201e}' => out.push_str(&format!("$([char]{})", u32::from(c))),
            _ if signs.contains(c) => out.extend(['`', c]),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// In quotes that all the usual shells read as plain text for this name (sh and its kin, Fish, csh and tcsh,
/// PowerShell, Nushell, Elvish and Command Prompt), if there are any.
fn quoted_for_all(path: &str) -> Option<String> {
    // Read in any quotes by one or the other: an escape, `!` by csh, PowerShell's own quotes, a variable by Command
    // Prompt, and a folder of dots by Nushell, for which `...` is two up.
    let read = |c| matches!(c, '\\' | '!' | '\u{2018}'..='\u{201e}');
    if path.contains(read) || has_variable(path) || path.split('/').any(many_dots) {
        return None;
    }
    // To Command Prompt single quotes are none, and these mean something outside of quotes.
    if !path.contains(['\'', '"', '&', '|', '<', '>', '^']) {
        return Some(format!("'{path}'"));
    }
    // Double quotes hold everything but their own end, and what starts a variable or a command.
    (!path.contains(['"', '$', '`'])).then(|| format!("\"{path}\""))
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
    /// Nothing was typed now. `line`: what the person can type themselves, unless the name can't be written for
    /// whatever may read it.
    Waits { why: Wait, line: Option<String> },
    /// It can't be done for this folder in this terminal.
    Refused(Refused),
}

/// Why nothing was typed now.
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
    /// Nothing shows that the shell waits for a command. `looks`: its line looks like an empty prompt, and the command
    /// can be typed there for the person to look at.
    Unsure { looks: bool },
}

/// What the system says of the shell of a terminal, nothing being typed to find out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Probe {
    pub shell: Kind,
    /// Whether it alone reads what is typed. None when that isn't known.
    pub alone: Option<bool>,
    /// Whether the terminal is set as a line editor needs it: it hands on each key, and shows none itself. A question
    /// for a whole line needs neither. One for a single key may need both, but, except in mksh, leaves what the keys
    /// mean as it was, which no line editor does. None when that isn't known.
    pub edits: Option<bool>,
}

/// What a server is asked for [`Probe::of_server`]. For each terminal of the connection the question comes over: the
/// line `/proc` has of its shell, whether the terminal is set as a line editor needs it (`edits`, or `asks`), and the
/// lines of the programs it listens to, except those that have ended (`Z`). Before each line `grep` puts the file it is
/// from. Nothing where the programs of other accounts are hidden, as one of them could be. For `sh`, whichever shell
/// the account has, and without the account's language, in which `grep` leaves out a name that isn't text. A name can
/// hold anything, a line break too, so `sh` itself takes only numbers from a line.
pub(crate) const ASK_SERVER: &str = "exec sh -c 'exec 2>/dev/null; export LC_ALL=C; [ -r /proc/1/stat ] || exit; \
    n=\"[0-9][0-9]*\"; grep \") [A-Za-z] $PPID $n $n [1-9][0-9]* $n [-0-9 ]*$\" /proc/[0-9]*/stat | \
    while read -r own; do set -- ${own##*\\) }; printf \"%s\\n\" \"$own\"; \
    t=$(stty -a </dev/pts/$(($5 % 256 + $5 / 1048576 * 256))); case $t in *-icanon*-echo\\ *) \
    case $t in *-icrnl*|*\\ inlcr*|*-isig*|*-iexten*) echo edits;; *) echo asks;; esac;; *icanon*) echo asks;; esac; \
    grep \") [A-Ya-z] [0-9]* $6 [^)]*$\" /proc/[0-9]*/stat; done'";

impl Probe {
    /// From the programs that read what is typed in a terminal, `own` being the one it was opened with.
    pub fn of(own: u32, reading: &[TerminalProgram], windows: bool) -> Self {
        let shell = |p: &TerminalProgram| Kind::of(&p.file, windows);
        let is_shell = |p: &TerminalProgram| shell(p) != Kind::Unknown;
        // These can give the shell they start a terminal of its own, and only pass on what is typed.
        let passes_on = |p: &TerminalProgram| ["sudo", "su", "script"].contains(&&*p.file);
        let (own, others): (Vec<_>, Vec<_>) = reading.iter().partition(|p| p.id == own);
        let (shell, alone) = match (own.as_slice(), others.as_slice()) {
            ([only], []) if is_shell(only) => (shell(only), Some(true)),
            ([launcher], [real]) if is_shell(real) && launches(launcher, real) => (shell(real), Some(true)),
            ([own, ..], _) => (shell(own), None),
            ([], []) => (Kind::Unknown, None),
            // A shell that was started in it may wait for a command, or run a script that asks something.
            ([], [only]) if is_shell(only) || passes_on(only) => (shell(only), None),
            ([], _) => (Kind::Unknown, Some(false)),
        };
        Self { shell, alone, edits: None }
    }

    /// From what a server said to [`ASK_SERVER`].
    pub fn of_server(said: &Output) -> Self {
        // Only the whole answer counts: what is missing may be the one that matters.
        if said.truncated || said.code.is_none() {
            return Self::default();
        }
        let answer = String::from_utf8_lossy(&said.stdout);
        // A name can hold anything, a line break too, and what comes after that is a line here. But no program chooses
        // the file it is in.
        let program = |line: &str| {
            let (file, stat) = line.split_once(':')?;
            let (program, ..) = stat_line(stat)?;
            (file == format!("/proc/{}/stat", program.id)).then_some(program)
        };
        let mut lines = answer.lines();
        // What the account's start files print comes first.
        let Some(own) = lines.find_map(program) else { return Self::default() };
        let (mut reading, mut edits) = (Vec::new(), None);
        for line in lines {
            match (line, program(line)) {
                ("edits", _) => edits = Some(true),
                ("asks", _) => edits = Some(false),
                (_, Some(p)) if p.parent != own.parent || p.id == own.id => reading.push(p),
                // Another terminal of the connection: which one was meant isn't known. Or a name with a line break.
                _ => return Self::default(),
            }
        }
        Self { edits, ..Self::of(own.id, &reading, false) }
    }
}

/// Whether this is the `bash.exe` in Git's `bin`, which only starts the real one, in `usr\bin`, and waits for it.
fn launches(launcher: &TerminalProgram, real: &TerminalProgram) -> bool {
    let file = launcher.file.to_lowercase();
    let starts = file.rsplit_once(r"\bin\").map(|(git, name)| format!(r"{git}\usr\bin\{name}"));
    real.parent == launcher.id && starts == Some(real.file.to_lowercase())
}

/// What is known of a terminal at the moment of typing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen<'a> {
    pub probe: Probe,
    /// The line being typed at; None for a full-screen program.
    pub area: Option<&'a InputArea>,
    /// Where the shell said it is, by its marks (OSC 133).
    pub mark: &'a ShellMark,
    /// By the same marks a command runs, one of the shell's own too, which the system knows nothing of. It may have
    /// marked a prompt since.
    pub in_command: bool,
    /// It asks for a password.
    pub secret: bool,
    /// The host is still typing what it types when it connects.
    pub setting_up: bool,
    /// Something was typed on the line since it was last sent or cleared, whatever is shown there.
    pub typed: bool,
    /// How long nothing was shown. None while nothing was since Enter was last sent, while what came is held back, and
    /// once anything was since the system was asked for `probe`.
    pub quiet: Option<Duration>,
    /// Pastes are asked to be marked, by the shell or by what ran in it before ([`Seen::shell_marks_pastes`]).
    pub marks_pastes: bool,
    /// A macro is being recorded, which can be played in any shell.
    pub recorded: bool,
}

impl Seen<'_> {
    /// Whether it is the shell that asks for pastes to be marked, as a line editor does while it waits for a command.
    /// Of the kinds named here none does, but for a Bash that runs as `sh`. The others take the marks for keys, where a
    /// program has asked for them that was cut off, as `ssh` can be. So do older versions of Bash and Zsh, and nothing
    /// tells them from those that ask: the line comes to nothing there then. Without marks, letters that the person has
    /// bound (`jk` for Escape) would be keys in a folder's name too, in every version.
    fn shell_marks_pastes(&self) -> bool {
        use Kind::{CommandPrompt, Csh, Ksh, Posix, PowerShell};
        self.marks_pastes && !matches!(self.probe.shell, Posix | Ksh | Csh | PowerShell | CommandPrompt)
    }
}

/// Nothing is typed now, for this reason: with the line for the person to type themselves, if there is one.
pub(crate) fn waits(to: &Destination, shell: Kind, why: Wait) -> Outcome {
    Outcome::Waits { why, line: line(shell, Reader::Later, to).ok() }
}

/// What to type now to take the shell to a folder, and what a macro that is being recorded keeps of it, or what came
/// of it instead.
pub(crate) fn to_type(to: &Destination, how: How, seen: &Seen) -> Result<(Vec<u8>, String), Outcome> {
    let alone = seen.probe.alone == Some(true);
    let line = |reader| line(seen.probe.shell, if alone { reader } else { Reader::Unsure }, to);
    let lines = match how {
        _ if !seen.recorded => line(Reader::Shell).map(|typed| (typed, String::new())),
        How::Run => line(Reader::Shell).and_then(|typed| Ok((typed, line(Reader::Later)?))),
        // The person may change it before they send it, and those keys are kept too: so it is typed as it is kept.
        How::Type => line(Reader::Later).map(|kept| (kept.clone(), kept)),
    };
    let may = match how {
        How::Run => ready(seen),
        How::Type => may_type(seen),
    };
    if let Err(why) = may {
        // What can be copied isn't always what can be typed, nor the other way round.
        let why = match why {
            Wait::Unsure { looks } => Wait::Unsure { looks: looks && lines.is_ok() },
            why => why,
        };
        return Err(waits(to, seen.probe.shell, why));
    }
    let (typed, mut kept) = lines.map_err(Outcome::Refused)?;
    // As a paste where the shell asks for that: no line editor then helps with its quotes or completes a word.
    let mut typed = paste::encode(&typed, seen.shell_marks_pastes());
    if seen.probe.shell == Kind::GitBash {
        // What Git Bash runs on may drop the first key that comes after the window got another size: so it is a blank.
        typed.insert(0, b' ');
        kept.insert(0, ' ');
    }
    if how == How::Run {
        typed.push(b'\r');
        kept.push('\r');
    }
    Ok((typed, kept))
}

/// Whether a line may be typed and run now: only at an empty prompt of a shell that alone reads what is typed.
fn ready(s: &Seen) -> Result<(), Wait> {
    let area = s.area.ok_or(Wait::FullScreen)?;
    if s.secret {
        return Err(Wait::Secret);
    }
    if s.setting_up || s.probe.alone == Some(false) {
        return Err(Wait::Busy);
    }
    // Nushell before 0.111 marks the end of its prompt before the sign it ends with.
    let sign = |typed: &str| s.probe.shell == Kind::Nushell && matches!(typed, "> " | ": ");
    let on_it =
        |(_, typed): (&str, &str)| !(typed.trim().is_empty() || sign(typed)) || !area.ends_at_cursor();
    // What is shown has settled, and is what the system was asked about.
    let resting = s.quiet.is_some_and(|quiet| quiet > QUIET);
    if s.typed || (resting && at_mark(area).is_some_and(on_it)) {
        return Err(Wait::Typed);
    }
    // Fish marks what its own `read` shows as a prompt too, but only Fish is known to mark the end of every command.
    let running = *s.mark == ShellMark::Running || (s.in_command && s.probe.shell == Kind::Fish);
    match empty_prompt(s, area).filter(|_| resting) {
        Some(true) if s.probe.alone == Some(true) && !running => Ok(()),
        Some(_) => Err(Wait::Unsure { looks: true }),
        None if running || !resting => Err(Wait::Busy),
        None => Err(Wait::Unsure { looks: false }),
    }
}

/// Whether a line may be typed without its Enter, for the person to look at and send: anything [`ready`] allows,
/// and a line that looks like an empty prompt though nothing else shows that it is one.
fn may_type(s: &Seen) -> Result<(), Wait> {
    match ready(s) {
        Err(Wait::Unsure { looks: true }) => Ok(()),
        other => other,
    }
}

/// What the shell marked as its prompt, and what comes after it on the line. Nothing may be shown where it is marked:
/// that says nothing, as every line starts so.
fn at_mark(area: &InputArea) -> Option<(&str, &str)> {
    let (prompt, typed) = area.at_mark()?;
    // A row that the shell filled before its prompt is no part of it.
    let prompt = prompt.get(area.filled..).unwrap_or(prompt);
    (!prompt.trim().is_empty()).then_some((prompt, typed))
}

/// Whether the line is a prompt, nothing having been typed there: None when it isn't, and if so whether it counts as
/// the shell's. A question that a command of the shell's own asks (`read -p 'Name> '`), which the system knows nothing
/// of, doesn't, unless the terminal is set for it as for a command (`read -e`) and it looks the same.
fn empty_prompt(s: &Seen, area: &InputArea) -> Option<bool> {
    // The line after a backslash may be the rest of a command, however its prompt is marked. In these a command doesn't
    // go on there, or shows no prompt for that.
    let reads_on = area.after_backslash
        && !matches!(
            s.probe.shell,
            Kind::Fish | Kind::Nushell | Kind::Elvish | Kind::PowerShell | Kind::CommandPrompt
        );
    // So may the last row of a prompt of several rows, if the others aren't above it.
    let last_row = match area.before.chars().next() {
        Some(corner @ ('└' | '┗' | '╚' | '╰')) => area.above.starts_with(corner),
        // The others can begin with this one too.
        Some('|') => area.above.starts_with(area.before.trim_end()),
        _ => false,
    };
    // Fish clears what it showed under its prompt and goes back up there. A further line of its own begins with blanks.
    let by_marks = area.goes_on && s.probe.shell != Kind::Fish;
    if reads_on || last_row || by_marks {
        return None;
    }
    if let Some((prompt, _)) = at_mark(area) {
        // Anything can send the mark, but not have a line editor wait. What is shown below may be more of the line.
        let sure = s.probe.edits != Some(false) && area.below_blank && !of_another(s.probe.shell, prompt);
        // Marked late, it may have a command behind it that the shell put there itself.
        let ends = !area.marked_late || prompt_end(prompt, false) == Some(prompt.len());
        return (ends && !goes_on(s.probe.shell, prompt)).then_some(sure);
    }
    // The shell marks where typing starts, and that isn't here: this may be the rest of a command.
    let marked = matches!(s.mark, ShellMark::Input { prompt } if !prompt.trim().is_empty());
    if !area.ends_at_cursor() || !area.below_blank || marked {
        return None;
    }
    // Nothing was typed, so a row that ends in blanks is one that the shell filled, before its prompt.
    let before = area.before.get(area.filled..).unwrap_or_default();
    if own_prompt(s.probe.shell, before) {
        return Some(true);
    }
    let (prompt, rest) = before.split_at_checked(prompt_end(before, false)?)?;
    if !rest.trim().is_empty() || goes_on(s.probe.shell, prompt) {
        return None;
    }
    Some(match s.probe.shell {
        // The terminal is set the same while they ask a question of their own.
        Kind::PowerShell | Kind::CommandPrompt | Kind::Ksh | Kind::Nushell => false,
        // And while Fish does. From version 4 on it marks where a prompt starts, saying that it takes clicks there, and
        // when a command runs. An older one marks only what a person has it mark, often no more than the start.
        Kind::Fish if *s.mark != ShellMark::Prompt { clicks: true } => false,
        // Not while others do, but for a few (`read -e` in Bash and yash, `vared`, `select` and `correct` in Zsh,
        // `read -n` in mksh after `stty -echo`). Without a word of the system's, only a line editor asks for pastes to
        // be marked.
        _ => s.probe.edits.unwrap_or(s.shell_marks_pastes()),
    })
}

/// Whether PowerShell says that what is typed goes to another computer or program, whose prompt it shows after its
/// name: `[web]: PS C:\>` once `Enter-PSSession` went there, for one. To the system it reads that alone all the same.
fn of_another(shell: Kind, prompt: &str) -> bool {
    shell == Kind::PowerShell && prompt.starts_with('[') && prompt.contains("]: ")
}

/// What follows the names of the environments that are on, as Python's: each stands in brackets before the prompt.
fn after_environments(mut line: &str) -> Option<&str> {
    while line.starts_with('(') {
        line = line.split_once(") ")?.1;
    }
    Some(line)
}

/// Whether the line is, to the letter, the prompt that a shell shows as long as nobody gives it another.
fn own_prompt(shell: Kind, line: &str) -> bool {
    let line = match shell {
        // With vi's keys it says first that they type text now.
        Kind::Fish => line.strip_prefix("[I] ").unwrap_or(line),
        _ => line,
    };
    let prompt = after_environments(line).unwrap_or_default();
    let folder = match shell {
        Kind::Posix | Kind::Ksh | Kind::GitBash => return matches!(line, "$ " | "# "),
        Kind::Csh => return matches!(line, "> " | "% " | "# "),
        // Theirs say more than a sign.
        Kind::Bash | Kind::Elvish | Kind::Unknown => return false,
        Kind::CommandPrompt => prompt.strip_suffix('>').filter(|folder| on_drive(folder)),
        Kind::PowerShell => prompt.strip_prefix("PS ").and_then(|l| l.strip_suffix("> ")),
        // `ana@web ~/src> `, and with a `#` for root.
        Kind::Fish => {
            let (who, rest) = prompt.split_once(' ').unwrap_or_default();
            let folder = rest.strip_suffix("> ").or_else(|| rest.strip_suffix("# "));
            folder.filter(|folder| who.contains('@') && folder.starts_with(['~', '/']))
        }
        Kind::Nushell => {
            prompt.strip_suffix("> ").filter(|folder| folder.starts_with(['~', '/']) || on_drive(folder))
        }
    };
    // What stands after a prompt may end as one does.
    folder.is_some_and(|folder| !folder.is_empty() && !folder.contains('>'))
}

/// What Zsh says is still open in a command that goes on over more lines.
const ZSH_OPEN: &str = "always array bquote brace braceparam case cmdand cmdor cmdsubst cond cursh dquote elif \
    elif-then else errpipe for foreach function heredoc heredocd if math mathsubst pipe quote repeat select subsh \
    then until while";

/// Whether a prompt asks for the rest of a command: `>` in sh and its kin, `>>` in PowerShell, what is open and `>`
/// in Zsh (`for then>`), or its `?#` for a choice. A theme may put more before that, and people's own are mostly made
/// of the same (`… for ❯`, `->`).
fn goes_on(shell: Kind, prompt: &str) -> bool {
    let prompt = prompt.trim();
    let Some(rest) = prompt.strip_suffix(['>', '❯']) else {
        return prompt.ends_with("?#");
    };
    // What is open comes last, whatever signs are around it, but those of a path make it a folder.
    let sign = |c: char| !c.is_alphanumeric() && !"/~".contains(c);
    let word = rest.trim_end_matches(sign).rsplit(' ').next().unwrap_or_default().trim_start_matches(sign);
    match rest {
        // Alone the second is what many have for a prompt, and the first is the one tcsh comes with.
        "" => prompt == ">" && shell != Kind::Csh,
        // What Bash says of its keys where it is asked to (`show-mode-in-prompt`), or an arrow of another kind.
        "(ins)" | "(cmd)" | "@" | "+" | ":" | "=" => true,
        // Some of Zsh's own themes have blocks there, and one of Oh My Zsh's a line.
        _ => ZSH_OPEN.split(' ').any(|open| open == word) || rest.chars().all(|c| " ….->❯█▓▒░|".contains(c)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shells that are known on each system.
    const UNIX: &[Kind] = &[
        Kind::Posix,
        Kind::Bash,
        Kind::Ksh,
        Kind::Fish,
        Kind::Csh,
        Kind::Nushell,
        Kind::Elvish,
        Kind::PowerShell,
    ];
    const WINDOWS: &[Kind] =
        &[Kind::PowerShell, Kind::CommandPrompt, Kind::GitBash, Kind::Nushell, Kind::Elvish];

    /// A folder on a drive of Windows, or as any other system has it.
    fn folder(path: &str) -> Destination {
        Destination(path.into())
    }
    /// The line for a shell that alone reads it.
    fn to(shell: Kind, path: &str) -> Result<String, Refused> {
        line(shell, Reader::Shell, &folder(path))
    }
    /// The line for one that may have started another.
    fn perhaps(shell: Kind, path: &str) -> Result<String, Refused> {
        line(shell, Reader::Unsure, &folder(path))
    }

    #[test]
    fn shells_are_known_by_their_programs() {
        for (name, shell) in [
            ("bash", Kind::Bash),
            ("zsh", Kind::Bash),
            ("sh", Kind::Posix),
            ("mksh", Kind::Posix),
            ("dash", Kind::Posix),
            ("ash", Kind::Posix),
            ("yash", Kind::Posix),
            ("ksh", Kind::Ksh),
            ("ksh93", Kind::Ksh),
            ("fish", Kind::Fish),
            ("pwsh", Kind::PowerShell),
            ("tcsh", Kind::Csh),
            ("nu", Kind::Nushell),
            ("elvish", Kind::Elvish),
        ] {
            assert_eq!(Kind::of(name, false), shell, "{name}");
        }
        for (file, shell) in [
            (r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", Kind::PowerShell),
            (r"C:\Program Files\PowerShell\7\PWSH.EXE", Kind::PowerShell),
            (r"C:\Windows\System32\cmd.exe", Kind::CommandPrompt),
            (r"C:\Program Files\Git\bin\bash.exe", Kind::GitBash),
            (r"C:\msys64\usr\bin\zsh.exe", Kind::GitBash),
            (r"C:\Tools\nu.exe", Kind::Nushell),
            // It opens WSL.
            (r"C:\Windows\System32\bash.exe", Kind::Unknown),
            (r"C:\Program Files\WindowsApps\WSL_2_x64\bash.exe", Kind::Unknown),
            (r"C:\Windows\System32\wsl.exe", Kind::Unknown),
            ("cmd.exe", Kind::Unknown),
        ] {
            assert_eq!(Kind::of(file, true), shell, "{file}");
        }
        for other in ["xonsh", "python3", "tmux: client", "my bash", "cmd", ""] {
            assert_eq!(Kind::of(other, false), Kind::Unknown, "{other}");
        }
    }

    #[test]
    fn posix_shells_get_the_name_as_one_word() {
        for (folder, line) in [
            ("/var/log", "cd /'var/log/'"),
            ("/", "cd /"),
            ("/srv/my files", r"cd /'srv/my'\ 'files/'"),
            ("/tmp/ *?[x]  a,b~^=%+@- ", r"cd /'tmp/'\ '*?[x]'\ ''\ 'a,b~^=%+@-'\ '/'"),
        ] {
            for shell in [Kind::Posix, Kind::Bash, Kind::Ksh, Kind::Fish] {
                assert_eq!(to(shell, folder), Ok(line.into()), "{shell:?}");
            }
        }
        // Those of Windows read its own paths.
        assert_eq!(to(Kind::GitBash, "C:/my files"), Ok(r"cd C:/'my'\ 'files/'".into()));
        assert_eq!(
            to(Kind::GitBash, "C:/Program Files (x86)"),
            Ok(r"cd C:/$'Program\040Files\040\050x86\051/'".into())
        );
        assert_eq!(to(Kind::GitBash, "E:/"), Ok("cd E:/".into()));
    }

    /// The line may be a further one of a command, where nothing tells: then its own first quote can end one.
    #[test]
    fn a_shell_gets_a_name_that_is_text_in_and_out_of_quotes() {
        for sign in r#"'"`$\;&|<>(){}!#"#.bytes() {
            let folder = format!("/a{} b", char::from(sign));
            let bash = format!("cd /$'a\\{sign:03o}\\040b/'");
            for (shell, line) in [
                (Kind::Posix, format!("cd /\"$(printf 'a\\{sign:03o}\\040b/')\"")),
                (Kind::Bash, bash.clone()),
                (Kind::Ksh, bash.clone()),
                (Kind::GitBash, bash),
                (Kind::Fish, format!("cd /'a'\\X{sign:02x}''\\X20'b/'")),
                (Kind::Csh, format!("cd \"`printf '/a\\{sign:03o}\\040b'`\"")),
                (Kind::Nushell, format!("cd \"/a\\u{{{sign:x}}}\\u{{20}}b\"")),
                (Kind::Elvish, format!("cd \"/a\\U{sign:08x}\\U00000020b\"")),
            ] {
                assert_eq!(to(shell, &folder), Ok(line), "{shell:?}");
            }
        }
        // A blank alone would make words.
        for shell in [Kind::Bash, Kind::Fish] {
            assert_eq!(to(shell, "/a b"), Ok(r"cd /'a'\ 'b/'".into()), "{shell:?}");
        }
        assert_eq!(to(Kind::Nushell, "/a b"), Ok(r#"cd "/a\u{20}b""#.into()));
        assert_eq!(perhaps(Kind::Nushell, "/a b"), Ok("cd '/a b'".into()));
    }

    #[test]
    fn a_name_beyond_ascii_is_written_in_ascii_where_a_shell_reads_bytes() {
        assert_eq!(
            to(Kind::Posix, "/home/ana/Área de trabalho"),
            Ok(r#"cd /"$(printf 'home/ana/\303\201rea\040de\040trabalho/')""#.into())
        );
        for shell in [Kind::Bash, Kind::Ksh] {
            assert_eq!(to(shell, "/é x"), Ok(r"cd /$'\303\251\040x/'".into()));
            // Another that was started in it may not know that form.
            assert_eq!(perhaps(shell, "/é x"), Ok(r#"cd "$(printf '/\303\251\040x')""#.into()));
        }
        // What `printf` or the shell would read otherwise goes by its number too: an option, a pattern, an escape.
        assert_eq!(
            to(Kind::Posix, "/-é/100% 'a' $b !c \\n"),
            Ok(r#"cd /"$(printf '\055\303\251/100\045\040\047a\047\040\044b\040\041c\040\134n/')""#.into())
        );
        assert_eq!(to(Kind::GitBash, "C:/Users/ana/Música"), Ok(r"cd C:/$'Users/ana/M\303\272sica/'".into()));
        assert_eq!(
            to(Kind::Fish, "/é's/日本"),
            Ok(r"cd /''\Xc3\Xa9''\X27's/'\Xe6\X97\Xa5''\Xe6\X9c\Xac'/'".into())
        );
        assert_eq!(
            to(Kind::PowerShell, "/é/😀 \"$a\""),
            Ok("Set-Location -LiteralPath \"/`u{e9}/`u{1f600}`u{20}`u{22}`u{24}a`u{22}\"".into())
        );
        assert_eq!(to(Kind::Csh, "/é's"), Ok(r#"cd "`printf '/\303\251\047s'`""#.into()));
        assert_eq!(to(Kind::Nushell, "/é's"), Ok(r#"cd "/\u{e9}\u{27}s""#.into()));
        assert_eq!(to(Kind::Elvish, "/é's"), Ok(r#"cd "/\U000000e9\U00000027s""#.into()));
        assert_eq!(perhaps(Kind::Unknown, "/é"), Ok(r#"cd "$(printf '/\303\251')""#.into()));
        let printed = r#"Set-Location -LiteralPath "$(printf '/\303\251')""#;
        assert_eq!(perhaps(Kind::PowerShell, "/é"), Ok(printed.into()));
        // The shells of Windows get characters. What they may have started need not.
        assert_eq!(to(Kind::PowerShell, "C:/é"), Ok(r"Set-Location -LiteralPath 'C:\é'".into()));
        assert_eq!(to(Kind::CommandPrompt, "C:/é"), Ok(r#" cd /d "C:\é""#.into()));
        assert_eq!(to(Kind::Nushell, "C:/é"), Ok("cd 'C:/é'".into()));
        assert_eq!(perhaps(Kind::PowerShell, "C:/é"), Err(Refused::Characters));
        assert_eq!(perhaps(Kind::CommandPrompt, "C:/é"), Err(Refused::Characters));
        assert_eq!(perhaps(Kind::Nushell, "C:/é"), Ok(r#"cd "C:/\u{e9}""#.into()));
    }

    #[test]
    fn a_line_that_a_shell_may_cut_off_is_refused() {
        let length = |shell, letter: &str, times| {
            to(shell, &format!("/{}", letter.repeat(times))).map(|line| line.len())
        };
        for (shell, most) in [(Kind::Posix, 1022), (Kind::Ksh, 767)] {
            assert_eq!(length(shell, "a", most - 7), Ok(most));
            assert_eq!(length(shell, "a", most - 6), Err(Refused::Characters), "{shell:?}");
        }
        // By its number a byte takes four.
        assert_eq!(length(Kind::Posix, "é", 125), Ok(1019));
        assert_eq!(length(Kind::Posix, "é", 126), Err(Refused::Characters));
        for shell in UNIX.iter().filter(|shell| !matches!(shell, Kind::Posix | Kind::Ksh)) {
            assert!(length(*shell, "é", 1000).is_ok(), "{shell:?}");
        }
    }

    #[test]
    fn fish_gets_what_it_reads_in_single_quotes_outside_of_them() {
        assert_eq!(to(Kind::Fish, "/tmp/a\\'b c"), Ok(r"cd /'tmp/a'\X5c''\X27'b'\X20'c/'".into()));
        assert_eq!(to(Kind::Fish, "/tmp/x\\"), Ok(r"cd /'tmp/x'\X5c'/'".into()));
    }

    /// A shell with vi's keys may take the first letters for commands, and nothing shows that.
    #[test]
    fn the_name_is_text_also_where_the_first_quote_is_taken_for_a_command() {
        let names = ["log", "my files", "it's", "C# x", "'; id #", "é", "a\\"];
        // There a `/` starts a search, which takes what comes after it, always with its quotes. Where that is taken for
        // text instead, the `/` it ends in makes it the path of a folder.
        for (root, shells) in
            [("/", &[Kind::Posix, Kind::Bash, Kind::Ksh, Kind::Fish] as &[_]), ("C:/", &[Kind::GitBash])]
        {
            for (shell, name) in shells.iter().flat_map(|s| names.map(|name| (*s, name))) {
                let line = to(shell, &format!("{root}{name}")).unwrap();
                let quoted = line.strip_prefix(&format!("cd {root}")).unwrap();
                assert!(quoted.trim_start_matches('$').starts_with(['\'', '"']), "{shell:?} {line}");
                assert!(line.ends_with("/'") || line.ends_with("/')\""), "{shell:?} {line}");
            }
        }
        // Without one, the last quote is left open, as no `#` makes it part of a comment.
        for name in names {
            let path = format!("/{name}");
            assert!(!to(Kind::Fish, &path).unwrap().contains('#'), "{name}");
            for shell in UNIX.iter().filter(|s| **s != Kind::PowerShell) {
                assert!(!perhaps(*shell, &path).unwrap().contains('#'), "{shell:?} {name}");
            }
        }
        // PowerShell's own command starts with letters that end that.
        assert_eq!(perhaps(Kind::PowerShell, "C:/C# x"), Ok("Set-Location -LiteralPath 'C:/C# x'".into()));
    }

    #[test]
    fn powershell_takes_the_path_literally_and_changes_drive() {
        let l = |f: &str| to(Kind::PowerShell, f);
        assert_eq!(l("C:/Users/ana"), Ok(r"Set-Location -LiteralPath 'C:\Users\ana'".into()));
        assert_eq!(l("D:/"), Ok(r"Set-Location -LiteralPath 'D:\'".into()));
        assert_eq!(l("C:/web/@types [x]!,~"), Ok(r"Set-Location -LiteralPath 'C:\web\@types [x]!,~'".into()));
        for no in ["/var/a\\b", "/var/a::b", "/var/a*b", "/var/a?b/c", "/é/a\\b", "/é::b", "/é/*"] {
            assert_eq!(l(no), Err(Refused::Characters), "{no}");
            assert_eq!(perhaps(Kind::PowerShell, no), Err(Refused::Characters), "{no}");
        }
    }

    /// Whatever its line editor makes of a quote that is typed, the name holds none of the kind it is in.
    #[test]
    fn powershell_gets_a_name_in_quotes_that_it_holds_none_of() {
        let l = |f: &str| to(Kind::PowerShell, f);
        let single = ["'", "\u{2018}", "\u{2019}", "\u{201a}", "\u{201b}"];
        let double = ["\"", "\u{201c}", "\u{201d}", "\u{201e}"];
        for q in single {
            let line = format!("Set-Location -LiteralPath \"C:\\x{q}\"");
            assert_eq!(l(&format!("C:/x{q}")), Ok(line));
        }
        for q in double {
            let line = format!("Set-Location -LiteralPath 'C:\\x{q}'");
            assert_eq!(l(&format!("C:/x{q}")), Ok(line));
        }
        // Both kinds: the double ones by their numbers.
        for (one, (other, number)) in
            single.iter().flat_map(|one| double.iter().zip([34, 8220, 8221, 8222]).map(move |o| (one, o)))
        {
            let line = format!("Set-Location -LiteralPath \"C:\\{one}$([char]{number})\"");
            assert_eq!(l(&format!("C:/{one}{other}")), Ok(line));
        }
    }

    /// As for the others, but a `` ` `` does for most of them.
    #[test]
    fn powershell_gets_a_name_that_is_text_in_and_out_of_quotes() {
        let l = |f: &str| to(Kind::PowerShell, f);
        for sign in "`$;&<>(){}#".chars() {
            assert_eq!(l(&format!("/a{sign} b")), Ok(format!("Set-Location -LiteralPath \"/a`{sign} b\"")));
        }
        assert_eq!(l("/a| b"), Ok("Set-Location -LiteralPath \"/a$([char]124) b\"".into()));
        let line = r#"Set-Location -LiteralPath "C:\Program Files `(x86`)""#;
        assert_eq!(l("C:/Program Files (x86)"), Ok(line.into()));
    }

    #[test]
    fn command_prompt_changes_drive_and_refuses_what_it_would_expand() {
        let l = |f: &str| to(Kind::CommandPrompt, f);
        assert_eq!(l("D:/My Files/a&b|c^d(e)$f`"), Ok(r#" cd /d "D:\My Files\a&b|c^d(e)$f`""#.into()));
        assert_eq!(l("C:/"), Ok(r#" cd /d "C:\""#.into()));
        assert_eq!(l("C:/100% x"), Ok(r#" cd /d "C:\100% x""#.into()));
        assert_eq!(l("C:/100%PATH%"), Err(Refused::Characters));
        assert_eq!(l("C:/wow!"), Err(Refused::Characters));
    }

    #[test]
    fn nushell_goes_to_no_folder_of_dots() {
        for no in ["/srv/...", "/srv/..../x", "/é/..."] {
            assert_eq!(to(Kind::Nushell, no), Err(Refused::Characters), "{no}");
            assert_eq!(perhaps(Kind::Nushell, no), Err(Refused::Characters), "{no}");
        }
        for yes in ["/srv/..a/b...", "/srv/../b"] {
            assert_eq!(to(Kind::Nushell, yes), Ok(format!("cd '{yes}'")));
        }
    }

    #[test]
    fn where_another_shell_may_read_the_line_it_holds_only_what_every_shell_reads_alike() {
        let every = |f: &str| perhaps(Kind::Unknown, f);
        for (path, quoted) in [
            ("/var/log", "'/var/log'"),
            ("C:/Users/ana", "'C:/Users/ana'"),
            ("/srv/a $b `c` ;(x) [y]~=,", "'/srv/a $b `c` ;(x) [y]~=,'"),
            ("/home/ana/John's files", "\"/home/ana/John's files\""),
            // Single quotes are none to Command Prompt.
            ("C:/R&D/a^b", "\"C:/R&D/a^b\""),
            ("/srv/a|b", "\"/srv/a|b\""),
            ("/srv/a<b", "\"/srv/a<b\""),
            ("/srv/a>b", "\"/srv/a>b\""),
            ("/srv/..a/b..", "'/srv/..a/b..'"),
            ("/srv/100% x", "'/srv/100% x'"),
        ] {
            assert_eq!(every(path), Ok(format!("cd {quoted}")));
            for shell in UNIX.iter().chain(WINDOWS) {
                let line = match shell {
                    Kind::CommandPrompt => continue,
                    Kind::PowerShell => format!("Set-Location -LiteralPath {quoted}"),
                    _ => format!("cd {quoted}"),
                };
                assert_eq!(perhaps(*shell, path), Ok(line), "{shell:?}");
            }
        }
        assert_eq!(every("/srv/a*b?"), Ok("cd '/srv/a*b?'".into()));
        assert_eq!(perhaps(Kind::CommandPrompt, "C:/R&D/it's"), Ok(r#" cd /d "C:/R&D/it's""#.into()));
        // To others a backslash before the last quote would make that a part of the name.
        assert_eq!(perhaps(Kind::CommandPrompt, "D:/"), Ok(r#" cd /d "D:/""#.into()));
        // No quotes do for these, so all but the plainest goes by its number.
        for no in [
            "/x/it's $HOME",
            "/x/a\\b",
            "/x/wow!",
            "/x/%PATH%",
            "/x/a \"b\" & c",
            "/x/'; id; '\"",
            "/x/'`id`",
            "/x/.../y",
            "/x/\u{2019}; id; \u{2019}",
        ] {
            for (shell, open, close) in [
                (Kind::Unknown, "cd \"$(printf '", "')\""),
                (Kind::Bash, "cd \"$(printf '", "')\""),
                (Kind::Csh, "cd \"`printf '", "'`\""),
                (Kind::Nushell, "cd \"", "\""),
                (Kind::Elvish, "cd \"", "\""),
                (Kind::PowerShell, "Set-Location -LiteralPath \"$(printf '", "')\""),
            ] {
                let line = perhaps(shell, no);
                let never = match shell {
                    Kind::PowerShell => no.contains('\\'),
                    _ => shell == Kind::Nushell && no.contains("..."),
                };
                if never {
                    assert_eq!(line, Err(Refused::Characters), "{shell:?} {no}");
                    continue;
                }
                let line = line.unwrap();
                let name = line.strip_prefix(open).and_then(|l| l.strip_suffix(close)).unwrap();
                let plain = |c: char| c.is_ascii_alphanumeric() || " /:._\\{}".contains(c);
                assert!(name.chars().all(plain), "{shell:?} {name}");
            }
            // What Windows PowerShell could read is a command to others.
            let no = no.replacen('/', "C:/", 1);
            assert_eq!(perhaps(Kind::PowerShell, &no), Err(Refused::Characters), "{no}");
        }
        // What Command Prompt takes for a name in double quotes others don't: a `#` only where their keys are vi's.
        for no in ["C:/$(id)", "C:/`id`", "C:/\u{201d}; id; \u{201d}", "C:/C# x"] {
            assert!(to(Kind::CommandPrompt, no).is_ok(), "{no}");
            for reader in [Reader::Unsure, Reader::Later] {
                let line = line(Kind::CommandPrompt, reader, &folder(no));
                assert_eq!(line, Err(Refused::Characters), "{no}");
            }
        }
    }

    #[test]
    fn a_line_to_copy_is_for_any_shell_and_in_windows_own_letters() {
        for (shell, windows) in UNIX.iter().map(|s| (*s, false)).chain(WINDOWS.iter().map(|s| (*s, true))) {
            for name in
                ["my files", "it's", "é", "it's é", "a\u{2019}; id; \u{2019}", "$(id)", "'; id; '", "x!"]
            {
                let to = folder(&format!("{}/{name}", if windows { "C:" } else { "/srv" }));
                let copied = line(shell, Reader::Later, &to);
                let typed = line(shell, Reader::Unsure, &to);
                // A shell of Windows gets a typed letter as it is only if nothing else can be there to read it.
                let as_it_is = windows && shell != Kind::GitBash && !name.is_ascii();
                if !as_it_is {
                    assert_eq!(copied, typed, "{shell:?} {name}");
                    continue;
                }
                let numbers = matches!(shell, Kind::Nushell | Kind::Elvish);
                assert_eq!(typed.is_ok(), numbers, "{shell:?} {name}");
                let quoted = !name.contains('\u{2019}') || shell == Kind::CommandPrompt;
                assert_eq!(copied.is_ok(), quoted || numbers, "{shell:?} {name}");
            }
        }
        let copied = |shell, path| line(shell, Reader::Later, &folder(path)).unwrap();
        assert_eq!(copied(Kind::PowerShell, "C:/é's"), "Set-Location -LiteralPath \"C:/é's\"");
        assert_eq!(copied(Kind::CommandPrompt, "C:/é"), r#" cd /d "C:/é""#);
        assert_eq!(copied(Kind::GitBash, "C:/é"), r#"cd "$(printf 'C:/\303\251')""#);
        assert_eq!(copied(Kind::Nushell, "C:/é"), "cd 'C:/é'");
    }

    #[test]
    fn only_a_full_path_of_the_shell_s_own_computer_is_typed() {
        for no in ["relative/path", "", "//server/share/x", r"\\server\share", "~"] {
            assert_eq!(Destination::new(no, false), Err(Refused::Elsewhere), "{no:?}");
        }
        for no in ["/C:/Users/ana", "/C:", "C:/Users/ana"] {
            assert_eq!(Destination::new(no, false), Err(Refused::WindowsServer), "{no:?}");
        }
        assert_eq!(Destination::new("/var/log", false), Ok(folder("/var/log")));
        for no in ["relative/path", "", "C:relative", "~"] {
            assert_eq!(Destination::new(no, true), Err(Refused::Elsewhere), "{no:?}");
        }
        if cfg!(windows) {
            // Below the list of drives the file pane writes a path with a `/` before it.
            for (path, is) in [("C:/Users/ana", "C:/Users/ana"), ("/d:/work", "D:/work"), ("/E:", "E:/")] {
                assert_eq!(Destination::new(path, true), Ok(folder(is)), "{path}");
            }
            for no in ["//server/share/x", r"\\server\share", "//?/C:/x", "/var/log"] {
                assert_eq!(Destination::new(no, true), Err(Refused::Elsewhere), "{no:?}");
            }
        } else {
            // A drive's letter is a name like any other.
            assert_eq!(Destination::new("/C:/x", true), Ok(folder("/C:/x")));
        }
    }

    #[test]
    fn nothing_that_can_end_the_line_is_typed() {
        for no in [
            "/tmp/a\nrm -rf ~",
            "/tmp/a\rb",
            "/tmp/\x1b[200~",
            "/tmp/\x03",
            "/tmp/\u{9b}x",
            "C:/a\tb",
            "/tmp/a\u{2028}b",
            "C:/a\u{2029}b",
        ] {
            for here in [true, false] {
                assert_eq!(Destination::new(no, here), Err(Refused::Characters), "{no:?}");
            }
        }
        // Nor anything a line editor could take for a key: outside Windows' own shells only ASCII is typed.
        for name in ["é", "\u{202e}", "ã touch x #", "日本", "\u{2019}; id; \u{2019}", "a\u{301}"] {
            for (path, shells) in [(format!("/srv/{name}"), UNIX), (format!("C:/{name}"), WINDOWS)] {
                let readers = |s: &Kind| [(*s, Reader::Shell), (*s, Reader::Unsure)];
                for (shell, reader) in shells.iter().flat_map(readers) {
                    let Ok(line) = line(shell, reader, &folder(&path)) else { continue };
                    let characters = shells == WINDOWS && reader == Reader::Shell && shell != Kind::GitBash;
                    assert!(!line.chars().any(char::is_control), "{shell:?} {line}");
                    assert!(line.is_ascii() || characters, "{shell:?} {line}");
                }
            }
        }
    }

    fn area(before: &str) -> InputArea {
        InputArea { before: before.into(), after_blank: true, below_blank: true, ..InputArea::default() }
    }
    /// The same, `prompt` being what the shell marked as its prompt.
    fn marked(prompt: &str, typed: &str) -> InputArea {
        InputArea { input_at: Some(prompt.chars().count()), ..area(&format!("{prompt}{typed}")) }
    }
    /// At rest, in a shell that alone reads what is typed, with its line editor, and marks nothing.
    fn seen(shell: Kind, area: &InputArea) -> Seen<'_> {
        Seen {
            probe: Probe { shell, alone: Some(true), edits: Some(true) },
            area: Some(area),
            mark: &ShellMark::None,
            in_command: false,
            secret: false,
            setting_up: false,
            typed: false,
            quiet: Some(Duration::from_secs(1)),
            marks_pastes: false,
            recorded: false,
        }
    }

    /// What is typed, where that is possible.
    fn typed(to: &Destination, how: How, seen: &Seen) -> String {
        String::from_utf8(to_type(to, how, seen).unwrap().0).unwrap()
    }

    #[test]
    fn a_line_is_typed_as_a_paste_where_the_shell_asks_for_that_and_runs_only_with_its_enter() {
        let (to, a) = (folder("/x y"), area("$ "));
        let s = seen(Kind::Bash, &a);
        assert_eq!(typed(&to, How::Run, &s), "cd /'x'\\ 'y/'\r");
        assert_eq!(typed(&to, How::Type, &s), "cd /'x'\\ 'y/'");
        let marks = Seen { marks_pastes: true, ..s };
        assert_eq!(typed(&to, How::Run, &marks), "\x1b[200~cd /'x'\\ 'y/'\x1b[201~\r");
        assert_eq!(typed(&to, How::Type, &marks), "\x1b[200~cd /'x'\\ 'y/'\x1b[201~");
        // Not in a shell that never does, whatever asked for it there.
        for (shell, prompt) in [
            (Kind::Posix, "$ "),
            (Kind::Ksh, "$ "),
            (Kind::Csh, "> "),
            (Kind::PowerShell, "PS /> "),
            (Kind::CommandPrompt, r"C:\>"),
        ] {
            let a = area(prompt);
            let run = |marks_pastes| typed(&to, How::Run, &Seen { marks_pastes, ..seen(shell, &a) });
            assert_eq!(run(true), run(false), "{shell:?}");
        }
        // A blank first, in case the first key is dropped.
        let git = Seen { marks_pastes: true, ..seen(Kind::GitBash, &a) };
        assert_eq!(typed(&to, How::Run, &git), " \x1b[200~cd /'x'\\ 'y/'\x1b[201~\r");
        // As the shell itself would have it, only where no other can read it.
        let quote = folder("/x'y");
        let unsure = Seen { probe: Probe { alone: None, ..s.probe }, ..s };
        assert_eq!(typed(&quote, How::Type, &s), r"cd /$'x\047y/'");
        assert_eq!(typed(&quote, How::Type, &unsure), "cd \"/x'y\"");
    }

    /// It can be played in another kind of shell than the one it was recorded in, and not all of those know marks.
    #[test]
    fn a_line_that_a_macro_keeps_is_for_any_shell() {
        let a = area("$ ");
        for (shell, windows) in UNIX.iter().map(|s| (*s, false)).chain(WINDOWS.iter().map(|s| (*s, true))) {
            for name in ["my files", "it's", "é", "$(id)", "(id)", "a\\b", "x!"] {
                let to = folder(&format!("{}/{name}", if windows { "C:" } else { "/srv" }));
                let alone = Seen { recorded: true, ..seen(shell, &a) };
                // What was started in the shell may read this one now.
                let started = Seen { probe: Probe { alone: None, ..alone.probe }, ..alone };
                let blank = if shell == Kind::GitBash { " " } else { "" };
                for (seen, reader) in [(alone, Reader::Later), (started, Reader::Unsure)] {
                    let kept = line(shell, reader, &to).map(|l| format!("{blank}{l}"));
                    let both = kept.map(|l| (l.clone().into_bytes(), l));
                    let typed = to_type(&to, How::Type, &seen);
                    assert_eq!(typed, both.map_err(Outcome::Refused), "{shell:?} {name} {reader:?}");
                }
            }
        }
        // What runs at once is typed as its own shell reads it best.
        let bash = Seen { recorded: true, marks_pastes: true, ..seen(Kind::Bash, &a) };
        let (typed, kept) = to_type(&folder("/x y"), How::Run, &bash).unwrap();
        assert_eq!((&*typed, &*kept), (&b"\x1b[200~cd /'x'\\ 'y/'\x1b[201~\r"[..], "cd '/x y'\r"));
        // A name that others would read otherwise isn't typed at all.
        let (wow, a) = (folder("C:/wow!"), area(r"PS C:\> "));
        let pwsh = seen(Kind::PowerShell, &a);
        for how in [How::Run, How::Type] {
            assert!(to_type(&wow, how, &pwsh).is_ok());
            let refused = Err(Outcome::Refused(Refused::Characters));
            assert_eq!(to_type(&wow, how, &Seen { recorded: true, ..pwsh }), refused);
        }
        // Nor offered to be typed, where it isn't sure that it is a prompt.
        let a = area("wow> ");
        for (recorded, looks) in [(false, true), (true, false)] {
            let waits = Outcome::Waits { why: Wait::Unsure { looks }, line: None };
            let unsure = Seen { recorded, ..seen(Kind::PowerShell, &a) };
            assert_eq!(to_type(&wow, How::Run, &unsure), Err(waits));
        }
    }

    #[test]
    fn what_cannot_be_typed_now_is_offered_as_a_line_if_the_name_allows_one() {
        let a = area("$ ");
        let busy = Seen { probe: Probe { alone: Some(false), ..Probe::default() }, ..seen(Kind::Posix, &a) };
        let waits = |line: Option<&str>| Outcome::Waits { why: Wait::Busy, line: line.map(Into::into) };
        assert_eq!(to_type(&folder("/x y"), How::Run, &busy), Err(waits(Some("cd '/x y'"))));
        let no = folder("/x/a*b");
        let pwsh = Seen { probe: Probe { shell: Kind::PowerShell, ..busy.probe }, ..busy };
        assert_eq!(to_type(&no, How::Run, &pwsh), Err(waits(None)));
        // One that can be copied but not typed there, and the other way round.
        let shell = seen(Kind::PowerShell, &a);
        let started = Seen { probe: Probe { alone: None, edits: None, ..shell.probe }, ..shell };
        let copy = Some("Set-Location -LiteralPath 'C:/é'".into());
        for (to, seen, looks, line) in [("C:/é", started, false, copy), ("C:/wow!", shell, true, None)] {
            let waits = Outcome::Waits { why: Wait::Unsure { looks }, line };
            assert_eq!(to_type(&folder(to), How::Run, &seen), Err(waits), "{to}");
            assert_eq!(to_type(&folder(to), How::Type, &seen).is_ok(), looks, "{to}");
        }
        // Who will read that isn't known, though the shell is now.
        let typed = Seen { typed: true, ..seen(Kind::Fish, &a) };
        let any = Some(r#"cd "$(printf '/x\134\047\073\040id\040\043')""#.into());
        assert_eq!(
            to_type(&folder(r"/x\'; id #"), How::Run, &typed),
            Err(Outcome::Waits { why: Wait::Typed, line: any })
        );
        assert_eq!(
            to_type(&no, How::Run, &seen(Kind::PowerShell, &area("PS /x> "))),
            Err(Outcome::Refused(Refused::Characters))
        );
    }

    #[test]
    fn it_runs_only_at_an_empty_prompt_of_a_shell_that_alone_reads_what_is_typed() {
        for (shell, prompt) in [
            (Kind::Posix, "ana@web:~$ "),
            (Kind::Posix, "[root@web log]# "),
            (Kind::Posix, "web% "),
            (Kind::Posix, "$ "),
            (Kind::Bash, "$ "),
            (Kind::Bash, "~/src \u{276f} "),
            (Kind::Bash, "\u{276f} "),
            (Kind::Bash, "\u{2514}> "),
            // A folder or a computer has the name of something Zsh says is open.
            (Kind::Bash, "/math> "),
            (Kind::Bash, "~/math> "),
            (Kind::Bash, "web:pipe> "),
            (Kind::Bash, "ana@web ~/src/if-then> "),
            (Kind::Bash, "(math) ~> "),
            (Kind::Ksh, "$ "),
            (Kind::Csh, "web:~> "),
            (Kind::Csh, "> "),
            (Kind::Csh, "% "),
            (Kind::Nushell, "~> "),
            (Kind::Nushell, "/srv/data> "),
            (Kind::Nushell, r"D:\src> "),
            (Kind::Fish, "ana@web ~> "),
            (Kind::Fish, "ana@web ~/C# Projects (main)> "),
            (Kind::Fish, "root@web /etc [1]# "),
            (Kind::PowerShell, r"PS C:\Users\ana> "),
            (Kind::PowerShell, r"PS D:\C# Projects> "),
            (Kind::PowerShell, "PS /home/ana> "),
            (Kind::CommandPrompt, r"C:\Users\ana>"),
            (Kind::CommandPrompt, r"D:\>"),
            (Kind::GitBash, "$ "),
            // With the names of environments before it.
            (Kind::Fish, "(web) ana@web ~/src> "),
            (Kind::PowerShell, r"(web) (base) PS C:\src> "),
            (Kind::CommandPrompt, r"(base) C:\src>"),
            // With vi's keys.
            (Kind::Fish, "[I] ana@web ~> "),
            (Kind::Fish, "[I] (web) root@web ~/src# "),
        ] {
            let a = area(prompt);
            let s = seen(shell, &a);
            assert_eq!(ready(&s), Ok(()), "{prompt}");
            // Without the system's word it may be anything that shows the same: typed for the person, never run.
            let unknown = Seen { probe: Probe { alone: None, ..s.probe }, ..s };
            assert_eq!(ready(&unknown), Err(Wait::Unsure { looks: true }), "{prompt}");
            assert_eq!(may_type(&unknown), Ok(()), "{prompt}");
            let busy = Seen { probe: Probe { alone: Some(false), ..s.probe }, ..s };
            assert_eq!((ready(&busy), may_type(&busy)), (Err(Wait::Busy), Err(Wait::Busy)), "{prompt}");
        }
        // The one a shell comes with will do where it has no line editor, or nothing says so.
        for (shell, prompt) in [
            (Kind::Posix, "$ "),
            (Kind::GitBash, "# "),
            (Kind::Csh, "% "),
            (Kind::Csh, "> "),
            (Kind::Fish, "ana@web ~> "),
        ] {
            let a = area(prompt);
            let s = seen(shell, &a);
            for edits in [Some(false), None] {
                let s = Seen { probe: Probe { edits, ..s.probe }, ..s };
                assert_eq!(ready(&s), Ok(()), "{shell:?} {prompt} {edits:?}");
            }
        }
    }

    #[test]
    fn any_number_of_environments_may_be_on() {
        let names = "(web) ".repeat(200_000);
        for (prompt, is) in [("ana@web ~> ", true), ("(ana@web ~> ", false)] {
            assert_eq!(own_prompt(Kind::Fish, &format!("{names}{prompt}")), is, "{prompt}");
        }
    }

    /// A command of the shell's own asks: to the system nothing but the shell runs.
    #[test]
    fn a_question_of_the_shell_itself_is_not_taken_for_its_prompt() {
        let looks = Err(Wait::Unsure { looks: true });
        let any = ["Name> ", "root@db:~# ", "Go on? [y/n] % ", "(y/n) $ "].as_slice();
        // Bash and Zsh ask with these alone, but have no such prompt of their own.
        let bash = ["Name> ", "$ ", "# "].as_slice();
        for (shell, questions) in
            [(Kind::Posix, any), (Kind::Bash, bash), (Kind::GitBash, any), (Kind::Csh, any)]
        {
            for question in questions {
                let a = area(question);
                let s = seen(shell, &a);
                // The terminal isn't set for a line editor, or nothing else shows that one waits.
                for (edits, marks_pastes) in [(Some(false), false), (Some(false), true), (None, false)] {
                    let s = Seen { probe: Probe { edits, ..s.probe }, marks_pastes, ..s };
                    assert_eq!((ready(&s), may_type(&s)), (looks, Ok(())), "{shell:?} {question}");
                }
                // That pastes are to be marked says so, but only where the shell can be who asks for that.
                let s = Seen { probe: Probe { edits: None, ..s.probe }, marks_pastes: true, ..s };
                let is = if matches!(shell, Kind::Posix | Kind::Csh) { looks } else { Ok(()) };
                assert_eq!(ready(&s), is, "{shell:?} {question}");
            }
        }
        for (shell, question) in [
            // These ask with the terminal set as for a command, so only their own prompt will do.
            (Kind::PowerShell, "Name> "),
            (Kind::PowerShell, "~\u{276f} "),
            (Kind::PowerShell, r"[web]: PS C:\Users\ana> "),
            (Kind::PowerShell, r"PS C:\>> "),
            (Kind::PowerShell, "PS > "),
            (Kind::PowerShell, "(y/n) > "),
            (Kind::CommandPrompt, "Name> "),
            (Kind::CommandPrompt, r"C:\Users\ana> "),
            (Kind::Ksh, "Name> "),
            (Kind::Ksh, "(y/n) $ "),
            (Kind::Nushell, "Name> "),
            (Kind::Nushell, "Copy ~/src> "),
            (Kind::Nushell, "~/src \u{276f} "),
            (Kind::Fish, "Name> "),
            (Kind::Fish, "read> "),
            (Kind::Fish, "[I] read> "),
            (Kind::Fish, "ana@web which folder> "),
            (Kind::Fish, "Copy ~/src> "),
            (Kind::Fish, "~/src \u{276f} "),
        ] {
            let a = area(question);
            for (edits, marks_pastes) in [(Some(true), true), (None, true), (None, false)] {
                let s = seen(shell, &a);
                let s = Seen { probe: Probe { edits, ..s.probe }, marks_pastes, ..s };
                assert_eq!((ready(&s), may_type(&s)), (looks, Ok(())), "{shell:?} {question}");
            }
        }
        // Fish marks its prompt from version 4 on. While the terminal isn't set for its editor, something else asks.
        let a = area("~/src \u{276f} ");
        let s = Seen { mark: &ShellMark::Prompt { clicks: true }, ..seen(Kind::Fish, &a) };
        assert_eq!(ready(&s), Ok(()));
        assert_eq!(ready(&Seen { probe: Probe { edits: Some(false), ..s.probe }, ..s }), looks);
        // An older one marks only what a person has it mark: that may not say when a command runs, which may ask.
        assert_eq!(ready(&Seen { mark: &ShellMark::Prompt { clicks: false }, ..s }), looks);
        // By the marks a command runs. Fish marks what that asks as a prompt too; another may not mark its end.
        let marked = marked("Name> ", "");
        for (area, mark) in [
            (area("$ "), ShellMark::Running),
            (area("Name> "), ShellMark::Prompt { clicks: true }),
            (marked, ShellMark::Input { prompt: "Name> ".into() }),
        ] {
            for (shell, in_command) in [(Kind::Fish, true), (Kind::Posix, true), (Kind::Fish, false)] {
                let s = Seen { mark: &mark, in_command, ..seen(shell, &area) };
                let asks = mark == ShellMark::Running || (shell == Kind::Fish && in_command);
                let is = if asks { looks } else { Ok(()) };
                assert_eq!((ready(&s), may_type(&s)), (is, Ok(())), "{shell:?} {in_command} {mark:?}");
            }
        }
    }

    /// Whatever the screen shows: it may have been drawn over.
    #[test]
    fn what_was_typed_is_left_alone_even_where_nothing_shows_it() {
        for a in [area("$ "), marked("$ ", ""), area("Name: ")] {
            let s = Seen { typed: true, ..seen(Kind::Posix, &a) };
            assert_eq!((ready(&s), may_type(&s)), (Err(Wait::Typed), Err(Wait::Typed)));
        }
    }

    #[test]
    fn a_line_that_is_not_an_empty_prompt_is_left_alone() {
        for (shell, before) in [
            // Text the shell or a tool put there, as what `!!` stands for: the person sent nothing after their Enter.
            (Kind::Posix, "ana@web:~$ rm -r "),
            (Kind::Posix, "$ echo a > "),
            (Kind::PowerShell, r"PS C:\> rm x"),
            (Kind::PowerShell, r"PS C:\x> Name> "),
            (Kind::Fish, "ana@web ~> Name> "),
            // The rest of a command is asked for, or a choice.
            (Kind::Posix, "> "),
            (Kind::Posix, "quote> "),
            (Kind::Posix, "for then cmdsubst dquote> "),
            (Kind::Posix, "?# "),
            (Kind::PowerShell, ">> "),
            // Behind what Zsh's own themes put there, and those that people have.
            (Kind::Bash, "ana@web ~/src quote> "),
            (Kind::Bash, "ana@web ~/src ?# "),
            (Kind::Bash, "`-elif-then> "),
            (Kind::Bash, "\u{2588}\u{2593}\u{2592}\u{2591}> "),
            (Kind::Bash, " |> "),
            (Kind::Bash, "[for then]> "),
            (Kind::Bash, "web while \u{2026}\u{276f} "),
            // And behind what the line editor says of its keys.
            (Kind::Bash, "(ins)> "),
            (Kind::Bash, "(cmd)> "),
            (Kind::Bash, "@> "),
            (Kind::Bash, "+> "),
            (Kind::Bash, ":> "),
            // As people have it.
            (Kind::Posix, "\u{2026} for \u{276f} "),
            (Kind::Posix, "\u{2026} \u{276f} "),
            (Kind::Posix, "\u{276f}\u{276f} "),
            (Kind::Posix, "-> "),
            (Kind::Posix, "=> "),
            (Kind::Posix, "...> "),
            // The line of a batch file that waits for an answer, or what such a line shows.
            (Kind::CommandPrompt, r"C:\Users\ana>set /p x=Name: "),
            (Kind::CommandPrompt, r"C:\Users\ana>set /p x=Name>"),
            (Kind::CommandPrompt, "Name: "),
            (Kind::CommandPrompt, "More? "),
            (Kind::CommandPrompt, "a>"),
            (Kind::Posix, "Name: "),
            (Kind::Posix, "\u{279c}  ~ "),
            (Kind::Posix, ""),
        ] {
            let a = area(before);
            let s = seen(shell, &a);
            for (s, why) in [
                (s, Wait::Unsure { looks: false }),
                (Seen { typed: true, ..s }, Wait::Typed),
                (Seen { mark: &ShellMark::Running, ..s }, Wait::Busy),
            ] {
                assert_eq!((ready(&s), may_type(&s)), (Err(why), Err(why)), "{before:?}");
            }
        }
        for (shell, before) in [(Kind::Posix, "$ "), (Kind::CommandPrompt, r"C:\>")] {
            // Something is shown after the prompt or under it.
            for a in [
                InputArea { after_blank: false, ..area(before) },
                InputArea { below_blank: false, ..area(before) },
                InputArea { after_blank: false, after_at_edge: true, below_blank: false, ..area(before) },
            ] {
                assert_eq!(ready(&seen(shell, &a)), Err(Wait::Unsure { looks: false }));
            }
            // A shell's right prompt is at the window's edge.
            let a = InputArea { after_blank: false, after_at_edge: true, ..area(before) };
            assert_eq!(ready(&seen(shell, &a)), Ok(()));
            // Before its prompt it filled a row, which may show anything.
            let shown = "Total: 5 % ";
            let a = InputArea { filled: shown.len(), ..area(&format!("{shown}{before}")) };
            assert_eq!(ready(&seen(shell, &a)), Ok(()));
        }
    }

    #[test]
    fn a_further_line_of_a_command_is_left_alone_whatever_its_prompt() {
        for (shell, prompt) in [
            (Kind::Posix, "$ "),
            (Kind::Bash, "~/src \u{276f} "),
            (Kind::GitBash, "$ "),
            (Kind::Nushell, "~> "),
            (Kind::PowerShell, r"PS C:\Users\ana> "),
        ] {
            for a in [area(prompt), marked(prompt, "")] {
                assert_eq!(ready(&seen(shell, &a)), Ok(()), "{shell:?} {prompt}");
                let a = InputArea { goes_on: true, ..a };
                let s = seen(shell, &a);
                let left = Err(Wait::Unsure { looks: false });
                assert_eq!((ready(&s), may_type(&s)), (left, left), "{shell:?} {prompt}");
            }
        }
        // It can also be known by the backslash before it, where a command goes on after one.
        for (shell, prompt, reads_on) in [
            (Kind::Posix, "$ ", true),
            (Kind::Bash, "web> ", true),
            (Kind::Ksh, "$ ", true),
            (Kind::Csh, "web% ", true),
            (Kind::GitBash, "$ ", true),
            (Kind::Fish, "ana@web ~> ", false),
            (Kind::Nushell, "~> ", false),
            (Kind::Elvish, "~> ", false),
            (Kind::PowerShell, r"PS C:\> ", false),
            (Kind::CommandPrompt, r"C:\>", false),
        ] {
            let is = if reads_on { Err(Wait::Unsure { looks: false }) } else { Ok(()) };
            for a in [area(prompt), marked(prompt, "")] {
                let a = InputArea { after_backslash: true, ..a };
                assert_eq!(ready(&seen(shell, &a)), is, "{shell:?}");
            }
        }
        // Or by the last row of a prompt of several that is right under another: the first prompt has its other rows
        // there. One of a single row is under the last command, if that showed nothing.
        for (above, prompt, last_row) in [
            ("\u{2514}> echo 'a", "\u{2514}> ", true),
            ("\u{250c} web", "\u{2514}> ", false),
            // It may end in another sign.
            ("\u{2517}\u{2501} $ echo 'a", "\u{2517}\u{2501} # ", true),
            ("\u{255a}\u{2550} $ echo 'a", "\u{255a}\u{2550} % ", true),
            ("\u{2570}\u{2500}$ echo 'a", "\u{2570}\u{2500}\u{276f} ", true),
            ("", "\u{2570}\u{2500}\u{276f} ", false),
            ("| => echo 'a", "| => ", true),
            ("| =>", "| => ", true),
            ("| ~/src", "| $ ", false),
            ("$ true", "$ ", false),
            ("ana@web:~$ true", "ana@web:~$ ", false),
        ] {
            let is = if last_row { Err(Wait::Unsure { looks: false }) } else { Ok(()) };
            for a in [area(prompt), marked(prompt, "")] {
                let a = InputArea { above: above.into(), ..a };
                assert_eq!(ready(&seen(Kind::Bash, &a)), is, "{prompt}");
            }
        }
        // Fish gave a command up, or cleared a list of what a word can be. In a further line there is no prompt.
        let prompt = "ana@web ~> ";
        let mark = ShellMark::Input { prompt: prompt.into() };
        for (a, is) in [(marked(prompt, ""), Ok(())), (area("      "), Err(Wait::Unsure { looks: false }))] {
            let a = InputArea { goes_on: true, ..a };
            assert_eq!(ready(&Seen { mark: &mark, ..seen(Kind::Fish, &a) }), is, "{a:?}");
        }
    }

    #[test]
    fn a_prompt_the_shell_marks_can_look_like_anything() {
        let empty = || marked("\u{279c}  ~ ", "");
        // With a right prompt or without.
        for a in [empty(), InputArea { after_blank: false, after_at_edge: true, ..empty() }] {
            let s = seen(Kind::Posix, &a);
            assert_eq!(ready(&s), Ok(()));
            assert_eq!(ready(&Seen { probe: Probe { edits: None, ..s.probe }, ..s }), Ok(()));
        }
        // What is typed after it is seen, whoever put it there and wherever the cursor is, also where it fills a row.
        let long = InputArea { filled: 20, ..marked("\u{279c}  ~ ", "echo 'a         b") };
        for a in [marked("\u{279c}  ~ ", "git st"), long, InputArea { after_blank: false, ..empty() }] {
            let s = seen(Kind::Posix, &a);
            assert_eq!((ready(&s), may_type(&s)), (Err(Wait::Typed), Err(Wait::Typed)));
            // Until it rests it may be what was sent just now.
            assert_eq!(ready(&Seen { quiet: Some(QUIET), ..s }), Err(Wait::Busy));
        }
        // Before it the shell filled a row, as one that a wider window left. That is no part of it.
        let left = "\u{276f}      ";
        let a = InputArea { filled: left.len(), ..marked(&format!("{left}\u{276f} "), "") };
        assert_eq!(ready(&seen(Kind::Posix, &a)), Ok(()));
        // More of it may be shown below.
        let a = InputArea { below_blank: false, ..empty() };
        assert_eq!(ready(&seen(Kind::Posix, &a)), Err(Wait::Unsure { looks: true }));
        // PowerShell says itself that another computer or program reads what is typed.
        for (shell, prompt, is) in [
            (Kind::PowerShell, r"[web]: PS C:\> ", Err(Wait::Unsure { looks: true })),
            (Kind::PowerShell, "[Process:4242]: \u{276f} ", Err(Wait::Unsure { looks: true })),
            (Kind::PowerShell, "[12:30] ~ ", Ok(())),
            (Kind::PowerShell, "~ [main]: ", Ok(())),
            (Kind::Bash, "[web]: ~ ", Ok(())),
        ] {
            let a = marked(prompt, "");
            let s = seen(shell, &a);
            assert_eq!((ready(&s), may_type(&s)), (is, Ok(())), "{shell:?} {prompt}");
        }
        // Marked only once the line is drawn, it has to end as prompts do: a command may stand there already.
        for (prompt, is) in [
            ("web ~ % ", Ok(())),
            ("web ~ % rm x", Err(Wait::Unsure { looks: false })),
            ("web ~ % echo 5 % ", Err(Wait::Unsure { looks: false })),
            ("\u{279c}  ~ ", Err(Wait::Unsure { looks: false })),
        ] {
            let a = InputArea { marked_late: true, ..marked(prompt, "") };
            assert_eq!(ready(&seen(Kind::Bash, &a)), is, "{prompt}");
        }
        // Anything can send the mark: by itself it runs nothing.
        let a = marked("$ ", "");
        let s = seen(Kind::Posix, &a);
        for (probe, why) in [
            (Probe::default(), Wait::Unsure { looks: true }),
            (Probe { edits: Some(false), ..s.probe }, Wait::Unsure { looks: true }),
            (Probe { alone: Some(false), ..s.probe }, Wait::Busy),
        ] {
            assert_eq!(ready(&Seen { probe, ..s }), Err(why));
        }
        let a = marked("> ", "");
        assert_eq!(ready(&seen(Kind::Posix, &a)), Err(Wait::Unsure { looks: false }));
        assert_eq!(ready(&seen(Kind::Csh, &a)), Ok(()));
        // Marked where nothing is shown it says nothing, as every line starts so: neither that this one is the prompt
        // of a shell that waits, nor that its prompt was typed.
        let mark = ShellMark::Input { prompt: " ".into() };
        for (line, is) in [(" ", Err(Wait::Unsure { looks: false })), (" $ ", Ok(()))] {
            let a = InputArea { input_at: Some(1), ..area(line) };
            let s = seen(Kind::GitBash, &a);
            let s = Seen { probe: Probe { edits: None, ..s.probe }, mark: &mark, marks_pastes: true, ..s };
            assert_eq!((ready(&s), may_type(&s)), (is, is), "{line:?}");
        }
        // The sign some versions of Nushell show after their mark isn't typed. What else stands there is.
        for (shell, sign, is) in [
            (Kind::Nushell, "> ", Ok(())),
            (Kind::Nushell, ": ", Ok(())),
            (Kind::Nushell, "> l", Err(Wait::Typed)),
            (Kind::Bash, "> ", Err(Wait::Typed)),
        ] {
            assert_eq!(ready(&seen(shell, &marked("~/src", sign))), is, "{shell:?} {sign:?}");
        }
        // Where it marks its prompt, one that isn't marked is for the rest of a command, or a program's.
        let (a, mark) = (area("more$ "), ShellMark::Input { prompt: "web$ ".into() });
        let s = Seen { mark: &mark, ..seen(Kind::Posix, &a) };
        assert_eq!(
            (ready(&s), may_type(&s)),
            (Err(Wait::Unsure { looks: false }), Err(Wait::Unsure { looks: false }))
        );
    }

    #[test]
    fn it_never_runs_over_a_program_a_question_or_the_person_s_typing() {
        let a = area("ana@web:~$ ");
        let ok = seen(Kind::Posix, &a);
        for (s, why) in [
            (Seen { area: None, ..ok }, Wait::FullScreen),
            (Seen { secret: true, ..ok }, Wait::Secret),
            (Seen { setting_up: true, ..ok }, Wait::Busy),
            (Seen { quiet: None, ..ok }, Wait::Busy),
            // Not on the screen yet.
            (Seen { typed: true, quiet: None, ..ok }, Wait::Typed),
        ] {
            assert_eq!((ready(&s), may_type(&s)), (Err(why), Err(why)));
        }
    }

    #[test]
    fn a_prompt_counts_once_it_has_settled() {
        let a = area("$ ");
        // Only just shown: more may follow.
        for (quiet, may) in [(QUIET, Err(Wait::Busy)), (QUIET + Duration::from_millis(1), Ok(()))] {
            let s = Seen { quiet: Some(quiet), ..seen(Kind::Posix, &a) };
            assert_eq!((ready(&s), may_type(&s)), (may, may), "{quiet:?}");
        }
    }

    fn program(id: u32, parent: u32, file: &str) -> TerminalProgram {
        TerminalProgram { id, parent, file: file.into() }
    }

    #[test]
    fn a_shell_is_alone_when_nothing_else_reads_what_is_typed() {
        let of = |reading: &[TerminalProgram]| {
            let probe = Probe::of(20, reading, false);
            (probe.shell, probe.alone)
        };
        let zsh = program(20, 9, "zsh");
        assert_eq!(of(std::slice::from_ref(&zsh)), (Kind::Bash, Some(true)));
        // A shell that was started in it, which may run a script, or what gives one a terminal of its own.
        for (other, shell) in [
            ("fish", Kind::Fish),
            ("bash", Kind::Bash),
            ("sudo", Kind::Unknown),
            ("su", Kind::Unknown),
            ("script", Kind::Unknown),
        ] {
            assert_eq!(of(&[program(21, 20, other)]), (shell, None), "{other}");
        }
        for other in ["sleep", "python3", "ssh", "tmux: client", ""] {
            assert_eq!(of(&[program(21, 20, other)]), (Kind::Unknown, Some(false)), "{other}");
        }
        assert_eq!(of(&[program(21, 20, "bash"), program(22, 21, "cat")]), (Kind::Unknown, Some(false)));
        // Without job control, what it started reads along with it: which of them, the system doesn't say.
        assert_eq!(of(&[zsh.clone(), program(21, 20, "python3")]), (Kind::Bash, None));
        assert_eq!(of(&[zsh, program(21, 20, "zsh")]), (Kind::Bash, None));
        // Not a shell that is known, or nothing at all.
        assert_eq!(of(&[program(20, 9, "xonsh")]), (Kind::Unknown, None));
        assert_eq!(Probe::of(20, &[], false), Probe::default());
    }

    #[test]
    fn a_launcher_and_the_shell_it_started_are_one() {
        let of = |reading: &[TerminalProgram]| {
            let probe = Probe::of(20, reading, true);
            (probe.shell, probe.alone)
        };
        let (bin, usr) = (r"C:\Program Files\Git\bin\bash.exe", r"C:\Program Files\Git\usr\bin\bash.exe");
        let bash = program(20, 9, bin);
        assert_eq!(of(&[bash.clone(), program(21, 20, usr)]), (Kind::GitBash, Some(true)));
        for other in [
            // It was started in the shell: by its own file, by another, or by something that has ended.
            &[program(21, 20, bin)] as &[_],
            &[program(21, 20, r"C:\Program Files\Git\usr\bin\sleep.exe")],
            &[program(21, 20, r"C:\Windows\System32\cmd.exe")],
            &[program(21, 7, usr)],
            &[program(21, 20, usr), program(22, 21, r"C:\Program Files\Git\usr\bin\ssh.exe")],
        ] {
            let all: Vec<_> = std::iter::once(&bash).chain(other).cloned().collect();
            assert_eq!(of(&all), (Kind::GitBash, None), "{other:?}");
        }
        let tool = [program(20, 9, r"C:\Git\bin\tool.exe"), program(21, 20, r"C:\Git\usr\bin\tool.exe")];
        assert_eq!(of(&tool), (Kind::Unknown, None));
        // Another of the same name was started in it too.
        let cmd = |id, parent, folder| program(id, parent, &format!(r"C:\Windows\{folder}\cmd.exe"));
        let started = [cmd(20, 9, "System32"), cmd(21, 20, "SysWOW64")];
        assert_eq!(of(&started), (Kind::CommandPrompt, None));
    }

    #[test]
    fn a_server_says_what_reads_in_the_terminal_of_the_connection() {
        let line = |id: u32, name: &str, parent: u32, group: u32, front: u32| {
            format!("/proc/{id}/stat:{id} ({name}) S {parent} {group} 4242 34816 {front} 4194560 0 0\n")
        };
        let bash = |front| line(4242, "bash", 4200, 4242, front);
        let is = |shell, alone, edits| Probe { shell, alone, edits };
        let said = |out: &str| Output { stdout: out.into(), code: Some(0), ..Output::default() };
        let of = |out: &str| Probe::of_server(&said(out));
        // What the account's start files print comes first.
        let idle = format!("Welcome (back)\n{0}edits\n{0}", bash(4242));
        assert_eq!(of(&idle), is(Kind::Bash, Some(true), Some(true)));
        // What is missing could be another program.
        assert_eq!(Probe::of_server(&Output { truncated: true, ..said(&idle) }), Probe::default());
        assert_eq!(Probe::of_server(&Output { code: None, ..said(&idle) }), Probe::default());
        let asks = format!("{0}asks\n{0}", bash(4242));
        assert_eq!(of(&asks), is(Kind::Bash, Some(true), Some(false)));
        // Its terminal can't be asked how it is set.
        assert_eq!(of(&bash(4242).repeat(2)), is(Kind::Bash, Some(true), None));
        let sleeps = format!("{}asks\n{}", bash(5000), line(5000, "sleep", 4242, 5000, 5000));
        assert_eq!(of(&sleeps), is(Kind::Unknown, Some(false), Some(false)));
        // A program can call itself anything.
        let odd = format!("{}asks\n{}", bash(5000), line(5000, "edits bash) S", 4242, 5000, 5000));
        assert_eq!(of(&odd), is(Kind::Unknown, Some(false), Some(false)));
        // Two terminals on one connection: which one is meant isn't known.
        let zsh = line(4300, "zsh", 4200, 4300, 4300);
        assert_eq!(of(&format!("{idle}{zsh}{zsh}")), Probe::default());
        // A line break in a program's name leaves only the end of it here, whether it reads along with the shell or
        // alone. That can be made to look like the shell's own line, but not the file it is from.
        for end in ["b", "edits", "(b", "4242 (bash", "/proc/4242/stat:4242 (bash"] {
            let half =
                |front| format!("/proc/5000/stat:{end}) S 4242 {front} 4242 34816 {front} 4194560 0 0\n");
            for all in [
                format!("{idle}{}", half(4242)),
                format!("{0}edits\n{1}{0}", bash(4242), half(4242)),
                format!("{}edits\n{}", bash(5000), half(5000)),
            ] {
                assert_eq!(of(&all), Probe::default(), "{end}");
            }
        }
        for nothing in ["", "sh: 1: grep: not found\n", "Welcome\n"] {
            assert_eq!(of(nothing), Probe::default(), "{nothing:?}");
        }
    }

    /// A made-up `/proc`, for what a server is asked.
    #[cfg(target_os = "linux")]
    struct Proc(std::path::PathBuf);

    #[cfg(target_os = "linux")]
    impl Proc {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("sy-proc-{}", crate::model::new_id())))
        }
        /// A program in a terminal that this computer doesn't have, so nothing says how it is set.
        fn program(&self, id: u32, name: &[u8], parent: u32, front: u32) {
            self.write(id, name, &format!("{parent} {id} 50 1083392 {front} 4194560 0 0"));
        }
        fn write(&self, id: u32, name: &[u8], rest: &str) {
            std::fs::create_dir_all(self.0.join(id.to_string())).unwrap();
            let stat = [format!("{id} (").as_bytes(), name, format!(") S {rest}\n").as_bytes()].concat();
            std::fs::write(self.0.join(format!("{id}/stat")), stat).unwrap();
        }
        fn asked(&self) -> Output {
            let folder = self.0.to_str().unwrap();
            let ask = ["-c", &ASK_SERVER.replace("/proc", folder)];
            let mut sh = std::process::Command::new("sh");
            let said = sh.args(ask).env("LC_ALL", "C.UTF-8").output().unwrap().stdout;
            let stdout = String::from_utf8_lossy(&said).replace(folder, "/proc").into_bytes();
            Output { stdout, code: Some(0), ..Output::default() }
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for Proc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_that_may_hide_programs_says_nothing() {
        let proc = Proc::new();
        // Its shell was started by what asks, as on a connection.
        proc.program(50, b"bash", std::process::id(), 51);
        // Its name was cut in the middle of a letter, as the system does.
        proc.program(51, b"menu-f\xc3\xbcr-g\xc3\xa4st\xc3", 50, 51);
        assert_eq!(Probe::of_server(&proc.asked()), Probe::default());
        // The first program is everybody's: one that is shown hides no other.
        proc.program(1, b"init", 0, 0);
        let is = Probe { shell: Kind::Unknown, alone: Some(false), edits: None };
        assert_eq!(Probe::of_server(&proc.asked()), is);
    }

    /// A program's name can hold a line break, and what comes after it look like the line of a shell.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_a_program_calls_itself_is_no_shell_to_a_server() {
        let (proc, me) = (Proc::new(), std::process::id());
        proc.program(1, b"init", 0, 0);
        proc.program(50, b"bash", me, 50);
        // What asks belongs to the connection too, but to no terminal.
        proc.write(55, b"sh", &format!("{me} 55 55 0 0 4194560 0 0"));
        let said = proc.asked();
        assert_eq!(Probe::of_server(&said), Probe { shell: Kind::Bash, alone: Some(true), edits: None });
        for rest in ["", "*", "1 1 1", "1  1 1 1 ", "1 1 x 1 ", "1 1 1 x ", "1 1 1 1 *"] {
            proc.program(60, format!("\n) S {me} {rest}\n").as_bytes(), 1, 60);
            assert_eq!(proc.asked().stdout, said.stdout, "{rest:?}");
        }
    }
}
