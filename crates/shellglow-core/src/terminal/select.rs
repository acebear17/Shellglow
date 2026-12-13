// SPDX-License-Identifier: GPL-3.0-only
//! Selecting, and reading text, over the grid and the archive in front of it (ADR 0059 D4).
//!
//! A selection wholly in the grid is `alacritty_terminal`'s, which clears it when its text changes. One that
//! reaches into the archive is kept here, by the same rules for what it covers.

use super::archive::{Block, Sheet};
use super::{ANCHOR_WALK, SelectKind, Terminal};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};

/// One end of a selection. Its line is counted from the first ever compacted, so output doesn't move it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct End {
    line: i64,
    col: usize,
    right: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pick {
    kind: SelectKind,
    from: End,
    to: End,
    /// It is kept here, not in the grid.
    pub far: bool,
}

const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

impl Terminal {
    pub(super) fn at(&self, col: usize, row: usize) -> Point {
        let line = row.min(self.size.rows - 1) as i32 - self.offset() as i32;
        Point::new(Line(line), Column(col.min(self.size.cols - 1)))
    }
    /// What a line number is short of one that stays.
    fn fixed(&self) -> i64 {
        self.archive.passed() + self.term.grid().history_size() as i64
    }
    fn end(&self, p: Point, right: bool) -> End {
        End { line: i64::from(p.line.0) + self.fixed(), col: p.column.0, right }
    }

    pub fn select_start(&mut self, col: usize, row: usize, right_half: bool, kind: SelectKind) {
        let p = self.at(col, row);
        let end = self.end(p, right_half);
        let top = self.grid_top();
        let spans = |t: &Self| t.other_bracket(p).is_some_and(|o| o.line.0 < top);
        let far = p.line.0 < top || (kind == SelectKind::Word && !self.archive.is_empty() && spans(self));
        self.pick = Some(Pick { kind, from: end, to: end, far });
        let ty = match kind {
            SelectKind::Character => SelectionType::Simple,
            SelectKind::Word => SelectionType::Semantic,
            SelectKind::Line => SelectionType::Lines,
            SelectKind::Block => SelectionType::Block,
        };
        let side = if right_half { Side::Right } else { Side::Left };
        self.term.selection = (!far).then(|| Selection::new(ty, p, side));
        self.force_full = true;
    }
    pub fn select_update(&mut self, col: usize, row: usize, right_half: bool) {
        if !self.selecting() {
            return;
        }
        let p = self.at(col, row);
        if p.line.0 < self.grid_top() {
            self.keep_selection();
        } else {
            self.follow_selection();
        }
        let end = self.end(p, right_half);
        if let Some(pick) = &mut self.pick {
            pick.to = end;
        }
        if let Some(s) = &mut self.term.selection {
            s.update(p, if right_half { Side::Right } else { Side::Left });
        }
        self.force_full = true;
    }
    pub fn select_all(&mut self) {
        self.select_clear();
        let top = Point::new(self.oldest(), Column(0));
        let far = top.line.0 < self.grid_top();
        let (from, to) = (self.end(top, false), self.end(self.bottom_right(), true));
        self.pick = Some(Pick { kind: SelectKind::Character, from, to, far });
        if !far {
            let mut s = Selection::new(SelectionType::Simple, top, Side::Left);
            s.update(self.bottom_right(), Side::Right);
            self.term.selection = Some(s);
        }
        self.force_full = true;
    }
    pub fn select_clear(&mut self) {
        if self.selecting() {
            self.force_full = true;
        }
        self.term.selection = None;
        self.pick = None;
    }
    fn selecting(&self) -> bool {
        self.term.selection.is_some() || self.pick.is_some_and(|p| p.far)
    }

    /// Where the grid's selection is by now: output may have moved it since it was marked.
    fn follow_selection(&mut self) {
        let fixed = self.fixed();
        let (Some(s), Some(p)) = (&self.term.selection, &mut self.pick) else { return };
        // Only whether it touches some lines can be asked, so both ends are looked for by halves.
        let (mut low, mut high) = (-(1 << 29), 1 << 29);
        while low < high {
            let mid = low + (high - low) / 2;
            if s.intersects_range(..=Line(mid)) { high = mid } else { low = mid + 1 }
        }
        let first = i64::from(low) + fixed;
        high = 1 << 29;
        while low < high {
            let mid = low + (high - low + 1) / 2;
            if s.intersects_range(Line(mid)..) { low = mid } else { high = mid - 1 }
        }
        let last = i64::from(low) + fixed;
        (p.from.line, p.to.line) = if p.from.line <= p.to.line { (first, last) } else { (last, first) };
    }
    /// Keep the grid's selection here from now on.
    pub(super) fn keep_selection(&mut self) {
        self.follow_selection();
        if let Some(p) = self.pick.as_mut().filter(|_| self.term.selection.is_some()) {
            p.far = true;
        }
        self.term.selection = None;
    }

    /// The cells that are selected.
    pub(super) fn selection(&self) -> Option<SelectionRange> {
        match &self.pick {
            Some(p) if p.far => self.far_selection(p),
            _ => self.term.selection.as_ref().and_then(|s| s.to_range(&self.term)),
        }
    }
    fn far_selection(&self, p: &Pick) -> Option<SelectionRange> {
        let (mut a, mut b) =
            if (p.from.line, p.from.col) <= (p.to.line, p.to.col) { (p.from, p.to) } else { (p.to, p.from) };
        let (top, bottom) = (i64::from(self.oldest().0), self.size.rows as i64 - 1);
        (a.line, b.line) = (a.line - self.fixed(), b.line - self.fixed());
        if b.line < top || a.line > bottom {
            return None;
        }
        let last = self.size.cols - 1;
        if a.line < top {
            (a.line, a.col) = (top, 0);
        }
        if b.line > bottom {
            (b.line, b.col) = (bottom, last);
        }
        let is_block = p.kind == SelectKind::Block;
        if is_block && a.col > b.col {
            (a.col, b.col) = (b.col, a.col);
            (a.right, b.right) = (b.right, a.right);
        }
        let point = |e: End| Point::new(Line(e.line as i32), Column(e.col));
        match p.kind {
            SelectKind::Word => {
                let (start, end) = self.words(point(a), point(b));
                return Some(SelectionRange { start, end, is_block });
            }
            SelectKind::Line => {
                let start = Point::new(self.line_start(point(a).line), Column(0));
                let end = Point::new(self.line_end(point(b).line), Column(last));
                return Some(SelectionRange { start, end, is_block });
            }
            SelectKind::Character | SelectKind::Block => {}
        }
        // Between two cells nothing is selected.
        let beside = a.col + 1 == b.col && a.right && !b.right;
        let same = (a.col, a.right) == (b.col, b.right);
        if (is_block || a.line == b.line) && (beside || same) {
            return None;
        }
        // An end at the near side of its cell leaves the cell out.
        if (a.line, a.col) != (b.line, b.col) {
            if !b.right {
                match b.col.checked_sub(1) {
                    Some(col) => b.col = col,
                    None if is_block => {}
                    None => (b.line, b.col) = (b.line - 1, last),
                }
            }
            if a.right {
                a.col += 1;
                if a.col > last && !is_block {
                    (a.line, a.col) = (a.line + 1, 0);
                }
            }
        }
        Some(SelectionRange { start: point(a), end: point(b), is_block })
    }
    fn line_end(&self, mut line: Line) -> Line {
        let mut walked = 0;
        while line.0 + 1 < self.size.rows as i32 && walked < ANCHOR_WALK && self.wraps(line) {
            line += 1;
            walked += 1;
        }
        line
    }
    /// The words two places are in, or what the bracket at one place spans.
    fn words(&self, a: Point, b: Point) -> (Point, Point) {
        if a == b
            && let Some(other) = self.other_bracket(a)
        {
            return (a.min(other), a.max(other));
        }
        let mut sheet = Sheet::new(self.size.cols, &self.options.word_delimiters);
        let mut edge = |p: Point, left: bool| {
            let first = self.line_start(p.line);
            let rows = (first.0..=self.line_end(p.line).0).map(|l| self.row(Line(l)).clone()).collect();
            sheet.put(rows);
            let on = Point::new(Line(p.line.0 - first.0), p.column);
            let mut e =
                if left { sheet.term.semantic_search_left(on) } else { sheet.term.semantic_search_right(on) };
            e.line += first.0;
            e
        };
        (edge(a, true), edge(b, false))
    }
    fn other_bracket(&self, p: Point) -> Option<Point> {
        let this = self.row(p.line)[p.column].c;
        let (other, forward) = PAIRS.iter().find_map(|(open, close)| {
            (this == *open).then_some((*close, true)).or((this == *close).then_some((*open, false)))
        })?;
        let mut depth = 0;
        let mut line = p.line;
        let mut col = p.column.0;
        for _ in 0..ANCHOR_WALK {
            let row = self.row(line);
            loop {
                let next = if forward { Some(col + 1) } else { col.checked_sub(1) };
                let Some(next) = next.filter(|c| *c < row.len()) else { break };
                col = next;
                let c = row[Column(col)].c;
                if c == other && depth == 0 {
                    return Some(Point::new(line, Column(col)));
                }
                depth += i32::from(c == this) - i32::from(c == other);
            }
            // The next row starts outside its first cell.
            line += if forward { 1 } else { -1 };
            if line < self.oldest() || line.0 >= self.size.rows as i32 {
                return None;
            }
            let row = self.row(line);
            col = if forward { 0 } else { row.len() - 1 };
            let c = row[Column(col)].c;
            if c == other && depth == 0 {
                return Some(Point::new(line, Column(col)));
            }
            depth += i32::from(c == this) - i32::from(c == other);
        }
        None
    }

    pub fn selected_text(&self) -> Option<String> {
        let Some(p) = self.pick.filter(|p| p.far) else {
            return self.term.selection_to_string().filter(|s| !s.is_empty());
        };
        let r = self.far_selection(&p)?;
        let text = match p.kind {
            SelectKind::Block => {
                let mut lines: Vec<String> = Vec::new();
                let (left, right) = (r.start.column, r.end.column);
                self.archived(r.start.line.0, r.end.line.0, |sheet, _, from, to| {
                    lines.extend((from..=to).map(|l| {
                        sheet.term.bounds_to_string(Point::new(Line(l), left), Point::new(Line(l), right))
                    }));
                    true
                });
                lines.extend((r.start.line.0.max(self.grid_top())..=r.end.line.0).map(|l| {
                    self.term.bounds_to_string(Point::new(Line(l), left), Point::new(Line(l), right))
                }));
                lines.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n")
            }
            SelectKind::Line => self.text_between(r.start, r.end) + "\n",
            _ => self.text_between(r.start, r.end),
        };
        Some(text).filter(|s| !s.is_empty())
    }

    /// Whether something is selected, without building its text.
    pub fn has_selection(&self) -> bool {
        match &self.pick {
            Some(p) if p.far => self.far_selection(p).is_some(),
            _ => self
                .term
                .selection
                .as_ref()
                .is_some_and(|s| !s.is_empty() && s.to_range(&self.term).is_some()),
        }
    }

    /// The compacted rows from one line to another, a block at a time on a sheet: the line number of the
    /// sheet's first row, and the first and last of its rows that are meant. Until `f` says false.
    pub(super) fn archived(&self, from: i32, to: i32, f: impl FnMut(&Sheet, i32, i32, i32) -> bool) {
        self.archived_where(from, to, |_| true, f);
    }
    /// The same, without the blocks that aren't wanted.
    pub(super) fn archived_where(
        &self,
        from: i32,
        to: i32,
        wanted: impl Fn(&Block) -> bool,
        mut f: impl FnMut(&Sheet, i32, i32, i32) -> bool,
    ) {
        let top = self.grid_top();
        let to = to.min(top - 1);
        if from > to {
            return;
        }
        let first = top - self.archive.rows() as i32;
        let mut sheet = Sheet::new(self.size.cols, &self.options.word_delimiters);
        for (at, block) in self.archive.blocks() {
            let at = first + at as i32;
            let last = at + block.rows() as i32 - 1;
            if last < from || (at <= to && !wanted(block)) {
                continue;
            }
            if at > to {
                break;
            }
            sheet.put_block(block);
            if !f(&sheet, at, from.max(at) - at, to.min(last) - at) {
                break;
            }
        }
    }

    /// The text from one cell to another, as a selection of it copies.
    pub(super) fn text_between(&self, start: Point, end: Point) -> String {
        let top = self.grid_top();
        let edge = Column(self.term.columns() - 1);
        let mut text = String::new();
        self.archived(start.line.0, end.line.0, |sheet, at, from, to| {
            let a = if at + from == start.line.0 { start.column } else { Column(0) };
            let whole = at + to != end.line.0;
            let b = if whole { edge } else { end.column };
            text += &sheet.term.bounds_to_string(Point::new(Line(from), a), Point::new(Line(to), b));
            if whole && !self.wraps_on(sheet, to) {
                text.push('\n');
            }
            true
        });
        if end.line.0 >= top {
            let from = if start.line.0 >= top { start } else { Point::new(Line(top), Column(0)) };
            text += &self.term.bounds_to_string(from, end);
        }
        text
    }
    fn wraps_on(&self, sheet: &Sheet, row: i32) -> bool {
        sheet.term.grid()[Line(row)]
            .last()
            .is_some_and(|c| c.flags.contains(alacritty_terminal::term::cell::Flags::WRAPLINE))
    }
}
