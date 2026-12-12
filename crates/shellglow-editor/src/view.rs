// SPDX-License-Identifier: GPL-3.0-only
//! What is on screen: the visible rows only, laid out in monospace cells, with word wrap and folding.
//!
//! Nothing here allocates per line of the document: a frame lays out the rows it shows (a few dozen), and
//! scrolling walks lines from the top of the view. A line longer than [`LONG_LINE`] chars is laid out one cell
//! per char, so a minified file with one ten-megabyte line still scrolls: grapheme clusters and wide characters
//! are only measured on lines shorter than that.

use crate::editor::Editor;
use crate::text::{Text, grapheme_width, graphemes, tab_width};

/// Lines longer than this (in chars) are laid out one cell per char.
pub const LONG_LINE: usize = 20_000;

/// The visible part of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Viewport {
    /// The first visible line, and which of its wrapped rows is at the top.
    pub top_line: usize,
    pub top_row: usize,
    /// Cells scrolled to the right (without word wrap).
    pub scroll_x: usize,
    /// Text rows and cells that fit.
    pub rows: usize,
    pub cols: usize,
}

/// What kind of thing a cell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Text,
    Tab,
    Space,
    /// A control character, drawn as a visible symbol.
    Control,
}

/// One grapheme on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The cell it starts at, counted from the start of the line (before horizontal scrolling).
    pub col: usize,
    /// Cells it covers.
    pub width: usize,
    /// Its position in the document, and how many chars it is.
    pub pos: usize,
    pub chars: usize,
    pub text: String,
    pub kind: CellKind,
}

/// One row of the screen: a line, or one wrapped part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisualRow {
    pub line: usize,
    /// Which wrapped part of the line (0 for the first).
    pub segment: usize,
    /// Document positions the row covers.
    pub start: usize,
    pub end: usize,
    /// The cell the row's first char is at (0 for a line's first row; the wrap point after).
    pub first_col: usize,
    pub cells: Vec<Cell>,
    /// The last row of its line.
    pub last_segment: bool,
    /// The line starts a folded block (drawn with a marker after it).
    pub folded: bool,
}

impl VisualRow {
    /// The cell just after the row's last grapheme.
    pub fn end_col(&self) -> usize {
        self.cells.last().map_or(self.first_col, |c| c.col + c.width)
    }
}

/// How a line breaks into rows: each row's char range within the line, as columns from the line start.
pub fn segments(text: &Text, line: usize, tab: usize, wrap: Option<usize>) -> Vec<(usize, usize)> {
    let len = text.line_len(line);
    let Some(width) = wrap.filter(|w| *w > 0) else { return vec![(0, len)] };
    if len > LONG_LINE {
        let mut out = Vec::with_capacity(len / width + 1);
        let mut s = 0;
        while s < len {
            out.push((s, (s + width).min(len)));
            s += width;
        }
        return out;
    }
    let mut out = Vec::new();
    let mut seg_start = 0;
    let mut col = 0;
    // Cells from the start of the line, as tabs are drawn (`line_cells`), and where the row started.
    let (mut cells, mut row_cells) = (0, 0);
    // The last place a row may break: after a space.
    let mut last_break: Option<(usize, usize)> = None;
    for g in graphemes(text.line(line)) {
        let n = g.chars().count();
        let w = if g.starts_with('\t') { tab_width(cells, tab) } else { grapheme_width(&g) };
        // Broken at a space, what is left may still not fit with this: then it breaks right here too.
        while cells + w - row_cells > width && col > seg_start {
            let (brk, brk_cells) = match last_break {
                Some(b) if b.0 > seg_start => b,
                _ => (col, cells),
            };
            out.push((seg_start, brk));
            seg_start = brk;
            row_cells = brk_cells;
            last_break = None;
        }
        cells += w;
        col += n;
        if g.chars().all(char::is_whitespace) {
            last_break = Some((col, cells));
        }
    }
    out.push((seg_start, len));
    out
}

fn cell_kind(g: &str) -> CellKind {
    match g.chars().next() {
        Some('\t') => CellKind::Tab,
        Some(' ') => CellKind::Space,
        Some(c) if c.is_control() => CellKind::Control,
        _ => CellKind::Text,
    }
}

/// The cells of part of a line (`from..to` chars from the line start), the first at cell `start_cell`. Only
/// cells up to `max_col` are produced.
pub fn line_cells(text: &Text, line: usize, from: usize, to: usize, tab: usize, max_col: usize) -> Vec<Cell> {
    let line_start = text.line_start(line);
    let slice = text.line(line);
    let len = slice.len_chars();
    let (from, to) = (from.min(len), to.min(len));
    let mut out = Vec::new();
    if len > LONG_LINE {
        for (i, c) in slice.slice(from..to).chars().enumerate() {
            let col = from + i;
            if col >= max_col {
                break;
            }
            let text = c.to_string();
            out.push(Cell {
                col,
                width: 1,
                pos: line_start + from + i,
                chars: 1,
                kind: cell_kind(&text),
                text,
            });
        }
        return out;
    }
    let start_cell = crate::text::display_width(slice.slice(..from), 0, tab);
    let mut col = start_cell;
    let mut pos = line_start + from;
    for g in graphemes(slice.slice(from..to)) {
        if col >= max_col {
            break;
        }
        let n = g.chars().count();
        let w = if g.starts_with('\t') { tab_width(col, tab) } else { grapheme_width(&g) };
        out.push(Cell { col, width: w, pos, chars: n, kind: cell_kind(&g), text: g.into_owned() });
        col += w;
        pos += n;
    }
    out
}

/// The cell a position is drawn at on its line (fast on long lines).
pub fn col_of(text: &Text, pos: usize, tab: usize) -> usize {
    let lc = text.to_line_col(pos);
    if text.line_len(lc.line) > LONG_LINE { lc.col } else { text.display_col(pos, tab) }
}

/// The position drawn at a cell of a line (fast on long lines).
pub fn pos_at_col(text: &Text, line: usize, col: usize, tab: usize) -> usize {
    if text.line_len(line) > LONG_LINE {
        text.line_start(line) + col.min(text.line_len(line))
    } else {
        text.pos_at_display_col(line, col, tab)
    }
}

fn wrap_width(editor: &Editor, vp: &Viewport) -> Option<usize> {
    (editor.config.word_wrap && editor.full_features()).then_some(vp.cols.max(8))
}

/// Lays out the visible rows.
pub fn layout(editor: &Editor, vp: &Viewport) -> Vec<VisualRow> {
    let text = editor.text();
    let tab = editor.config.tab_width;
    let wrap = wrap_width(editor, vp);
    let folds = editor.folds();
    let n_lines = text.len_lines();
    let mut out = Vec::with_capacity(vp.rows);
    let top = vp.top_line.min(n_lines.saturating_sub(1));
    let mut line = folds.shown_at(top);
    let mut skip = if line == top { vp.top_row } else { 0 };
    let max_col = if wrap.is_some() { usize::MAX } else { vp.scroll_x + vp.cols + 1 };
    while out.len() < vp.rows && line < n_lines {
        let segs = segments(text, line, tab, wrap);
        let count = segs.len();
        // Fewer rows than when the view was put there (it is wider now).
        skip = skip.min(count.saturating_sub(1));
        let line_start = text.line_start(line);
        for (i, &(from, to)) in segs.iter().enumerate().skip(skip) {
            if out.len() >= vp.rows {
                break;
            }
            // Without wrap, only the cells in view (and a long line's start is found by arithmetic).
            let visible_from = if wrap.is_none() {
                // One whole character before, which may reach into view.
                let first = pos_at_col(text, line, vp.scroll_x, tab);
                let before = if to > LONG_LINE { first.saturating_sub(1) } else { text.prev_grapheme(first) };
                from.max(before.saturating_sub(line_start))
            } else {
                from
            };
            let cells = line_cells(text, line, visible_from, to, tab, max_col);
            let first_col = if i == 0 { 0 } else { cells.first().map_or(0, |c| c.col) };
            out.push(VisualRow {
                line,
                segment: i,
                start: line_start + from,
                end: line_start + to,
                first_col,
                cells,
                last_segment: i + 1 == count,
                folded: folds.is_folded(line),
            });
        }
        skip = 0;
        line = folds.next_visible(line);
    }
    out
}

/// The position under a point: a row index and a cell column (fractional, from the row's left edge after
/// horizontal scrolling).
pub fn hit_test(editor: &Editor, vp: &Viewport, rows: &[VisualRow], row: usize, col: f32) -> usize {
    let text = editor.text();
    let Some(r) = rows.get(row).or_else(|| rows.last()) else { return 0 };
    if row >= rows.len() && r.last_segment && r.line + 1 >= text.len_lines() {
        return text.len_chars();
    }
    let x =
        col.max(0.0) + if wrap_width(editor, vp).is_some() { r.first_col as f32 } else { vp.scroll_x as f32 };
    let mut best = r.start;
    for c in &r.cells {
        let mid = c.col as f32 + c.width as f32 / 2.0;
        if x < mid {
            return c.pos;
        }
        best = c.pos + c.chars;
    }
    // Past the end of a wrapped row that isn't the line's last: stay before the wrap point.
    if !r.last_segment {
        return r.cells.last().map_or(r.start, |c| c.pos);
    }
    best
}

/// Where a position is in the laid-out rows: (row index, cell column relative to the row's first cell).
pub fn locate(editor: &Editor, vp: &Viewport, rows: &[VisualRow], pos: usize) -> Option<(usize, usize)> {
    let tab = editor.config.tab_width;
    let text = editor.text();
    let wrapped = wrap_width(editor, vp).is_some();
    for (i, r) in rows.iter().enumerate() {
        let inside = pos >= r.start && (pos < r.end || (pos == r.end && r.last_segment));
        if inside {
            let col = col_of(text, pos, tab);
            let rel = if wrapped { col.saturating_sub(r.first_col) } else { col.saturating_sub(vp.scroll_x) };
            if !wrapped && col < vp.scroll_x {
                return None;
            }
            return Some((i, rel));
        }
    }
    None
}

/// Rows a line takes on screen.
fn row_count(editor: &Editor, vp: &Viewport, line: usize) -> usize {
    match wrap_width(editor, vp) {
        Some(_) => segments(editor.text(), line, editor.config.tab_width, wrap_width(editor, vp)).len(),
        None => 1,
    }
}

/// Scrolls by whole rows (positive is down).
pub fn scroll_by(editor: &Editor, vp: &mut Viewport, delta: isize) {
    let n_lines = editor.text().len_lines();
    let folds = editor.folds();
    if delta > 0 {
        for _ in 0..delta {
            let rows = row_count(editor, vp, vp.top_line);
            if vp.top_row + 1 < rows {
                vp.top_row += 1;
            } else {
                let next = folds.next_visible(vp.top_line);
                if next >= n_lines {
                    break;
                }
                vp.top_line = next;
                vp.top_row = 0;
            }
        }
    } else {
        for _ in 0..delta.unsigned_abs() {
            if vp.top_row > 0 {
                vp.top_row -= 1;
            } else {
                match folds.prev_visible(vp.top_line) {
                    Some(p) => {
                        vp.top_line = p;
                        vp.top_row = row_count(editor, vp, p).saturating_sub(1);
                    }
                    None => break,
                }
            }
        }
    }
}

/// Keeps the top of the view on a row there is, after the width, the wrapping or the folds changed.
pub fn settle(editor: &Editor, vp: &mut Viewport) {
    let top = vp.top_line.min(editor.text().len_lines().saturating_sub(1));
    let shown = editor.folds().shown_at(top);
    if shown != vp.top_line {
        vp.top_line = shown;
        vp.top_row = 0;
    } else if vp.top_row > 0 {
        vp.top_row = vp.top_row.min(row_count(editor, vp, shown).saturating_sub(1));
    }
}

/// Puts a line at the top (scroll bar), the last lines filling the view at most.
pub fn scroll_to_line(editor: &Editor, vp: &mut Viewport, line: usize) {
    let n = editor.text().len_lines();
    let line = line.min(n.saturating_sub(vp.rows.max(1) / 2)).min(n.saturating_sub(1));
    vp.top_line = editor.folds().shown_at(line);
    vp.top_row = 0;
}

/// Scrolls just enough that `pos` is visible, with the configured margin.
pub fn reveal(editor: &Editor, vp: &mut Viewport, pos: usize) {
    let text = editor.text();
    let tab = editor.config.tab_width;
    let wrap = wrap_width(editor, vp);
    let line = text.line_of(pos);
    let margin = editor.config.scroll_margin.min(vp.rows.saturating_sub(1) / 2);
    let segs = segments(text, line, tab, wrap);
    let col_in_line = pos - text.line_start(line);
    let seg = segs.iter().rposition(|&(s, _)| s <= col_in_line).unwrap_or(0);
    // Above the view: bring it to the top margin.
    if (line, seg) < (vp.top_line, vp.top_row) {
        vp.top_line = line;
        vp.top_row = seg;
        scroll_by(editor, vp, -(margin as isize));
    } else {
        // Count rows from the top to the target; past the bottom margin, scroll down the difference.
        let limit = vp.rows.saturating_sub(margin + 1);
        let mut rows = 0usize;
        let mut l = vp.top_line;
        let mut r = vp.top_row;
        let folds = editor.folds();
        let mut too_far = false;
        while (l, r) < (line, seg) {
            rows += 1;
            if rows > vp.rows + 1 {
                too_far = true;
                break;
            }
            if r + 1 < row_count(editor, vp, l) {
                r += 1;
            } else {
                l = folds.next_visible(l);
                r = 0;
            }
        }
        if too_far {
            vp.top_line = line;
            vp.top_row = seg;
            scroll_by(editor, vp, -(limit as isize));
        } else if rows > limit {
            scroll_by(editor, vp, (rows - limit) as isize);
        }
    }
    if wrap.is_none() {
        let col = col_of(text, pos, tab);
        let hmargin = 4.min(vp.cols / 4);
        if col < vp.scroll_x + hmargin {
            vp.scroll_x = col.saturating_sub(hmargin);
        } else if col + hmargin >= vp.scroll_x + vp.cols {
            vp.scroll_x = (col + hmargin + 1).saturating_sub(vp.cols);
        }
    } else {
        vp.scroll_x = 0;
    }
}

/// The widest line among the first lines, for the horizontal scroll bar (bounded work).
pub fn approx_max_width(text: &Text, tab: usize, sample_lines: usize) -> usize {
    (0..text.len_lines().min(sample_lines))
        .map(|l| {
            if text.line_len(l) > LONG_LINE {
                text.line_len(l)
            } else {
                crate::text::display_width(text.line(l), 0, tab)
            }
        })
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::EditorConfig;
    use crate::document::Document;

    fn ed(s: &str, wrap: bool) -> Editor {
        let config = EditorConfig { word_wrap: wrap, detect_indentation: false, ..EditorConfig::default() };
        Editor::new(Document::from_text("v", s), config)
    }

    #[test]
    fn no_row_is_wider_than_the_view() {
        for (s, width) in [("ab cdefgh\tX", 8), (" bbbbbbb漢", 8), ("\t\tab\tc de\tfgh", 9)] {
            let e = ed(s, true);
            for (from, to) in segments(e.text(), 0, 4, Some(width)) {
                let cells = line_cells(e.text(), 0, from, to, 4, usize::MAX);
                let wide: usize = cells.iter().map(|c| c.width).sum();
                assert!(wide <= width, "{s:?}: {wide}");
            }
        }
    }

    #[test]
    fn a_wider_view_still_shows_the_line_it_was_on() {
        let e = ed("one two three four five six", true);
        let mut vp = Viewport { rows: 5, cols: 80, top_row: 2, ..Viewport::default() };
        assert_eq!(layout(&e, &vp).len(), 1);
        settle(&e, &mut vp);
        assert_eq!(vp.top_row, 0);
    }

    #[test]
    fn scrolled_sideways_it_starts_at_a_whole_character() {
        let e = ed("a\u{301}x", false);
        let vp = Viewport { rows: 1, cols: 10, scroll_x: 1, ..Viewport::default() };
        let rows = layout(&e, &vp);
        assert_eq!(rows[0].cells.iter().map(|c| c.pos).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(hit_test(&e, &vp, &rows, 0, 0.0), 2);
    }

    #[test]
    fn a_jump_into_a_fold_goes_to_its_start() {
        let s = format!("a\n{}b\n{}", "  x\n".repeat(50), "y\n".repeat(50));
        let mut e = ed(&s, false);
        assert!(e.toggle_fold(0));
        let mut vp = Viewport { rows: 10, cols: 80, ..Viewport::default() };
        scroll_to_line(&e, &mut vp, 30);
        assert_eq!(vp.top_line, 0);
        scroll_by(&e, &mut vp, 1);
        assert_eq!(vp.top_line, 51);
    }

    #[test]
    fn wraps_at_spaces_and_hard_breaks_long_words() {
        let e = ed("hello world foo\nabcdefghijkl", true);
        assert_eq!(segments(e.text(), 0, 4, Some(8)), vec![(0, 6), (6, 12), (12, 15)]);
        assert_eq!(segments(e.text(), 1, 4, Some(5)), vec![(0, 5), (5, 10), (10, 12)]);
    }

    #[test]
    fn layout_hit_test_and_locate_round_trip() {
        let e = ed("a\t漢x\nsecond line", false);
        let vp = Viewport { rows: 10, cols: 40, ..Viewport::default() };
        let rows = layout(&e, &vp);
        assert_eq!(rows.len(), 2);
        let cols: Vec<usize> = rows[0].cells.iter().map(|c| c.col).collect();
        assert_eq!(cols, vec![0, 1, 4, 6]);
        for pos in 0..e.text().len_chars() {
            let (r, c) = locate(&e, &vp, &rows, pos).expect("visible");
            assert_eq!(hit_test(&e, &vp, &rows, r, c as f32), pos, "pos {pos}");
        }
    }

    #[test]
    fn reveal_scrolls_down_and_right() {
        let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let e = ed(&text, false);
        let mut vp = Viewport { rows: 10, cols: 20, ..Viewport::default() };
        reveal(&e, &mut vp, e.text().line_start(50));
        assert!(vp.top_line > 40 && vp.top_line <= 50, "{vp:?}");
        let long = ed(&"x".repeat(200), false);
        let mut vp = Viewport { rows: 5, cols: 20, ..Viewport::default() };
        reveal(&long, &mut vp, 150);
        assert!(vp.scroll_x > 120);
        let rows = layout(&long, &vp);
        assert!(rows[0].cells.len() <= 22);
    }

    #[test]
    fn very_long_lines_are_laid_out_quickly() {
        let e = ed(&"ab".repeat(5_000_000), false);
        let mut vp = Viewport { rows: 30, cols: 120, ..Viewport::default() };
        let t = std::time::Instant::now();
        reveal(&e, &mut vp, 9_000_000);
        let rows = layout(&e, &vp);
        assert!(t.elapsed() < std::time::Duration::from_millis(500));
        assert!(rows[0].cells.len() <= 122);
    }
}
