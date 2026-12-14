// SPDX-License-Identifier: GPL-3.0-only
//! Looks for text in many files. The text editor is a crate of its own, `shellglow-editor` (ADR 0055).

use super::duplicates::walk;
use super::{Cancel, blocking};
use crate::{Error, Result};
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub pattern: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

impl Query {
    fn compile(&self) -> Result<Regex> {
        if self.pattern.is_empty() {
            return Err(Error::Invalid("nothing to look for".into()));
        }
        let mut pattern = if self.regex { self.pattern.clone() } else { regex::escape(&self.pattern) };
        if self.whole_word {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        let built =
            RegexBuilder::new(&pattern).case_insensitive(!self.case_sensitive).multi_line(true).build();
        built.map_err(|e| Error::Invalid(format!("the search pattern does not work: {e}")))
    }
}

/// The text of a file, and whether it was UTF-16, where bytes that are zero don't mean it is no text.
fn decode(bytes: &[u8]) -> (String, bool) {
    let latin1 = || bytes.iter().map(|b| char::from(*b)).collect::<String>();
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf])
        && let Ok(text) = std::str::from_utf8(rest)
    {
        return (text.to_string(), false);
    }
    let utf16 = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let (pairs, rest) = bytes.as_chunks::<2>();
        let text =
            char::decode_utf16(pairs.iter().map(|p| read(*p))).collect::<std::result::Result<String, _>>();
        text.ok().filter(|_| rest.is_empty())
    };
    if let Some(text) = bytes.strip_prefix(&[0xff, 0xfe]).and_then(|b| utf16(b, u16::from_le_bytes)) {
        return (text, true);
    }
    if let Some(text) = bytes.strip_prefix(&[0xfe, 0xff]).and_then(|b| utf16(b, u16::from_be_bytes)) {
        return (text, true);
    }
    // Without a mark, UTF-16 shows itself by a zero in nearly every second byte.
    let (pairs, _) = bytes.as_chunks::<2>();
    let sample = pairs.len().min(512);
    if sample >= 4 {
        let zeros = |pick: fn(&[u8; 2]) -> u8| pairs.iter().take(sample).filter(|p| pick(p) == 0).count();
        let (first, second) = (zeros(|p| p[0]), zeros(|p| p[1]));
        if second * 10 >= sample * 7
            && first == 0
            && let Some(text) = utf16(bytes, u16::from_le_bytes)
        {
            return (text, true);
        }
        if first * 10 >= sample * 7
            && second == 0
            && let Some(text) = utf16(bytes, u16::from_be_bytes)
        {
            return (text, true);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_string(), false),
        Err(_) => (latin1(), false),
    }
}

/// A file's bytes, or `None` when it has more than `most`. Reads no further than that, even when
/// the file grows meanwhile.
fn read_at_most(path: &Path, most: u64) -> Result<Option<Vec<u8>>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let size = file.metadata().map(|m| m.len()).unwrap_or_default();
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(most)).unwrap_or_default());
    file.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= most).then_some(bytes))
}

#[derive(Clone, Debug)]
pub struct SearchOptions {
    /// Only files whose name fits one of these, such as `*.conf`. Empty means every file.
    pub names: Vec<String>,
    /// Folder names to leave out.
    pub skip: Vec<String>,
    /// Larger files are left out.
    pub largest_file: u64,
    /// Stop after this many matches.
    pub limit: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            skip: [".git", "node_modules", "target"].map(String::from).to_vec(),
            largest_file: 8 << 20,
            limit: 10_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatch {
    pub path: PathBuf,
    /// From 1.
    pub line: usize,
    pub text: String,
    /// Bytes of `text` that match.
    pub range: Range<usize>,
}

/// Search every text file under `folder`. Matches are found line by line; binary files and links are left out.
pub async fn find_in_files(
    folder: PathBuf,
    query: Query,
    options: SearchOptions,
    cancel: Cancel,
) -> Result<Vec<FileMatch>> {
    let regex = query.compile()?;
    blocking(move || {
        let mut files = Vec::new();
        walk(&folder, &options.skip, &cancel, &mut |path, size| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let wanted = options.names.is_empty() || options.names.iter().any(|p| name_fits(p, &name));
            if wanted && size <= options.largest_file {
                files.push(path);
            }
        })?;
        let mut found = Vec::new();
        for path in files {
            cancel.check()?;
            let Ok(Some(bytes)) = read_at_most(&path, options.largest_file) else { continue };
            let (text, utf16) = decode(&bytes);
            if !utf16 && bytes.iter().take(8192).any(|b| *b == 0) {
                continue;
            }
            for (line, text) in text.lines().enumerate() {
                for hit in regex.find_iter(text).filter(|m| !m.is_empty()).take(MOST_PER_LINE) {
                    if found.len() >= options.limit {
                        return Ok(found);
                    }
                    let (text, range) = around(text, hit.range());
                    found.push(FileMatch { path: path.clone(), line: line + 1, text, range });
                }
            }
        }
        Ok(found)
    })
    .await
}

/// How many finds one line may have.
const MOST_PER_LINE: usize = 20;
/// How much of a line is kept on each side of a find, in bytes.
const AROUND: usize = 120;

/// The part of a line around a find, and where the find is in it. Some lines are millions of letters long.
fn around(text: &str, range: Range<usize>) -> (String, Range<usize>) {
    let mut start = range.start.saturating_sub(AROUND);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = range.end.min(range.start + 8 * AROUND).saturating_add(AROUND).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    let part = text.get(start..end).unwrap_or_default().to_string();
    let len = part.len();
    (part, (range.start - start).min(len)..(range.end - start).min(len))
}

/// Whether a file name fits a pattern where `*` is anything and `?` is one letter. Case does not matter.
pub fn name_fits(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || Some(c) == name.get(n) => (p, n) = (p + 1, n + 1),
            _ => match &mut star {
                // Let the last star take one more letter.
                Some((at, taken)) => {
                    *taken += 1;
                    (p, n) = (*at + 1, *taken);
                }
                None => return false,
            },
        }
    }
    pattern.get(p..).unwrap_or_default().iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::super::testing::Folder;
    use super::*;

    fn literal(pattern: &str) -> Query {
        Query { pattern: pattern.into(), case_sensitive: true, ..Query::default() }
    }
    fn pattern(pattern: &str) -> Query {
        Query { regex: true, ..literal(pattern) }
    }

    #[test]
    fn files_are_read_no_further_than_allowed() {
        let folder = Folder::new();
        let path = folder.write("a.txt", "0123456789");
        assert_eq!(read_at_most(&path, 10).unwrap().as_deref(), Some(&b"0123456789"[..]));
        assert_eq!(read_at_most(&path, 9).unwrap(), None);
        assert!(read_at_most(&folder.path().join("none"), 9).is_err());
    }

    #[test]
    fn name_patterns() {
        for (p, n, want) in [
            ("*.rs", "main.RS", true),
            ("*.rs", "main.rsx", false),
            ("a?c*", "abcdef", true),
            ("*a*b*", "xxaxxbxx", true),
            ("", "", true),
            ("*", "", true),
            ("?", "", false),
            ("*ab", "aab", true),
        ] {
            assert_eq!(name_fits(p, n), want, "{p} {n}");
        }
    }

    #[tokio::test]
    async fn many_files_are_searched() {
        let folder = Folder::new();
        folder.write("a.conf", "Port 22\r\nport 22 port\n");
        folder.write("sub/b.txt", "port\n");
        folder.write("sub/b.bin", b"port\0port");
        folder.write(".git/c.conf", "port\n");
        folder.write(
            "wide.conf",
            "\u{feff}port\n".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>(),
        );
        let root = folder.path().to_path_buf();
        let search = |options| find_in_files(root.clone(), literal("port"), options, Cancel::new());
        let found = search(SearchOptions::default()).await.unwrap();
        let got: Vec<_> = found
            .iter()
            .map(|m| (m.path.file_name().unwrap().to_str().unwrap(), m.line, m.range.clone()))
            .collect();
        assert_eq!(
            got,
            [("a.conf", 2, 0..4), ("a.conf", 2, 8..12), ("wide.conf", 1, 0..4), ("b.txt", 1, 0..4)]
        );
        let only = SearchOptions { names: vec!["*.txt".into()], ..SearchOptions::default() };
        assert_eq!(search(only).await.unwrap().len(), 1);
        let few = SearchOptions { limit: 2, ..SearchOptions::default() };
        assert_eq!(search(few).await.unwrap().len(), 2);
        let cancel = Cancel::new();
        cancel.cancel();
        let stopped = find_in_files(root.clone(), literal("port"), SearchOptions::default(), cancel).await;
        assert!(matches!(stopped, Err(Error::Cancelled)));
    }

    #[tokio::test]
    async fn files_in_every_encoding_are_searched() {
        let folder = Folder::new();
        let wide = |text: &str, be: bool| {
            text.encode_utf16()
                .flat_map(|u| if be { u.to_be_bytes() } else { u.to_le_bytes() })
                .collect::<Vec<u8>>()
        };
        folder.write("a", "\u{feff}# é\nport=1\n");
        folder.write("b", wide("\u{feff}# é😀\r\nport=2\r\n", false));
        folder.write("c", wide("\u{feff}# é😀\nport=3\n", true));
        folder.write("d", wide("[ascii]\nport=4\n", false));
        folder.write("e", wide("[ascii]\nport=5\n", true));
        folder.write("f", b"# \xe9\nport=6\n");
        folder.write("g", b"\0\nport=7\n");
        let root = folder.path().to_path_buf();
        let find = async |query| {
            let found = find_in_files(root.clone(), query, SearchOptions::default(), Cancel::new()).await;
            let mut found: Vec<_> = found.unwrap().into_iter().map(|m| (m.line, m.text)).collect();
            found.sort();
            found
        };
        let all: Vec<_> = (1..=6).map(|n| (2, format!("port={n}"))).collect();
        assert_eq!(find(literal("port")).await, all);
        assert_eq!(find(literal("é")).await.len(), 4);
        // What is asked for is plain text unless it is said to be a pattern.
        assert_eq!(find(pattern(r"^port=[12]$")).await, all[..2]);
        assert!(find(literal("por.")).await.is_empty());
        assert!(find(literal("PORT")).await.is_empty());
        assert_eq!(find(Query { case_sensitive: false, ..literal("PORT") }).await, all);
        assert!(find(Query { whole_word: true, ..literal("por") }).await.is_empty());
        for bad in [literal(""), pattern("(")] {
            let r = find_in_files(root.clone(), bad, SearchOptions::default(), Cancel::new()).await;
            assert!(matches!(r, Err(Error::Invalid(_))));
        }
    }
}
