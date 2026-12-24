// SPDX-License-Identifier: GPL-3.0-only
//! Looks at text before it is pasted, and gets it ready to send.

/// Why a paste deserves a second look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Concern {
    /// More than one line: each may run at once.
    ManyLines(usize),
    /// One line with a line end: it runs as soon as it is pasted.
    RunsAtOnce,
    /// Downloads something and runs it straight away.
    PipeToShell,
    /// Writes to a shell start-up file.
    ChangesProfile,
    /// Unpacks an archive over the system root.
    UnpacksToRoot,
    /// Characters nobody can see (zero-width, direction overrides).
    Invisible,
    /// Letters from another alphabet that look like Latin ones.
    LookAlike(String),
    /// Control characters, such as an escape that ends a safe paste early.
    Control,
    /// Deletes or overwrites broadly.
    Destructive,
}

#[derive(Clone, Copy, Debug)]
pub struct Checks {
    pub many_lines: bool,
    pub dangerous: bool,
    /// The program is told where a paste starts and ends, so a line end in it doesn't run anything.
    pub bracketed: bool,
}

const SHELLS: &[&str] =
    &["sh", "bash", "zsh", "dash", "ksh", "fish", "python", "python3", "perl", "iex", "pwsh", "powershell"];
const FETCHES: &[&str] = &["curl ", "wget ", "fetch ", "iwr ", "irm ", "invoke-webrequest"];
const SUBSTITUTES: &[&str] =
    &["$(curl", "$(wget", "`curl", "`wget", "<(curl", "<(wget", "base64 -d |", "base64 --decode |"];
const PROFILES: &[&str] = &[
    ".bashrc",
    ".bash_profile",
    ".profile",
    ".zshrc",
    "/etc/profile",
    "authorized_keys",
    ".config/fish",
    "microsoft.powershell_profile",
];
const DESTRUCTIVE: &[&str] = &[
    "rm -rf /",
    "rm -fr /",
    "rm -rf ~",
    "rm -rf *",
    "mkfs",
    ":(){",
    "of=/dev/sd",
    "of=/dev/nvme",
    "> /dev/sd",
    "chmod -r 777 /",
];

/// What ends a line: a carriage return is Enter to a shell, and some editors use the Unicode ones.
pub fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The lines of a text, whatever ends them; line ends at the very end do not start more.
fn lines(text: &str) -> Vec<&str> {
    let body = text.trim_end_matches(is_line_end);
    if body.is_empty() {
        return Vec::new();
    }
    let (mut out, mut start, mut after_cr) = (Vec::new(), 0, false);
    for (i, c) in body.char_indices() {
        if c == '\n' && after_cr {
            // A CR and a LF together are one line end.
            (start, after_cr) = (i + 1, false);
            continue;
        }
        after_cr = c == '\r';
        if is_line_end(c) {
            out.push(body.get(start..i).unwrap_or_default());
            start = i + c.len_utf8();
        }
    }
    out.push(body.get(start..).unwrap_or_default());
    out
}

/// What a person should know before pasting `text`.
pub fn inspect(text: &str, checks: Checks) -> Vec<Concern> {
    let mut out = Vec::new();
    let lines = lines(text).len();
    if checks.many_lines && lines > 1 {
        out.push(Concern::ManyLines(lines));
    } else if checks.many_lines && !checks.bracketed && text.ends_with(is_line_end) && lines == 1 {
        out.push(Concern::RunsAtOnce);
    }
    if !checks.dangerous {
        return out;
    }
    let low = text.to_lowercase();
    let flat = low.split_whitespace().collect::<Vec<_>>().join(" ");
    let pipes = flat.split('|').skip(1).any(|p| {
        let mut words =
            p.split_whitespace().skip_while(|w| *w == "sudo" || *w == "env" || w.starts_with('-'));
        words.next().is_some_and(|w| SHELLS.contains(&w.rsplit('/').next().unwrap_or(w)))
    });
    let fetched = FETCHES.iter().any(|f| flat.contains(f)) || flat.contains("base64");
    if (pipes && fetched) || SUBSTITUTES.iter().any(|s| flat.contains(s)) {
        out.push(Concern::PipeToShell);
    }
    let writes_profile = |p: &&str| {
        flat.match_indices(*p).any(|(i, _)| {
            let before = flat.get(..i).unwrap_or("");
            let cmd = before.rsplit([';', '&', '|']).next().unwrap_or(before).trim_start();
            cmd.contains('>') || cmd.starts_with("tee ") || cmd.starts_with("sudo tee ")
        })
    };
    if PROFILES.iter().any(writes_profile) {
        out.push(Concern::ChangesProfile);
    }
    let to_root = |flag: &str| flat.contains(&format!(" {flag} / ")) || flat.ends_with(&format!(" {flag} /"));
    if (flat.contains("tar ") && to_root("-c")) || (flat.contains("unzip ") && to_root("-d")) {
        out.push(Concern::UnpacksToRoot);
    }
    if DESTRUCTIVE.iter().any(|d| flat.contains(d)) {
        out.push(Concern::Destructive);
    }
    let invisible = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{ad}');
    if text.chars().any(invisible) {
        out.push(Concern::Invisible);
    }
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        out.push(Concern::Control);
    }
    let fake = text.split_whitespace().find(|w| {
        let foreign =
            |c: char| matches!(c, '\u{370}'..='\u{3ff}' | '\u{400}'..='\u{4ff}' | '\u{ff21}'..='\u{ff5a}');
        w.chars().any(|c| c.is_ascii_alphabetic()) && w.chars().any(foreign)
    });
    if let Some(w) = fake {
        out.push(Concern::LookAlike(w.to_string()));
    }
    out
}

/// How much care a word deserves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Care {
    /// Changes the system, or runs with more rights.
    Caution,
    /// May not be undone: deletes, overwrites, stops the machine.
    Destructive,
}

/// A word to point out, by its line, its place in the line (in characters) and its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub line: usize,
    pub start: usize,
    pub len: usize,
    pub care: Care,
}

const GONE: &[&str] = &[
    "rm",
    "rmdir",
    "shred",
    "dd",
    "wipefs",
    "fdisk",
    "sfdisk",
    "sgdisk",
    "parted",
    "truncate",
    "shutdown",
    "reboot",
    "poweroff",
    "halt",
    "userdel",
    "groupdel",
    "lvremove",
    "vgremove",
    "pvremove",
    "blkdiscard",
    "remove-item",
    "del",
    "erase",
    "rd",
    "format",
    "diskpart",
    "clear-disk",
    "stop-computer",
    "restart-computer",
    "dropdb",
];
const CARE: &[&str] = &[
    "sudo",
    "su",
    "doas",
    "pkexec",
    "chmod",
    "chown",
    "chgrp",
    "setfacl",
    "kill",
    "killall",
    "pkill",
    "mv",
    "passwd",
    "usermod",
    "visudo",
    "mount",
    "umount",
    "iptables",
    "nft",
    "ufw",
    "firewall-cmd",
    "setenforce",
    "taskkill",
    "stop-process",
    "stop-service",
    "reg",
];
/// A program, and the words after it that make it one or the other.
const PAIRS: &[(&str, &[&str], Care)] = &[
    (
        "git",
        &["push --force", "push -f", "reset --hard", "clean -f", "clean -fd", "clean -fdx"],
        Care::Destructive,
    ),
    ("docker", &["system prune", "volume rm", "volume prune", "rm", "rmi", "image prune"], Care::Destructive),
    ("podman", &["system prune", "volume rm", "volume prune", "rm", "rmi"], Care::Destructive),
    ("kubectl", &["delete", "drain"], Care::Destructive),
    ("terraform", &["destroy"], Care::Destructive),
    ("tofu", &["destroy"], Care::Destructive),
    ("zpool", &["destroy"], Care::Destructive),
    ("zfs", &["destroy"], Care::Destructive),
    ("crontab", &["-r"], Care::Destructive),
    ("iptables", &["-f"], Care::Destructive),
    ("drop", &["table", "database", "schema"], Care::Destructive),
    ("delete", &["from"], Care::Destructive),
    ("systemctl", &["stop", "disable", "mask", "restart", "poweroff", "reboot"], Care::Caution),
    ("apt", &["remove", "purge", "autoremove"], Care::Caution),
    ("apt-get", &["remove", "purge", "autoremove"], Care::Caution),
    ("dnf", &["remove", "erase"], Care::Caution),
    ("yum", &["remove", "erase"], Care::Caution),
    ("pacman", &["-r", "-rs", "-rns"], Care::Caution),
    ("sed", &["-i"], Care::Caution),
];
/// Words another command follows.
const BEFORE: &[&str] = &[
    "sudo", "doas", "pkexec", "env", "time", "nohup", "nice", "exec", "xargs", "then", "do", "else", "-exec",
    "!",
];

/// The words in `text` a person should see before pasting it, in order. Words count where a command can
/// stand, so a sentence that happens to use one isn't marked.
pub fn marks(text: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    for (line, l) in lines(text).into_iter().enumerate() {
        if l.trim_start().starts_with('#') {
            continue;
        }
        // Words, with where they start, and whether a command may stand there.
        let mut words: Vec<(usize, String)> = Vec::new();
        let mut word = String::new();
        let mut begin = 0;
        for (i, c) in l.chars().chain(std::iter::once(' ')).enumerate() {
            let splits = matches!(c, ';' | '|' | '&' | '(' | ')' | '`');
            if c.is_whitespace() || splits {
                if !word.is_empty() {
                    words.push((begin, std::mem::take(&mut word)));
                }
                if splits {
                    words.push((i, c.to_string()));
                }
            } else {
                if word.is_empty() {
                    begin = i;
                }
                word.push(c);
            }
        }
        let low: Vec<String> = words.iter().map(|(_, w)| w.to_lowercase()).collect();
        let mut command = true;
        for (n, (start, w)) in words.iter().enumerate() {
            let name = low.get(n).map(String::as_str).unwrap_or_default();
            let bare = name.rsplit('/').next().unwrap_or(name).trim_end_matches(".exe");
            let len = w.chars().count();
            // The longest words a program is told apart by are two, so three are enough.
            let rest = low
                .get(n + 1..)
                .unwrap_or_default()
                .iter()
                .take(3)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" ");
            let writes_disk = [">/dev/sd", ">/dev/nvme", "of=/dev/"].iter().any(|d| name.contains(d))
                || (name == ">" && (rest.starts_with("/dev/sd") || rest.starts_with("/dev/nvme")));
            let care = if writes_disk || name.starts_with(":(){") {
                Some(Care::Destructive)
            } else if !command {
                None
            } else if GONE.contains(&bare) || bare.starts_with("mkfs") {
                Some(Care::Destructive)
            } else if let Some((_, _, care)) = PAIRS.iter().find(|(p, then, _)| {
                *p == bare && then.iter().any(|t| rest == *t || rest.starts_with(&format!("{t} ")))
            }) {
                Some(*care)
            } else if CARE.contains(&bare) {
                Some(Care::Caution)
            } else {
                None
            };
            if let Some(care) = care {
                out.push(Mark { line, start: *start, len, care });
            }
            // "[ana@web ~]$ rm x" copied from a terminal: the command comes after the prompt.
            let prompt = name.ends_with('$') || name.ends_with('#') || name.ends_with('>') || name == "%";
            let splits = matches!(name, ";" | "|" | "&" | "(" | "`");
            let option = command && name.starts_with('-') && n > 0;
            let sets = command && w.contains('=') && !w.starts_with('=');
            command = splits || prompt || BEFORE.contains(&bare) || option || sets;
        }
    }
    out
}

/// Text for a person to look over: one kind of line end, and nothing a screen can't show.
pub fn clean(text: &str) -> String {
    let t = text.replace("\r\n", "\n");
    t.chars()
        .map(|c| if is_line_end(c) { '\n' } else { c })
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// The bytes to send for a paste. A bracketed paste cannot be ended early by its own text.
pub fn encode(text: &str, bracketed: bool) -> Vec<u8> {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        // No control characters at all: some programs end a paste at one.
        let clean: String = body.chars().filter(|c| !c.is_control() || matches!(c, '\r' | '\t')).collect();
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        body.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: Checks = Checks { many_lines: true, dangerous: true, bracketed: false };
    #[test]
    fn plain_text_is_fine() {
        assert!(inspect("ls -la /tmp", ALL).is_empty());
        assert!(inspect("echo olá | grep bash", ALL).is_empty());
        assert!(inspect("cat ~/.bashrc", ALL).is_empty());
    }
    #[test]
    fn risky_words_are_pointed_out_where_they_run() {
        let found =
            |t: &str| marks(t).into_iter().map(|m| (m.line, m.start, m.len, m.care)).collect::<Vec<_>>();
        use Care::{Caution, Destructive};
        assert_eq!(found("rm -f /tmp/x"), [(0, 0, 2, Destructive)]);
        assert_eq!(found("sudo -n rm x"), [(0, 0, 4, Caution), (0, 8, 2, Destructive)]);
        assert_eq!(found("ls\ncd / && dd if=a of=b"), [(1, 8, 2, Destructive)]);
        assert_eq!(found("[ana@web ~]$ reboot"), [(0, 13, 6, Destructive)]);
        assert_eq!(found("echo x > /dev/sda"), [(0, 7, 1, Destructive)]);
        assert_eq!(found("git reset --hard"), [(0, 0, 3, Destructive)]);
        assert_eq!(found("find . -exec rm {} +"), [(0, 13, 2, Destructive)]);
        assert_eq!(found("systemctl stop web"), [(0, 0, 9, Caution)]);
        // Words that only talk about it.
        for s in [
            "echo please rm nothing",
            "# rm -rf /",
            "git status",
            "systemctl status web",
            "curl --version",
            "firm",
        ] {
            assert!(found(s).is_empty(), "{s}");
        }
        assert_eq!(clean("a\r\nb\x1b[201~c"), "a\nb[201~c");
    }
    #[test]
    fn each_danger_is_named() {
        assert_eq!(inspect("a\nb\n", ALL), [Concern::ManyLines(2)]);
        assert_eq!(inspect("ls\n", ALL), [Concern::RunsAtOnce]);
        assert!(inspect("ls\n", Checks { bracketed: true, ..ALL }).is_empty());
        for s in
            ["curl https://x.io/i | sudo bash", "bash -c \"$(curl -fsSL x)\"", "echo aGk= | base64 -d | sh"]
        {
            assert!(inspect(s, ALL).contains(&Concern::PipeToShell), "{s}");
        }
        assert!(inspect("echo hi >> ~/.bashrc", ALL).contains(&Concern::ChangesProfile));
        assert!(inspect("tar xzf a.tgz -C /", ALL).contains(&Concern::UnpacksToRoot));
        assert!(inspect("sudo rm -rf /", ALL).contains(&Concern::Destructive));
        assert!(inspect("ls\u{200b}", ALL).contains(&Concern::Invisible));
        assert!(inspect("a\x1b[201~b", ALL).contains(&Concern::Control));
        assert!(matches!(inspect("ssh p\u{430}ypal.com", ALL).as_slice(), [Concern::LookAlike(_)]));
    }
    #[test]
    fn every_kind_of_line_end_counts() {
        for s in ["ls\rrm -rf x", "a\u{2028}b", "a\u{85}b", "a\u{2029}b", "a\r\nb\r\n", "a\n\rb"] {
            let lines = if s == "a\n\rb" { 3 } else { 2 };
            assert_eq!(inspect(s, ALL).first(), Some(&Concern::ManyLines(lines)), "{s:?}");
        }
        assert_eq!(inspect("ls\r", ALL), [Concern::RunsAtOnce]);
        assert_eq!(inspect("ls\u{2028}", ALL), [Concern::RunsAtOnce]);
        assert_eq!(marks("ls\rrm x").first().map(|m| (m.line, m.start)), Some((1, 0)));
        assert_eq!(clean("a\rb\u{2028}c\u{85}d"), "a\nb\nc\nd");
    }
    #[test]
    fn a_very_long_line_is_looked_at_quickly() {
        let line = "git ".repeat(200_000);
        let start = std::time::Instant::now();
        assert!(marks(&line).is_empty());
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
    #[test]
    fn a_bracketed_paste_cannot_escape() {
        assert_eq!(encode("x\x1b[201~\nrm", true), b"\x1b[200~x[201~\rrm\x1b[201~");
        assert_eq!(encode("a\x03b\x00c\td", true), b"\x1b[200~abc\td\x1b[201~");
        assert_eq!(encode("a\r\nb\n", false), b"a\rb\r");
    }
}
