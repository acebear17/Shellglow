// SPDX-License-Identifier: GPL-3.0-only
//! Words printed or sent outside the window: command-line mistakes, a start that fails and what the AI bridge
//! tells a person. They come from the window's own catalogue (ADR 0007 R5), built into the program, so they can
//! be said before there is a window and by a program that has none. Their English is listed for translators in
//! `shellglow-ui/ui/plain-words.slint`.

use crate::Error;
use crate::session::refused;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The translations, by folder under `i18n/`. Number 0 is English.
const CATALOGUES: [(&str, &str); 4] = [
    ("de", include_str!("../../../i18n/de/LC_MESSAGES/shellglow-ui.po")),
    ("es", include_str!("../../../i18n/es/LC_MESSAGES/shellglow-ui.po")),
    ("fr", include_str!("../../../i18n/fr/LC_MESSAGES/shellglow-ui.po")),
    ("pt_PT", include_str!("../../../i18n/pt_PT/LC_MESSAGES/shellglow-ui.po")),
];

static LANGUAGE: AtomicUsize = AtomicUsize::new(0);

/// The language the system uses, such as `pt-PT`.
pub fn system_locale() -> String {
    for v in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(l) = std::env::var(v)
            && !l.is_empty()
        {
            return l;
        }
    }
    sys_locale::get_locale().unwrap_or_default()
}

/// The translation folder for a system language such as "de-AT" or "fr_CA": "" for English, or for a language
/// Shellglow has no translation for.
pub fn folder_for(system: &str) -> &'static str {
    let l = system.to_lowercase();
    let main = l.split(['-', '_', '.']).next().unwrap_or("");
    CATALOGUES.iter().map(|(folder, _)| *folder).find(|f| f.split('_').next() == Some(main)).unwrap_or("")
}

/// Say things in this language from now on, by translation folder; anything else is English.
pub fn use_language(folder: &str) {
    let at = CATALOGUES.iter().position(|(f, _)| *f == folder).map_or(0, |i| i + 1);
    LANGUAGE.store(at, Ordering::Relaxed);
}

/// The system's language from now on, for what is said before the settings are read.
pub fn use_system_language() {
    use_language(folder_for(&system_locale()));
}

/// The text in the language in use; as it is when it has no translation.
pub fn say(english: &str) -> String {
    static READ: [OnceLock<HashMap<String, String>>; 4] = [const { OnceLock::new() }; 4];
    let at = LANGUAGE.load(Ordering::Relaxed).checked_sub(1);
    at.and_then(|i| {
        let (_, po) = CATALOGUES.get(i)?;
        READ.get(i)?.get_or_init(|| read(po)).get(english)
    })
    .map_or_else(|| english.to_string(), Clone::clone)
}

/// `say`, with each `{}` filled in turn.
pub fn fill(english: &str, with: &[&str]) -> String {
    let text = say(english);
    let mut parts = text.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    let mut with = with.iter();
    for part in parts {
        out.push_str(with.next().copied().unwrap_or("{}"));
        out.push_str(part);
    }
    out
}

/// An error in the language in use. What the system or a library said stays in its own words.
pub fn error(e: &Error) -> String {
    let (kind, why) = match e {
        Error::Io(e) => return e.to_string(),
        Error::Cancelled => return say("cancelled"),
        Error::Busy(m) => return say(m),
        Error::Vault(v) => return error(&v.plain()),
        Error::Connect(m) => ("could not connect: {}", m),
        Error::Auth(m) if let Some(said) = refused::translated(m) => return said,
        Error::Auth(m) => ("sign-in failed: {}", m),
        Error::HostKey(m) => ("the server's identity is not trusted: {}", m),
        Error::NotFound(m) => ("not found: {}", m),
        Error::Denied(m) => ("not allowed: {}", m),
        Error::Invalid(m) => ("invalid input: {}", m),
        Error::Store(m) => ("storage problem: {}", m),
        Error::Protocol(m) => ("protocol problem: {}", m),
        Error::Unsupported(m) => ("not supported: {}", m),
    };
    fill(kind, &[&say(why)])
}

/// An error as the window says it: what happened, in the language in use and starting with a capital letter,
/// without the kind of error in front where the words already say all there is.
pub fn plain(e: &Error) -> String {
    let path = |m: &str| m.contains(['/', '\\']) && !m.contains(": ") && !ours(m);
    let (kind, why) = match e {
        Error::Io(e) => return sentence(&system(e)),
        Error::Vault(v) => return plain(&v.plain()),
        Error::Denied(m) if path(m) => ("no access to {}", m),
        Error::Denied(m)
        | Error::Invalid(m)
        | Error::Unsupported(m)
        | Error::Protocol(m)
        | Error::Busy(m) => {
            return sentence(&say(m));
        }
        Error::Connect(m) if m.ends_with(" took too long") => {
            return sentence(&say("the server took too long to answer"));
        }
        Error::Connect(m) if ours(m) => return sentence(&say(m)),
        Error::NotFound(m) if told(m) => return sentence(&say(m)),
        _ => return sentence(&error(e)),
    };
    sentence(&fill(kind, &[why]))
}

/// Whether these are Shellglow's own words for what happened, rather than a name, an address or what a library
/// said.
fn ours(m: &str) -> bool {
    ["the ", "that ", "there ", "there's ", "this ", "it ", "a "].iter().any(|start| m.starts_with(start))
}

/// Whether these words already say that something isn't there, rather than only name it.
fn told(m: &str) -> bool {
    !m.contains(['/', '\\'])
        && ["no such ", "not found", " is ", " isn't ", " doesn't ", " has "]
            .iter()
            .any(|said| m.to_lowercase().contains(said))
}

/// What the system said, in plain words where it is something known. Else as it was said, with its number.
fn system(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    if let Some(inner) = e.get_ref() {
        return say(&inner.to_string());
    }
    // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION
    if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
        return say("another program is using the file");
    }
    say(match e.kind() {
        K::NotFound => "the file or folder isn't there",
        K::PermissionDenied => "access was denied",
        K::StorageFull | K::QuotaExceeded => "there isn't enough room on the disk",
        K::ReadOnlyFilesystem => "the disk is read-only",
        K::InvalidFilename => "that name isn't allowed",
        K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::NotConnected | K::UnexpectedEof => {
            "the connection was lost"
        }
        K::TimedOut => "the server took too long to answer",
        K::HostUnreachable | K::NetworkUnreachable | K::NetworkDown => "the network can't be reached",
        _ => return e.to_string(),
    })
}

/// Starts with a capital letter, unless the first word is a path, a name with a dot in it or the like.
fn sentence(text: &str) -> String {
    let first = text.split_whitespace().next().unwrap_or_default();
    let word = first.trim_end_matches([',', ':', ';', '.']);
    let mut letters = text.chars();
    match letters.next() {
        Some(c) if word.chars().all(|c| c.is_alphabetic() || matches!(c, '\'' | '’' | '-')) => {
            c.to_uppercase().chain(letters).collect()
        }
        _ => text.to_string(),
    }
}

/// The entries of this module's words in a `.po` file.
fn read(po: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for entry in po.replace("\r\n", "\n").split("\n\n") {
        let (mut ours, mut id, mut text, mut into) = (false, String::new(), String::new(), 0);
        for line in entry.lines() {
            let quoted = if let Some(rest) = line.strip_prefix("msgctxt ") {
                ours = rest == "\"PlainWords\"";
                continue;
            } else if let Some(rest) = line.strip_prefix("msgid ") {
                into = 1;
                rest
            } else if let Some(rest) = line.strip_prefix("msgstr ") {
                into = 2;
                rest
            } else {
                line
            };
            let Some(quoted) = quoted.strip_prefix('"').and_then(|q| q.strip_suffix('"')) else { continue };
            match into {
                1 => unescape(quoted, &mut id),
                2 => unescape(quoted, &mut text),
                _ => {}
            }
        }
        if ours && !text.is_empty() {
            found.insert(id, text);
        }
    }
    found
}

fn unescape(quoted: &str, into: &mut String) {
    let mut letters = quoted.chars();
    while let Some(c) = letters.next() {
        into.push(match c {
            '\\' => match letters.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(other) => other,
                None => c,
            },
            c => c,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::plain;
    use crate::Error;
    use std::io::{Error as Io, ErrorKind};

    #[test]
    fn an_error_is_said_plainly_in_the_window() {
        let cases = [
            (Error::Invalid("that name isn't allowed".into()), "That name isn't allowed"),
            (Error::Connect("the connection was lost".into()), "The connection was lost"),
            (
                Error::Connect("the server's answer took too long".into()),
                "The server took too long to answer",
            ),
            (Error::Connect("web-01:22: refused".into()), "Could not connect: web-01:22: refused"),
            (Error::NotFound("there is no such file or folder".into()), "There is no such file or folder"),
            (Error::NotFound("C:/a/b.txt".into()), "Not found: C:/a/b.txt"),
            (Error::Denied("C:/a/b.txt".into()), "No access to C:/a/b.txt"),
            (Error::Protocol("550 Not today".into()), "550 Not today"),
            (Error::Protocol("KeePassXC's answer can't be read".into()), "KeePassXC's answer can't be read"),
            (Error::NotFound("that host".into()), "Not found: that host"),
            (Error::NotFound("C:/this is it/b.txt".into()), "Not found: C:/this is it/b.txt"),
            (
                Error::NotFound("KeePassXC doesn't have that login".into()),
                "KeePassXC doesn't have that login",
            ),
            (Error::Io(Io::from(ErrorKind::StorageFull)), "There isn't enough room on the disk"),
            (Error::Io(Io::from(ErrorKind::ConnectionReset)), "The connection was lost"),
            // A name keeps its letters.
            (Error::Invalid("readme.md is a folder".into()), "readme.md is a folder"),
            (Error::Invalid("/etc is a folder".into()), "/etc is a folder"),
        ];
        for (e, said) in cases {
            assert_eq!(plain(&e), said);
            assert!(!said.contains("os error"));
        }
    }
}
