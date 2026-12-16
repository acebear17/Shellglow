// SPDX-License-Identifier: GPL-3.0-only
//! Takes a shell command apart so every piece can be checked. It never runs anything. Whatever it can't
//! fully understand is reported as a doubt, and a doubt means a person is asked at best.

use super::paths;
use std::collections::BTreeSet;

/// The shell a command will meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Shell {
    Posix,
    Windows,
    #[default]
    Unknown,
}

/// One simple command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its words without quotes, joined by single spaces.
    pub text: String,
    pub words: Vec<String>,
}

impl Part {
    fn new(words: Vec<String>) -> Self {
        Self { text: words.join(" "), words }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Analysis {
    /// Every simple command, including those inside `$( )`, backticks and brackets.
    pub parts: Vec<Part>,
    /// Other commands hidden in the words (`sudo rm`, `sh -c "rm"`), for deny rules only.
    pub hidden: Vec<Part>,
    /// Every piece again without its first word, its first two, and so on: deny rules see through any program
    /// that starts another one, known or not.
    pub tails: Vec<String>,
    /// Words of the command as typed, with backslashes read as folder separators.
    pub raw_words: Vec<String>,
    /// Why the command can't be fully understood.
    pub doubts: BTreeSet<&'static str>,
}

const MAX_DEPTH: usize = 6;

const ANYTHING: &str = "it runs a program that can do anything";
const GRAMMAR_DOUBT: &str = "it uses shell grammar that can't be checked";
const WILDCARDS: &str = "it uses wildcards";
const UNKNOWN_SHELL: &str = "the server's shell isn't known";
const CONTINUED: &str = "it goes on over several lines";
const QUOTES: &str = "its quotes don't match";
const BRACKETS: &str = "its brackets don't match";
const SPREAD: &str = "it has text spread over several lines";
const NESTED: &str = "it is nested too deeply";
const SUBSTITUTION: &str = "it uses the output of another command";

/// Programs that run text or files we can't look into, or fetch, change or encode files in their own way.
const OPAQUE: &[&str] = &[
    "sh",
    "bash",
    "dash",
    "zsh",
    "ksh",
    "mksh",
    "fish",
    "csh",
    "tcsh",
    "ash",
    "rbash",
    "busybox",
    "toybox",
    "xargs",
    "sem",
    "entr",
    "ii",
    "icm",
    "saps",
    "start-process",
    "invoke-command",
    "invoke-item",
    "eval",
    "source",
    ".",
    "alias",
    "trap",
    "exec",
    "enable",
    "hash",
    "bind",
    "complete",
    "coproc",
    "fc",
    "node",
    "nodejs",
    "deno",
    "bun",
    "tclsh",
    "wish",
    "expect",
    "osascript",
    "r",
    "rscript",
    "julia",
    "ghci",
    "irb",
    "erl",
    "elixir",
    "iex",
    "scala",
    "groovy",
    "jshell",
    "java",
    "dotnet",
    "mono",
    "go",
    "cargo",
    "make",
    "gmake",
    "cmake",
    "ninja",
    "npm",
    "npx",
    "yarn",
    "pnpm",
    "pip",
    "pip3",
    "pipx",
    "uv",
    "uvx",
    "gem",
    "awk",
    "gawk",
    "mawk",
    "nawk",
    "vi",
    "vim",
    "nvim",
    "view",
    "ex",
    "ed",
    "emacs",
    "nano",
    "pico",
    "less",
    "more",
    "man",
    "most",
    "gdb",
    "lldb",
    "strace",
    "ltrace",
    "ssh",
    "slogin",
    "rsh",
    "telnet",
    "nc",
    "ncat",
    "netcat",
    "socat",
    "screen",
    "tmux",
    "script",
    "docker",
    "podman",
    "nerdctl",
    "kubectl",
    "oc",
    "lxc",
    "machinectl",
    "nsenter",
    "unshare",
    "su",
    "runuser",
    "chroot",
    "systemd-run",
    "at",
    "batch",
    "crontab",
    "parallel",
    "watch",
    "ansible",
    "ansible-playbook",
    "salt",
    "mysql",
    "mariadb",
    "psql",
    "sqlite3",
    "mongo",
    "mongosh",
    "redis-cli",
    "powershell",
    "pwsh",
    "cmd",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "wsl",
    "invoke-expression",
    "wmic",
    "certutil",
    "schtasks",
    "bitsadmin",
    "forfiles",
    "start",
    "call",
    "openssl",
    "gpg",
    "age",
    "sops",
    "rsync",
    "scp",
    "sftp",
    "ftp",
    "lftp",
    "curl",
    "wget",
    "ln",
    "mount",
    "base64",
    "xxd",
    "uudecode",
];

const OPAQUE_FAMILIES: &[&str] = &["python", "pypy", "php", "perl", "ruby", "lua"];

/// Programs that run the rest of their line as another command.
const WRAPPERS: &[&str] = &[
    "sudo",
    "doas",
    "env",
    "nohup",
    "nice",
    "ionice",
    "time",
    "timeout",
    "stdbuf",
    "setsid",
    "command",
    "builtin",
    "exec",
    "xargs",
    "unbuffer",
    "flock",
    "taskset",
    "chrt",
    "numactl",
    "pkexec",
    "gosu",
    "find",
    "fd",
    "cpulimit",
    "catchsegv",
    "ssh",
    "su",
    "runuser",
    "chroot",
    "docker",
    "podman",
    "kubectl",
    "watch",
    "parallel",
    "busybox",
    "toybox",
    "strace",
    "ltrace",
    "nsenter",
    "unshare",
    "systemd-run",
    "script",
    "start",
    "cmd",
    "wsl",
    "tmux",
    "screen",
    "lxc",
    "eval",
    "setarch",
    "linux32",
    "linux64",
    "systemd-inhibit",
    "prlimit",
    "chronic",
    "setpriv",
    "capsh",
    "runcon",
    "chpst",
    "cgexec",
    "firejail",
    "bwrap",
    "fakeroot",
    "faketime",
    "eatmydata",
    "torsocks",
    "proxychains",
    "proxychains4",
    "dbus-run-session",
    "xvfb-run",
    "rlwrap",
    "gtimeout",
    "iex",
    "sem",
    "entr",
];

/// More words than this in one piece, and deny rules can't be tried on each.
const MAX_TAILS: usize = 256;

/// Words that start shell grammar we don't follow.
const GRAMMAR: &[&str] = &["if", "while", "until", "for", "case", "select", "function", "coproc", "[["];
const KEYWORDS: &[&str] =
    &["do", "then", "else", "elif", "if", "while", "until", "!", "{", "}", "done", "fi", "esac"];

/// Whether a shell would wait for the rest of this after Enter.
pub fn is_unfinished(text: &str, shell: Shell) -> bool {
    let text = text.trim_end_matches(['\n', '\r']);
    if text.ends_with(['\\', '|', '^', '`', '&', '(', '{', ',']) {
        return true;
    }
    if shell == Shell::Windows {
        return text.matches(['"', '\'']).count() % 2 == 1;
    }
    let a = analyse(text, shell);
    [QUOTES, BRACKETS, SPREAD, GRAMMAR_DOUBT].iter().any(|d| a.doubts.contains(d))
}

/// Whether typed text comes with keys that change the line before Enter (Backspace, Delete, Ctrl keys, Escape
/// sequences such as arrows). The shell applies those keys, so what it runs is not the text that was checked.
/// Keys sent on their own (a lone Ctrl-C, an arrow) and Enter or Tab after text are not counted.
pub fn edits_line(text: &str) -> bool {
    // Ctrl-C at the very end throws the whole line away rather than changing it.
    let text = text.strip_suffix('\u{3}').unwrap_or(text);
    let (mut keys, mut typed) = (false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => {
                keys = true;
                // A whole sequence is one key: ESC [ ... final, ESC O x, or ESC and one character.
                if let Some('[' | 'O') = chars.next() {
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
            }
            '\n' | '\r' | '\t' => {}
            c if c.is_control() => keys = true,
            c if !c.is_whitespace() => typed = true,
            _ => {}
        }
        if keys && typed {
            return true;
        }
    }
    false
}

/// The name of a program without its folder and Windows ending, in lower case.
pub fn program(word: &str) -> String {
    let name = word.replace('\\', "/");
    let name = name.rsplit('/').next().unwrap_or("").to_lowercase();
    for end in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(n) = name.strip_suffix(end) {
            return n.to_string();
        }
    }
    name
}

/// The names a word may start a program by: `cmd/c` starts `cmd`, and `./x/rm` starts `rm`.
fn names(word: &str) -> Vec<String> {
    let mut all = vec![program(word)];
    // zsh reads `=name` as the program's path; `{a,b}` is two programs.
    let plain = word.strip_prefix('=').filter(|w| !w.is_empty()).unwrap_or(word);
    for word in paths::expand_braces(plain) {
        all.push(program(&word));
        if !word.starts_with(['/', '.', '~', '\\'])
            && let Some((first, _)) = word.split_once('/')
            && !first.is_empty()
        {
            all.push(program(first));
        }
    }
    all.dedup();
    all
}

fn is_redirect(word: &str) -> bool {
    !word.is_empty() && word.contains(['<', '>']) && word.chars().all(|c| "<>&|".contains(c))
}

/// The words without redirections and without the variables set in front of them: what really is started.
fn bare(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut it = words.iter();
    while let Some(w) = it.next() {
        if is_redirect(w) {
            let _ = it.next();
            let is_number = |w: &String| w.chars().all(|c| c.is_ascii_digit()) || w.starts_with('{');
            let _ = out.pop_if(|w| is_number(w));
        } else if !(out.is_empty() && is_assignment(w)) {
            out.push(w.clone());
        }
    }
    out
}

/// A program named by where it is, somewhere a file could have been put.
fn is_stray(word: &str) -> bool {
    const SYSTEM: &[&str] =
        &["/bin/", "/sbin/", "/usr/bin/", "/usr/sbin/", "/usr/local/bin/", "/usr/local/sbin/"];
    let w = word.replace('\\', "/");
    if !w.contains('/') || w.split('/').any(|p| p == "..") {
        return w.contains('/');
    }
    let inside = |folder: &str| w.strip_prefix(folder).is_some_and(|rest| !rest.contains('/'));
    !SYSTEM.iter().any(|f| inside(f)) && !w.to_lowercase().starts_with("c:/windows/system32/")
}

/// Whether it reads, or takes along, whatever is in a folder: files with keys are never named then.
fn reads_all(name: &str, words: &[String]) -> bool {
    let long = |list: &[&str]| words.iter().skip(1).any(|w| list.iter().any(|o| w.starts_with(o)));
    let short = |letters: &str| {
        let options = words.iter().skip(1).filter(|w| w.starts_with('-') && !w.starts_with("--"));
        options.into_iter().any(|w| w.chars().any(|c| letters.contains(c)))
    };
    match name {
        "grep" | "egrep" | "fgrep" => {
            short("rR") || long(&["--recursive", "--dereference-recursive", "--directories"])
        }
        "zgrep" | "bzgrep" | "xzgrep" => short("rR"),
        "cp" | "install" | "ln" => short("rRa") || long(&["--recursive", "--archive"]),
        "rg" | "ag" | "ack" | "rgrep" | "tar" | "gtar" | "bsdtar" | "zip" | "7z" | "7za" | "cpio" | "pax"
        | "dd" | "findstr" | "robocopy" | "xcopy" | "select-string" | "sls" | "compress-archive" => true,
        _ => false,
    }
}

fn is_opaque(name: &str) -> bool {
    OPAQUE.contains(&name) || OPAQUE_FAMILIES.iter().any(|f| name.starts_with(f))
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(n, _)| {
        let n = n.trim_end_matches('+').split('[').next().unwrap_or("");
        !n.is_empty()
            && !n.starts_with(|c: char| c.is_ascii_digit())
            && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// Take a command apart.
pub fn analyse(command: &str, shell: Shell) -> Analysis {
    let mut a = Analysis::default();
    analyse_into(command, shell, 0, false, &mut a);
    a.raw_words = command
        .split(|c: char| c.is_whitespace() || "\"';|&()`<>".contains(c))
        .filter(|w| !w.is_empty())
        .map(|w| w.replace('\\', "/"))
        .collect();
    if a.parts.is_empty() {
        a.doubts.insert("there is no command in it");
    }
    a
}

fn analyse_into(command: &str, shell: Shell, depth: usize, hidden: bool, a: &mut Analysis) {
    if depth > MAX_DEPTH {
        a.doubts.insert(NESTED);
        return;
    }
    if command.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        a.doubts.insert("it has control characters in it");
    }
    if command.chars().any(is_invisible) {
        a.doubts.insert("it has invisible characters in it");
    }
    let parts = match shell {
        Shell::Windows => split_windows(command, a),
        Shell::Posix | Shell::Unknown => {
            let chars = command.chars().collect();
            let unknown = shell == Shell::Unknown;
            let mut s = Splitter { chars, at: 0, depth, unknown, parts: Vec::new(), a };
            s.list(None);
            s.parts
        }
    };
    for words in parts {
        // zsh reads a first word `=name` as the program's path, so it is never simply allowed.
        if shell == Shell::Posix && words.first().is_some_and(|w| w.len() > 1 && w.starts_with('=')) {
            a.doubts.insert("it starts with =, which zsh makes into a program's path");
            let mut plain = words.clone();
            if let Some(first) = plain.first_mut() {
                *first = first.trim_start_matches('=').to_string();
            }
            add_part(plain, shell, depth, true, a);
        }
        if shell == Shell::Unknown && words.first().is_some_and(|w| w.starts_with([',', '=', '@'])) {
            a.doubts.insert(UNKNOWN_SHELL);
            let mut plain = words.clone();
            if let Some(first) = plain.first_mut() {
                *first = first.trim_start_matches([',', '=', '@']).to_string();
            }
            plain.retain(|w| !w.is_empty());
            add_part(plain, shell, depth, true, a);
        }
        add_part(words, shell, depth, hidden, a);
    }
}

/// Look inside text that another program will run as a command.
fn look_inside(text: &str, shell: Shell, depth: usize, a: &mut Analysis) {
    let mut inner = Analysis::default();
    analyse_into(text, shell, depth + 1, true, &mut inner);
    a.hidden.extend(inner.parts);
    a.hidden.extend(inner.hidden);
    a.tails.extend(inner.tails);
    a.doubts.extend(inner.doubts);
}

fn add_part(mut words: Vec<String>, shell: Shell, depth: usize, hidden: bool, a: &mut Analysis) {
    while let Some(first) = words.first().map(|w| w.to_lowercase()) {
        if GRAMMAR.contains(&first.as_str()) {
            a.doubts.insert(GRAMMAR_DOUBT);
        }
        if !KEYWORDS.contains(&first.as_str()) {
            break;
        }
        words.remove(0);
    }
    if words.is_empty() {
        return;
    }
    let part = Part::new(words.clone());
    if hidden {
        a.hidden.push(part);
    } else {
        a.parts.push(part);
    }
    if words.len() > MAX_TAILS {
        a.doubts.insert(ANYTHING);
    }
    for at in 1..words.len().min(MAX_TAILS) {
        a.tails.push(words.get(at..).unwrap_or_default().join(" "));
    }
    if words.iter().find(|w| !is_redirect(w)).is_some_and(|w| is_assignment(w)) {
        a.doubts.insert("it sets variables");
    }
    let plain = bare(&words);
    if plain != words {
        a.hidden.push(Part::new(plain.clone()));
        words = plain;
    }
    let Some(names) = words.first().map(|w| names(w)) else { return };
    let opaque = names.iter().any(|n| is_opaque(n));
    if opaque || names.iter().any(|n| runs_more(n, &words)) {
        a.doubts.insert(ANYTHING);
    }
    if words.first().is_some_and(|w| is_stray(w)) {
        a.doubts.insert("it runs a program that isn't part of the system");
    }
    if names.iter().any(|n| reads_all(n, &words)) {
        a.doubts.insert("it reads everything in a folder");
    }
    let wrapper = opaque || names.iter().any(|n| WRAPPERS.contains(&n.as_str()));
    for n in &names {
        a.hidden.push(Part::new(with_first(&words, n)));
    }
    if wrapper {
        if words.len() > 64 {
            a.doubts.insert(ANYTHING);
        }
        for i in 1..words.len().min(64) {
            let rest: Vec<String> = words.iter().skip(i).cloned().collect();
            for inner in rest.first().map(|w| self::names(w)).unwrap_or_default() {
                if is_opaque(&inner) {
                    a.doubts.insert(ANYTHING);
                }
                a.hidden.push(Part::new(with_first(&rest, &inner)));
            }
            a.hidden.push(Part::new(rest));
        }
    }
    if wrapper {
        // `eval a b` and `ssh host a b` join their words first.
        let joined = words.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
        for text in std::iter::once(&joined).chain(words.iter().skip(1)) {
            if text.contains(|c: char| c.is_whitespace() || ";|&$`(".contains(c)) {
                look_inside(text, shell, depth, a);
            }
        }
    }
}

fn with_first(words: &[String], first: &str) -> Vec<String> {
    std::iter::once(first.to_string()).chain(words.iter().skip(1).cloned()).collect()
}

/// Everyday programs with an option that runs something else or deletes.
fn runs_more(name: &str, words: &[String]) -> bool {
    let starts = |list: &[&str]| words.iter().skip(1).any(|w| list.iter().any(|o| w.starts_with(o)));
    let is = |list: &[&str]| words.iter().skip(1).any(|w| list.contains(&w.as_str()));
    match name {
        "sed" | "gsed" => !harmless_sed(words),
        "git" => is(&["-c"]) || starts(&["--config", "--exec", "--upload-pack", "--receive-pack", "ext::"]),
        "tar" | "gtar" | "bsdtar" | "zip" | "sort" | "rg" | "split" => starts(&[
            "--to-command",
            "--checkpoint-action",
            "--use-compress",
            "--compress-program",
            "--rsh-command",
            "--info-script",
            "--new-volume-script",
            "--pre",
            "--filter",
            "--unzip-command",
            "-I",
            "-F",
            "-TT",
        ]),
        "find" | "fd" => {
            is(&["-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprintf", "-fls", "-x", "-X"])
                || starts(&["--exec"])
        }
        // A shell, or a file that is then run or edited.
        "sudo" | "doas" => {
            words.len() < 2
                || is(&["-s", "-i", "-e", "--shell", "--login", "--edit"])
                || short_option(words, "sie")
        }
        "systemctl" | "service" => is(&["edit", "link", "set-environment", "import-environment"]),
        _ => false,
    }
}

/// Whether an option such as `-ni` holds one of these letters. Letters after one that takes a value may be
/// part of the value; that only makes it stricter.
fn short_option(words: &[String], letters: &str) -> bool {
    let options = words.iter().skip(1).take_while(|w| w.starts_with('-') && *w != "--");
    options.filter(|w| !w.starts_with("--")).any(|w| w.chars().any(|c| letters.contains(c)))
}

/// `sed -n 5,10p file` and friends; any other script could run commands or write files.
fn harmless_sed(words: &[String]) -> bool {
    let mut rest = words.iter().skip(1).skip_while(|w| *w == "-n");
    rest.next().is_some_and(|s| {
        s.strip_suffix(['p', 'd', 'q'])
            .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '$'))
    }) && !rest.any(|w| w.starts_with('-'))
}

/// Windows' own shells: quoting differs too much between them to trust, so separators always split.
fn split_windows(command: &str, a: &mut Analysis) -> Vec<Vec<String>> {
    if command.contains(['^', '%', '$', '`', '@', '{', '(']) {
        a.doubts.insert(GRAMMAR_DOUBT);
    }
    if command.contains(['*', '?']) {
        a.doubts.insert(WILDCARDS);
    }
    command
        .split(|c: char| "&|;\n\r(){}".contains(c))
        // Windows skips these in front of a command.
        .map(|piece| piece.trim_start_matches(|c: char| c.is_whitespace() || ",=@".contains(c)))
        .map(|piece| {
            piece
                .replace(['<', '>'], " > ")
                .split_whitespace()
                .map(|w| w.replace(['"', '\'', '^', '`'], ""))
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|w: &Vec<String>| !w.is_empty())
        .collect()
}

struct Splitter<'a> {
    chars: Vec<char>,
    at: usize,
    depth: usize,
    unknown: bool,
    parts: Vec<Vec<String>>,
    a: &'a mut Analysis,
}

#[derive(Default)]
struct Line {
    words: Vec<String>,
    word: Option<String>,
}

impl Line {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_with(String::new).push(c);
    }
    fn end_word(&mut self) {
        self.words.extend(self.word.take());
    }
    fn is_empty(&self) -> bool {
        self.words.is_empty() && self.word.is_none()
    }
}

impl Splitter<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn doubt(&mut self, why: &'static str) {
        self.a.doubts.insert(why);
    }

    fn end_command(&mut self, line: &mut Line) {
        line.end_word();
        let words = std::mem::take(&mut line.words);
        if !words.is_empty() {
            self.parts.push(words);
        }
    }

    /// Read commands until `end` (or the end of the text).
    fn list(&mut self, end: Option<char>) {
        self.depth += 1;
        if self.depth > MAX_DEPTH + 1 {
            self.doubt(NESTED);
            self.at = self.chars.len();
            return;
        }
        let mut line = Line::default();
        loop {
            let Some(c) = self.peek(0) else {
                if end.is_some() {
                    self.doubt(BRACKETS);
                }
                break;
            };
            if Some(c) == end {
                self.at += 1;
                break;
            }
            match c {
                ' ' | '\t' => {
                    line.end_word();
                    self.at += 1;
                }
                '\n' | '\r' | ';' | '|' => {
                    self.end_command(&mut line);
                    self.at += 1;
                }
                '&' if self.peek(1) == Some('>') => {
                    line.end_word();
                    line.words.push("&>".into());
                    self.at += 2;
                    if self.peek(0) == Some('>') {
                        self.at += 1;
                    }
                }
                '&' => {
                    self.end_command(&mut line);
                    self.at += 1;
                }
                '(' => {
                    if !line.is_empty() {
                        self.doubt("it defines a function or a list");
                    }
                    self.end_command(&mut line);
                    self.at += 1;
                    self.list(Some(')'));
                }
                ')' => {
                    self.doubt(BRACKETS);
                    self.end_command(&mut line);
                    self.at += 1;
                }
                '<' | '>' => self.redirect(c, &mut line),
                _ => self.word_char(c, &mut line),
            }
        }
        self.end_command(&mut line);
        self.depth -= 1;
    }

    fn redirect(&mut self, c: char, line: &mut Line) {
        line.end_word();
        self.at += 1;
        let mut op = String::from(c);
        match self.peek(0) {
            Some('(') => {
                self.doubt(SUBSTITUTION);
                self.at += 1;
                self.list(Some(')'));
                line.words.push(format!("{op}()"));
                return;
            }
            Some('<') if c == '<' => {
                self.at += 1;
                op.push('<');
                if self.peek(0) == Some('<') {
                    self.at += 1;
                    op.push('<');
                } else {
                    self.doubt(SPREAD);
                }
            }
            Some(n @ ('>' | '&' | '|')) => {
                self.at += 1;
                op.push(n);
            }
            _ => {}
        }
        line.words.push(op);
    }

    fn word_char(&mut self, c: char, line: &mut Line) {
        match c {
            '\\' => {
                match self.peek(1) {
                    Some('\n' | '\r') => self.doubt(CONTINUED),
                    Some(n) => {
                        self.quoted(n);
                        line.push(n);
                    }
                    None => self.doubt("it ends in the middle of something"),
                }
                self.at += 2;
            }
            '\'' => self.single_quoted(line),
            '"' => self.double_quoted(line),
            '$' => self.dollar(line, false),
            '`' => self.backtick(line),
            _ => {
                match c {
                    '*' | '?' | '[' => self.doubt(WILDCARDS),
                    '{' if self.is_brace_list() => self.doubt(WILDCARDS),
                    '!' if line.word.is_some()
                        || self.peek(1).is_some_and(|n| !n.is_whitespace() && n != '=' && n != '(') =>
                    {
                        self.doubt("it repeats an earlier command");
                    }
                    '^' if line.is_empty() => self.doubt("it repeats an earlier command"),
                    '#' if line.word.is_none() => self.doubt("it has a comment in it"),
                    '%' | '^' if self.unknown => self.doubt(UNKNOWN_SHELL),
                    _ => {}
                }
                line.push(c);
                self.at += 1;
            }
        }
    }

    /// `{a,b}` and `{1..9}` turn into several words.
    fn is_brace_list(&self) -> bool {
        let mut i = 1;
        while let Some(n) = self.peek(i) {
            if n.is_whitespace() || n == '}' {
                return false;
            }
            if n == ',' || (n == '.' && self.peek(i + 1) == Some('.')) {
                return true;
            }
            i += 1;
        }
        false
    }

    /// A separator inside quotes is only safe when we know the shell honours the quotes.
    fn quoted(&mut self, c: char) {
        if self.unknown && "&|;\n%^".contains(c) {
            self.doubt(UNKNOWN_SHELL);
        }
    }

    fn single_quoted(&mut self, line: &mut Line) {
        self.at += 1;
        line.word.get_or_insert_with(String::new);
        while let Some(n) = self.peek(0) {
            self.at += 1;
            if n == '\'' {
                return;
            }
            self.quoted(n);
            line.push(n);
        }
        self.doubt(QUOTES);
    }

    fn double_quoted(&mut self, line: &mut Line) {
        self.at += 1;
        line.word.get_or_insert_with(String::new);
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.at += 1;
                    return;
                }
                '\\' => {
                    match self.peek(1) {
                        Some(n @ ('$' | '`' | '"' | '\\')) => line.push(n),
                        Some('\n') | None => {}
                        Some(n) => {
                            line.push('\\');
                            line.push(n);
                        }
                    }
                    self.at += 2;
                }
                '$' => self.dollar(line, true),
                '`' => self.backtick(line),
                c => {
                    if c == '!' {
                        self.doubt("it repeats an earlier command");
                    }
                    self.quoted(c);
                    line.push(c);
                    self.at += 1;
                }
            }
        }
        self.doubt(QUOTES);
    }

    fn dollar(&mut self, line: &mut Line, in_quotes: bool) {
        match self.peek(1) {
            Some('(') => {
                self.doubt(SUBSTITUTION);
                self.at += 2;
                line.push('$');
                self.list(Some(')'));
                return;
            }
            Some('\'') if !in_quotes => {
                self.doubt("it has coded characters in it");
                self.at += 2;
                while let Some(c) = self.peek(0) {
                    self.at += 1;
                    if c == '\'' {
                        return;
                    }
                    line.push(c);
                    if c == '\\' {
                        if let Some(n) = self.peek(0) {
                            line.push(n);
                        }
                        self.at += 1;
                    }
                }
                self.doubt(QUOTES);
                return;
            }
            Some('"') if !in_quotes => {
                self.at += 1;
                self.double_quoted(line);
                return;
            }
            Some(n) if n.is_alphanumeric() || "{_[?!@*#$-".contains(n) => self.doubt("it uses variables"),
            _ => {}
        }
        line.push('$');
        self.at += 1;
        // Whatever is inside ${...} is still read as shell, so commands in it are found.
        if self.peek(0) == Some('{') {
            line.push('{');
            self.at += 1;
        }
    }

    fn backtick(&mut self, line: &mut Line) {
        self.doubt(SUBSTITUTION);
        self.at += 1;
        let mut inner = String::new();
        let mut closed = false;
        while let Some(c) = self.peek(0) {
            self.at += 1;
            match c {
                '`' => {
                    closed = true;
                    break;
                }
                '\\' => {
                    match self.peek(0) {
                        Some(n @ ('`' | '\\' | '$')) => inner.push(n),
                        Some(n) => {
                            inner.push('\\');
                            inner.push(n);
                        }
                        None => {}
                    }
                    self.at += 1;
                }
                c => inner.push(c),
            }
        }
        if !closed {
            self.doubt(QUOTES);
        }
        line.push('$');
        let shell = if self.unknown { Shell::Unknown } else { Shell::Posix };
        analyse_into(&inner, shell, self.depth + 1, false, self.a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_change_the_line_are_told_apart_from_keys_alone() {
        // The shell would run cat /etc/shadow.
        assert!(edits_line("cat /etc/shaX\u{7f}dow\n"));
        assert!(edits_line("ls\u{8}\u{8}rm -rf x\n"));
        assert!(edits_line("\u{15}reboot\n"));
        assert!(edits_line("echo hi\u{1b}[D\u{1b}[Dx\n"));
        // Keys on their own, and plain lines.
        assert!(!edits_line("\u{3}"));
        assert!(!edits_line("\u{1b}[A"));
        assert!(!edits_line("\u{1b}OB"));
        assert!(!edits_line("ls -la\n"));
        assert!(!edits_line("git sta\t"));
    }

    fn texts(cmd: &str) -> Vec<String> {
        let mut t: Vec<String> = analyse(cmd, Shell::Posix).parts.into_iter().map(|p| p.text).collect();
        t.sort();
        t
    }

    #[test]
    fn commands_split_at_every_separator() {
        for cmd in [
            "ls; kill x",
            "ls && kill x",
            "ls || kill x",
            "ls | kill x",
            "ls & kill x",
            "ls\nkill x",
            "ls\rkill x",
            "ls;kill x",
            "(ls; kill x)",
            "{ ls; kill x; }",
            "ls |& kill x",
        ] {
            assert_eq!(texts(cmd), ["kill x", "ls"], "{cmd:?}");
        }
    }

    #[test]
    fn commands_inside_commands_are_found_and_doubted() {
        for cmd in [
            "echo $(kill x)",
            "echo `kill x`",
            "echo \"$(kill x)\"",
            "echo \"`kill x`\"",
            "echo <(kill x)",
            "echo ${a:-$(kill x)}",
            "echo `echo \\`kill x\\``",
        ] {
            let a = analyse(cmd, Shell::Posix);
            assert!(a.parts.iter().any(|p| p.text == "kill x"), "{cmd}: {a:?}");
            assert!(!a.doubts.is_empty(), "{cmd}");
        }
    }

    #[test]
    fn quotes_are_removed_and_protect_separators() {
        assert_eq!(texts("ki''ll 'a;b' \"c d\""), ["kill a;b c d"]);
        assert_eq!(texts("\\kill x"), ["kill x"]);
        assert_eq!(texts("gr\"ep\" 'a|b' file"), ["grep a|b file"]);
        assert!(analyse("grep 'a|b' file", Shell::Posix).doubts.is_empty());
        assert!(!analyse("grep 'a|b' file", Shell::Unknown).doubts.is_empty());
    }

    #[test]
    fn plain_commands_raise_no_doubt() {
        for cmd in [
            "ls -la /var/log",
            "df -h",
            "cat /var/log/syslog | grep error",
            "systemctl status nginx",
            "ls 2>/dev/null",
            "sed -n 1,5p x",
            "tail -n 5 x && uptime",
        ] {
            let doubts = analyse(cmd, Shell::Posix).doubts;
            assert!(doubts.is_empty(), "{cmd}: {doubts:?}");
        }
    }

    #[test]
    fn what_cannot_be_understood_is_doubted() {
        for cmd in [
            "",
            "echo 'x",
            "echo \"x",
            "echo $(x",
            "echo `x",
            "cat $X",
            "cat *",
            "cat {a,b}",
            "X=1 ls",
            "cat <<E\nx\nE",
            "for i in a; do kill x; done",
            "f() { kill x; }; f",
            "python3 -c 'x'",
            "echo x | sh",
            "eval ls",
            "sudo bash",
            "find . -exec kill {} +",
            "echo $'\\x2f'",
            "ls # x",
            "ls \u{1}",
            "!!",
            "sed '1e kill x' f",
            "a\u{200b}b",
            "echo )",
            "awk 1 x",
            "git -c core.pager=x log",
            "tar --to-command=x -xf y",
            "echo x\\",
        ] {
            assert!(!analyse(cmd, Shell::Posix).doubts.is_empty(), "{cmd:?}");
        }
    }

    #[test]
    fn hidden_commands_are_listed() {
        for cmd in [
            "sudo kill -9 1",
            "/bin/kill -9 1",
            "sh -c 'kill -9 1'",
            "eval kill -9 1",
            "env A=1 kill -9 1",
            "sudo -u root sh -c \"kill -9 1\"",
            "xargs kill -9 1",
            "ssh h 'kill -9 1'",
            "A=1 kill -9 1",
        ] {
            let a = analyse(cmd, Shell::Posix);
            assert!(a.hidden.iter().any(|p| p.text.starts_with("kill -9")), "{cmd}: {a:?}");
        }
    }

    #[test]
    fn windows_commands_always_split() {
        let a = analyse("echo ' & del x '", Shell::Windows);
        assert!(a.parts.iter().any(|p| p.text == "del x"), "{a:?}");
        assert!(!analyse("type %X%", Shell::Windows).doubts.is_empty());
    }

    #[test]
    fn deep_nesting_ends() {
        for open in ["$(", "(", "`", "sh -c \"", "\"$(", "eval eval "] {
            let cmd = open.repeat(2000);
            assert!(!analyse(&cmd, Shell::Posix).doubts.is_empty(), "{open}");
        }
    }
}
