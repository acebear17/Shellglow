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
const CATALOGUES: [(&str, &str); 3] = [
    ("de", include_str!("../../../i18n/de/LC_MESSAGES/shellglow-ui.po")),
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
    static READ: [OnceLock<HashMap<String, String>>; 3] = [const { OnceLock::new() }; 3];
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
