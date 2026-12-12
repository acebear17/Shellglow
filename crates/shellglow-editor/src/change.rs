// SPDX-License-Identifier: GPL-3.0-only
//! Edits to a text: a set of replacements made at once (one per cursor), and the set that undoes them.

use crate::text::Text;
use std::ops::Range;

/// One replacement: the chars in `range` (in the text before the change) become `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self { range, text: text.into() }
    }

    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self { range: at..at, text: text.into() }
    }

    pub fn delete(range: Range<usize>) -> Self {
        Self { range, text: String::new() }
    }

    fn inserted_chars(&self) -> usize {
        self.text.chars().count()
    }
}

/// Which way a position at the exact place of an insertion goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assoc {
    /// Stays before the inserted text.
    Before,
    /// Moves after it (a cursor typing).
    After,
}

/// Characters taken out at a place, and how many came in their stead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub removed: usize,
    pub inserted: usize,
}

impl Splice {
    /// Where a range that keeps its text (a search's scope, a match, a problem) is after this. What is put in at
    /// either end stays outside it. `None` when the range was inside what was taken out: it is gone.
    pub fn keep(&self, r: &Range<usize>) -> Option<Range<usize>> {
        let end = self.at.saturating_add(self.removed);
        let past = |p: usize| p - self.removed + self.inserted;
        if self.removed > 0 && self.at <= r.start && r.end <= end && (self.at, end) != (r.start, r.end) {
            return None;
        }
        let start = match r.start {
            s if s < self.at || (s == self.at && self.removed > 0) => s,
            s if s >= end => past(s),
            _ => self.at + self.inserted,
        };
        let last = match r.end {
            e if e <= self.at => e,
            e if e >= end => past(e),
            _ => self.at,
        };
        Some(start..last.max(start))
    }
}

/// How one edit changed the lines, for whatever keeps per-line state (highlighting, folds, markers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineEdit {
    /// The first line touched.
    pub line: usize,
    /// Line breaks removed.
    pub removed: usize,
    /// Line breaks inserted.
    pub inserted: usize,
    /// The same edit in characters.
    pub chars: Splice,
}

/// Replacements made together, sorted and never overlapping, all in the coordinates of the text before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSet {
    edits: Vec<Edit>,
}

fn breaks(s: &str) -> usize {
    // CRLF is one break, as the text counts it.
    let b = s.as_bytes();
    let mut n = 0;
    for (i, &c) in b.iter().enumerate() {
        if c == b'\n' || (c == b'\r' && b.get(i + 1) != Some(&b'\n')) {
            n += 1;
        }
    }
    n
}

/// Line breaks in `s` and in what it touches: a CR before it, a LF after it.
fn breaks_between(cr: bool, s: &str, lf: bool) -> usize {
    let mut n = breaks(s);
    if s.is_empty() {
        return if cr && lf { 1 } else { usize::from(cr) + usize::from(lf) };
    }
    n += usize::from(cr && !s.starts_with('\n'));
    n + usize::from(lf && !s.ends_with('\r'))
}

impl ChangeSet {
    /// Sorts the edits, drops empty ones and trims any that overlap the one before.
    pub fn new(mut edits: Vec<Edit>) -> Self {
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        let mut out: Vec<Edit> = Vec::with_capacity(edits.len());
        for mut e in edits {
            if e.range.end < e.range.start {
                e.range.end = e.range.start;
            }
            if let Some(prev) = out.last_mut() {
                if e.range.start < prev.range.end {
                    e.range.start = prev.range.end;
                    e.range.end = e.range.end.max(e.range.start);
                }
                // Two inserts at one place: keep their order as one.
                if e.range.start == prev.range.end && e.range.is_empty() && prev.range.is_empty() {
                    prev.text.push_str(&e.text);
                    continue;
                }
            }
            if e.range.is_empty() && e.text.is_empty() {
                continue;
            }
            out.push(e);
        }
        Self { edits: out }
    }

    pub fn single(edit: Edit) -> Self {
        Self::new(vec![edit])
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    /// Applies the edits and returns the set that undoes them, and how each edit moved lines (last edit first,
    /// the order they are applied in, so every line number is right when it is read).
    pub fn apply(&self, text: &mut Text) -> (ChangeSet, Vec<LineEdit>) {
        let mut inverse = Vec::with_capacity(self.edits.len());
        let mut lines = Vec::with_capacity(self.edits.len());
        // Where each edit lands in the new text: its start plus what the edits before it added.
        let mut shift: isize = 0;
        let len = text.len_chars();
        let mut places = Vec::with_capacity(self.edits.len());
        for e in &self.edits {
            let end = e.range.end.min(len);
            let start = e.range.start.min(end);
            places.push((start..end, start.saturating_add_signed(shift)));
            shift += e.inserted_chars() as isize - (end - start) as isize;
        }
        for (e, (range, new_start)) in self.edits.iter().zip(places).rev() {
            let removed = text.slice_string(range.clone());
            // A CR just before and a LF just after can come together, or be parted, without being touched.
            let cr = range.start > 0 && text.char_at(range.start - 1) == Some('\r');
            let lf = text.char_at(range.end) == Some('\n');
            let line = text.line_of(range.start);
            let (old, new) = (breaks_between(cr, &removed, lf), breaks_between(cr, &e.text, lf));
            let same = (old - breaks(&removed)).min(new - breaks(&e.text));
            let chars = Splice { at: range.start, removed: range.len(), inserted: e.inserted_chars() };
            lines.push(LineEdit { line, removed: old - same, inserted: new - same, chars });
            text.remove(range.clone());
            text.insert(range.start, &e.text);
            inverse.push(Edit { range: new_start..new_start + e.inserted_chars(), text: removed });
        }
        inverse.reverse();
        (ChangeSet { edits: inverse }, lines)
    }

    /// Where `pos` (in the text before) is after the change.
    pub fn map(&self, pos: usize, assoc: Assoc) -> usize {
        let mut shift: isize = 0;
        for e in &self.edits {
            if pos < e.range.start || (pos == e.range.start && !e.range.is_empty() && assoc == Assoc::Before)
            {
                break;
            }
            if pos == e.range.start && e.range.is_empty() {
                if assoc == Assoc::Before {
                    break;
                }
                shift += e.inserted_chars() as isize;
                continue;
            }
            if pos < e.range.end {
                // Inside replaced text: to the end of what replaced it, or its start.
                let start = e.range.start.saturating_add_signed(shift);
                return match assoc {
                    Assoc::Before => start,
                    Assoc::After => start + e.inserted_chars(),
                };
            }
            shift += e.inserted_chars() as isize - e.range.len() as isize;
        }
        pos.saturating_add_signed(shift)
    }

    /// Clears the text the set carries (for sensitive documents).
    pub fn wipe(&mut self) {
        use zeroize::Zeroize;
        for e in &mut self.edits {
            e.text.zeroize();
        }
        self.edits.clear();
    }

    /// Bytes of text the set holds, for bounding undo memory.
    pub fn weight(&self) -> usize {
        self.edits.iter().map(|e| e.text.len() + 16).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(l: &[LineEdit]) -> Vec<(usize, usize, usize)> {
        l.iter().map(|l| (l.line, l.removed, l.inserted)).collect()
    }

    #[test]
    fn a_range_keeps_its_text() {
        let after = |at, removed, inserted| Splice { at, removed, inserted }.keep(&(3..6));
        assert_eq!(after(0, 1, 3), Some(5..8), "before it");
        assert_eq!(after(3, 0, 2), Some(5..8), "put in at its start");
        assert_eq!(after(4, 1, 3), Some(3..8), "inside it");
        assert_eq!(after(6, 0, 2), Some(3..6), "put in at its end");
        assert_eq!(after(7, 1, 0), Some(3..6), "after it");
        assert_eq!(after(3, 3, 1), Some(3..4), "all of it written anew");
        assert_eq!(after(5, 1, 4), Some(3..9), "its end written anew");
        assert_eq!(after(1, 3, 1), Some(2..4), "over its start");
        assert_eq!(after(5, 3, 1), Some(3..5), "over its end");
        assert_eq!(after(2, 9, 5), None, "gone");
    }

    #[test]
    fn apply_and_invert() {
        let mut t = Text::from("hello world");
        let cs = ChangeSet::new(vec![Edit::new(6..11, "there"), Edit::insert(0, ">> "), Edit::delete(4..5)]);
        let (inv, _) = cs.apply(&mut t);
        assert_eq!(t.to_string(), ">> hell there");
        inv.apply(&mut t);
        assert_eq!(t.to_string(), "hello world");
    }

    #[test]
    fn mapping_positions() {
        let cs = ChangeSet::new(vec![Edit::insert(2, "xx"), Edit::new(5..7, "")]);
        assert_eq!(cs.map(0, Assoc::After), 0);
        assert_eq!(cs.map(2, Assoc::Before), 2);
        assert_eq!(cs.map(2, Assoc::After), 4);
        assert_eq!(cs.map(6, Assoc::After), 7);
        assert_eq!(cs.map(9, Assoc::After), 9);
    }

    #[test]
    fn breaks_that_come_together_or_apart_are_counted() {
        let mut t = Text::from("a\rx\nB");
        let (undo, lines) = ChangeSet::single(Edit::delete(2..3)).apply(&mut t);
        assert_eq!(counts(&lines), [(1, 1, 0)]);
        let (_, lines) = undo.apply(&mut t);
        assert_eq!(lines.iter().map(|l| (l.removed, l.inserted)).collect::<Vec<_>>(), [(0, 1)]);
        assert_eq!(t.to_string(), "a\rx\nB");
        // Nothing joins: an ordinary deletion has no breaks.
        let (_, lines) = ChangeSet::single(Edit::delete(2..3)).apply(&mut Text::from("a\rxy\nB"));
        assert_eq!(counts(&lines), [(1, 0, 0)]);
    }

    #[test]
    fn an_edit_past_the_end_can_be_undone() {
        let mut t = Text::from("abc");
        let (undo, _) = ChangeSet::new(vec![Edit::insert(10, "X"), Edit::new(12..20, "Y")]).apply(&mut t);
        assert_eq!(t.to_string(), "abcXY");
        undo.apply(&mut t);
        assert_eq!(t.to_string(), "abc");
    }

    #[test]
    fn line_edits_count_breaks() {
        let mut t = Text::from("a\nb\r\nc\nd");
        let (_, lines) = ChangeSet::single(Edit::new(2..5, "x\ny\nz")).apply(&mut t);
        assert_eq!(counts(&lines), [(1, 1, 2)]);
        assert_eq!(t.to_string(), "a\nx\ny\nzc\nd");
    }
}
