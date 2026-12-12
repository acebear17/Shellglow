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

/// How one edit changed the lines, for whatever keeps per-line state (highlighting, folds, markers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineEdit {
    /// The first line touched.
    pub line: usize,
    /// Line breaks removed.
    pub removed: usize,
    /// Line breaks inserted.
    pub inserted: usize,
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
        let mut starts = Vec::with_capacity(self.edits.len());
        for e in &self.edits {
            let start = e.range.start.saturating_add_signed(shift);
            starts.push(start);
            shift += e.inserted_chars() as isize - e.range.len() as isize;
        }
        for (e, &new_start) in self.edits.iter().zip(&starts).rev() {
            let end = e.range.end.min(text.len_chars());
            let start = e.range.start.min(end);
            let removed = text.slice_string(start..end);
            let line = text.line_of(start);
            lines.push(LineEdit { line, removed: breaks(&removed), inserted: breaks(&e.text) });
            text.remove(start..end);
            text.insert(start, &e.text);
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
    fn line_edits_count_breaks() {
        let mut t = Text::from("a\nb\r\nc\nd");
        let (_, lines) = ChangeSet::single(Edit::new(2..5, "x\ny\nz")).apply(&mut t);
        assert_eq!(lines, vec![LineEdit { line: 1, removed: 1, inserted: 2 }]);
        assert_eq!(t.to_string(), "a\nx\ny\nzc\nd");
    }
}
