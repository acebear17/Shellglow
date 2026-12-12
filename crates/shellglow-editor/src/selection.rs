// SPDX-License-Identifier: GPL-3.0-only
//! Cursors and what they select. There is always at least one; with several, one is the primary (the one the
//! view follows and the status bar reports).

use crate::change::{Assoc, ChangeSet};

/// One cursor: `head` is where it is, `anchor` where its selection started (equal when nothing is selected).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    pub anchor: usize,
    pub head: usize,
    /// The screen column vertical movement aims for, kept across short lines.
    pub goal: Option<usize>,
}

impl Range {
    pub const fn point(pos: usize) -> Self {
        Self { anchor: pos, head: pos, goal: None }
    }

    pub const fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head, goal: None }
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn span(&self) -> std::ops::Range<usize> {
        self.start()..self.end()
    }

    pub fn len(&self) -> usize {
        self.end() - self.start()
    }

    fn backward(&self) -> bool {
        self.head < self.anchor
    }

    /// Where the range is after a change. An empty range follows typed text.
    pub fn map(&self, changes: &ChangeSet) -> Self {
        if self.is_empty() {
            let p = changes.map(self.head, Assoc::After);
            return Self::point(p);
        }
        let (a, h) = if self.backward() {
            (changes.map(self.anchor, Assoc::After), changes.map(self.head, Assoc::Before))
        } else {
            (changes.map(self.anchor, Assoc::Before), changes.map(self.head, Assoc::After))
        };
        Self { anchor: a, head: h, goal: None }
    }
}

/// All the cursors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    ranges: Vec<Range>,
    primary: usize,
}

impl Default for Selection {
    fn default() -> Self {
        Self::point(0)
    }
}

impl Selection {
    pub fn point(pos: usize) -> Self {
        Self { ranges: vec![Range::point(pos)], primary: 0 }
    }

    pub fn single(range: Range) -> Self {
        Self { ranges: vec![range], primary: 0 }
    }

    /// Several ranges; overlapping ones are merged. An empty list gives a cursor at 0.
    pub fn new(ranges: Vec<Range>, primary: usize) -> Self {
        if ranges.is_empty() {
            return Self::point(0);
        }
        let primary = primary.min(ranges.len() - 1);
        let mut s = Self { ranges, primary };
        s.normalize();
        s
    }

    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    pub fn primary(&self) -> Range {
        self.ranges.get(self.primary).copied().unwrap_or(Range::point(0))
    }

    pub fn primary_index(&self) -> usize {
        self.primary
    }

    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.iter().all(Range::is_empty)
    }

    /// Adds a cursor, which becomes the primary.
    pub fn push(&mut self, range: Range) {
        self.ranges.push(range);
        self.primary = self.ranges.len() - 1;
        self.normalize();
    }

    /// Only the primary cursor.
    pub fn only_primary(&self) -> Self {
        Self::single(self.primary())
    }

    /// Every range changed by `f`, merged again after.
    pub fn transform(&self, mut f: impl FnMut(Range) -> Range) -> Self {
        let ranges = self.ranges.iter().map(|&r| f(r)).collect();
        Self::new(ranges, self.primary)
    }

    /// Where the selection is after a change.
    pub fn map(&self, changes: &ChangeSet) -> Self {
        self.transform(|r| r.map(changes))
    }

    /// Clamps every position to a text of `len` chars.
    pub fn clamp(&self, len: usize) -> Self {
        self.transform(|r| Range { anchor: r.anchor.min(len), head: r.head.min(len), goal: r.goal })
    }

    fn normalize(&mut self) {
        let primary = self.primary();
        let mut order: Vec<(Range, bool)> =
            self.ranges.iter().enumerate().map(|(i, &r)| (r, i == self.primary)).collect();
        order.sort_by_key(|(r, _)| (r.start(), r.end()));
        let mut out: Vec<(Range, bool)> = Vec::with_capacity(order.len());
        for (r, is_primary) in order {
            if let Some((prev, prev_primary)) = out.last_mut() {
                let overlaps =
                    r.start() < prev.end() || (r.start() == prev.end() && (r.is_empty() || prev.is_empty()));
                if overlaps {
                    let start = prev.start().min(r.start());
                    let end = prev.end().max(r.end());
                    let backward = if is_primary { r.backward() } else { prev.backward() };
                    *prev = if backward { Range::new(end, start) } else { Range::new(start, end) };
                    *prev_primary |= is_primary;
                    continue;
                }
            }
            out.push((r, is_primary));
        }
        self.primary = out.iter().position(|(_, p)| *p).unwrap_or(0);
        self.ranges = out.into_iter().map(|(r, _)| r).collect();
        if self.ranges.len() == 1
            && let Some(only) = self.ranges.first_mut()
            && only.goal.is_none()
            && only.head == primary.head
        {
            only.goal = primary.goal;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::Edit;

    #[test]
    fn overlapping_ranges_merge_and_keep_primary() {
        let s =
            Selection::new(vec![Range::new(5, 10), Range::new(0, 2), Range::new(8, 12), Range::point(2)], 2);
        assert_eq!(s.ranges(), &[Range::new(0, 2), Range::new(5, 12)]);
        assert_eq!(s.primary(), Range::new(5, 12));
    }

    #[test]
    fn same_points_merge() {
        let s = Selection::new(vec![Range::point(3), Range::point(3), Range::point(1)], 0);
        assert_eq!(s.ranges(), &[Range::point(1), Range::point(3)]);
    }

    #[test]
    fn mapping_through_edits() {
        let s = Selection::new(vec![Range::point(2), Range::new(4, 6)], 0);
        let cs = ChangeSet::new(vec![Edit::insert(2, "ab"), Edit::insert(4, "X")]);
        let m = s.map(&cs);
        assert_eq!(m.ranges(), &[Range::point(4), Range::new(6, 9)]);
    }
}
