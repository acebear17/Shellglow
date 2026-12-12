// SPDX-License-Identifier: GPL-3.0-only
//! Name patterns for including and leaving out files: shell wildcards, read once and matched in linear time.
//!
//! `*` is any text within one name, `**` any text across folders, `?` one character, `[abc]`, `[a-z]` and `[!a]`
//! a set. A pattern without `/` is matched against the name alone, wherever it is; one with `/` against the whole
//! path below the folder being walked, with no leading `/`.

use crate::{Error, Result};
use regex::Regex;

/// The longest pattern taken.
const LONGEST: usize = 1024;

/// One wildcard pattern.
#[derive(Clone, Debug)]
pub struct Pattern {
    text: String,
    whole_path: bool,
    regex: Regex,
}

impl Pattern {
    /// Reads `text`; `ignore_case` makes `README` and `readme` match alike.
    pub fn new(text: &str, ignore_case: bool) -> Result<Self> {
        if text.is_empty() || text.len() > LONGEST {
            return Err(Error::Invalid("a pattern must have between 1 and 1024 characters".into()));
        }
        let trimmed = text.trim_start_matches('/');
        let whole_path = trimmed.contains('/');
        let body = translate(trimmed)?;
        let flags = if ignore_case { "(?i)" } else { "" };
        let regex = regex::RegexBuilder::new(&format!(r"{flags}\A(?s:{body})\z"))
            .size_limit(1 << 20)
            .build()
            .map_err(|e| Error::Invalid(format!("{text}: {e}")))?;
        Ok(Self { text: text.to_string(), whole_path, regex })
    }

    /// Whether it matches the entry at `path` (below the walked folder, `/` between names, no leading `/`).
    pub fn matches(&self, path: &str) -> bool {
        let path = path.trim_start_matches('/');
        if self.whole_path {
            self.regex.is_match(path)
        } else {
            self.regex.is_match(path.rsplit('/').next().unwrap_or(path))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

fn translate(pattern: &str) -> Result<String> {
    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        match c {
            '*' if chars.get(i + 1) == Some(&'*') => {
                // `**/` also matches nothing at all, so `a/**/b` matches `a/b`.
                if chars.get(i + 2) == Some(&'/') {
                    out.push_str("(?:.*/)?");
                    i += 3;
                } else {
                    out.push_str(".*");
                    i += 2;
                }
                continue;
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '[' => {
                let end = chars.iter().skip(i + 2).position(|c| *c == ']').map(|p| p + i + 2);
                let Some(end) = end else {
                    return Err(Error::Invalid(format!("{pattern}: a `[` has no `]`")));
                };
                let inner: String = chars.get(i + 1..end).unwrap_or_default().iter().collect();
                let (negated, inner) = match inner.strip_prefix(['!', '^']) {
                    Some(rest) => (true, rest.to_string()),
                    None => (false, inner),
                };
                if inner.is_empty() {
                    return Err(Error::Invalid(format!("{pattern}: a set has nothing in it")));
                }
                // Whatever the set holds or leaves out, it never takes the `/` between names.
                out.push_str(if negated { "[[^" } else { "[[" });
                for ch in inner.chars() {
                    if matches!(ch, '\\' | '[' | ']' | '^' | '&' | '~') {
                        out.push('\\');
                    }
                    out.push(ch);
                }
                out.push_str("]&&[^/]]");
                i = end + 1;
                continue;
            }
            c => out.push_str(&regex::escape(&c.to_string())),
        }
        i += 1;
    }
    Ok(out)
}

/// Patterns that say which entries to take: none of `exclude`, and one of `include` when there are any.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub include: Vec<Pattern>,
    pub exclude: Vec<Pattern>,
}

impl Filter {
    /// Reads both lists of patterns.
    pub fn new(include: &[String], exclude: &[String], ignore_case: bool) -> Result<Self> {
        let read =
            |list: &[String]| list.iter().map(|p| Pattern::new(p, ignore_case)).collect::<Result<Vec<_>>>();
        Ok(Self { include: read(include)?, exclude: read(exclude)? })
    }

    /// Whether a file at `path` is taken.
    pub fn takes_file(&self, path: &str) -> bool {
        !self.excludes(path) && (self.include.is_empty() || self.include.iter().any(|p| p.matches(path)))
    }

    /// Whether a folder at `path` is gone into: only `exclude` can keep one out, since what it holds may match.
    pub fn excludes(&self, path: &str) -> bool {
        self.exclude.iter().any(|p| p.matches(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pattern: &str, path: &str) -> bool {
        Pattern::new(pattern, false).unwrap().matches(path)
    }

    #[test]
    fn wildcards_match_names_and_paths() {
        assert!(m("*.txt", "a/b/notes.txt"));
        assert!(!m("*.txt", "a/b/notes.txt.bak"));
        assert!(m("?.log", "x/1.log"));
        assert!(!m("?.log", "x/12.log"));
        assert!(m("[ab]*", "beta"));
        assert!(!m("[!ab]*", "beta"));
        assert!(m("src/*.rs", "src/main.rs"));
        assert!(!m("src/*.rs", "src/deep/main.rs"));
        assert!(m("src/**/*.rs", "src/main.rs"));
        assert!(m("src/**/*.rs", "src/a/b/main.rs"));
        assert!(m("**/target", "x/y/target"));
        assert!(m("a+b(1).txt", "a+b(1).txt"), "regex characters are plain");
        assert!(Pattern::new("*.TXT", true).unwrap().matches("a.txt"));
        assert!(!m("*.TXT", "a.txt"));
        // A set is one character of one name, whether it says what it takes or what it doesn't.
        assert!(m("a[!b]c/*", "axc/y") && !m("a[!b]c/*", "a/c/y"));
        assert!(m("a[+-9]c/*", "a.c/y") && !m("a[+-9]c/*", "a/c/y"), "`/` is between `+` and `9`");
        assert!(!m("a[/]c", "a/c"));
        assert!(Pattern::new("[abc", false).is_err());
        assert!(Pattern::new("[!]", false).is_err());
        assert!(Pattern::new("", false).is_err());
    }

    #[test]
    fn a_filter_includes_and_excludes() {
        let f = Filter::new(&["*.rs".into()], &["target".into(), "*.tmp.rs".into()], false).unwrap();
        assert!(f.takes_file("src/main.rs"));
        assert!(!f.takes_file("src/x.tmp.rs"));
        assert!(!f.takes_file("README.md"));
        assert!(f.excludes("a/target"));
        assert!(!f.excludes("src"));
        assert!(Filter::default().takes_file("anything"));
    }
}
