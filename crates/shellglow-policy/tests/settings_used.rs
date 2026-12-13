// SPDX-License-Identifier: GPL-3.0-only
//! Every setting an administrator can fix does something, or says that it doesn't yet.
// A test fails by panicking.
#![allow(clippy::unwrap_used)]

use shellglow_policy::Schema;
use std::collections::BTreeSet;
use std::path::Path;

/// What the description of a setting nothing reads yet has to say.
const RESERVED: &str = "Reserved: it has no effect yet.";

/// The programs people get. What only other crates read has no effect for them.
const SHIPPED: [&str; 2] = ["shellglow-ui", "shellglow-mcp"];

/// The crates of this workspace that end up in those programs.
fn shipped(crates: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut open: Vec<String> = SHIPPED.map(String::from).into();
    while let Some(name) = open.pop() {
        if !found.insert(name.clone()) {
            continue;
        }
        let manifest = std::fs::read_to_string(crates.join(&name).join("Cargo.toml")).unwrap();
        let mut section = "";
        for line in manifest.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
            } else if section.ends_with("dependencies]")
                && !section.contains("dev-")
                && !section.contains("build-")
            {
                let key = line.split(['.', '=', ' ']).next().unwrap_or("");
                if key.starts_with("shellglow-") {
                    open.push(key.into());
                }
            }
        }
    }
    found
}

/// The program's own code, without its tests.
fn code(folder: &Path, out: &mut String) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                code(&path, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            out.push_str(without_tests(&text));
            out.push('\n');
        }
    }
}

/// What comes before a file's own block of tests, which is the last thing in it.
fn without_tests(text: &str) -> &str {
    let block = text.match_indices("\n#[cfg(test)]\n").find(|(at, mark)| {
        let mut after = text[at + mark.len()..].lines().skip_while(|l| l.starts_with("#["));
        after.next().is_some_and(|l| l.starts_with("mod ") && l.ends_with('{'))
    });
    block.map_or(text, |(at, _)| &text[..at])
}

#[test]
fn every_setting_is_read_somewhere_or_says_it_is_reserved() {
    let mut all = String::new();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let shipped = shipped(crates);
    assert!(shipped.contains("shellglow-core"), "{shipped:?}");
    for name in &shipped {
        code(&crates.join(name).join("src"), &mut all);
    }
    let mut wrong = Vec::new();
    for s in Schema::embedded().settings() {
        let read = all.contains(&format!("\"{}\"", s.key));
        let reserved = s.description.ends_with(RESERVED);
        if !read && !reserved {
            wrong.push(format!("{}: nothing in the app reads it, and its description doesn't say so", s.key));
        }
        if read && reserved {
            wrong.push(format!("{}: it is read now, so it isn't reserved", s.key));
        }
        if reserved && s.show {
            wrong.push(format!("{}: shown in Settings without an effect", s.key));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
