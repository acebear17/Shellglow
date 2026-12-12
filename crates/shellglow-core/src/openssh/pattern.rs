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

/// True when a pattern holds a wildcard or a negation, so it names no single host.
pub fn is_pattern(word: &str) -> bool {
    word.contains(['*', '?', '!', ','])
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
/// leading dot only matched by a leading dot.
pub fn file_name(pattern: &str, name: &str) -> bool {
    if pattern.len() > LONGEST || name.len() > LONGEST {
        return false;
    }
    if name.starts_with('.') && !pattern.starts_with('.') {
        return false;
    }
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    class_match(&p, &n)
}

fn class_match(pattern: &[char], name: &[char]) -> bool {
    // Positions after the last star, to come back to: at most pattern times name steps.
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    loop {
        if t >= name.len() {
            return pattern.iter().skip(p).all(|c| *c == '*');
        }
        let step = match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
                continue;
            }
            Some('?') => Some(1),
            Some('[') => match class(pattern, p, name.get(t).copied()) {
                Some((true, len)) => Some(len),
                Some((false, _)) => None,
                // A class that never closes is an ordinary `[`.
                None => (name.get(t) == Some(&'[')).then_some(1),
            },
            Some(c) if Some(c) == name.get(t) => Some(1),
            _ => None,
        };
        match step {
            Some(len) => {
                p += len;
                t += 1;
            }
            None => match star {
                Some((at, from)) => {
                    p = at + 1;
                    t = from + 1;
                    star = Some((at, t));
                }
                None => return false,
            },
        }
    }
}

/// A `[...]` class at `at`: whether `c` is in it, and how long the class is. `None` when it never closes,
/// in which case `[` is an ordinary character.
fn class(pattern: &[char], at: usize, c: Option<char>) -> Option<(bool, usize)> {
    let c = c?;
    let mut i = at + 1;
    let negated = matches!(pattern.get(i), Some('!' | '^'));
    if negated {
        i += 1;
    }
    let mut found = false;
    let mut first = true;
    loop {
        let here = *pattern.get(i)?;
        if here == ']' && !first {
            return Some((found != negated, i + 1 - at));
        }
        first = false;
        if pattern.get(i + 1) == Some(&'-') && pattern.get(i + 2).is_some_and(|e| *e != ']') {
            let end = *pattern.get(i + 2)?;
            found |= here <= c && c <= end;
            i += 3;
        } else {
            found |= here == c;
            i += 1;
        }
    }
}

/// True when a path holds a file name pattern.
pub fn has_glob(text: &str) -> bool {
    text.contains(['*', '?', '['])
}
