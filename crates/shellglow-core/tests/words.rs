// SPDX-License-Identifier: GPL-3.0-only
//! What is printed outside the window is in the person's language. The language is one for the whole process,
//! so these run in a process of their own.
// A test fails by panicking.
#![allow(clippy::unwrap_used)]

use shellglow_core::cli::Cli;
use shellglow_core::words;

#[test]
fn command_line_mistakes_are_said_in_the_person_s_language() {
    let wrong: &[&[&str]] = &[
        &["--hidden=1"],
        &["--exec"],
        &["--dpi", "5"],
        &["--screenshot", "a.txt"],
        &["--nonsense-of-all-sorts"],
        &["--hiden"],
        &["--edit", "a", "--edit", "b"],
        &["--edit", "a", "--view", "b"],
        &["ssh"],
        &["ssh", "-Z", "h"],
        &["ssh", "-p"],
        &["ssh", "h", "-p", "0"],
        &["telnet", "-x"],
        &["serial", "COM3", "fast"],
        &["ssh", "bad host"],
    ];
    let english: Vec<String> =
        wrong.iter().map(|a| words::error(&Cli::parse(a.iter().copied()).unwrap_err())).collect();
    for (a, said) in wrong.iter().zip(&english) {
        assert_eq!(*said, Cli::parse(a.iter().copied()).unwrap_err().to_string(), "{a:?}");
    }
    for language in ["de", "es", "fr", "pt_PT"] {
        words::use_language(language);
        for (a, english) in wrong.iter().zip(&english) {
            let said = words::error(&Cli::parse(a.iter().copied()).unwrap_err());
            let (kind, why) = said.split_once(':').unwrap();
            let (english_kind, english_why) = english.split_once(':').unwrap();
            assert_ne!(kind.trim(), english_kind, "{language} {a:?}: {said}");
            assert_ne!(why, english_why, "{language} {a:?}: {said}");
        }
        assert_ne!(words::say(shellglow_core::cli::HELP), shellglow_core::cli::HELP, "{language}");
    }
    words::use_language("");
    assert_eq!(words::say("the host is missing"), "the host is missing");
    // A text with no translation comes back as it is, and what is put in is never read as a place to fill.
    words::use_language("de");
    assert_eq!(words::say("no such words"), "no such words");
    assert_eq!(words::fill("{} / {}", &["{}", "b"]), "{} / b");
}

/// A source without its tests.
fn made(source: &'static str) -> &'static str {
    source
        .split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap()
        .split("#[cfg(test)]\r\nmod tests {")
        .next()
        .unwrap()
}

/// What the transfer queue says about a file, and the AI bridge about its token file, is in the person's language
/// too, so each text they use has to be in every catalogue, with as many places to fill.
#[test]
fn what_the_transfer_queue_and_the_ai_bridge_say_is_translated() {
    let sources = [
        include_str!("../src/fs.rs"),
        made(include_str!("../src/words.rs")),
        made(include_str!("../src/transfer/ftp/conn.rs")),
        made(include_str!("../src/transfer/ftp/mod.rs")),
        made(include_str!("../src/transfer/guarded.rs")),
        made(include_str!("../src/transfer/http.rs")),
        made(include_str!("../src/transfer/local.rs")),
        made(include_str!("../src/transfer/s3.rs")),
        made(include_str!("../src/transfer/sftp.rs")),
        made(include_str!("../src/transfer/tree.rs")),
        include_str!("../src/transfer/verify.rs"),
        include_str!("../src/transfer/queue/work.rs"),
        include_str!("../src/transfer/queue/persist.rs"),
        include_str!("../src/transfer/queue/restore.rs"),
        include_str!("../src/engine/transfers.rs"),
        made(include_str!("../src/engine/ai.rs")),
        made(include_str!("../src/engine/ai_view.rs")),
        include_str!("../src/access/gate.rs"),
        made(include_str!("../src/access/guard.rs")),
        made(include_str!("../src/access/permissions.rs")),
        include_str!("../src/access/workspace.rs"),
        made(include_str!("../src/live.rs")),
        include_str!("../../shellglow-mcp/src/private.rs"),
    ];
    let mut said = Vec::new();
    for source in sources {
        // What the window says of an error is looked up by its words, wherever it was made.
        let places = [
            "say(",
            "fill(",
            "Error::Connect(",
            "Error::NotFound(",
            "Error::Denied(",
            "Error::Invalid(",
            "Error::Protocol(",
            "Error::Unsupported(",
            "Error::Busy(",
        ];
        for call in places {
            for (at, _) in source.match_indices(call) {
                let Some(text) = source[at + call.len()..].trim_start().strip_prefix('"') else { continue };
                said.push(text.split('"').next().unwrap());
            }
        }
    }
    assert!(said.len() > 30, "they were found: {}", said.len());
    let catalogues = [
        include_str!("../../../i18n/de/LC_MESSAGES/shellglow-ui.po"),
        include_str!("../../../i18n/fr/LC_MESSAGES/shellglow-ui.po"),
        include_str!("../../../i18n/pt_PT/LC_MESSAGES/shellglow-ui.po"),
    ];
    for text in said {
        for po in catalogues {
            let po = po.replace("\r\n", "\n");
            let entry = format!("msgctxt \"PlainWords\"\nmsgid \"{text}\"\nmsgstr \"");
            let (_, rest) = po.split_once(&entry).unwrap_or_else(|| panic!("not translated: {text}"));
            let translated = rest.lines().next().unwrap().trim_end_matches('"');
            assert!(!translated.is_empty(), "{text}");
            assert_eq!(translated.matches("{}").count(), text.matches("{}").count(), "{text}");
        }
    }
}
