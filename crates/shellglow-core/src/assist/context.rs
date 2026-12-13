// SPDX-License-Identifier: GPL-3.0-only
//! What Assist sends, and how it is cleaned first (ADR 0032 §3): escape codes out, every secret the redactor
//! knows out, every unlocked secret value out, and the host's name, address and user name replaced.

use crate::access::redact::{Scrub, plain, redact};
use zeroize::Zeroizing;

/// What would identify the host or the person, each replaced by its placeholder.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub hosts: Vec<String>,
    pub addresses: Vec<String>,
    pub users: Vec<String>,
    /// The home folder, written as `~`.
    pub homes: Vec<String>,
}

impl Names {
    /// Replace every name, longest first so a longer one isn't left half replaced. Only whole words: a user
    /// called `al` doesn't turn `alias` into `<user>ias`.
    fn hide(&self, text: &str) -> String {
        let mut s = text.to_string();
        for home in self.homes.iter().filter(|h| h.len() > 1) {
            s = s.replace(home, "~");
        }
        let mut all: Vec<(&str, &str)> = Vec::new();
        for (list, mark) in [(&self.addresses, "<address>"), (&self.hosts, "<host>"), (&self.users, "<user>")]
        {
            all.extend(list.iter().map(|n| n.trim()).filter(|n| n.chars().count() >= 2).map(|n| (n, mark)));
        }
        all.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        for (name, mark) in all {
            s = replace_word(&s, name, mark);
        }
        s
    }
}

/// Replace `name` wherever it stands as a whole word (any case).
fn replace_word(text: &str, name: &str, with: &str) -> String {
    let Ok(rx) = regex::RegexBuilder::new(&regex::escape(name)).case_insensitive(true).build() else {
        return text.to_string();
    };
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in rx.find_iter(text) {
        let before = text.get(..m.start()).and_then(|s| s.chars().next_back());
        let after = text.get(m.end()..).and_then(|s| s.chars().next());
        if word(before) || word(after) {
            continue;
        }
        out.push_str(text.get(last..m.start()).unwrap_or_default());
        out.push_str(with);
        last = m.end();
    }
    out.push_str(text.get(last..).unwrap_or_default());
    out
}

/// Cleaned, in the order ADR 0032 §3 gives: plain text, the redactor, unlocked secrets, then names.
pub fn clean(text: &str, names: &Names, scrub: &dyn Scrub) -> Zeroizing<String> {
    let plain = Zeroizing::new(plain(text));
    let redacted = Zeroizing::new(redact(&plain));
    let scrubbed = Zeroizing::new(scrub.scrub(&redacted));
    Zeroizing::new(names.hide(&scrubbed))
}

/// What one request says about where the person is.
pub struct Facts<'a> {
    /// The system or shell: `linux`, `windows`, a network device, `PowerShell`…
    pub system: &'a str,
    pub folder: Option<&'a str>,
    /// Lines above the prompt, oldest first.
    pub above: &'a [String],
    pub prompt: &'a str,
    pub input: &'a str,
    /// For a remark after a command failed: the command and its exit code.
    pub failed: Option<(&'a str, i32)>,
}

/// The request's text, cleaned. Holds no instruction: each app adds Shellglow's fixed instruction itself.
pub fn request(f: &Facts<'_>, names: &Names, scrub: &dyn Scrub) -> Zeroizing<String> {
    let mut t = Zeroizing::new(String::new());
    let mut add = |label: &str, value: &str| {
        t.push_str(label);
        t.push_str(value);
        t.push('\n');
    };
    if !f.system.is_empty() {
        add("System: ", f.system);
    }
    if let Some(folder) = f.folder.filter(|d| !d.is_empty()) {
        add("Folder: ", folder);
    }
    if !f.above.is_empty() {
        add("Output above:\n", &f.above.join("\n"));
    }
    if let Some((command, code)) = f.failed {
        add("Last command: ", command);
        add("Exit code: ", &code.to_string());
    }
    add("Prompt: ", f.prompt);
    add("Typed: ", f.input);
    clean(&t, names, scrub)
}

/// The fixed instruction every app is given, by what is asked. Plain ASCII without quotes, so it is safe on any
/// command line it has to go on.
pub fn instruction(kind: super::provider::Kind) -> &'static str {
    match kind {
        super::provider::Kind::Complete => {
            "You complete shell commands. You get the system, recent output and the text typed after the \
             prompt. Reply with only the characters that should follow the typed text to finish the command, \
             on one line, with no explanation, no label and no code fence. If you have nothing to add, are \
             unsure, or the typed text has a mistake, reply with exactly NO_SUGGESTION and nothing else. Never \
             explain. Never use tools."
        }
        super::provider::Kind::Remark => {
            "You check shell commands. You get the system, recent output and the text typed after the prompt, \
             or a command that failed with its exit code. If something is wrong or risky, reply with one short \
             remark under 80 characters, starting with ERROR: for a mistake, WARNING: for a risk, or nothing \
             for a tip. Otherwise reply OK. No code fence. Never use tools."
        }
        super::provider::Kind::Both => {
            "You help someone type shell commands. You get the system, recent output and the text typed after the \
             prompt. Reply with exactly two lines and nothing else. Line 1: only the characters that should \
             follow the typed text to finish the command, with no label, or exactly NO_SUGGESTION if there is \
             nothing to add, you are unsure, or the typed text has a mistake. Line 2: if something is wrong or \
             risky, one short remark under 80 characters, starting with ERROR: for a mistake, WARNING: for a \
             risk, or nothing for a tip; otherwise OK. The command may still be unfinished, which is not a \
             mistake. No code fence. Never explain. Never use tools."
        }
    }
}

/// Added to the instruction when the person forces quick answers (`ai_assist.answer_quickly`).
pub const QUICKLY: &str = " Answer at once, without thinking first.";

/// The instruction for a request, with [`QUICKLY`] when it is asked for.
pub fn instruction_for(kind: super::provider::Kind, quick: bool) -> String {
    format!("{}{}", instruction(kind), if quick { QUICKLY } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::redact::NoScrub;
    struct Known(&'static str);
    impl Scrub for Known {
        fn scrub(&self, t: &str) -> String {
            t.replace(self.0, crate::access::redact::HIDDEN)
        }
    }
    #[test]
    fn names_and_secrets_never_leave() {
        let names = Names {
            hosts: vec!["web1".into(), "web1.corp.example".into()],
            addresses: vec!["10.0.0.5".into()],
            users: vec!["ana".into()],
            homes: vec!["/home/ana".into()],
        };
        let above =
            vec!["ssh ana@web1.corp.example".to_string(), "\x1b[31mexport TOKEN=abc123def456\x1b[0m".into()];
        let f = Facts {
            system: "linux",
            folder: Some("/home/ana/src"),
            above: &above,
            prompt: "ana@web1:~$ ",
            input: "ping 10.0.0.5 && echo hunter2-vault && cat banana",
            failed: None,
        };
        let t = request(&f, &names, &Known("hunter2-vault"));
        for gone in ["web1", "10.0.0.5", "ana@", "/home/ana", "abc123def456", "hunter2-vault", "\x1b"] {
            assert!(!t.contains(gone), "{gone} left in {}", t.as_str());
        }
        for kept in ["<user>@<host>", "<address>", "~/src", "banana", "[redacted]"] {
            assert!(t.contains(kept), "{kept} missing from {}", t.as_str());
        }
        assert_eq!(
            clean("al alias", &Names { users: vec!["al".into()], ..Names::default() }, &NoScrub).as_str(),
            "<user> alias"
        );
    }
}
