// SPDX-License-Identifier: GPL-3.0-only
//! Every word the editor shows can be translated, and every translation is there. The template is made with
//! `slint-tr-extractor -o i18n/shellglow-editor-ui.pot -d shellglow-editor-ui --package-name Shellglow ui/*.slint`.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

const LANGUAGES: &[&str] = &["pt_PT", "de", "fr", "es"];

/// Each entry as (context, words, plural words), with lines that were wrapped put back together.
fn entries(file: &str) -> Vec<(String, String, Vec<String>)> {
    let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut at = "";
    for line in file.lines() {
        let (key, rest) = match line.split_once(' ') {
            Some((k, r)) if k.starts_with("msg") => (k, r),
            _ if line.starts_with('"') => ("", line),
            _ => continue,
        };
        let words = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(rest);
        match key {
            "msgctxt" => out.push((words.into(), String::new(), Vec::new())),
            "msgid" if !out.is_empty() => out.last_mut().unwrap().1 = words.into(),
            k if k.starts_with("msgstr") && !out.is_empty() => out.last_mut().unwrap().2.push(words.into()),
            "" if at == "msgid" && !out.is_empty() => out.last_mut().unwrap().1.push_str(words),
            "" if at == "msgstr" && !out.is_empty() => {
                if let Some(t) = out.last_mut().unwrap().2.last_mut() {
                    t.push_str(words);
                }
            }
            _ => {}
        }
        if !key.is_empty() {
            at = match key {
                "msgid" => "msgid",
                k if k.starts_with("msgstr") => "msgstr",
                _ => "other",
            };
        }
    }
    out
}

#[test]
fn every_language_has_every_word() {
    let pot = entries(&std::fs::read_to_string("i18n/shellglow-editor-ui.pot").unwrap());
    assert!(pot.len() > 100);
    for language in LANGUAGES {
        let path = format!("i18n/{language}/LC_MESSAGES/shellglow-editor-ui.po");
        let po = entries(&std::fs::read_to_string(path).unwrap());
        assert_eq!(po.len(), pot.len(), "{language}");
        for (a, b) in pot.iter().zip(&po) {
            assert_eq!((&a.0, &a.1), (&b.0, &b.1), "{language}");
            for t in &b.2 {
                assert!(!t.is_empty(), "{language}: {:?} has no translation", b.1);
                for hole in ["{}", "{n}"] {
                    assert_eq!(b.1.matches(hole).count(), t.matches(hole).count(), "{language}: {:?}", b.1);
                }
            }
        }
    }
}

/// The template has what the window says now: each `@tr("…")` is in it.
#[test]
fn the_template_is_up_to_date() {
    let pot = std::fs::read_to_string("i18n/shellglow-editor-ui.pot").unwrap();
    let known: Vec<String> = entries(&pot).into_iter().map(|e| e.1).collect();
    let mut seen = 0;
    for e in std::fs::read_dir("ui").unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "slint") {
            continue;
        }
        let source = std::fs::read_to_string(&p).unwrap();
        for piece in source.split("@tr(\"").skip(1) {
            let quoted = piece.replace("\\\"", "\u{1}");
            let words = quoted.split('"').next().unwrap_or_default().replace('\u{1}', "\\\"");
            assert!(known.contains(&words), "{}: {words:?} is not in the template", p.display());
            seen += 1;
        }
    }
    assert!(seen >= known.len(), "the template has words the window no longer says");
}
