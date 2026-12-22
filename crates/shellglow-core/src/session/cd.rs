// SPDX-License-Identifier: GPL-3.0-only
//! Moving a shell that already runs to another folder, for the person, by typing `cd` into it: the line each kind
//! of shell is given, and whether the shell can be seen to wait for a command. Pure functions.
//!
//! A folder's name is somebody else's text, and a shell reads what is typed as a command. So a name only ever goes in
//! written so that the shell reads it as plain text, and one that can't be isn't typed at all. A line runs only when
//! the system says that the shell alone reads what is typed, and the terminal shows its empty prompt and not a
//! question that looks the same. What it shows is never enough by itself: anything can show a prompt there.

use crate::assist::screen::{QUIET, prompt_end};
use crate::snippets::shell_quote;
use crate::terminal::{InputArea, paste};
use crate::transfer::local::told_folder;
use shellglow_osbind::{TerminalProgram, stat_line};
use std::time::Duration;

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
    /// By its program's file as the system has it: the whole path on Windows, elsewhere the name alone (`zsh`).
    fn of(file: &str, windows: bool) -> Self {
        const SH: [&str; 9] = ["sh", "bash", "zsh", "dash", "ksh", "ksh93", "mksh", "ash", "yash"];
        let file = file.to_lowercase();
        let (folder, name) = if windows { file.rsplit_once('\\').unwrap_or_default() } else { ("", &*file) };
        match name.strip_suffix(".exe").unwrap_or(name) {
            "pwsh" | "powershell" => Self::PowerShell,
            "nu" | "elvish" => Self::Other,
            "cmd" if windows => Self::CommandPrompt,
            // As on Unix they are in a `bin`. The `bash.exe` that comes with Windows isn't: it opens WSL, which has
            // paths of its own.
            sh if windows && SH.contains(&sh) && folder.ends_with(r"\bin") => Self::GitBash,
            sh if !windows && SH.contains(&sh) => Self::Posix,
            "fish" if !windows => Self::Fish,
            "csh" | "tcsh" if !windows => Self::Other,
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
    /// Its name has characters that this shell would read otherwise than as part of a name, or that can't be typed.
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
pub struct Destination {
    path: String,
    /// It is on a drive of Windows (`C:/Users/ana`).
    windows: bool,
}

impl Destination {
    /// The folder at `path`, as the file pane writes it: of this computer (`here`), or of a server. Nothing is looked
    /// at.
    pub fn new(path: &str, here: bool) -> Result<Self, Refused> {
        if path.chars().any(char::is_control) {
            return Err(Refused::Characters);
        }
        if !here && on_drive(path.trim_start_matches('/')) {
            return Err(Refused::WindowsServer);
        }
        let on_server = |path: &str| path.starts_with('/') && !path.starts_with("//");
        let path = if here { told_folder(path) } else { on_server(path).then(|| path.to_string()) };
        let path = path.ok_or(Refused::Elsewhere)?;
        Ok(Self { windows: on_drive(&path), path })
    }
}

/// Whether a path starts at a drive of Windows: `C:/Users`, `C:\Users` or `C:` alone.
fn on_drive(path: &str) -> bool {
    match path.as_bytes() {
        [letter, b':', rest @ ..] => letter.is_ascii_alphabetic() && matches!(rest, [] | [b'/' | b'\\', ..]),
        _ => false,
    }
}

/// The line that takes `shell` to a folder, without its Enter. `sure`: no other reads it. Otherwise the name is written
/// so that no shell which may have been started in this one reads more than a name in it.
///
/// A terminal of Windows hands a shell the characters that were typed. Elsewhere a shell gets their bytes, and which
/// characters they are, or whether they are keys of its line editor's, depends on the locale it was started with. So
/// a name with others than ASCII's is written there with their numbers.
fn line(shell: Shell, sure: bool, to: &Destination) -> Result<String, Refused> {
    let path = to.path.as_str();
    let own = if to.windows { path.replace('/', "\\") } else { path.to_string() };
    let plain = path.is_ascii() || (sure && to.windows && shell != Shell::GitBash);
    let for_all = || if plain { quoted_for_all(path) } else { None };
    let name = match shell {
        // Off Windows too it takes a backslash for a `/`, and `::` for the end of the name of what holds the folder.
        Shell::PowerShell if !to.windows && (path.contains('\\') || path.contains("::")) => None,
        Shell::PowerShell if sure && plain => Some(powershell_quoted(&own)),
        Shell::PowerShell if sure => Some(powershell_numbered(path)),
        // Inside double quotes it still reads %…% and, where it is turned on, !…!; others read the last two.
        Shell::CommandPrompt => {
            let read: &[char] = if sure { &['%', '!', '"'] } else { &['%', '!', '"', '$', '`'] };
            (plain && !path.contains(read)).then(|| format!("\"{own}\""))
        }
        Shell::Posix | Shell::GitBash if sure && plain => Some(shell_quote(path)),
        Shell::Fish if sure => Some(fish_quoted(path)),
        Shell::PowerShell | Shell::Other => for_all(),
        // Most likely one of sh's kin; any other makes an error of what they read, whatever the name.
        Shell::Posix | Shell::GitBash | Shell::Fish | Shell::Unknown => {
            for_all().or_else(|| Some(posix_numbered(path)))
        }
    };
    let command = match shell {
        Shell::PowerShell => "Set-Location -LiteralPath",
        Shell::CommandPrompt => "cd /d",
        _ => "cd",
    };
    Ok(format!("{command} {}", name.ok_or(Refused::Characters)?))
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
/// PowerShell, Nushell, Elvish and Command Prompt), if there are any.
fn quoted_for_all(path: &str) -> Option<String> {
    // Read in any quotes by one or the other: an escape, `!` by csh, `%` by Command Prompt, PowerShell's own quotes, and
    // a folder of dots by Nushell, for which `...` is two up.
    let read = |c| matches!(c, '\\' | '!' | '%' | '\u{2018}'..='\u{201e}');
    let dots = |part: &str| part.len() > 2 && part.bytes().all(|b| b == b'.');
    if path.contains(read) || path.split('/').any(dots) {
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
    /// Nothing shows that the shell waits for a command. `looks`: its line looks like an empty prompt.
    Unsure { looks: bool },
}

/// What the system says of the shell of a terminal, nothing being typed to find out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub shell: Shell,
    /// Whether it alone reads what is typed. None when that isn't known.
    pub alone: Option<bool>,
    /// Whether what is typed is handed on key by key, as a shell's line editor needs it, and not only by the line. None
    /// when that isn't known.
    pub keys: Option<bool>,
}

/// What a server is asked for [`Probe::of_server`]. For each terminal of the connection the question comes over: the
/// line `/proc` has of its shell, how the terminal hands on what is typed, and the lines of the programs it listens to.
/// Nothing where the programs of other accounts are hidden, as one of them could be. For `sh`, whichever shell the
/// account has.
pub const ASK_SERVER: &str = "exec sh -c 'exec 2>/dev/null; [ -r /proc/1/stat ] || exit; \
    grep -h \") [A-Za-z] $PPID [^)]*$\" /proc/[0-9]*/stat | while read -r own; do \
    set -- ${own##*) }; [ $5 = 0 ] && continue; printf \"%s\\n\" \"$own\"; \
    stty -a </dev/pts/$(($5 % 256 + $5 / 1048576 * 256)); \
    grep -h \") [A-Za-z] [0-9]* $6 [^)]*$\" /proc/[0-9]*/stat; done'";

impl Probe {
    /// From the programs that read what is typed in a terminal, `own` being the one it was opened with.
    pub fn of(own: u32, reading: &[TerminalProgram], windows: bool) -> Self {
        let shell = |p: &TerminalProgram| Shell::of(&p.file, windows);
        let is_shell = |p: &TerminalProgram| shell(p) != Shell::Unknown;
        let (own, others): (Vec<_>, Vec<_>) = reading.iter().partition(|p| p.id == own);
        let (shell, alone) = match (own.as_slice(), others.as_slice()) {
            ([], []) => (Shell::Unknown, None),
            // It, or a shell that was started in it.
            ([only], []) | ([], [only]) if is_shell(only) => (shell(only), Some(true)),
            // Git's `bash.exe` starts the real one, and waits for it.
            ([launcher], [real]) if is_shell(real) && launches(launcher, real) => (shell(real), Some(true)),
            ([own, ..], _) => (shell(own), None),
            ([], _) => (Shell::Unknown, Some(false)),
        };
        Self { shell, alone, keys: None }
    }

    /// From what a server said to [`ASK_SERVER`].
    pub fn of_server(answer: &str) -> Self {
        let mut lines = answer.lines();
        // What the account's start files print comes first.
        let Some((own, ..)) = lines.find_map(stat_line) else { return Self::default() };
        // What `stty` says has no brackets.
        let (programs, stty): (Vec<_>, Vec<_>) = lines.partition(|l| l.contains(')'));
        let reading = programs.into_iter().map(|l| {
            // Of a program whose name holds a line break only the end is here. And when the connection has another
            // terminal, which one was meant isn't known.
            stat_line(l).map(|(p, ..)| p).filter(|p| p.parent != own.parent || p.id == own.id)
        });
        let Some(reading) = reading.collect::<Option<Vec<_>>>() else { return Self::default() };
        let keys = stty.iter().flat_map(|l| l.split_whitespace()).find_map(|word| match word {
            "-icanon" => Some(true),
            "icanon" => Some(false),
            _ => None,
        });
        Self { keys, ..Self::of(own.id, &reading, false) }
    }
}

/// Whether a program of Windows only started another of the same name from another folder, and waits for it.
fn launches(launcher: &TerminalProgram, real: &TerminalProgram) -> bool {
    let name = |p: &TerminalProgram| p.file.rsplit('\\').next().map(str::to_lowercase);
    real.parent == launcher.id
        && name(real) == name(launcher)
        && !real.file.eq_ignore_ascii_case(&launcher.file)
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
    /// How long nothing was shown. None while nothing was since something was last sent.
    pub quiet: Option<Duration>,
    /// How long ago the system was asked for `probe`.
    pub asked: Duration,
    /// Pastes are asked to be marked, as a shell's line editor does while it waits for a command.
    pub marks_pastes: bool,
}

impl Seen<'_> {
    /// Whether what is shown has settled, and is what the system was asked about.
    fn resting(&self) -> bool {
        self.quiet.is_some_and(|quiet| quiet > self.asked.max(QUIET))
    }
}

/// What to type now to take the shell to a folder, or what came of it instead. `marks`: a paste may be marked.
pub fn to_type(to: &Destination, how: How, seen: &Seen, marks: bool) -> Result<Vec<u8>, Outcome> {
    let line = line(seen.probe.shell, seen.probe.alone == Some(true), to);
    let may = match how {
        How::Run => ready(seen),
        How::Type => may_type(seen),
    };
    if let Err(why) = may {
        return Err(Outcome::Waits { why, line: line.ok() });
    }
    // As a paste where that is asked for: no line editor then helps with its quotes or completes a word.
    let mut bytes = paste::encode(&line.map_err(Outcome::Refused)?, marks && seen.marks_pastes);
    if how == How::Run {
        bytes.push(b'\r');
    }
    Ok(bytes)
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
    let typed = s.typed || area.at_mark().is_some_and(|(_, typed)| !typed.trim().is_empty());
    match empty_prompt(s, area).filter(|_| s.resting()) {
        Some(sure) if sure && s.probe.alone == Some(true) && !typed && !s.running => Ok(()),
        Some(_) => Err(Wait::Unsure { looks: true }),
        None if typed => Err(Wait::Typed),
        None if s.running || !s.resting() => Err(Wait::Busy),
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

/// Whether the line is a prompt with nothing after it: None when it isn't, and if so whether it is sure to be the
/// shell's, not a question that a command of the shell's own asks (`read -p 'Name> '`), which the system knows nothing
/// of.
fn empty_prompt(s: &Seen, area: &InputArea) -> Option<bool> {
    // Text after the cursor or under its line may be typed, or what some shells show there by themselves: at the
    // window's edge it is a right prompt, if nothing was typed.
    let clear = (area.after_blank || (area.after_at_edge && !s.typed)) && area.below_blank;
    if let Some((prompt, rest)) = area.at_mark() {
        // Anything can send the mark, but not have a line editor wait.
        let empty = rest.trim().is_empty() && !goes_on(prompt) && (clear || !s.typed);
        return empty.then_some(s.probe.keys != Some(false));
    }
    let before = area.before.as_str();
    if clear && own_prompt(s.probe.shell, before) {
        return Some(true);
    }
    let (prompt, rest) = before.split_at_checked(prompt_end(before, false).filter(|_| clear)?)?;
    if !rest.trim().is_empty() || goes_on(prompt) {
        return None;
    }
    Some(match s.probe.shell {
        // Their own questions are asked by the same line editor.
        Shell::PowerShell | Shell::CommandPrompt => false,
        Shell::Fish if prompt == "read> " => false,
        // The answer to a question is read by the line, and with nothing asked of the terminal.
        _ => s.probe.keys.unwrap_or(s.marks_pastes),
    })
}

/// Whether the line is, to the letter, the prompt that a shell shows as long as nobody gives it another.
fn own_prompt(shell: Shell, line: &str) -> bool {
    let folder = match shell {
        Shell::CommandPrompt => line.trim_end().strip_suffix('>').filter(|folder| on_drive(folder)),
        Shell::PowerShell => line.strip_prefix("PS ").and_then(|l| l.strip_suffix("> ")),
        _ => return matches!(line, "$ " | "# "),
    };
    // What stands after a prompt may end as one does.
    folder.is_some_and(|folder| !folder.is_empty() && !folder.contains('>'))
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

    /// The shells that can be known, and what one that isn't gets.
    const UNIX: [Shell; 4] = [Shell::Posix, Shell::Fish, Shell::PowerShell, Shell::Other];
    const WINDOWS: [Shell; 4] = [Shell::PowerShell, Shell::CommandPrompt, Shell::GitBash, Shell::Other];

    /// A folder on a drive of Windows, or as any other system has it.
    fn folder(path: &str) -> Destination {
        Destination { path: path.into(), windows: on_drive(path) }
    }
    /// The line for a shell that alone reads it.
    fn to(shell: Shell, path: &str) -> Result<String, Refused> {
        line(shell, true, &folder(path))
    }
    /// The line for one that may have started another.
    fn perhaps(shell: Shell, path: &str) -> Result<String, Refused> {
        line(shell, false, &folder(path))
    }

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
            assert_eq!(Shell::of(name, false), shell, "{name}");
        }
        for (file, shell) in [
            (r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", Shell::PowerShell),
            (r"C:\Program Files\PowerShell\7\PWSH.EXE", Shell::PowerShell),
            (r"C:\Windows\System32\cmd.exe", Shell::CommandPrompt),
            (r"C:\Program Files\Git\bin\bash.exe", Shell::GitBash),
            (r"C:\msys64\usr\bin\zsh.exe", Shell::GitBash),
            (r"C:\Tools\nu.exe", Shell::Other),
            // It opens WSL.
            (r"C:\Windows\System32\bash.exe", Shell::Unknown),
            (r"C:\Program Files\WindowsApps\WSL_2_x64\bash.exe", Shell::Unknown),
            (r"C:\Windows\System32\wsl.exe", Shell::Unknown),
            ("cmd.exe", Shell::Unknown),
        ] {
            assert_eq!(Shell::of(file, true), shell, "{file}");
        }
        for other in ["xonsh", "python3", "tmux: client", "my bash", "cmd", ""] {
            assert_eq!(Shell::of(other, false), Shell::Unknown, "{other}");
        }
    }

    #[test]
    fn posix_shells_get_the_name_as_one_word() {
        let l = |f: &str| to(Shell::Posix, f);
        assert_eq!(l("/var/log"), Ok("cd /var/log".into()));
        assert_eq!(l("/"), Ok("cd /".into()));
        assert_eq!(l("/srv/my files"), Ok("cd '/srv/my files'".into()));
        assert_eq!(l("/tmp/John's"), Ok(r"cd '/tmp/John'\''s'".into()));
        // What a shell would run or expand stays a name.
        assert_eq!(
            l("/tmp/$(rm -rf ~);`id`&|<>*?[x]{a,b}~!#\"\\"),
            Ok("cd '/tmp/$(rm -rf ~);`id`&|<>*?[x]{a,b}~!#\"\\'".into())
        );
        assert_eq!(l("/tmp/'; rm -rf ~; '"), Ok(r"cd '/tmp/'\''; rm -rf ~; '\'''".into()));
        // Those of Windows read its own paths.
        assert_eq!(to(Shell::GitBash, "C:/Program Files/it's"), Ok(r"cd 'C:/Program Files/it'\''s'".into()));
        assert_eq!(to(Shell::GitBash, "E:/"), Ok("cd E:/".into()));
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
        assert_eq!(perhaps(Shell::Unknown, "/é"), Ok(r#"cd "$(printf '/\303\251')""#.into()));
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
        assert_eq!(l("D:/"), Ok(r"Set-Location -LiteralPath 'D:\'".into()));
        // Each of the quotes PowerShell takes for a single one, doubled; wildcards and variables stay names.
        assert_eq!(
            l("C:/a'b\u{2019}c\u{2018}d/[x]*$env:PATH`"),
            Ok("Set-Location -LiteralPath 'C:\\a''b\u{2019}\u{2019}c\u{2018}\u{2018}d\\[x]*$env:PATH`'"
                .into())
        );
        assert_eq!(l("/var/it's $x"), Ok("Set-Location -LiteralPath '/var/it''s $x'".into()));
        for no in ["/var/a\\b", "/var/a::b", "/é/a\\b", "/é::b"] {
            assert_eq!(l(no), Err(Refused::Characters), "{no}");
        }
    }

    #[test]
    fn command_prompt_changes_drive_and_refuses_what_it_would_expand() {
        let l = |f: &str| to(Shell::CommandPrompt, f);
        assert_eq!(l("D:/My Files/a&b|c^d(e)$f`"), Ok(r#"cd /d "D:\My Files\a&b|c^d(e)$f`""#.into()));
        assert_eq!(l("C:/"), Ok(r#"cd /d "C:\""#.into()));
        assert_eq!(l("C:/100%PATH%"), Err(Refused::Characters));
        assert_eq!(l("C:/wow!"), Err(Refused::Characters));
    }

    #[test]
    fn where_another_shell_may_read_the_line_it_holds_only_what_every_shell_reads_alike() {
        let every = |f: &str| perhaps(Shell::Unknown, f);
        for (path, quoted) in [
            ("/var/log", "'/var/log'"),
            ("C:/Users/ana", "'C:/Users/ana'"),
            ("/srv/a $b `c` ;(x) *?[y]~#=,", "'/srv/a $b `c` ;(x) *?[y]~#=,'"),
            ("/home/ana/John's files", "\"/home/ana/John's files\""),
            // Single quotes are none to Command Prompt.
            ("C:/R&D/a^b", "\"C:/R&D/a^b\""),
            ("/srv/..a/b..", "'/srv/..a/b..'"),
        ] {
            assert_eq!(every(path), Ok(format!("cd {quoted}")));
            for shell in [Shell::Posix, Shell::Fish, Shell::GitBash, Shell::Other] {
                assert_eq!(perhaps(shell, path), every(path), "{shell:?}");
            }
            assert_eq!(perhaps(Shell::PowerShell, path), Ok(format!("Set-Location -LiteralPath {quoted}")));
        }
        assert_eq!(perhaps(Shell::CommandPrompt, "C:/R&D/it's"), Ok(r#"cd /d "C:\R&D\it's""#.into()));
        // No quotes do for these. Where it may be PowerShell, a POSIX shell's `\'` ends the text: what that gets instead
        // is an error at worst.
        for no in [
            "/x/it's $HOME",
            "/x/a\\b",
            "/x/wow!",
            "/x/100%",
            "/x/a \"b\" & c",
            "/x/'; id; '\"",
            "/x/'`id`",
            "/x/.../y",
            "/x/\u{2019}; id; \u{2019}",
        ] {
            assert_eq!(perhaps(Shell::Other, no), Err(Refused::Characters), "{no}");
            assert_eq!(perhaps(Shell::PowerShell, no), Err(Refused::Characters), "{no}");
            let numbered = every(no).unwrap();
            let name = numbered.strip_prefix("cd \"$(printf '").and_then(|l| l.strip_suffix("')\"")).unwrap();
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || " /:._-\\".contains(c)), "{name}");
        }
        // What Command Prompt takes for a name in double quotes runs in others.
        for no in ["C:/$(id)", "C:/`id`", "C:/é"] {
            assert!(to(Shell::CommandPrompt, no).is_ok(), "{no}");
            assert_eq!(perhaps(Shell::CommandPrompt, no), Err(Refused::Characters), "{no}");
        }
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
        for no in ["/tmp/a\nrm -rf ~", "/tmp/a\rb", "/tmp/\x1b[200~", "/tmp/\x03", "/tmp/\u{9b}x", "C:/a\tb"]
        {
            for here in [true, false] {
                assert_eq!(Destination::new(no, here), Err(Refused::Characters), "{no:?}");
            }
        }
        // Nor anything a line editor could take for a key: outside Windows' own shells only ASCII is typed.
        for name in ["é", "\u{202e}", "ã touch x #", "日本", "\u{2019}; id; \u{2019}", "a\u{301}"] {
            for (path, shells) in [(format!("/srv/{name}"), UNIX), (format!("C:/{name}"), WINDOWS)] {
                for (shell, sure) in shells.into_iter().flat_map(|s| [(s, true), (s, false)]) {
                    let Ok(line) = line(shell, sure, &folder(&path)) else { continue };
                    let characters = shells == WINDOWS && sure && shell != Shell::GitBash;
                    assert!(!line.chars().any(char::is_control), "{shell:?} {line}");
                    assert_eq!(line.is_ascii(), !characters, "{shell:?} {line}");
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
    /// At rest, in a shell that alone reads what is typed, with its line editor.
    fn seen(shell: Shell, area: &InputArea) -> Seen<'_> {
        Seen {
            probe: Probe { shell, alone: Some(true), keys: Some(true) },
            area: Some(area),
            secret: false,
            setting_up: false,
            running: false,
            typed: false,
            quiet: Some(Duration::from_secs(1)),
            asked: Duration::from_millis(20),
            marks_pastes: false,
        }
    }

    #[test]
    fn a_line_is_typed_as_a_paste_where_that_is_asked_for_and_runs_only_with_its_enter() {
        let (to, a) = (folder("/x y"), area("$ "));
        let s = seen(Shell::Posix, &a);
        assert_eq!(to_type(&to, How::Run, &s, true).unwrap(), b"cd '/x y'\r");
        assert_eq!(to_type(&to, How::Type, &s, true).unwrap(), b"cd '/x y'");
        let marks = Seen { marks_pastes: true, ..s };
        assert_eq!(to_type(&to, How::Run, &marks, true).unwrap(), b"\x1b[200~cd '/x y'\x1b[201~\r");
        assert_eq!(to_type(&to, How::Type, &marks, true).unwrap(), b"\x1b[200~cd '/x y'\x1b[201~");
        // Not where the person turned that off.
        assert_eq!(to_type(&to, How::Run, &marks, false).unwrap(), b"cd '/x y'\r");
    }

    #[test]
    fn what_cannot_be_typed_now_is_offered_as_a_line_if_the_name_allows_one() {
        let a = area("$ ");
        let busy = Seen { probe: Probe { alone: Some(false), ..Probe::default() }, ..seen(Shell::Other, &a) };
        let waits = |line: Option<&str>| Outcome::Waits { why: Wait::Busy, line: line.map(Into::into) };
        assert_eq!(to_type(&folder("/x y"), How::Run, &busy, true), Err(waits(Some("cd '/x y'"))));
        let no = folder("/x/wow!");
        let tcsh = Seen { probe: Probe { shell: Shell::Other, ..busy.probe }, ..busy };
        assert_eq!(to_type(&no, How::Run, &tcsh, true), Err(waits(None)));
        assert_eq!(
            to_type(&no, How::Run, &seen(Shell::Other, &a), true),
            Err(Outcome::Refused(Refused::Characters))
        );
    }

    #[test]
    fn it_runs_only_at_an_empty_prompt_of_a_shell_that_alone_reads_what_is_typed() {
        for (shell, prompt) in [
            (Shell::Posix, "ana@web:~$ "),
            (Shell::Posix, "[root@web log]# "),
            (Shell::Posix, "web% "),
            (Shell::Posix, "$ "),
            (Shell::Fish, "ana@web ~> "),
            (Shell::PowerShell, r"PS C:\Users\ana> "),
            (Shell::PowerShell, r"PS D:\C# Projects> "),
            (Shell::PowerShell, "PS /home/ana> "),
            (Shell::CommandPrompt, r"C:\Users\ana>"),
            (Shell::CommandPrompt, r"D:\>"),
            (Shell::GitBash, "$ "),
            (Shell::Other, "web> "),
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
    }

    /// A command of the shell's own asks: to the system nothing but the shell runs.
    #[test]
    fn a_question_of_the_shell_itself_is_not_taken_for_its_prompt() {
        let looks = Err(Wait::Unsure { looks: true });
        for shell in [Shell::Posix, Shell::Fish, Shell::GitBash, Shell::Other] {
            for question in ["Name> ", "root@db:~# ", "Go on? [y/n] % "] {
                let a = area(question);
                let s = seen(shell, &a);
                // Its answer is read by the line, or nothing else shows that a line editor waits.
                for (keys, marks_pastes) in [(Some(false), false), (Some(false), true), (None, false)] {
                    let s = Seen { probe: Probe { keys, ..s.probe }, marks_pastes, ..s };
                    assert_eq!((ready(&s), may_type(&s)), (looks, Ok(())), "{shell:?} {question}");
                }
                let s = Seen { probe: Probe { keys: None, ..s.probe }, marks_pastes: true, ..s };
                assert_eq!(ready(&s), Ok(()), "{shell:?} {question}");
            }
        }
        for (shell, question) in [
            // These ask with the line editor that reads their commands, so only their own prompt will do.
            (Shell::PowerShell, "Name> "),
            (Shell::PowerShell, "~\u{276f} "),
            (Shell::PowerShell, r"[web]: PS C:\Users\ana> "),
            (Shell::PowerShell, r"PS C:\>> "),
            (Shell::CommandPrompt, "Name> "),
            (Shell::Fish, "read> "),
        ] {
            let a = area(question);
            for (keys, marks_pastes) in [(Some(true), true), (None, true), (None, false)] {
                let s = seen(shell, &a);
                let s = Seen { probe: Probe { keys, ..s.probe }, marks_pastes, ..s };
                assert_eq!((ready(&s), may_type(&s)), (looks, Ok(())), "{shell:?} {question}");
            }
        }
        // The shell marked that a command runs, or something was typed that left the line empty.
        let a = area("$ ");
        let s = seen(Shell::Posix, &a);
        for s in [Seen { running: true, ..s }, Seen { typed: true, ..s }] {
            assert_eq!((ready(&s), may_type(&s)), (looks, Ok(())));
        }
    }

    #[test]
    fn a_line_that_is_not_an_empty_prompt_is_left_alone() {
        for (shell, before) in [
            // Text a tool put there: the person sent nothing after their last Enter.
            (Shell::Posix, "ana@web:~$ rm -r "),
            (Shell::Posix, "$ echo a > "),
            (Shell::PowerShell, r"PS C:\> rm x"),
            (Shell::PowerShell, r"PS C:\x> Name> "),
            // The rest of a command is asked for, or a choice.
            (Shell::Posix, "> "),
            (Shell::Posix, "quote> "),
            (Shell::Posix, "for then cmdsubst dquote> "),
            (Shell::Posix, "?# "),
            (Shell::PowerShell, ">> "),
            // The line of a batch file that waits for an answer, or what such a line shows.
            (Shell::CommandPrompt, r"C:\Users\ana>set /p x=Name: "),
            (Shell::CommandPrompt, r"C:\Users\ana>set /p x=Name>"),
            (Shell::CommandPrompt, "Name: "),
            (Shell::CommandPrompt, "More? "),
            (Shell::CommandPrompt, "a>"),
            (Shell::Posix, "Name: "),
            (Shell::Posix, "\u{279c}  ~ "),
            (Shell::Posix, ""),
        ] {
            let a = area(before);
            let s = seen(shell, &a);
            for (s, why) in [
                (s, Wait::Unsure { looks: false }),
                (Seen { typed: true, ..s }, Wait::Typed),
                (Seen { running: true, ..s }, Wait::Busy),
            ] {
                assert_eq!((ready(&s), may_type(&s)), (Err(why), Err(why)), "{before:?}");
            }
        }
        for (shell, before) in [(Shell::Posix, "$ "), (Shell::CommandPrompt, r"C:\>")] {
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
            let s = seen(shell, &a);
            assert_eq!(ready(&s), Ok(()));
            // Once something was typed, it may be that.
            let s = Seen { typed: true, ..s };
            assert_eq!((ready(&s), may_type(&s)), (Err(Wait::Typed), Err(Wait::Typed)));
        }
    }

    #[test]
    fn a_prompt_the_shell_marks_can_look_like_anything() {
        for after_at_edge in [false, true] {
            let a = InputArea { after_blank: false, after_at_edge, ..marked("\u{279c}  ~ ", "") };
            let s = seen(Shell::Posix, &a);
            assert_eq!(ready(&s), Ok(()));
            assert_eq!(ready(&Seen { probe: Probe { keys: None, ..s.probe }, ..s }), Ok(()));
            // Once something was typed, what stands after the cursor may be that.
            let s = Seen { typed: true, ..s };
            assert_eq!((ready(&s), may_type(&s)), (Err(Wait::Typed), Err(Wait::Typed)));
        }
        // What is typed after it is seen, whoever put it there.
        let a = marked("\u{279c}  ~ ", "git st");
        assert_eq!(ready(&seen(Shell::Posix, &a)), Err(Wait::Typed));
        assert_eq!(may_type(&seen(Shell::Posix, &a)), Err(Wait::Typed));
        // Anything can send the mark: by itself it runs nothing.
        let a = marked("$ ", "");
        let s = seen(Shell::Posix, &a);
        for (probe, why) in [
            (Probe::default(), Wait::Unsure { looks: true }),
            (Probe { keys: Some(false), ..s.probe }, Wait::Unsure { looks: true }),
            (Probe { alone: Some(false), ..s.probe }, Wait::Busy),
        ] {
            assert_eq!(ready(&Seen { probe, ..s }), Err(why));
        }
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
            (Seen { quiet: None, ..ok }, Wait::Busy),
            // Not on the screen yet.
            (Seen { typed: true, quiet: None, ..ok }, Wait::Typed),
        ] {
            assert_eq!((ready(&s), may_type(&s)), (Err(why), Err(why)));
        }
    }

    #[test]
    fn a_prompt_counts_once_it_has_settled_and_only_if_nothing_was_shown_since_the_system_was_asked() {
        let a = area("$ ");
        let ms = Duration::from_millis;
        for (quiet, asked, may) in [
            // Only just shown: more may follow.
            (QUIET, ms(1), Err(Wait::Busy)),
            (QUIET + ms(1), ms(1), Ok(())),
            // Shown after the question, or at the same moment, however long ago that is by now.
            (ms(4_999), ms(5_000), Err(Wait::Busy)),
            (ms(5_000), ms(5_000), Err(Wait::Busy)),
            (ms(5_001), ms(5_000), Ok(())),
        ] {
            let s = Seen { quiet: Some(quiet), asked, ..seen(Shell::Posix, &a) };
            assert_eq!((ready(&s), may_type(&s)), (may, may), "{quiet:?} {asked:?}");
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
        assert_eq!(of(std::slice::from_ref(&zsh)), (Shell::Posix, Some(true)));
        // A shell started in it, which reads now; or any other program.
        assert_eq!(of(&[program(21, 20, "fish")]), (Shell::Fish, Some(true)));
        for other in ["sleep", "python3", "ssh", "tmux: client", "sudo", ""] {
            assert_eq!(of(&[program(21, 20, other)]), (Shell::Unknown, Some(false)), "{other}");
        }
        assert_eq!(of(&[program(21, 20, "bash"), program(22, 21, "cat")]), (Shell::Unknown, Some(false)));
        // Without job control, what it started reads along with it: which of them, the system doesn't say.
        assert_eq!(of(&[zsh.clone(), program(21, 20, "python3")]), (Shell::Posix, None));
        assert_eq!(of(&[zsh, program(21, 20, "zsh")]), (Shell::Posix, None));
        // Not a shell that is known, or nothing at all.
        assert_eq!(of(&[program(20, 9, "xonsh")]), (Shell::Unknown, None));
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
        assert_eq!(of(&[bash.clone(), program(21, 20, usr)]), (Shell::GitBash, Some(true)));
        for other in [
            // It was started in the shell: by its own file, by another, or by something that has ended.
            &[program(21, 20, bin)] as &[_],
            &[program(21, 20, r"C:\Program Files\Git\usr\bin\sleep.exe")],
            &[program(21, 7, usr)],
            &[program(21, 20, usr), program(22, 21, r"C:\Program Files\Git\usr\bin\ssh.exe")],
        ] {
            let all: Vec<_> = std::iter::once(&bash).chain(other).cloned().collect();
            assert_eq!(of(&all), (Shell::GitBash, None), "{other:?}");
        }
        let tool = [program(20, 9, r"C:\Tools\tool.exe"), program(21, 20, r"C:\Tools\1.2\tool.exe")];
        assert_eq!(of(&tool), (Shell::Unknown, None));
    }

    #[test]
    fn a_server_says_what_reads_in_the_terminal_of_the_connection() {
        let line = |id: u32, name: &str, parent: u32, group: u32, front: u32| {
            format!("{id} ({name}) S {parent} {group} 4242 34816 {front} 4194560 0 0\n")
        };
        let stty =
            |icanon: &str| format!("speed 38400 baud; rows 40; columns 160;\nisig {icanon} iexten echo\n");
        let bash = |front| line(4242, "bash", 4200, 4242, front);
        let is = |shell, alone, keys| Probe { shell, alone, keys };
        // What the account's start files print comes first.
        let idle = format!("Welcome (back)\n{}{}{}", bash(4242), stty("-icanon"), bash(4242));
        assert_eq!(Probe::of_server(&idle), is(Shell::Posix, Some(true), Some(true)));
        let asks = format!("{}{}{}", bash(4242), stty("icanon"), bash(4242));
        assert_eq!(Probe::of_server(&asks), is(Shell::Posix, Some(true), Some(false)));
        // Its terminal can't be asked how it hands on what is typed.
        assert_eq!(Probe::of_server(&bash(4242).repeat(2)), is(Shell::Posix, Some(true), None));
        let sleeps = format!("{}{}{}", bash(5000), stty("icanon"), line(5000, "sleep", 4242, 5000, 5000));
        assert_eq!(Probe::of_server(&sleeps), is(Shell::Unknown, Some(false), Some(false)));
        // A program can call itself anything.
        let odd = format!("{}{}", bash(5000), line(5000, "-icanon bash) S", 4242, 5000, 5000));
        assert_eq!(Probe::of_server(&odd), is(Shell::Unknown, Some(false), None));
        // Two terminals on one connection: which one is meant isn't known.
        let zsh = line(4300, "zsh", 4200, 4300, 4300);
        assert_eq!(Probe::of_server(&format!("{idle}{zsh}{zsh}")), Probe::default());
        // Something reads along with the shell, and a line break in its name leaves only the end of it here.
        for end in ["b", "-icanon b", "(b"] {
            let half = format!("{end}) S 4242 4242 4242 34816 4242 4194560 0 0\n");
            for all in [format!("{idle}{half}"), format!("{}{}{half}{0}", bash(4242), stty("-icanon"))] {
                assert_eq!(Probe::of_server(&all), Probe::default(), "{end}");
            }
        }
        for nothing in ["", "sh: 1: grep: not found\n", "Welcome\n"] {
            assert_eq!(Probe::of_server(nothing), Probe::default(), "{nothing:?}");
        }
    }
}
