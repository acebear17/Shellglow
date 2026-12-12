// SPDX-License-Identifier: GPL-3.0-only
//! Host patterns as OpenSSH's `match.c` reads them, and file name patterns for `Include`.

/// The most characters a pattern or a name may have here; longer ones never match. Real ones are far shorter.
const LONGEST: usize = 1024;

/// `*` and `?`, remembering only the last star so a pattern with many stars costs at most its
/// length times the text's, never more.
pub fn wildcard(pattern: &str, text: &str) -> bool {
    if pattern.len() > LONGEST || text.len() > LONGEST {
        return false;
    }
    if !pattern.contains(['*', '?']) {
        return pattern == text;
    }
    let (pattern, text): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(c) if *c == '?' || Some(c) == text.get(t) => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((at, from)) => {
                    p = at + 1;
                    t = from + 1;
                    star = Some((at, t));
                }
                None => return false,
            },
        }
    }
    pattern.iter().skip(p).all(|c| *c == '*')
}

/// True when a word of a `Host` line holds a wildcard or a negation, so it names no single host. A comma is
/// an ordinary character there: only `Match` splits lists at it.
pub fn is_pattern(word: &str) -> bool {
    word.contains(['*', '?', '!'])
}

/// The patterns of a `Host` line: one negated pattern that matches rules the line out, otherwise any plain
/// pattern that matches is enough. OpenSSH compares these as written, without folding case.
pub fn host_line(patterns: &[String], host: &str) -> bool {
    let mut matched = false;
    for pattern in patterns {
        match pattern.strip_prefix('!') {
            Some(negated) if wildcard(negated, host) => return false,
            Some(_) => {}
            None if wildcard(pattern, host) => matched = true,
            None => {}
        }
    }
    matched
}

/// A comma-separated list, as `Match` uses it (`match_pattern_list`): a negated entry that matches means no
/// match. With `fold`, both sides are compared in lower case, as OpenSSH does for host names.
pub fn list(text: &str, list: &str, fold: bool) -> bool {
    let folded = if fold { text.to_lowercase() } else { text.to_string() };
    let mut matched = false;
    for entry in list.split(',') {
        let (negated, entry) = match entry.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, entry),
        };
        let entry = if fold { entry.to_lowercase() } else { entry.to_string() };
        if wildcard(&entry, &folded) {
            if negated {
                return false;
            }
            matched = true;
        }
    }
    matched
}

/// A file name pattern as `glob(3)` reads it: `*`, `?` and `[...]` classes (`!` or `^` negates), and a
/// leading dot only matched by a leading dot. Read once, then used for every name in a folder.
pub struct FileName(Option<Vec<Part>>);

enum Part {
    Star,
    Any,
    Char(char),
    /// Negated or not, and the ranges it holds.
    Class(bool, Vec<(char, char)>),
}

impl FileName {
    pub fn new(pattern: &str) -> Self {
        if pattern.len() > LONGEST {
            return Self(None);
        }
        let pattern: Vec<char> = pattern.chars().collect();
        let mut parts = Vec::new();
        let mut at = 0;
        // Once one `[` never closes, no later one does either.
        let mut open = false;
        while let Some(&c) = pattern.get(at) {
            let class = if c == '[' && !open { class(&pattern, at) } else { None };
            open |= c == '[' && class.is_none();
            let (part, len) = class.unwrap_or(match c {
                '*' => (Part::Star, 1),
                '?' => (Part::Any, 1),
                // A class that never closes is an ordinary `[`.
                c => (Part::Char(c), 1),
            });
            parts.push(part);
            at += len;
        }
        Self(Some(parts))
    }

    pub fn matches(&self, name: &str) -> bool {
        let Some(parts) = &self.0 else { return false };
        if name.len() > LONGEST || (name.starts_with('.') && !matches!(parts.first(), Some(Part::Char('.'))))
        {
            return false;
        }
        let name: Vec<char> = name.chars().collect();
        // Positions after the last star, to come back to: at most the pattern's length times the name's.
        let (mut p, mut t) = (0usize, 0usize);
        let mut star: Option<(usize, usize)> = None;
        while let Some(&c) = name.get(t) {
            let fits = match parts.get(p) {
                Some(Part::Star) => {
                    star = Some((p, t));
                    p += 1;
                    continue;
                }
                Some(Part::Any) => true,
                Some(Part::Char(want)) => *want == c,
                Some(Part::Class(negated, ranges)) => {
                    ranges.iter().any(|(from, to)| *from <= c && c <= *to) != *negated
                }
                None => false,
            };
            if fits {
                p += 1;
                t += 1;
            } else if let Some((at, from)) = star {
                p = at + 1;
                t = from + 1;
                star = Some((at, t));
            } else {
                return false;
            }
        }
        parts.iter().skip(p).all(|p| matches!(p, Part::Star))
    }
}

/// [`FileName`] for one name.
pub fn file_name(pattern: &str, name: &str) -> bool {
    FileName::new(pattern).matches(name)
}

/// The `[...]` class at `at`, and how long it is. `None` when it never closes.
fn class(pattern: &[char], at: usize) -> Option<(Part, usize)> {
    let mut i = at + 1;
    let negated = matches!(pattern.get(i), Some('!' | '^'));
    if negated {
        i += 1;
    }
    let mut ranges = Vec::new();
    loop {
        let here = *pattern.get(i)?;
        if here == ']' && !ranges.is_empty() {
            return Some((Part::Class(negated, ranges), i + 1 - at));
        }
        match pattern.get(i + 2) {
            Some(end) if *end != ']' && pattern.get(i + 1) == Some(&'-') => {
                ranges.push((here, *end));
                i += 3;
            }
            _ => {
                ranges.push((here, here));
                i += 1;
            }
        }
    }
}

/// True when a path holds a file name pattern.
pub fn has_glob(text: &str) -> bool {
    text.contains(['*', '?', '['])
}
