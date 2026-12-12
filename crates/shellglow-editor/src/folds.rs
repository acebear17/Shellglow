// SPDX-License-Identifier: GPL-3.0-only
//! Code folding by indentation: a line followed by more deeply indented lines can hide them. Works for every
//! language without parsing (a closing bracket at the opening line's depth stays visible).

use crate::change::LineEdit;
use crate::text::Text;
use std::collections::BTreeMap;

/// Lines looked at to find where a fold ends.
const MAX_SCAN: usize = 200_000;

/// The indentation of a line in cells, or `None` for a blank line.
pub fn indent_of(text: &Text, line: usize, tab: usize) -> Option<usize> {
    let mut cells = 0;
    for c in text.line(line).chars() {
        match c {
            ' ' => cells += 1,
            '\t' => cells += crate::text::tab_width(cells, tab),
            _ => return Some(cells),
        }
    }
    None
}

/// The last line a fold starting at `line` hides, if the line can fold.
pub fn fold_end(text: &Text, line: usize, tab: usize) -> Option<usize> {
    let base = indent_of(text, line, tab)?;
    let last = text.len_lines().saturating_sub(1);
    let mut end = None;
    let mut l = line + 1;
    while l <= last && l <= line + MAX_SCAN {
        match indent_of(text, l, tab) {
            None => {}
            Some(i) if i > base => end = Some(l),
            Some(_) => break,
        }
        l += 1;
    }
    end
}

/// The folded ranges: start line → last hidden line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folds {
    folded: BTreeMap<usize, usize>,
    /// The folded ranges inside no other, in order: what hides a line is found in one look.
    outer: Vec<(usize, usize)>,
}

impl Folds {
    /// After `folded` changed.
    fn refresh(&mut self) {
        self.outer.clear();
        for (&s, &end) in &self.folded {
            match self.outer.last_mut() {
                Some(o) if s <= o.1 => o.1 = o.1.max(end),
                _ => self.outer.push((s, end)),
            }
        }
    }

    /// The outermost fold that hides `line`.
    fn hiding(&self, line: usize) -> Option<(usize, usize)> {
        let after = self.outer.partition_point(|(s, _)| *s < line);
        let fold = self.outer.get(after.checked_sub(1)?)?;
        (line <= fold.1).then_some(*fold)
    }

    /// The line seen where `line` is: itself, or the start of the fold that hides it.
    pub fn shown_at(&self, line: usize) -> usize {
        self.hiding(line).map_or(line, |(s, _)| s)
    }

    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.folded.contains_key(&line)
    }

    /// Folds or unfolds at `line`. Returns whether anything changed.
    pub fn toggle(&mut self, text: &Text, line: usize, tab: usize) -> bool {
        if self.unfold(line) {
            return true;
        }
        self.fold(text, line, tab)
    }

    pub fn fold(&mut self, text: &Text, line: usize, tab: usize) -> bool {
        match fold_end(text, line, tab) {
            Some(end) => {
                self.folded.insert(line, end);
                self.refresh();
                true
            }
            None => false,
        }
    }

    pub fn unfold(&mut self, line: usize) -> bool {
        let had = self.folded.remove(&line).is_some();
        self.refresh();
        had
    }

    /// Folds every foldable line at the outermost level.
    pub fn fold_all(&mut self, text: &Text, tab: usize) {
        self.folded.clear();
        let mut line = 0;
        let n = text.len_lines();
        while line < n {
            if let Some(end) = fold_end(text, line, tab) {
                self.folded.insert(line, end);
                line = end + 1;
            } else {
                line += 1;
            }
        }
        self.refresh();
    }

    pub fn unfold_all(&mut self) {
        self.folded.clear();
        self.outer.clear();
    }

    /// Whether `line` is hidden inside a fold.
    pub fn is_hidden(&self, line: usize) -> bool {
        self.hiding(line).is_some()
    }

    /// Opens any fold that hides `line` (the cursor went there).
    pub fn reveal(&mut self, line: usize) {
        if !self.is_hidden(line) {
            return;
        }
        let hiding: Vec<usize> =
            self.folded.range(..line).filter(|(_, end)| line <= **end).map(|(&s, _)| s).collect();
        for s in hiding {
            self.folded.remove(&s);
        }
        self.refresh();
    }

    /// The next visible line after `line`.
    pub fn next_visible(&self, line: usize) -> usize {
        // From a folded line, or one inside its fold, past all it hides.
        self.hiding(line + 1).map_or(line + 1, |(_, end)| end + 1)
    }

    /// The visible line before `line`.
    pub fn prev_visible(&self, line: usize) -> Option<usize> {
        Some(self.shown_at(line.checked_sub(1)?))
    }

    /// Keeps folds in place after an edit: folds after it move, folds it touches open.
    pub fn edited(&mut self, e: LineEdit) {
        if self.folded.is_empty() {
            return;
        }
        let delta = e.inserted as isize - e.removed as isize;
        let old: Vec<(usize, usize)> = self.folded.iter().map(|(&s, &x)| (s, x)).collect();
        self.folded.clear();
        for (s, end) in old {
            if end < e.line {
                self.folded.insert(s, end);
            } else if s > e.line + e.removed {
                self.folded.insert(s.saturating_add_signed(delta), end.saturating_add_signed(delta));
            }
        }
        self.refresh();
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.folded.iter().map(|(&s, &e)| (s, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_by_indentation() {
        let t = Text::from("fn a() {\n    x\n\n    y\n}\nz");
        assert_eq!(fold_end(&t, 0, 4), Some(3));
        assert_eq!(fold_end(&t, 1, 4), None);
        let mut f = Folds::default();
        assert!(f.toggle(&t, 0, 4));
        assert!(f.is_hidden(2));
        assert!(!f.is_hidden(4));
        assert_eq!(f.next_visible(0), 4);
        assert_eq!(f.prev_visible(4), Some(0));
        f.edited(LineEdit { line: 5, removed: 0, inserted: 2, ..LineEdit::default() });
        assert!(f.is_folded(0));
        f.edited(LineEdit { line: 2, removed: 0, inserted: 1, ..LineEdit::default() });
        assert!(!f.is_folded(0));
    }

    #[test]
    fn folds_inside_folds_show_the_outermost_start() {
        let t = Text::from("a\n  b\n    c\n  d\ne\n  f\ng");
        let mut f = Folds::default();
        assert!(f.fold(&t, 1, 4) && f.fold(&t, 0, 4) && f.fold(&t, 4, 4));
        assert_eq!((f.prev_visible(4), f.prev_visible(6)), (Some(0), Some(4)));
        assert_eq!((f.next_visible(0), f.next_visible(2)), (4, 4));
        assert_eq!((f.shown_at(2), f.shown_at(4), f.shown_at(6)), (0, 4, 6));
        assert!(f.unfold(0));
        assert_eq!((f.is_hidden(1), f.is_hidden(2), f.next_visible(1)), (false, true, 3));
    }
}
