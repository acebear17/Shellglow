// SPDX-License-Identifier: GPL-3.0-only
//! Hides secrets in text before it leaves the app or reaches the audit log.

use regex::{Captures, Regex};
use serde_json::Value;
use std::borrow::Cow;
use std::sync::LazyLock;
use zeroize::{Zeroize, Zeroizing};

/// What a hidden value is replaced with.
pub const HIDDEN: &str = "[redacted]";

/// Removes secret values the app knows about right now (the unlocked secret cache).
pub trait Scrub: Send + Sync {
    fn scrub(&self, text: &str) -> String;
}

/// Knows no secrets.
pub struct NoScrub;

impl Scrub for NoScrub {
    fn scrub(&self, text: &str) -> String {
        text.to_string()
    }
}

const WORDS: &str = r"pass(?:word|wd|phrase|code)|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|account[_-]?key|encryption[_-]?key|credentials?|client[_-]?secret|auth[_-]?key|client[_-]?key[_-]?data";

/// Patterns whose first group is kept and whose rest is hidden.
fn keyed() -> Vec<String> {
    vec![
        // name = value, name: value, "name": "value", NAME_PASSWORD=value
        format!(
            r#"(?i)([\w.-]*(?:{WORDS})[\w.-]*["']?[ \t]*(?::=|=>|[:=])[ \t]*)(?:"(?:\\.|[^"\\\n])*"|'[^'\n]*'|[^\s,;&"']+)"#
        ),
        r#"(?i)([\w.-]*pass["']?[ \t]*(?::=|=>|[:=])[ \t]*)(?:"[^"\n]*"|'[^'\n]*'|[^\s,;&"']+)"#.into(),
        // Registry logins in container settings: "auth": "dXNlcjpwYXNz"
        r#"(?i)(["']?\bauth["']?[ \t]*[:=][ \t]*)(?:"(?:\\.|[^"\\\n])+"|'[^'\n]+'|[^\s,;&"'{\[]+)"#.into(),
        // --password value
        format!(r#"(?i)(--?(?:[\w-]*(?:{WORDS}))[ \t]+)(?:"[^"\n]*"|'[^'\n]*'|[^\s"']+)"#),
        // <password>value</password>
        format!(r"(?i)(<(?:[\w.-]*(?:{WORDS})[\w.-]*)>)[^<\n]+"),
        r"(?i)(\b(?:mysql|mysqldump|mysqladmin|mariadb)\b[^\n|;&]*?\s-p)[^\s]+".into(),
        r"(?i)(\bsshpass\b[^\n|;&]*?\s-p[ \t]*)[^\s]+".into(),
        r"(?i)(\bcurl\b[^\n|;&]*?\s(?:-u|--user)[ \t]*)[^\s]+".into(),
        r"(?i)(\bredis-cli\b[^\n|;&]*?\s-a[ \t]*)[^\s]+".into(),
        r"(?i)(\b(?:bearer|basic|digest|negotiate)[ \t]+)[A-Za-z0-9._~+/=-]{8,}".into(),
        r"(?i)((?:set-)?cookie:[ \t]*)[^\n]+".into(),
        r"(\b[A-Za-z][A-Za-z0-9+.-]*://[^\s/:@]*:)[^\s/@]+(?:@)".into(),
        r"(?i)(\bmachine[ \t]+\S+[ \t\n]+login[ \t]+\S+[ \t\n]+password[ \t]+)\S+".into(),
    ]
}

const WHOLE: &[&str] = &[
    // Private keys, whole, cut off at the end, or cut off at the start.
    r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----(?s:.*?)(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|\z)",
    r"\A(?s:.*?)-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----",
    r"---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----(?s:.*?)(?:---- END SSH2 ENCRYPTED PRIVATE KEY ----|\z)",
    r"(?m)^Private-Lines: \d+\r?\n(?:[A-Za-z0-9+/=]+\r?(?:\n|\z))+",
    r"b3BlbnNzaC1rZXktdjE[A-Za-z0-9+/=\s]*",
    r"AGE-SECRET-KEY-1[A-Z0-9]+",
    // Well-known token shapes.
    r"\b(?:AKIA|ASIA|ABIA|ACCA)[0-9A-Z]{16}\b",
    r"\bgh[pousr]_[A-Za-z0-9]{16,}",
    r"\bgithub_pat_[A-Za-z0-9_]{20,}",
    r"\bgl(?:pat|dt|rt|cbt|ptt|soat)-[A-Za-z0-9_.-]{16,}",
    r"\bxox[abeoprs]-[A-Za-z0-9-]{10,}",
    r"\bxapp-[A-Za-z0-9-]{10,}",
    r"\bsk-[A-Za-z0-9_-]{16,}",
    r"\b[rsp]k_(?:live|test)_[A-Za-z0-9]{10,}",
    r"\bwhsec_[A-Za-z0-9]{16,}",
    r"\bAIza[A-Za-z0-9_-]{30,}",
    r"\bya29\.[A-Za-z0-9_-]{16,}",
    r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?",
    r"\bnpm_[A-Za-z0-9]{20,}",
    r"\bpypi-[A-Za-z0-9_-]{20,}",
    r"\bhf_[A-Za-z0-9]{20,}",
    r"\bSG\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    r"\bdckr_(?:pat|oat)_[A-Za-z0-9_-]{16,}",
    r"\bops_eyJ[A-Za-z0-9_-]+",
    r"\bdop_v1_[a-f0-9]{32,}",
    r"\bhv[sbr]\.[A-Za-z0-9_-]{16,}",
    r"\bxprv[A-Za-z0-9]{50,}",
    // Password hashes as found in shadow files and htpasswd.
    r"\$(?:1|2[abxy]?|5|6|7|y|gy|apr1|argon2(?:id|i|d)|pbkdf2[\w-]*)\$[A-Za-z0-9./$=,+_-]{8,}",
];

static KEYED: LazyLock<Vec<Regex>> =
    LazyLock::new(|| keyed().iter().filter_map(|p| Regex::new(p).ok()).collect());
static WHOLE_RE: LazyLock<Vec<Regex>> =
    LazyLock::new(|| WHOLE.iter().filter_map(|p| Regex::new(p).ok()).collect());
static BLOCK: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?m)^([ \t]*(?:data|stringData):[ \t]*)$").ok());

/// Plain text: no colour codes, no cursor movement, no hidden control characters. Codes in the middle of
/// a token would otherwise hide the token from the patterns.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\u{1b}' => match it.next() {
                Some('[') => {
                    for n in it.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    for n in it.by_ref() {
                        if n == '\u{7}' || n == '\u{9c}' {
                            break;
                        }
                        if n == '\u{1b}' {
                            let _ = it.next();
                            break;
                        }
                    }
                }
                Some('(' | ')' | '*' | '+' | '#' | '%' | ' ') => {
                    let _ = it.next();
                }
                _ => {}
            },
            '\r' => {
                if it.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\u{8}' => {
                if !out.ends_with('\n') {
                    let _ = out.pop();
                }
            }
            '\n' | '\t' => out.push(c),
            // Invisible characters that could split a token, and ones that reorder text on screen.
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}'
            | '\u{ad}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A name as the record and the screen may show it: one line, nothing hidden, and no control character acts on
/// the text around it. A backspace is dropped rather than erasing, so what a caller says of itself can't rub out
/// the name the person knows it by.
pub fn plain_name(text: &str) -> String {
    plain(&text.replace('\u{8}', "")).replace(['\n', '\t'], " ")
}

/// Hide everything that looks like a secret.
pub fn redact(text: &str) -> String {
    // Each step's copy may still hold what the next one hides, so each is wiped once the next is made.
    let mut s = Zeroizing::new(plain(text));
    for re in WHOLE_RE.iter() {
        if let Some(next) = replace_wiped(re, &s, &|_| Cow::Borrowed(HIDDEN)) {
            s = next;
        }
    }
    for re in KEYED.iter() {
        let next = replace_wiped(re, &s, &|c: &Captures<'_>| {
            let kept = c.get(1).map_or("", |m| m.as_str());
            let whole = c.get(0).map_or("", |m| m.as_str());
            let tail = if whole.ends_with('@') { "@" } else { "" };
            Cow::Owned(format!("{kept}{HIDDEN}{tail}"))
        });
        if let Some(next) = next {
            s = next;
        }
    }
    hide_manifest_secrets(&s)
}

/// Every match of `re` in `text` replaced, as `Regex::replace_all` does, but in one buffer sized for what it
/// becomes: one that grew would leave the text before it in memory, secrets and all. `None` when nothing
/// matched.
fn replace_wiped(
    re: &Regex,
    text: &str,
    with: &dyn Fn(&Captures<'_>) -> Cow<'static, str>,
) -> Option<Zeroizing<String>> {
    let found: Vec<(usize, usize, Zeroizing<String>)> = re
        .captures_iter(text)
        .filter_map(|c| c.get(0).map(|m| (m.start(), m.end(), Zeroizing::new(with(&c).into_owned()))))
        .collect();
    if found.is_empty() {
        return None;
    }
    let gone: usize = found.iter().map(|(start, end, _)| end - start).sum();
    let added: usize = found.iter().map(|(_, _, put)| put.len()).sum();
    let mut out = Zeroizing::new(String::with_capacity(text.len() - gone + added));
    let mut from = 0;
    for (start, end, put) in &found {
        out.push_str(text.get(from..*start).unwrap_or(""));
        out.push_str(put);
        from = *end;
    }
    out.push_str(text.get(from..).unwrap_or(""));
    Some(out)
}

/// Cluster secret manifests list values under `data:` with harmless-looking names; hide the values.
fn hide_manifest_secrets(text: &str) -> String {
    let is_secret = text.lines().any(|l| l.trim() == "kind: Secret");
    let Some(re) = BLOCK.as_ref().filter(|_| is_secret) else { return text.to_string() };
    // Lines of the text being cleaned: wiped once joined.
    let mut out = Zeroizing::new(Vec::new());
    let mut depth: Option<usize> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        if depth.is_some_and(|d| indent <= d && !line.trim().is_empty()) {
            depth = None;
        }
        if depth.is_some() {
            match line.split_once(':') {
                Some((name, _)) => out.push(format!("{name}: {HIDDEN}")),
                None => out.push(HIDDEN.to_string()),
            }
            continue;
        }
        if re.is_match(line) {
            depth = Some(indent);
        }
        out.push(line.to_string());
    }
    out.join("\n")
}

/// Run `f` over every string inside a JSON value, names included. What was there before is wiped: it is
/// the text before it was cleaned.
pub fn map_strings(value: Value, f: &dyn Fn(&str) -> String) -> Value {
    match value {
        Value::String(mut s) => {
            let out = f(&s);
            s.zeroize();
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.into_iter().map(|v| map_strings(v, f)).collect()),
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(mut k, v)| {
                    let name = f(&k);
                    k.zeroize();
                    (name, map_strings(v, f))
                })
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_gives_what_the_regex_library_would_in_a_buffer_that_never_grew() {
        let text = "password=hunter2 and token: abc, https://joe:pw@x.org/             -----BEGIN RSA PRIVATE KEY-----
MII
-----END RSA PRIVATE KEY----- ghp_abcdefghijklmnopqrstuvwxyz0123 é";
        let mut hid = 0;
        for re in WHOLE_RE.iter().chain(KEYED.iter()) {
            let theirs = re.replace_all(text, |c: &Captures<'_>| {
                format!("{}{HIDDEN}", c.get(1).map_or("", |m| m.as_str()))
            });
            let ours = replace_wiped(re, text, &|c: &Captures<'_>| {
                Cow::Owned(format!("{}{HIDDEN}", c.get(1).map_or("", |m| m.as_str())))
            });
            match (theirs, ours) {
                (Cow::Borrowed(_), None) => {}
                (Cow::Owned(theirs), Some(ours)) => {
                    assert_eq!(*ours, theirs);
                    // Sized for what it became: it never grew, leaving the text before it behind.
                    assert_eq!(ours.capacity(), ours.len());
                    hid += 1;
                }
                (theirs, ours) => panic!("{re}: {theirs:?} against {ours:?}"),
            }
        }
        assert!(hid >= 4, "{hid}");
    }

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(KEYED.len(), keyed().len());
        assert_eq!(WHOLE_RE.len(), WHOLE.len());
        assert!(BLOCK.is_some());
    }

    #[test]
    fn secrets_in_text_are_hidden() {
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nMIIsecretbody\n-----END OPENSSH PRIVATE KEY-----";
        for (text, secret) in [
            (key, "MIIsecretbody"),
            ("-----BEGIN RSA PRIVATE KEY-----\nMIIsecretbody", "MIIsecretbody"),
            ("MIIsecretbody\n-----END EC PRIVATE KEY-----\nnext", "MIIsecretbody"),
            (
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\nMIIsecretbody\n-----END PGP PRIVATE KEY BLOCK-----",
                "MIIsecretbody",
            ),
            (
                "PuTTY-User-Key-File-3\nPrivate-Lines: 2\nMIIsecretbody\nABCD==\nPrivate-MAC: 1",
                "MIIsecretbody",
            ),
            ("password=hunter2", "hunter2"),
            ("Password: hunter2 ok", "hunter2"),
            ("DB_PASSWORD=\"hunter 2\"", "hunter 2"),
            (r#"{"password": "hun\"ter2"}"#, "ter2"),
            ("aws_secret_access_key = wJalrXUtnFEMI/K7MDENG", "wJalrXUtnFEMI"),
            ("mysql -uroot -phunter2 db", "hunter2"),
            ("sshpass -p hunter2 ssh x", "hunter2"),
            ("curl -u joe:hunter2 https://x", "hunter2"),
            ("tool --password hunter2 go", "hunter2"),
            ("tool --api-key 'hunter2'", "hunter2"),
            ("Authorization: Bearer abcdefgh12345", "abcdefgh12345"),
            ("https://joe:hunter2@example.org/x", "hunter2"),
            ("key AKIAIOSFODNN7EXAMPLE end", "AKIAIOSFODNN7EXAMPLE"),
            ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "ghp_abcdefghij"),
            ("xoxb-123456789012-abcdef", "123456789012"),
            ("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.abc-def", "eyJhbGci"),
            ("root:$6$saltsalt$hashhashhash:19000:0", "hashhashhash"),
            ("<password>hunter2</password>", "hunter2"),
            ("machine x login y password hunter2", "hunter2"),
            ("kind: Secret\ndata:\n  foo: aHVudGVyMg==\nmetadata:\n  name: web", "aHVudGVyMg"),
            ("    client-key-data: LS0tLS1CRUdJTiBSU0Eg", "LS0tLS1CRUdJTiBSU0Eg"),
            (r#"{"auths": {"ghcr.io": {"auth": "am9lOmh1bnRlcjI="}}}"#, "am9lOmh1bnRlcjI"),
        ] {
            let out = redact(text);
            assert!(!out.contains(secret), "{text:?} -> {out:?}");
            assert!(out.contains(HIDDEN), "{text:?} -> {out:?}");
        }
    }

    #[test]
    fn colour_codes_backspaces_and_invisible_characters_cannot_split_a_token() {
        for text in [
            "ghp_\u{1b}[31mabcdefghijklmnopqrstuvwxyz",
            "gh\u{200b}p_abcdefghijklmnopqrstuvwxyz",
            "ghX\u{8}p_abcdefghijklmnopqrstuvwxyz",
            "\u{1b}]0;title\u{7}ghp_abcdefghijklmnopqrstuvwxyz",
            "g\0hp_abcdefghijklmnopqrstuvwxyz",
        ] {
            assert_eq!(redact(text), HIDDEN, "{text:?}");
        }
    }

    #[test]
    fn ordinary_text_is_left_alone() {
        for text in [
            "total 12\ndrwxr-xr-x 2 joe joe 4096 .",
            "listening on http://example.org:8080/x",
            "uptime 3 days",
            "author: Jane",
            "auth: {",
        ] {
            assert_eq!(redact(text), text);
        }
    }
}
