// SPDX-License-Identifier: GPL-3.0-only
//! A text editor without a window: the text, undo, find and replace, saving, searching many files.
//!
//! Places in the text are byte offsets into [`Document::text`], where every line ends with `\n`.

use super::duplicates::walk;
use super::syntax::{Language, by_line, highlight};
use super::{Cancel, blocking};
use crate::{Error, Result};
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Files larger than this are refused.
pub const LARGEST: usize = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    Latin1,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
}

/// Line and column, both from 0. The column counts characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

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

#[derive(Clone, Debug)]
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
}

/// An open text.
#[derive(Clone, Debug)]
pub struct Document {
    text: String,
    /// Where each line starts.
    starts: Vec<usize>,
    pub encoding: Encoding,
    /// Whether the file starts with a byte-order mark.
    pub bom: bool,
    pub line_ending: LineEnding,
    /// The file used both kinds of line ending; saving makes them all the same.
    pub mixed_endings: bool,
    pub language: Language,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// How long `undo` was when the text was last saved.
    saved: Option<usize>,
    /// Typing may still join the last undo step.
    joining: bool,
}

impl Default for Document {
    fn default() -> Self {
        Self::from_text(String::new())
    }
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    fn from_text(text: String) -> Self {
        let starts = line_starts(&text);
        Self {
            text,
            starts,
            encoding: Encoding::Utf8,
            bom: false,
            line_ending: LineEnding::Lf,
            mixed_endings: false,
            language: Language::Plain,
            undo: Vec::new(),
            redo: Vec::new(),
            saved: Some(0),
            joining: false,
        }
    }

    /// Read a file's bytes, working out how they are encoded. `name` helps to guess the language.
    pub fn from_bytes(name: &str, bytes: &[u8]) -> Result<Self> {
        if bytes.len() > LARGEST {
            return Err(Error::Unsupported(format!("files over {} MB cannot be edited", LARGEST >> 20)));
        }
        let (text, encoding, bom) = decode(bytes);
        let crlf = text.matches("\r\n").count();
        let lf = text.matches('\n').count() - crlf;
        let mut document = Self::from_text(if crlf > 0 { text.replace("\r\n", "\n") } else { text });
        document.encoding = encoding;
        document.bom = bom;
        document.line_ending = if crlf > lf { LineEnding::CrLf } else { LineEnding::Lf };
        document.mixed_endings = crlf > 0 && lf > 0;
        document.language = Language::detect(name, document.line(0).unwrap_or_default());
        Ok(document)
    }

    pub async fn open(path: &Path) -> Result<Self> {
        let at = path.to_path_buf();
        let Some(bytes) = blocking(move || read_at_most(&at, LARGEST as u64)).await? else {
            return Err(Error::Unsupported(format!("files over {} MB cannot be edited", LARGEST >> 20)));
        };
        Self::from_bytes(&path.to_string_lossy(), &bytes)
    }

    /// The text as it would be saved.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let with_crlf;
        let text = match self.line_ending {
            LineEnding::Lf => &self.text,
            LineEnding::CrLf => {
                with_crlf = self.text.replace('\n', "\r\n");
                &with_crlf
            }
        };
        let mut out = Vec::with_capacity(text.len() + 3);
        match self.encoding {
            Encoding::Utf8 => {
                if self.bom {
                    out.extend_from_slice(&[0xef, 0xbb, 0xbf]);
                }
                out.extend_from_slice(text.as_bytes());
            }
            Encoding::Utf16Le => {
                let bom = self.bom.then_some(0xfeff);
                out.extend(bom.into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes));
            }
            Encoding::Utf16Be => {
                let bom = self.bom.then_some(0xfeff);
                out.extend(bom.into_iter().chain(text.encode_utf16()).flat_map(u16::to_be_bytes));
            }
            Encoding::Latin1 => {
                for c in text.chars() {
                    out.push(u8::try_from(u32::from(c)).map_err(|_| {
                        Error::Invalid(format!("'{c}' cannot be saved as Latin-1; choose UTF-8 instead"))
                    })?);
                }
            }
        }
        Ok(out)
    }

    /// Save so that a crash or a full disk never leaves half a file: write a new file, then swap it in.
    pub async fn save(&mut self, path: &Path) -> Result<()> {
        let bytes = self.to_bytes()?;
        // Saving through a link changes the file it points at.
        let target = tokio::fs::canonicalize(path).await.unwrap_or_else(|_| path.to_path_buf());
        blocking(move || swap_in(&target, &bytes)).await?;
        self.mark_saved();
        Ok(())
    }

    /// Tell the document its current text has been stored (for files saved some other way).
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.mixed_endings = false;
        self.joining = false;
    }

    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }
    /// One line, without its ending.
    pub fn line(&self, line: usize) -> Option<&str> {
        let start = *self.starts.get(line)?;
        let end = self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1);
        self.text.get(start..end)
    }
    /// Where a line starts. Numbers past the end give the last line ("go to line").
    pub fn line_offset(&self, line: usize) -> usize {
        self.starts.get(line).or(self.starts.last()).copied().unwrap_or_default()
    }
    pub fn position(&self, offset: usize) -> Position {
        let line = self.starts.partition_point(|start| *start <= offset).saturating_sub(1);
        let before = self.text.get(self.line_offset(line)..offset).unwrap_or_default();
        Position { line, column: before.chars().count() }
    }
    /// The offset of a position; columns past the end of a line give its end.
    pub fn offset(&self, position: Position) -> usize {
        let start = self.line_offset(position.line);
        let line = self.line(position.line.min(self.line_count() - 1)).unwrap_or_default();
        start + line.char_indices().nth(position.column).map_or(line.len(), |(n, _)| n)
    }

    pub fn insert(&mut self, at: usize, text: &str) -> Result<()> {
        self.replace(at..at, text)
    }
    pub fn delete(&mut self, range: Range<usize>) -> Result<()> {
        self.replace(range, "")
    }

    /// Put `text` in place of `range`. One undo step; letters typed one after another share a step.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> Result<()> {
        let removed = self.text.get(range.clone()).map(String::from);
        let removed = removed.ok_or_else(|| Error::Invalid("that is not a place in the text".into()))?;
        let inserted = text.replace("\r\n", "\n").replace('\r', "\n");
        if removed == inserted {
            return Ok(());
        }
        let typed = inserted.chars().count() == 1 && inserted != "\n" && removed.is_empty();
        self.splice(range.clone(), &inserted);
        self.redo.clear();
        if self.saved.is_some_and(|saved| saved > self.undo.len()) {
            self.saved = None;
        }
        if self.joining
            && typed
            && self.saved != Some(self.undo.len())
            && let Some(last) = self.undo.last_mut()
            && last.at + last.inserted.len() == range.start
        {
            last.inserted.push_str(&inserted);
        } else {
            self.undo.push(Edit { at: range.start, removed, inserted });
        }
        self.joining = typed;
        Ok(())
    }

    /// Undo the last step. Returns where the cursor belongs.
    pub fn undo(&mut self) -> Option<usize> {
        let edit = self.undo.pop()?;
        self.splice(edit.at..edit.at + edit.inserted.len(), &edit.removed);
        let cursor = edit.at + edit.removed.len();
        self.redo.push(edit);
        self.joining = false;
        Some(cursor)
    }

    /// Do the last undone step again. Returns where the cursor belongs.
    pub fn redo(&mut self) -> Option<usize> {
        let edit = self.redo.pop()?;
        self.splice(edit.at..edit.at + edit.removed.len(), &edit.inserted);
        let cursor = edit.at + edit.inserted.len();
        self.undo.push(edit);
        self.joining = false;
        Some(cursor)
    }

    /// Change the text and its line starts. The range is known to be valid.
    fn splice(&mut self, range: Range<usize>, new: &str) {
        let first = self.starts.partition_point(|s| *s <= range.start);
        let last = self.starts.partition_point(|s| *s <= range.end);
        let fresh = new.match_indices('\n').map(|(n, _)| range.start + n + 1);
        let count = fresh.clone().count();
        self.starts.splice(first..last, fresh);
        for start in self.starts.iter_mut().skip(first + count) {
            *start = *start + new.len() - range.len();
        }
        self.text.replace_range(range, new);
    }

    /// Every match, up to `limit`.
    pub fn find_all(&self, query: &Query, limit: usize) -> Result<Vec<Range<usize>>> {
        Ok(query.compile()?.find_iter(&self.text).take(limit).map(|m| m.range()).collect())
    }

    /// The first match at or after `from`, starting again at the top if there is none.
    pub fn find_next(&self, query: &Query, from: usize) -> Result<Option<Range<usize>>> {
        let regex = query.compile()?;
        let from = (from..=self.text.len()).find(|n| self.text.is_char_boundary(*n)).unwrap_or_default();
        let found = regex.find_at(&self.text, from).or_else(|| regex.find(&self.text));
        Ok(found.map(|m| m.range()))
    }

    /// The last match that starts before `from`, starting again at the bottom if there is none.
    pub fn find_previous(&self, query: &Query, from: usize) -> Result<Option<Range<usize>>> {
        let regex = query.compile()?;
        let (mut before, mut last) = (None, None);
        for found in regex.find_iter(&self.text) {
            if found.start() < from {
                before = Some(found.range());
            }
            last = Some(found.range());
        }
        Ok(before.or(last))
    }

    /// Replace the match at `range`, if it still matches. Returns where the replacement ends.
    pub fn replace_match(&mut self, query: &Query, range: Range<usize>, with: &str) -> Result<Option<usize>> {
        let regex = query.compile()?;
        let start = range.start;
        if !self.text.is_char_boundary(start) {
            return Ok(None);
        }
        let Some(found) = regex.captures_at(&self.text, start) else { return Ok(None) };
        if found.get(0).map(|m| m.range()) != Some(range.clone()) {
            return Ok(None);
        }
        let new = replacement(query, &found, with);
        self.joining = false;
        self.replace(range, &new)?;
        self.joining = false;
        Ok(Some(start + new.len()))
    }

    /// Replace every match as one undo step. With a regex, `$1` is the first group and `\n` a line break.
    pub fn replace_all(&mut self, query: &Query, with: &str) -> Result<usize> {
        let regex = query.compile()?;
        let mut new = String::new();
        let mut count = 0;
        let mut whole: Option<Range<usize>> = None;
        let template = template(query, with);
        for found in regex.captures_iter(&self.text) {
            let Some(range) = found.get(0).map(|m| m.range()) else { continue };
            let reached = whole.as_ref().map_or(range.start, |w| w.end);
            new.push_str(self.text.get(reached..range.start).unwrap_or_default());
            new.push_str(&expand(&found, template.as_deref(), with));
            whole = Some(whole.map_or(range.start, |w| w.start)..range.end);
            count += 1;
        }
        if let Some(range) = whole {
            self.joining = false;
            self.replace(range, &new)?;
            self.joining = false;
        }
        Ok(count)
    }

    /// The coloured parts of each line.
    pub fn highlight(&self) -> Vec<Vec<super::syntax::Span>> {
        by_line(&self.text, &highlight(&self.text, self.language))
    }

    /// A web page showing the text with its colours and line numbers.
    pub fn to_html(&self, title: &str) -> String {
        let mut out = format!(
            "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>{}</title>\n<style>{HTML_STYLE}</style></head><body><pre>",
            escape(title)
        );
        for (line, spans) in self.text.split('\n').zip(self.highlight()) {
            out.push_str("<span class=\"line\">");
            let mut at = 0;
            for span in spans {
                out.push_str(&escape(line.get(at..span.range.start).unwrap_or_default()));
                out.push_str(&format!("<span class=\"{}\">", span.kind.name()));
                out.push_str(&escape(line.get(span.range.clone()).unwrap_or_default()));
                out.push_str("</span>");
                at = span.range.end;
            }
            out.push_str(&escape(line.get(at..).unwrap_or_default()));
            out.push_str("</span>\n");
        }
        out.push_str("</pre></body></html>\n");
        out
    }
}

const HTML_STYLE: &str = "body{background:#fff;color:#1b1f24}pre{font:13px/1.5 monospace;counter-reset:n}\
.line::before{counter-increment:n;content:counter(n);display:inline-block;width:4ch;margin-right:2ch;text-align:right;color:#8a929c}\
.comment{color:#68727d}.text{color:#0a6b3d}.number,.constant{color:#1559b7}.keyword{color:#a3217c}.key{color:#8a4b00}\
.section{color:#5a3bb0;font-weight:bold}.variable{color:#a12d2d}";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn replacement(query: &Query, found: &regex::Captures<'_>, with: &str) -> String {
    expand(found, template(query, with).as_deref(), with)
}

/// What a regex replacement is made from, with `\n` and `\t` turned into the letters. `None` for
/// plain text.
fn template(query: &Query, with: &str) -> Option<String> {
    query.regex.then(|| {
        with.replace(r"\\", "\u{0}").replace(r"\n", "\n").replace(r"\t", "\t").replace('\u{0}', r"\")
    })
}

fn expand(found: &regex::Captures<'_>, template: Option<&str>, with: &str) -> String {
    let Some(template) = template else { return with.to_string() };
    let mut out = String::new();
    found.expand(template, &mut out);
    out
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(n, _)| n + 1)).collect()
}

/// The text, its encoding, and whether it had a byte-order mark.
fn decode(bytes: &[u8]) -> (String, Encoding, bool) {
    let latin1 = || bytes.iter().map(|b| char::from(*b)).collect::<String>();
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf])
        && let Ok(text) = std::str::from_utf8(rest)
    {
        return (text.to_string(), Encoding::Utf8, true);
    }
    let utf16 = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let (pairs, rest) = bytes.as_chunks::<2>();
        let text =
            char::decode_utf16(pairs.iter().map(|p| read(*p))).collect::<std::result::Result<String, _>>();
        text.ok().filter(|_| rest.is_empty())
    };
    if let Some(text) = bytes.strip_prefix(&[0xff, 0xfe]).and_then(|b| utf16(b, u16::from_le_bytes)) {
        return (text, Encoding::Utf16Le, true);
    }
    if let Some(text) = bytes.strip_prefix(&[0xfe, 0xff]).and_then(|b| utf16(b, u16::from_be_bytes)) {
        return (text, Encoding::Utf16Be, true);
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
            return (text, Encoding::Utf16Le, false);
        }
        if first * 10 >= sample * 7
            && second == 0
            && let Some(text) = utf16(bytes, u16::from_be_bytes)
        {
            return (text, Encoding::Utf16Be, false);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_string(), Encoding::Utf8, false),
        Err(_) => (latin1(), Encoding::Latin1, false),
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

fn swap_in(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().ok_or_else(|| Error::Invalid("that is not a file name".into()))?;
    let old = std::fs::metadata(path).ok();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // A file with other names keeps them only when it is written where it is.
        if old.as_ref().is_some_and(|m| m.is_file() && m.nlink() > 1) {
            let mut file = std::fs::OpenOptions::new().write(true).truncate(true).open(path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            return Ok(());
        }
    }
    let temporary = folder.join(format!(".{}.{}.tmp", name.to_string_lossy(), crate::model::new_id()));
    let work = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            // Nobody else may open it before it has the old file's permissions.
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        #[cfg(unix)]
        if old.is_none() {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(crate::fs::usual_mode()))?;
        }
        if let Some(meta) = &old {
            file.set_permissions(meta.permissions())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // Only the owner's administrator may give a file away; anyone else keeps it as theirs.
                let _ = std::os::unix::fs::fchown(&file, Some(meta.uid()), Some(meta.gid()));
            }
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    };
    work().map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        e.into()
    })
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
            let (text, encoding, _) = decode(&bytes);
            if matches!(encoding, Encoding::Utf8 | Encoding::Latin1)
                && bytes.iter().take(8192).any(|b| *b == 0)
            {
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

    fn document(text: &str) -> Document {
        Document::from_bytes("a.txt", text.as_bytes()).unwrap()
    }
    fn literal(pattern: &str) -> Query {
        Query { pattern: pattern.into(), case_sensitive: true, ..Query::default() }
    }
    fn pattern(pattern: &str) -> Query {
        Query { regex: true, ..literal(pattern) }
    }

    #[test]
    fn every_encoding_survives_a_round_trip() {
        let utf16 = |text: &str, be: bool| {
            text.encode_utf16()
                .flat_map(|u| if be { u.to_be_bytes() } else { u.to_le_bytes() })
                .collect::<Vec<u8>>()
        };
        let cases: Vec<(Vec<u8>, &str, Encoding, bool)> = vec![
            ("héllo\n".into(), "héllo\n", Encoding::Utf8, false),
            ("\u{feff}x".into(), "x", Encoding::Utf8, true),
            (utf16("\u{feff}a😀\n", false), "a😀\n", Encoding::Utf16Le, true),
            (utf16("\u{feff}a😀\n", true), "a😀\n", Encoding::Utf16Be, true),
            (utf16("[Windows]\n", false), "[Windows]\n", Encoding::Utf16Le, false),
            (utf16("[Windows]\n", true), "[Windows]\n", Encoding::Utf16Be, false),
            (vec![b'c', 0xe9, 0x80], "cé\u{80}", Encoding::Latin1, false),
            (vec![0xff, 0xfe, 0x41], "ÿþA", Encoding::Latin1, false),
            (vec![], "", Encoding::Utf8, false),
        ];
        for (bytes, text, encoding, bom) in cases {
            let d = Document::from_bytes("x", &bytes).unwrap();
            assert_eq!((d.text(), d.encoding, d.bom), (text, encoding, bom));
            assert_eq!(d.to_bytes().unwrap(), bytes, "{text}");
        }
        let mut d = Document::from_bytes("x", &[0xe9]).unwrap();
        d.insert(0, "€").unwrap();
        assert!(matches!(d.to_bytes(), Err(Error::Invalid(_))));
        d.encoding = Encoding::Utf8;
        assert_eq!(d.to_bytes().unwrap(), "€é".as_bytes());
    }

    #[test]
    fn line_endings_are_kept() {
        let d = document("a\r\nb\r\n");
        assert_eq!((d.text(), d.line_ending, d.mixed_endings), ("a\nb\n", LineEnding::CrLf, false));
        assert_eq!(d.to_bytes().unwrap(), b"a\r\nb\r\n");
        let mut d = document("a\nb\r\nc\n");
        assert_eq!((d.line_ending, d.mixed_endings), (LineEnding::Lf, true));
        d.insert(0, "x\r\ny\r").unwrap();
        assert_eq!(d.text(), "x\ny\na\nb\nc\n");
    }

    #[test]
    fn lines_and_positions() {
        let d = document("one\nzwei ö!\n");
        assert_eq!((d.line_count(), d.line(1), d.line(2), d.line(3)), (3, Some("zwei ö!"), Some(""), None));
        assert_eq!(d.position(11), Position { line: 1, column: 6 });
        assert_eq!(d.offset(Position { line: 1, column: 6 }), 11);
        assert_eq!(d.offset(Position { line: 0, column: 99 }), 3);
        assert_eq!(d.offset(Position { line: 99, column: 99 }), d.text().len());
        assert_eq!((d.line_offset(1), d.line_offset(99)), (4, 13));
    }

    #[test]
    fn line_starts_stay_right_through_any_edit() {
        let mut seed = 3u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % n
        };
        let mut d = document("a\nb\n");
        let parts = ["", "x", "\n", "y\nz", "\n\n", "é"];
        for _ in 0..500 {
            let len = d.text().len();
            let (a, b) = (next(len + 1), next(len + 1));
            let _ = d.replace(a.min(b)..a.max(b).min(a.min(b) + 4), parts[next(parts.len())]);
            match next(5) {
                0 => drop(d.undo()),
                1 => drop(d.redo()),
                _ => {}
            }
            assert_eq!(d.starts, line_starts(&d.text));
        }
        while d.undo().is_some() {}
        assert_eq!(d.text(), "a\nb\n");
        assert!(!d.is_changed());
    }

    #[test]
    fn typing_joins_into_one_undo_step() {
        let mut d = document("");
        for (n, c) in "abc".char_indices() {
            d.insert(n, &c.to_string()).unwrap();
        }
        d.insert(3, "\n").unwrap();
        d.insert(4, "d").unwrap();
        assert_eq!(d.undo(), Some(4));
        assert_eq!(d.undo(), Some(3));
        assert_eq!(d.text(), "abc");
        d.undo();
        assert_eq!(d.text(), "");
        assert_eq!(d.undo(), None);
        assert_eq!(d.redo(), Some(3));
        d.insert(0, "x").unwrap();
        assert_eq!(d.redo(), None, "a new edit forgets what was undone");
    }

    #[test]
    fn knows_whether_it_is_saved() {
        let mut d = document("");
        assert!(!d.is_changed());
        d.insert(0, "a").unwrap();
        assert!(d.is_changed());
        d.mark_saved();
        d.insert(1, "b").unwrap();
        assert!(d.is_changed(), "typing after a save does not join the saved step");
        d.undo();
        assert!(!d.is_changed());
        d.undo();
        d.insert(0, "z").unwrap();
        assert!(d.is_changed(), "the saved text can no longer be reached");
    }

    #[test]
    fn bad_places_are_refused() {
        let mut d = document("é");
        assert!(d.insert(1, "x").is_err());
        assert!(d.insert(9, "x").is_err());
        assert!(d.delete(0..5).is_err());
        assert_eq!(d.text(), "é");
    }

    #[test]
    fn find_wraps_both_ways() {
        let d = document("cat Cat scatter cat");
        assert_eq!(d.find_all(&literal("cat"), 10).unwrap(), [0..3, 9..12, 16..19]);
        assert_eq!(d.find_all(&literal("cat"), 1).unwrap().len(), 1);
        let any = Query { case_sensitive: false, whole_word: true, ..literal("cat") };
        assert_eq!(d.find_all(&any, 10).unwrap(), [0..3, 4..7, 16..19]);
        assert_eq!(d.find_next(&literal("cat"), 1).unwrap(), Some(9..12));
        assert_eq!(d.find_next(&literal("cat"), 17).unwrap(), Some(0..3));
        assert_eq!(d.find_previous(&literal("cat"), 16).unwrap(), Some(9..12));
        assert_eq!(d.find_previous(&literal("cat"), 0).unwrap(), Some(16..19));
        assert_eq!(d.find_next(&literal("dog"), 0).unwrap(), None);
        assert_eq!(d.find_all(&pattern(r"c.t\b"), 10).unwrap().len(), 2);
        assert!(d.find_all(&pattern("("), 1).is_err() && d.find_all(&literal(""), 1).is_err());
    }

    #[test]
    fn replace_is_one_undo_step() {
        let mut d = document("a=1\nb=2\n$1\n");
        assert_eq!(d.replace_all(&pattern(r"^(\w)=(\d)$"), r"$2\t$1\n").unwrap(), 2);
        assert_eq!(d.text(), "1\ta\n\n2\tb\n\n$1\n");
        d.undo();
        assert_eq!(d.text(), "a=1\nb=2\n$1\n");
        assert_eq!(d.replace_all(&literal("$1"), r"\n$2").unwrap(), 1);
        assert_eq!(d.text(), "a=1\nb=2\n\\n$2\n");
        assert_eq!(d.replace_match(&literal("a"), 0..1, "long").unwrap(), Some(4));
        assert_eq!(d.replace_match(&literal("a"), 0..1, "x").unwrap(), None);
        assert_eq!(d.replace_all(&literal("zzz"), "x").unwrap(), 0);
    }

    #[tokio::test]
    async fn saving_swaps_the_file_in() {
        let folder = Folder::new();
        let path = folder.write("a.py", "x = 1\r\n");
        let mut d = Document::open(&path).await.unwrap();
        assert_eq!(d.language, Language::Python);
        d.insert(0, "# hi\n").unwrap();
        d.save(&path).await.unwrap();
        assert!(!d.is_changed());
        assert_eq!(std::fs::read(&path).unwrap(), b"# hi\r\nx = 1\r\n");
        let fresh = folder.path().join("new.txt");
        Document::new().save(&fresh).await.unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"");
        assert!(Document::new().save(&folder.path().join("no/such/x")).await.is_err());
        let names: Vec<_> =
            std::fs::read_dir(folder.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 2, "no temporary files are left: {names:?}");
    }

    #[test]
    fn files_are_read_no_further_than_allowed() {
        let folder = Folder::new();
        let path = folder.write("a.txt", "0123456789");
        assert_eq!(read_at_most(&path, 10).unwrap().as_deref(), Some(&b"0123456789"[..]));
        assert_eq!(read_at_most(&path, 9).unwrap(), None);
        assert!(read_at_most(&folder.path().join("none"), 9).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_file_with_other_names_keeps_them_when_saved() {
        let folder = Folder::new();
        let path = folder.write("a.txt", "one\n");
        let other = folder.path().join("b.txt");
        std::fs::hard_link(&path, &other).unwrap();
        let mut d = Document::open(&path).await.unwrap();
        d.insert(0, "zero\n").unwrap();
        d.save(&path).await.unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"zero\none\n");
    }

    #[test]
    fn html_is_escaped_and_coloured() {
        let d = Document::from_bytes("a.sh", b"echo \"<b>\" & # x").unwrap();
        let html = d.to_html("a & b");
        assert!(html.contains("<title>a &amp; b</title>"));
        assert!(html.contains(
            "echo <span class=\"text\">&quot;&lt;b&gt;&quot;</span> &amp; <span class=\"comment\"># x</span>"
        ));
        assert!(!html.contains("<b>"));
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
