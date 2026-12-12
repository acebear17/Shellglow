// SPDX-License-Identifier: GPL-3.0-only
//! The text of a document: a rope, with every position counted in `char`s from the start.
//!
//! Lines end at LF, CR or CRLF only (ropey's `cr_lines`), and the line break stays in the text exactly as it was
//! read, so a file with mixed line endings is written back byte for byte. Cursor movement and deletion go by
//! grapheme cluster (UAX #29), never by `char`, so an emoji with a skin tone, a flag or a letter with combining
//! marks is never split; CRLF is one cluster too.

use ropey::{Rope, RopeSlice};
use std::borrow::Cow;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

/// A line and a column, both from zero. The column counts `char`s from the line's start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineCol {
    pub line: usize,
    pub col: usize,
}

impl LineCol {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// How one line ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Break {
    Lf,
    CrLf,
    Cr,
}

/// Characters that count towards a word, for word movement, whole-word search and double-click. Accents and
/// vowel signs written as characters of their own belong to the word they are in.
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || is_mark(c)
}

/// A mark that goes on the letter before it. Not the invisible characters that separate or direct text, nor
/// what picks how an emoji is drawn.
fn is_mark(c: char) -> bool {
    c > '\u{2ff}'
        && !matches!(c, '\u{200b}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e0000}'..)
        && unicode_width::UnicodeWidthChar::width(c) == Some(0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Word,
    Space,
    Break,
    Other,
}

fn class(c: char) -> Class {
    if c == '\n' || c == '\r' {
        Class::Break
    } else if c.is_whitespace() {
        Class::Space
    } else if is_word_char(c) {
        Class::Word
    } else {
        Class::Other
    }
}

/// How many cells a grapheme takes on screen: 2 for wide (CJK, most emoji), else 1. A tab is counted by the
/// caller, which knows the tab stops.
pub fn grapheme_width(g: &str) -> usize {
    if g.starts_with('\t') {
        return 1;
    }
    let w = UnicodeWidthStr::width(g);
    // A lone combining mark or a control character still takes a cell, so it can be seen and selected.
    if w == 0 && !g.is_empty() { 1 } else { w.min(2) }
}

/// The text of a document.
#[derive(Clone, Default, Debug)]
pub struct Text {
    rope: Rope,
}

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Self { rope: Rope::from_str(s) }
    }
}

impl From<String> for Text {
    fn from(s: String) -> Self {
        Self { rope: Rope::from_str(&s) }
    }
}

impl From<Rope> for Text {
    fn from(rope: Rope) -> Self {
        Self { rope }
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.rope == other.rope
    }
}
impl Eq for Text {}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for chunk in self.rope.chunks() {
            f.write_str(chunk)?;
        }
        Ok(())
    }
}

impl Text {
    pub fn new() -> Self {
        Self::default()
    }

    /// The rope itself, for reading. Cloning it is cheap (its nodes are shared), which is how snapshots and
    /// background work take a copy without copying the text.
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }

    /// Lines, counting the empty one after a final line break.
    pub fn len_lines(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn char_at(&self, pos: usize) -> Option<char> {
        self.rope.get_char(pos)
    }

    fn clamp(&self, pos: usize) -> usize {
        pos.min(self.len_chars())
    }

    /// The line `pos` is on.
    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(self.clamp(pos))
    }

    /// Where a line starts. A line past the end gives the end.
    pub fn line_start(&self, line: usize) -> usize {
        if line >= self.len_lines() { self.len_chars() } else { self.rope.line_to_char(line) }
    }

    /// The line's text with its line break, if any.
    pub fn line_with_break(&self, line: usize) -> RopeSlice<'_> {
        self.rope.get_line(line).unwrap_or_else(|| self.rope.slice(0..0))
    }

    /// How the line ends, or `None` for the last line.
    pub fn line_break(&self, line: usize) -> Option<Break> {
        let l = self.line_with_break(line);
        let n = l.len_chars();
        let last = n.checked_sub(1).and_then(|i| l.get_char(i));
        let before = n.checked_sub(2).and_then(|i| l.get_char(i));
        match (before, last) {
            (Some('\r'), Some('\n')) => Some(Break::CrLf),
            (_, Some('\n')) => Some(Break::Lf),
            (_, Some('\r')) => Some(Break::Cr),
            _ => None,
        }
    }

    fn break_len(&self, line: usize) -> usize {
        match self.line_break(line) {
            Some(Break::CrLf) => 2,
            Some(_) => 1,
            None => 0,
        }
    }

    /// The line's length in chars, without its line break.
    pub fn line_len(&self, line: usize) -> usize {
        self.line_with_break(line).len_chars().saturating_sub(self.break_len(line))
    }

    /// Where the line's text ends, before its line break.
    pub fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line_len(line)
    }

    /// The line's text, without its line break.
    pub fn line(&self, line: usize) -> RopeSlice<'_> {
        let l = self.line_with_break(line);
        l.slice(..self.line_len(line).min(l.len_chars()))
    }

    /// The line's text as a string, without its line break.
    pub fn line_string(&self, line: usize) -> String {
        self.line(line).to_string()
    }

    /// The text in a range of chars, clamped to the text.
    pub fn slice(&self, range: Range<usize>) -> RopeSlice<'_> {
        let end = self.clamp(range.end);
        let start = range.start.min(end);
        self.rope.slice(start..end)
    }

    pub fn slice_string(&self, range: Range<usize>) -> String {
        self.slice(range).to_string()
    }

    /// Inserts `s` at `pos` (clamped).
    pub fn insert(&mut self, pos: usize, s: &str) {
        let pos = self.clamp(pos);
        self.rope.insert(pos, s);
    }

    /// Removes a range of chars (clamped).
    pub fn remove(&mut self, range: Range<usize>) {
        let end = self.clamp(range.end);
        let start = range.start.min(end);
        if start < end {
            self.rope.remove(start..end);
        }
    }

    pub fn to_line_col(&self, pos: usize) -> LineCol {
        let pos = self.clamp(pos);
        let line = self.rope.char_to_line(pos);
        LineCol { line, col: pos - self.rope.line_to_char(line) }
    }

    /// The position of a line and column, the column clamped to the line's text.
    pub fn from_line_col(&self, lc: LineCol) -> usize {
        let line = lc.line.min(self.len_lines().saturating_sub(1));
        self.line_start(line) + lc.col.min(self.line_len(line))
    }

    /// The column in UTF-16 code units (what the Language Server Protocol counts by default).
    pub fn utf16_col(&self, pos: usize) -> usize {
        let lc = self.to_line_col(pos);
        self.line(lc.line).chars().take(lc.col).map(char::len_utf16).sum()
    }

    /// The position of a line and a UTF-16 column.
    pub fn from_utf16(&self, line: usize, utf16_col: usize) -> usize {
        let line = line.min(self.len_lines().saturating_sub(1));
        let mut units = 0;
        let mut col = 0;
        for c in self.line(line).chars() {
            if units >= utf16_col {
                break;
            }
            units += c.len_utf16();
            col += 1;
        }
        self.line_start(line) + col
    }

    /// The next grapheme boundary after `pos`, or the end.
    pub fn next_grapheme(&self, pos: usize) -> usize {
        next_boundary(self.rope.slice(..), self.clamp(pos))
    }

    /// The grapheme boundary before `pos`, or 0.
    pub fn prev_grapheme(&self, pos: usize) -> usize {
        prev_boundary(self.rope.slice(..), self.clamp(pos))
    }

    pub fn is_grapheme_boundary(&self, pos: usize) -> bool {
        let pos = self.clamp(pos);
        if pos == 0 || pos == self.len_chars() {
            return true;
        }
        self.next_grapheme(self.prev_grapheme(pos)) == pos
    }

    /// `pos`, moved back to a grapheme boundary if it is inside a cluster.
    pub fn snap(&self, pos: usize) -> usize {
        let pos = self.clamp(pos);
        if self.is_grapheme_boundary(pos) { pos } else { self.prev_grapheme(pos) }
    }

    /// `pos`, moved on to a grapheme boundary if it is inside a cluster.
    pub fn snap_forward(&self, pos: usize) -> usize {
        if self.is_grapheme_boundary(pos) { pos } else { self.next_grapheme(pos) }
    }

    /// Where a word movement to the right ends (Ctrl+Right): over spaces, then over one run of word characters
    /// or of other signs. A line break is a stop of its own.
    pub fn next_word(&self, pos: usize) -> usize {
        let len = self.len_chars();
        let mut p = self.clamp(pos);
        let mut chars = self.rope.chars_at(p).peekable();
        while chars.peek().is_some_and(|&c| class(c) == Class::Space) {
            chars.next();
            p += 1;
        }
        let Some(&first) = chars.peek() else { return len };
        let k = class(first);
        if k == Class::Break {
            return if p == self.clamp(pos) { self.next_grapheme(p) } else { p };
        }
        while chars.peek().is_some_and(|&c| class(c) == k) {
            chars.next();
            p += 1;
        }
        self.snap_forward(p)
    }

    /// Where a word movement to the left ends (Ctrl+Left).
    pub fn prev_word(&self, pos: usize) -> usize {
        let start = self.clamp(pos);
        let mut p = start;
        let mut chars = self.rope.chars_at(p);
        let mut c = chars.prev();
        while c.is_some_and(|ch| class(ch) == Class::Space) {
            p -= 1;
            c = chars.prev();
        }
        let Some(first) = c else { return 0 };
        let k = class(first);
        if k == Class::Break {
            return if p == start { self.prev_grapheme(p) } else { p };
        }
        while c.is_some_and(|ch| class(ch) == k) {
            p -= 1;
            c = chars.prev();
        }
        self.snap(p)
    }

    /// The word around `pos` (for double-click and "select next occurrence"), or an empty range.
    pub fn word_at(&self, pos: usize) -> Range<usize> {
        let pos = self.clamp(pos);
        let is_word = |p: usize| self.char_at(p).is_some_and(is_word_char);
        let (mut start, mut end) = (pos, pos);
        if !is_word(pos) && pos > 0 && is_word(pos - 1) {
            start = pos - 1;
            end = pos - 1;
        }
        if !is_word(start) {
            return pos..pos;
        }
        let mut back = self.rope.chars_at(start);
        while back.prev().is_some_and(is_word_char) {
            start -= 1;
        }
        let mut fwd = self.rope.chars_at(end);
        while fwd.next().is_some_and(is_word_char) {
            end += 1;
        }
        self.snap(start)..self.snap_forward(end)
    }

    /// The cell a position on its line is drawn at, with tabs to the next multiple of `tab`.
    pub fn display_col(&self, pos: usize, tab: usize) -> usize {
        let lc = self.to_line_col(pos);
        display_width(self.line(lc.line).slice(..lc.col.min(self.line_len(lc.line))), 0, tab)
    }

    /// The position on a line drawn at or just before the cell `col`, never inside a grapheme.
    pub fn pos_at_display_col(&self, line: usize, col: usize, tab: usize) -> usize {
        let start = self.line_start(line);
        let whole = self.line(line);
        let len = whole.len_chars();
        // A piece of the line at a time: the cell asked for is usually near its start, whatever its length.
        let (mut done, mut cell) = (0, 0);
        let mut piece = col.saturating_add(2).saturating_mul(2).max(64);
        while done < len {
            let end = done.saturating_add(piece).min(len);
            let mut chars = done;
            for g in graphemes(whole.slice(done..end)) {
                let n = g.chars().count();
                // The last of the piece may go on in the next one.
                if chars + n == end && end < len && chars > done {
                    break;
                }
                let w = if g.starts_with('\t') { tab_width(cell, tab) } else { grapheme_width(&g) };
                if cell + w > col {
                    return start + chars;
                }
                cell += w;
                chars += n;
            }
            done = chars;
            piece = piece.saturating_mul(2);
        }
        start + done
    }
}

/// Cells from `cell` to the next tab stop.
pub fn tab_width(cell: usize, tab: usize) -> usize {
    let tab = tab.max(1);
    tab - cell % tab
}

/// The width in cells of a piece of one line, starting at cell `from`.
pub fn display_width(s: RopeSlice<'_>, from: usize, tab: usize) -> usize {
    let mut cell = from;
    for g in graphemes(s) {
        cell += if g.starts_with('\t') { tab_width(cell, tab) } else { grapheme_width(&g) };
    }
    cell - from
}

/// The grapheme clusters of a slice, in order. A slice made of several chunks is joined first: callers keep
/// what they pass bounded (a line, or a window of a very long one).
pub fn graphemes(s: RopeSlice<'_>) -> std::vec::IntoIter<Cow<'_, str>> {
    let whole: Cow<'_, str> = s.into();
    let out: Vec<Cow<'_, str>> = match whole {
        Cow::Borrowed(b) => b.graphemes(true).map(Cow::Borrowed).collect(),
        Cow::Owned(o) => o.graphemes(true).map(|g| Cow::Owned(g.to_string())).collect(),
    };
    out.into_iter()
}

fn chars_in(chunk: &str, bytes: usize) -> usize {
    chunk.get(..bytes).map_or(0, |s| s.chars().count())
}

fn next_boundary(slice: RopeSlice<'_>, char_idx: usize) -> usize {
    if char_idx >= slice.len_chars() {
        return slice.len_chars();
    }
    let byte_idx = slice.char_to_byte(char_idx);
    let (mut chunk, mut chunk_byte, mut chunk_char, _) = slice.chunk_at_byte(byte_idx);
    let mut gc = GraphemeCursor::new(byte_idx, slice.len_bytes(), true);
    // Each step either finishes or moves to the next chunk, and the text has finitely many.
    for _ in 0..=slice.len_bytes() + 2 {
        match gc.next_boundary(chunk, chunk_byte) {
            Ok(None) => return slice.len_chars(),
            Ok(Some(n)) => return chunk_char + chars_in(chunk, n - chunk_byte),
            Err(GraphemeIncomplete::NextChunk) => {
                let (c, b, ch, _) = slice.chunk_at_byte(chunk_byte + chunk.len());
                (chunk, chunk_byte, chunk_char) = (c, b, ch);
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let ctx = slice.chunk_at_byte(n.saturating_sub(1)).0;
                gc.provide_context(ctx, n - ctx.len());
            }
            Err(_) => break,
        }
    }
    (char_idx + 1).min(slice.len_chars())
}

fn prev_boundary(slice: RopeSlice<'_>, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    let byte_idx = slice.char_to_byte(char_idx);
    let (mut chunk, mut chunk_byte, mut chunk_char, _) = slice.chunk_at_byte(byte_idx);
    let mut gc = GraphemeCursor::new(byte_idx, slice.len_bytes(), true);
    for _ in 0..=slice.len_bytes() + 2 {
        match gc.prev_boundary(chunk, chunk_byte) {
            Ok(None) => return 0,
            Ok(Some(n)) => return chunk_char + chars_in(chunk, n - chunk_byte),
            Err(GraphemeIncomplete::PrevChunk) => {
                let (c, b, ch, _) = slice.chunk_at_byte(chunk_byte.saturating_sub(1));
                (chunk, chunk_byte, chunk_char) = (c, b, ch);
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let ctx = slice.chunk_at_byte(n.saturating_sub(1)).0;
                gc.provide_context(ctx, n - ctx.len());
            }
            Err(_) => break,
        }
    }
    char_idx - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_keep_their_own_breaks() {
        let t = Text::from("a\r\nb\nc\rd");
        assert_eq!(t.len_lines(), 4);
        assert_eq!(t.line_break(0), Some(Break::CrLf));
        assert_eq!(t.line_break(1), Some(Break::Lf));
        assert_eq!(t.line_break(2), Some(Break::Cr));
        assert_eq!(t.line_break(3), None);
        assert_eq!(t.line_string(0), "a");
        assert_eq!(t.line_end(0), 1);
        assert_eq!(t.line_start(1), 3);
        assert_eq!(t.to_string(), "a\r\nb\nc\rd");
    }

    #[test]
    fn graphemes_are_never_split() {
        // e + combining acute, a family emoji (ZWJ sequence), a flag, CRLF, a CJK character.
        let t = Text::from("e\u{301}👨‍👩‍👧🇵🇹\r\n漢");
        let mut stops = vec![0];
        let mut p = 0;
        while p < t.len_chars() {
            p = t.next_grapheme(p);
            stops.push(p);
        }
        assert_eq!(stops, vec![0, 2, 7, 9, 11, 12]);
        let mut back = vec![t.len_chars()];
        let mut p = t.len_chars();
        while p > 0 {
            p = t.prev_grapheme(p);
            back.push(p);
        }
        back.reverse();
        assert_eq!(back, stops);
        assert!(!t.is_grapheme_boundary(1));
        assert_eq!(t.snap(4), 2);
    }

    #[test]
    fn words() {
        let t = Text::from("foo_bar  (baz)\nqux");
        assert_eq!(t.next_word(0), 7);
        assert_eq!(t.next_word(7), 10);
        assert_eq!(t.next_word(14), 15);
        assert_eq!(t.prev_word(7), 0);
        assert_eq!(t.prev_word(13), 10);
        assert_eq!(t.word_at(2), 0..7);
        assert_eq!(t.word_at(7), 0..7);
        assert_eq!(t.word_at(8), 8..8);
    }

    #[test]
    fn display_columns_count_wide_and_tabs() {
        let t = Text::from("\t漢a");
        assert_eq!(t.display_col(1, 4), 4);
        assert_eq!(t.display_col(2, 4), 6);
        assert_eq!(t.pos_at_display_col(0, 5, 4), 1);
        assert_eq!(t.pos_at_display_col(0, 6, 4), 2);
    }

    #[test]
    fn utf16_columns() {
        let t = Text::from("😀x\nab");
        assert_eq!(t.utf16_col(1), 2);
        assert_eq!(t.from_utf16(0, 2), 1);
        assert_eq!(t.from_utf16(1, 1), 4);
    }
}
