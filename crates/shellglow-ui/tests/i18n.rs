// SPDX-License-Identifier: GPL-3.0-only
//! Every word in the window can be translated, and every translation is there.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

/// Names and codes that are the same in every language.
const NAMES: &[&str] = &[
    "",
    "Shellglow",
    "SSH",
    "SOCKS5",
    "HTTP",
    "SQL",
    "Whois",
    "Ctrl K",
    "JetBrains Mono",
    // A specimen of how a highlighting rule looks.
    "Aa",
    "…",
    "  …",
    "  ✓",
    "  ✕",
    " ↑",
    " ↓",
    "/",
    "   ",
    "  ·  ",
    " / ",
    "  +",
];

#[test]
fn no_untranslated_words_in_the_window() {
    let mut bad = Vec::new();
    for e in std::fs::read_dir("ui").unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "slint") {
            continue;
        }
        for (n, line) in std::fs::read_to_string(&p).unwrap().lines().enumerate() {
            for key in ["text:", "title:", "note:", "label:", "placeholder:", "tip:"] {
                for (i, _) in line.match_indices(key) {
                    let rest = line[i + key.len()..].trim_start();
                    if let Some(q) = rest.strip_prefix('"') {
                        let word = q.split('"').next().unwrap_or("");
                        let plain = word.chars().all(|c| !c.is_alphabetic());
                        // Examples of what to type are the same everywhere.
                        let example = word.chars().any(|c| ".:/@-{0123456789".contains(c));
                        if !plain && !example && !NAMES.contains(&word) && !word.starts_with("COM") {
                            bad.push(format!("{}:{} {word}", p.display(), n + 1));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The translations, by folder under i18n/. A new one is added here and to the language setting.
const LANGUAGES: &[&str] = &["pt_PT", "de", "fr", "es"];

#[test]
fn every_language_has_every_word() {
    let pot = std::fs::read_to_string("../../i18n/shellglow-ui.pot").unwrap();
    // Long texts are wrapped in one file and not in the other, so count the entries.
    let entries = |t: &str| t.lines().filter(|l| l.starts_with("msgctxt ")).count();
    for language in LANGUAGES {
        let po =
            std::fs::read_to_string(format!("../../i18n/{language}/LC_MESSAGES/shellglow-ui.po")).unwrap();
        assert_eq!(entries(&po), entries(&pot), "{language}");
        let empty = po.lines().skip(8).filter(|l| *l == "msgstr \"\"").count();
        assert_eq!(empty, 0, "{language}: words without a translation");
        // Every {} in the English is in the translation.
        let lines: Vec<&str> = po.lines().collect();
        for w in lines.windows(2).filter(|w| w[0].starts_with("msgid ")) {
            assert_eq!(w[0].matches("{}").count(), w[1].matches("{}").count(), "{language}: {}", w[0]);
        }
    }
}
