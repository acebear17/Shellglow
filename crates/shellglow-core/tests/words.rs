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
    for language in ["de", "fr", "pt_PT"] {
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
