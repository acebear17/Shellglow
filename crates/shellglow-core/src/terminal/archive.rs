// SPDX-License-Identifier: GPL-3.0-only
//! Old lines kept compactly (ADR 0059 D3): rows taken out of the grid's history, as text with runs of looks
//! beside it. Expanding gives the same cells back.

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, GridCell, Row};
use alacritty_terminal::index::Line;
use alacritty_terminal::term::cell::{Cell, CellExtra, Flags};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use super::Size;

/// In a block's text: the second cell of the wide character before it. No cell holds it as a character.
const SPACER: char = '\u{1}';
/// In a block's text: the next character is meant as it is.
const LITERAL: char = '\u{2}';
/// How many blocks stay expanded: the one in view and those either way.
const EXPANDED: usize = 3;
/// What one cell's links and combining characters take, about.
const EXTRA: usize = 128;

/// Cells that follow each other and look the same.
#[derive(Clone, Copy, Debug)]
struct Run {
    look: u32,
    cells: u32,
}

/// Everything about a cell but its character.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    fg: Color,
    bg: Color,
    flags: Flags,
    /// 0 for none, else which of the block's extras, counted from 1.
    extra: u32,
}

/// One line, the rows it wraps over joined.
#[derive(Clone, Copy, Debug)]
struct Entry {
    /// Where its text and its runs end in the block's.
    text: u32,
    runs: u32,
    /// Its cells up to the last one that isn't plain and empty.
    cells: u32,
    /// Its cells up to the last one that counts when it is wrapped anew.
    solid: u32,
    /// It has wide characters, so how it wraps depends on where they are.
    wide: bool,
    /// The line goes on in what comes after the block: it was too long to take whole.
    open: bool,
}

/// About a thousand rows of whole lines.
pub(super) struct Block {
    id: u64,
    /// The width it was taken at: at this width its rows come back exactly.
    made: usize,
    text: String,
    runs: Vec<Run>,
    looks: Vec<Look>,
    extras: Vec<Arc<CellExtra>>,
    lines: Vec<Entry>,
    /// Rows at the terminal's width now.
    rows: usize,
}

/// Makes a block out of rows.
pub(super) struct Packer {
    block: Block,
    looks: HashMap<(u32, u32, u16, u32), u32>,
    extras: HashMap<usize, u32>,
}

fn number(c: Color) -> u32 {
    match c {
        Color::Named(n) => n as u32,
        Color::Indexed(i) => 0x0100_0000 | u32::from(i),
        Color::Spec(c) => 0x0200_0000 | u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b),
    }
}

fn clamp(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Packer {
    pub fn new(cols: usize) -> Self {
        Self {
            block: Block {
                id: 0,
                made: cols,
                text: String::new(),
                runs: Vec::new(),
                looks: Vec::new(),
                extras: Vec::new(),
                lines: Vec::new(),
                rows: 0,
            },
            looks: HashMap::new(),
            extras: HashMap::new(),
        }
    }

    fn look(&mut self, cell: &Cell, flags: Flags) -> u32 {
        let extra = cell.extra.as_ref().map_or(0, |e| {
            *self.extras.entry(Arc::as_ptr(e) as usize).or_insert_with(|| {
                self.block.extras.push(e.clone());
                clamp(self.block.extras.len())
            })
        });
        let (fg, bg) = (cell.fg, cell.bg);
        *self.looks.entry((number(fg), number(bg), flags.bits(), extra)).or_insert_with(|| {
            self.block.looks.push(Look { fg, bg, flags, extra });
            clamp(self.block.looks.len() - 1)
        })
    }

    /// Add one line: the rows it wraps over, all but the last of them full. `open`: it goes on after them.
    pub fn line<'a>(&mut self, rows: impl Iterator<Item = &'a Row<Cell>>, open: bool) {
        let mut rows = rows.peekable();

        let (mut cells, mut solid, mut wide) = (0, 0, false);
        let mut run: Option<(&Cell, Flags, Run)> = None;
        while let Some(row) = rows.next() {
            let full = open || rows.peek().is_some();
            let len = row.len();
            let end = if full {
                len
            } else {
                row[..]
                    .iter()
                    .rposition(|c| {
                        c.c != ' '
                            || !c.flags.is_empty()
                            || c.extra.is_some()
                            || !matches!(c.fg, Color::Named(NamedColor::Foreground))
                            || !matches!(c.bg, Color::Named(NamedColor::Background))
                    })
                    .map_or(0, |i| i + 1)
            };
            let kept = row[..].get(..end).unwrap_or_default();
            // Only the trailing blanks of the final row affect rewrapping. A styled blank
            // can still be empty for reflow, so keep its appearance in the packed text.
            let used = if full { len } else { kept.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1) };
            if used > 0 {
                solid = cells + clamp(used);
            }
            cells += clamp(kept.len());
            let mut before: Option<&Cell> = None;
            let mut remaining = kept;
            while let Some((cell, rest)) = remaining.split_first() {
                remaining = rest;
                let mut flags = cell.flags;
                if full && remaining.is_empty() {
                    flags.remove(Flags::WRAPLINE);
                }
                wide |= flags.intersects(Flags::WIDE_CHAR | Flags::LEADING_WIDE_CHAR_SPACER);
                // The second half of a wide character looks like the first.
                let half = before.is_some_and(|b| {
                    b.flags.contains(Flags::WIDE_CHAR)
                        && cell.c == ' '
                        && (b.flags - Flags::WIDE_CHAR) | Flags::WIDE_CHAR_SPACER == flags
                        && b.fg == cell.fg
                        && b.bg == cell.bg
                        && b.extra == cell.extra
                });
                before = Some(cell);
                if half && let Some((_, _, r)) = &mut run {
                    self.block.text.push(SPACER);
                    r.cells += 1;
                } else {
                    if matches!(cell.c, SPACER | LITERAL) {
                        self.block.text.push(LITERAL);
                    }
                    self.block.text.push(cell.c);
                    match &mut run {
                        Some((as_, f, r))
                            if *f == flags
                                && as_.fg == cell.fg
                                && as_.bg == cell.bg
                                && match (&as_.extra, &cell.extra) {
                                    (None, None) => true,
                                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                                    _ => false,
                                } =>
                        {
                            r.cells += 1;
                        }
                        _ => {
                            self.block.runs.extend(run.take().map(|(_, _, r)| r));
                            let look = self.look(cell, flags);
                            run = Some((cell, flags, Run { look, cells: 1 }));
                        }
                    }
                }
                // Long stretches of ordinary text share one look. Consume them without
                // repeating the wide-character, link and escape handling for each cell.
                if flags.is_empty()
                    && cell.extra.is_none()
                    && let Some((_, _, r)) = &mut run
                {
                    while let Some((next, rest)) = remaining.split_first() {
                        if !next.flags.is_empty()
                            || next.extra.is_some()
                            || next.fg != cell.fg
                            || next.bg != cell.bg
                            || matches!(next.c, SPACER | LITERAL)
                        {
                            break;
                        }
                        self.block.text.push(next.c);
                        r.cells += 1;
                        remaining = rest;
                    }
                }
            }
            self.block.rows += 1;
        }
        self.block.runs.extend(run.map(|(_, _, r)| r));
        self.block.lines.push(Entry {
            text: clamp(self.block.text.len()),
            runs: clamp(self.block.runs.len()),
            cells,
            solid,
            wide,
            open,
        });
    }
}

fn extra_bytes(e: &Arc<CellExtra>) -> usize {
    let cell = Cell { extra: Some(e.clone()), ..Cell::default() };
    let link = cell.hyperlink().map_or(0, |h| h.uri().len() + h.id().len());
    EXTRA + link + cell.zerowidth().map_or(0, |z| z.len() * 4)
}

/// A line of a block, with where its text and its runs begin.
type Place = (Entry, usize, usize);

impl Entry {
    /// How many rows it takes at `cols`, when that can be told without looking at its characters.
    fn rows(&self, cols: usize, made: usize) -> Option<usize> {
        let (cells, solid) = (self.cells as usize, self.solid as usize);
        if cols == made {
            Some(cells.div_ceil(cols).max(1))
        } else if self.wide && solid > cols {
            None
        } else {
            Some(solid.div_ceil(cols).max(1))
        }
    }
}

/// The next character of a line's text, put in `cell`: a wide character's second half, or one taken as it is.
#[inline]
fn put(cell: &mut Cell, chars: &mut std::str::Chars<'_>) {
    match chars.next() {
        Some(SPACER) => {
            cell.flags.remove(Flags::WIDE_CHAR);
            cell.flags.insert(Flags::WIDE_CHAR_SPACER);
        }
        Some(LITERAL) => cell.c = chars.next().unwrap_or(' '),
        Some(c) => cell.c = c,
        None => {}
    }
}

impl Block {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.text.capacity()
            + self.runs.capacity() * size_of::<Run>()
            + self.looks.capacity() * size_of::<Look>()
            + self.lines.capacity() * size_of::<Entry>()
            + self.extras.iter().map(extra_bytes).sum::<usize>()
    }

    fn places(&self) -> impl Iterator<Item = Place> {
        let mut from = (0, 0);
        self.lines.iter().map(move |e| {
            let (text, runs) = std::mem::replace(&mut from, (e.text as usize, e.runs as usize));
            (*e, text, runs)
        })
    }

    /// A line's text and its runs of looks.
    fn parts(&self, (e, text, runs): Place) -> (std::str::Chars<'_>, &[Run]) {
        let chars = self.text.get(text..e.text as usize).unwrap_or_default().chars();
        (chars, self.runs.get(runs..e.runs as usize).unwrap_or_default())
    }

    /// A blank cell with the look of the run `r`.
    fn like(&self, r: &Run) -> Cell {
        let mut like = Cell::default();
        if let Some(look) = self.looks.get(r.look as usize) {
            (like.fg, like.bg, like.flags) = (look.fg, look.bg, look.flags);
            like.extra = (look.extra as usize).checked_sub(1).and_then(|i| self.extras.get(i)).cloned();
        }
        like
    }

    /// One line's cells as they were, without the marks of where it was wrapped.
    fn cells(&self, line: Place) -> impl Iterator<Item = Cell> {
        let (mut chars, runs) = self.parts(line);
        runs.iter().flat_map(|r| std::iter::repeat_n(self.like(r), r.cells as usize)).map(move |mut cell| {
            put(&mut cell, &mut chars);
            cell
        })
    }

    /// The same cells as [`Self::cells`], pushed onto `row`. Scrolling through compacted lines expands a thousand
    /// lines at once, most of them as they were: this, their way, is a plain loop, so how fast it is doesn't hang
    /// on whether the compiler inlines a chain of iterators, which code elsewhere in the crate can change.
    fn fill(&self, line: Place, row: &mut Vec<Cell>) {
        let (mut chars, runs) = self.parts(line);
        for r in runs {
            let like = self.like(r);
            for _ in 0..r.cells {
                let mut cell = like.clone();
                put(&mut cell, &mut chars);
                row.push(cell);
            }
        }
    }

    /// One line's rows at `cols`, all of them `cols` long.
    fn wrap(&self, line: Place, cols: usize, out: &mut Vec<Row<Cell>>) {
        let e = line.0;
        let same = cols == self.made;
        let (cells, solid) = (e.cells as usize, e.solid as usize);
        // Wrapped anew, blanks after the last character that counts make no row of their own.
        let take = match same {
            true => cells,
            false if solid <= cols => cells.min(cols),
            false => solid,
        };
        let mut finish = |mut row: Vec<Cell>, on: bool| {
            row.resize(cols, Cell::default());
            if let Some(last) = row.last_mut().filter(|_| on) {
                last.flags.insert(Flags::WRAPLINE);
            }
            out.push(Row::from_vec(row, cols));
        };
        let mut row: Vec<Cell> = Vec::with_capacity(cols);
        // Most lines still fit their original row. No reflow or lookahead is needed.
        if same && cells <= cols {
            self.fill(line, &mut row);
            finish(row, e.open);
            return;
        }
        let mut cells = self.cells(line).take(take).peekable();
        while let Some(mut cell) = cells.next() {
            if !same {
                cell.flags.remove(Flags::WRAPLINE);
                if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                let pair = cell.flags.contains(Flags::WIDE_CHAR)
                    && cells.peek().is_some_and(|n| n.flags.contains(Flags::WIDE_CHAR_SPACER));
                if pair && row.len() + 1 == cols {
                    // A wide character is never cut by the edge.
                    row.push(Cell { flags: Flags::LEADING_WIDE_CHAR_SPACER, ..Cell::default() });
                }
            }
            if row.len() == cols {
                finish(row, true);
                row = Vec::with_capacity(cols);
            }
            row.push(cell);
        }
        finish(row, e.open);
    }

    /// The rows at `cols`, oldest first.
    fn expand(&self, cols: usize) -> Vec<Row<Cell>> {
        let mut out = Vec::with_capacity(self.rows);
        self.places().for_each(|l| self.wrap(l, cols, &mut out));
        out
    }

    /// How many rows it has at `cols`.
    fn count(&self, cols: usize) -> usize {
        let mut rows = Vec::new();
        self.places()
            .map(|l| {
                l.0.rows(cols, self.made).unwrap_or_else(|| {
                    rows.clear();
                    self.wrap(l, cols, &mut rows);
                    rows.len()
                })
            })
            .sum()
    }

    /// Whether its text has this in it, without expanding it.
    pub fn may_hold(&self, piece: &regex::Regex) -> bool {
        piece.is_match(&self.text)
    }
    /// Its rows at the terminal's width now.
    pub fn rows(&self) -> usize {
        self.rows
    }
}

type Rows = Arc<Vec<Arc<Row<Cell>>>>;

/// The blocks of one terminal, oldest first.
pub(super) struct Archive {
    blocks: VecDeque<Block>,
    cols: usize,
    /// Rows in all blocks at this width.
    rows: usize,
    /// Rows of blocks that are gone, at this width.
    gone: usize,
    made: u64,
    bytes: usize,
    expanded: RefCell<VecDeque<(u64, Rows)>>,
}

impl Archive {
    pub fn new(cols: usize) -> Self {
        Self {
            blocks: VecDeque::new(),
            cols,
            rows: 0,
            gone: 0,
            made: 0,
            bytes: 0,
            expanded: RefCell::default(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    /// Rows ever put in: added to a row's line number, a number that stays the same as output arrives.
    pub fn passed(&self) -> i64 {
        (self.gone + self.rows) as i64
    }
    /// About how much memory it takes, with what is expanded now.
    pub fn bytes(&self) -> usize {
        let open: usize = self.expanded.borrow().iter().map(|(_, r)| r.len()).sum();
        self.bytes + open * row_bytes(self.cols)
    }

    pub fn push(&mut self, packer: Packer) {
        let mut b = packer.block;
        b.text.shrink_to_fit();
        b.runs.shrink_to_fit();
        b.looks.shrink_to_fit();
        b.extras.shrink_to_fit();
        b.lines.shrink_to_fit();
        self.made += 1;
        b.id = self.made;
        self.bytes += b.bytes();
        self.rows += b.rows;
        self.blocks.push_back(b);
    }
    /// Let the oldest block go. False when there is none.
    pub fn drop_oldest(&mut self) -> bool {
        let Some(b) = self.blocks.pop_front() else { return false };
        self.bytes = self.bytes.saturating_sub(b.bytes());
        self.rows -= b.rows;
        self.gone += b.rows;
        self.expanded.borrow_mut().retain(|(id, _)| *id != b.id);
        true
    }
    /// Let blocks go that lie wholly before the newest `most` rows.
    pub fn trim(&mut self, most: usize) {
        while self.blocks.front().is_some_and(|b| self.rows - b.rows >= most) {
            self.drop_oldest();
        }
    }
    /// Wrap for another width.
    pub fn resize(&mut self, cols: usize) {
        if cols == self.cols {
            return;
        }
        (self.cols, self.gone, self.rows) = (cols, 0, 0);
        self.close();
        for b in &mut self.blocks {
            b.rows = b.count(cols);
            self.rows += b.rows;
        }
    }
    /// Nothing in it is looked at any more.
    pub fn close(&self) {
        self.expanded.borrow_mut().clear();
    }

    /// Each block with the number of its first row, counted from the oldest.
    pub fn blocks(&self) -> impl Iterator<Item = (usize, &Block)> {
        let mut at = 0;
        self.blocks.iter().map(move |b| {
            at += b.rows;
            (at - b.rows, b)
        })
    }

    /// One row, counted from the oldest.
    pub fn row(&self, n: usize) -> Arc<Row<Cell>> {
        // Looked for from the newest, where most reading is.
        let mut start = self.rows;
        for b in self.blocks.iter().rev() {
            start -= b.rows;
            if n >= start {
                if let Some(row) = self.open(b).get(n - start) {
                    return row.clone();
                }
                break;
            }
        }
        Arc::new(Row::new(self.cols))
    }

    fn open(&self, b: &Block) -> Rows {
        let mut open = self.expanded.borrow_mut();
        let hit = open.iter().position(|(id, _)| *id == b.id).and_then(|i| open.remove(i));
        let rows =
            hit.map_or_else(|| Arc::new(b.expand(self.cols).into_iter().map(Arc::new).collect()), |h| h.1);
        open.truncate(EXPANDED - 1);
        open.push_front((b.id, Arc::clone(&rows)));
        rows
    }
}

/// What a row of the grid takes.
pub(super) fn row_bytes(cols: usize) -> usize {
    cols * size_of::<Cell>() + size_of::<Row<Cell>>()
}

/// A screen with no history that rows are put on, so that what `alacritty_terminal` knows of words, text and
/// patterns holds for them too.
pub(super) struct Sheet {
    pub term: Term<VoidListener>,
    words: String,
    cols: usize,
}

impl Sheet {
    pub fn new(cols: usize, words: &str) -> Self {
        Self { term: Self::screen(cols, 1, words), words: words.into(), cols }
    }
    fn screen(cols: usize, rows: usize, words: &str) -> Term<VoidListener> {
        let config =
            Config { scrolling_history: 0, semantic_escape_chars: words.into(), ..Config::default() };
        Term::new(config, &Size { cols, rows }, VoidListener)
    }
    /// Put these rows on it, from the top.
    pub fn put(&mut self, rows: Vec<Row<Cell>>) {
        if self.term.grid().screen_lines() < rows.len() {
            self.term = Self::screen(self.cols, rows.len() + rows.len() / 8, &self.words);
        }
        let grid = self.term.grid_mut();
        for (i, row) in rows.into_iter().enumerate() {
            grid[Line(i as i32)] = row;
        }
    }
    pub fn put_block(&mut self, b: &Block) {
        self.put(b.expand(self.cols));
    }
}
