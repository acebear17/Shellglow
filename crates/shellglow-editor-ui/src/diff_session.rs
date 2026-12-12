// SPDX-License-Identifier: GPL-3.0-only
//! Two texts compared, as the window shows them: side by side or as one list, always scrolled together since
//! both sides are drawn from one list of rows. It works on documents in memory; where they came from, and
//! whether an applied change is saved, is the application's business.

use crate::clipboard::Clipboard;
use crate::keys::{KeyPress, PressedKey};
use crate::painter::{Frame, Painter, Palette, RowDeco, RowImage, RowTint};
use crate::worker::Job;
use shellglow_editor::config::EditorConfig;
use shellglow_editor::diff::{
    ApplyDirection, Degraded, DiffOptions, DiffResult, DiffStats, Row, RowKind, Side, WhitespaceMode,
    diff_text, next_hunk, prev_hunk,
};
use shellglow_editor::document::Document;
use shellglow_editor::editor::{DragUnit, Editor};
use shellglow_editor::selection::Selection;
use shellglow_editor::syntax::{Highlighter, LanguageRegistry};
use shellglow_editor::view::{self, Viewport, VisualRow};
use std::time::Duration;

/// One of the two texts.
pub struct DiffSide {
    pub title: String,
    pub document: Document,
    /// Whether changes can be brought into it from the other side.
    pub editable: bool,
}

impl DiffSide {
    /// A text to compare, which stays as it is.
    pub fn read_only(title: &str, text: &str) -> Self {
        Self { title: title.into(), document: Document::from_text(title, text), editable: false }
    }

    pub fn editable(title: &str, text: &str) -> Self {
        Self { editable: true, ..Self::read_only(title, text) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffEvent {
    /// A change was brought into this side (or undone there): its text is another now.
    Changed(Side),
}

/// A line of the single-list view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OneRow {
    side: Side,
    /// The row of the side-by-side list it stands for.
    row: usize,
}

struct Pane {
    title: String,
    editor: Editor,
    editable: bool,
    highlighter: Highlighter,
    painter: Painter,
}

pub struct DiffSession {
    old: Pane,
    new: Pane,
    options: DiffOptions,
    result: DiffResult,
    rows: Vec<Row>,
    /// For each row of a hunk, which of the hunk's pairs it is.
    pair: Vec<usize>,
    one: Vec<OneRow>,
    unified: bool,
    job: Option<(Job<DiffResult>, (u64, u64))>,
    /// Something changed since the comparison that runs was started: another follows it. Only one runs at a time.
    again: bool,
    /// What is shown isn't of the texts as they are: the last comparison ended without an answer.
    stale: bool,
    stats: DiffStats,
    /// Where changes are in the whole list, as the view gives them. Made once for each result and layout.
    overview: Vec<(f32, f32, i32)>,
    note: &'static str,
    /// Go to the first change once the comparison is known.
    first: bool,
    top: usize,
    /// The widest line on either side, in cells.
    widest: usize,
    scroll_x: usize,
    size: (f32, f32),
    scale: f32,
    focused: bool,
    /// The side the keyboard and the selection are in.
    pub side: Side,
    drag: Option<(Side, usize)>,
    wheel: (f32, f32),
    current: Option<usize>,
    clipboard: Box<dyn Clipboard>,
    events: Vec<DiffEvent>,
}

/// What the window shows beside the rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffView {
    pub old_title: String,
    pub new_title: String,
    pub unified: bool,
    pub busy: bool,
    /// Whether what is shown is of the texts as they are now.
    pub is_current: bool,
    pub identical: bool,
    /// `no-patch`, `not-copied` or `failed`: something asked for that could not be done.
    pub note: &'static str,
    /// `too-large` or `timed-out` when the comparison is coarser than it could be.
    pub degraded: &'static str,
    pub added: i32,
    pub removed: i32,
    pub modified: i32,
    pub hunks: i32,
    /// From 1; 0 when none is.
    pub current: i32,
    pub whitespace: i32,
    pub ignore_case: bool,
    pub ignore_endings: bool,
    pub to_old: bool,
    pub to_new: bool,
    pub cell_h: i32,
    pub top: f32,
    pub shown: f32,
    pub left: f32,
    pub shown_across: f32,
    /// Where changes start in view: (hunk, y in physical pixels).
    pub marks: Vec<(i32, i32)>,
    /// Where changes are in the whole, for the scroll bar: (start 0 to 1, length 0 to 1, 0 added 1 removed
    /// 2 modified).
    pub overview: Vec<(f32, f32, i32)>,
}

impl DiffSession {
    /// Compares two documents. `language` (an id) colours both.
    pub fn new(
        old: DiffSide,
        new: DiffSide,
        options: DiffOptions,
        config: &EditorConfig,
        language: &str,
        languages: &LanguageRegistry,
        clipboard: Box<dyn Clipboard>,
    ) -> Option<Self> {
        let pane = |s: DiffSide| {
            let config = EditorConfig {
                word_wrap: false,
                folding: false,
                match_brackets: false,
                highlight_current_line: false,
                highlight_trailing_whitespace: false,
                ..config.clone()
            };
            let lang = languages.get(language).unwrap_or_else(|| languages.plain()).clone();
            Some(Pane {
                title: s.title,
                painter: Painter::new(
                    config.effective_font_size(),
                    config.line_height,
                    Palette::default(),
                    config.font_path.as_deref(),
                )?,
                highlighter: Highlighter::new(lang),
                editor: Editor::new(s.document, config),
                editable: s.editable,
            })
        };
        let empty =
            DiffResult { old_lines: 0, new_lines: 0, hunks: Vec::new(), identical: false, degraded: None };
        let mut s = Self {
            old: pane(old)?,
            new: pane(new)?,
            options,
            result: empty,
            rows: Vec::new(),
            pair: Vec::new(),
            one: Vec::new(),
            unified: false,
            job: None,
            again: false,
            stale: true,
            stats: DiffStats::default(),
            overview: Vec::new(),
            note: "",
            first: true,
            top: 0,
            widest: 0,
            scroll_x: 0,
            size: (0.0, 0.0),
            scale: 1.0,
            focused: false,
            side: Side::New,
            drag: None,
            wheel: (0.0, 0.0),
            current: None,
            clipboard,
            events: Vec::new(),
        };
        s.compare();
        Some(s)
    }

    fn pane(&self, side: Side) -> &Pane {
        match side {
            Side::Old => &self.old,
            Side::New => &self.new,
        }
    }

    fn pane_mut(&mut self, side: Side) -> &mut Pane {
        match side {
            Side::Old => &mut self.old,
            Side::New => &mut self.new,
        }
    }

    /// A side's document, with the changes brought into it.
    pub fn document(&self, side: Side) -> &Document {
        self.pane(side).editor.document()
    }

    /// The comparison as data.
    pub fn result(&self) -> &DiffResult {
        &self.result
    }

    pub fn take_events(&mut self) -> Vec<DiffEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- comparing ----

    fn versions(&self) -> (u64, u64) {
        (self.document(Side::Old).version(), self.document(Side::New).version())
    }

    fn compare(&mut self) {
        self.note = "";
        if self.job.is_some() {
            self.again = true;
            return;
        }
        self.again = false;
        let (a, b) = (self.old.editor.text().clone(), self.new.editor.text().clone());
        let options = self.options.clone();
        self.job = Some((Job::spawn("editor-diff", move || diff_text(&a, &b, &options)), self.versions()));
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Whether what is shown is of the texts and options as they are now. Until it is, its changes say nothing
    /// about where to copy from or what to bring over.
    pub fn is_current(&self) -> bool {
        self.job.is_none() && !self.stale
    }

    fn can_change(&self, side: Side) -> bool {
        let p = self.pane(side);
        p.editable && !p.editor.is_read_only()
    }

    pub fn next_wake(&self) -> Option<Duration> {
        let catching_up = self.old.highlighter.pending() || self.new.highlighter.pending();
        (self.busy() || catching_up).then_some(Duration::from_millis(12))
    }

    pub fn pump(&mut self) -> bool {
        let mut changed = false;
        for p in [&mut self.old, &mut self.new] {
            if p.highlighter.pending() {
                p.highlighter.advance(p.editor.text(), 2_000);
                changed = true;
            }
        }
        let Some((done, at)) = self.job.as_ref().and_then(|(j, v)| j.poll().map(|r| (r, *v))) else {
            return changed;
        };
        self.job = None;
        if self.again || at != self.versions() {
            self.compare();
        } else if let Some(r) = done {
            self.take(r);
        } else {
            self.stale = true;
            self.note = "failed";
        }
        true
    }

    fn take(&mut self, r: DiffResult) {
        self.rows = r.rows("", "");
        let widest = |p: &Pane| view::approx_max_width(p.editor.text(), p.editor.config.tab_width, 2_000);
        self.widest = widest(&self.old).max(widest(&self.new));
        self.stats = r.stats();
        self.result = r;
        self.stale = false;
        self.pair.clear();
        let mut before: Option<usize> = None;
        let mut n = 0;
        for row in &self.rows {
            n = if row.hunk.is_some() && row.hunk == before { n + 1 } else { 0 };
            before = row.hunk;
            self.pair.push(n);
        }
        self.one.clear();
        let mut i = 0;
        while let Some(row) = self.rows.get(i) {
            let Some(h) = row.hunk else {
                self.one.push(OneRow { side: Side::New, row: i });
                i += 1;
                continue;
            };
            let end = i + self.rows.iter().skip(i).take_while(|r| r.hunk == Some(h)).count();
            for (side, has) in [(Side::Old, true), (Side::New, false)] {
                let here = (i..end).filter(|j| {
                    self.rows.get(*j).is_some_and(|r| if has { r.old.is_some() } else { r.new.is_some() })
                });
                self.one.extend(here.map(|row| OneRow { side, row }));
            }
            i = end;
        }
        self.overview = self.make_overview();
        let hunks = self.result.hunks.len();
        self.current = self.current.filter(|_| hunks > 0).map(|c| c.min(hunks - 1));
        self.old.painter.invalidate();
        self.new.painter.invalidate();
        self.clamp();
        if std::mem::take(&mut self.first) && hunks > 0 {
            self.go_to_hunk(0);
        }
    }

    /// Turns an option over: `whitespace` (counted, ignored at line ends, ignored), `case`, `endings`,
    /// `unified`.
    pub fn toggle(&mut self, what: &str) {
        match what {
            "whitespace" => {
                self.options.ignore_whitespace = match self.options.ignore_whitespace {
                    WhitespaceMode::None => WhitespaceMode::Trailing,
                    WhitespaceMode::Trailing => WhitespaceMode::All,
                    WhitespaceMode::All => WhitespaceMode::None,
                };
            }
            "case" => self.options.ignore_case = !self.options.ignore_case,
            "endings" => self.options.ignore_line_endings = !self.options.ignore_line_endings,
            "unified" => {
                let hunk = self.current;
                self.unified = !self.unified;
                self.overview = self.make_overview();
                self.old.painter.invalidate();
                self.new.painter.invalidate();
                self.clamp();
                if let Some(h) = hunk {
                    self.go_to_hunk(h);
                }
                return;
            }
            _ => return,
        }
        self.compare();
    }

    // ---- changes ----

    fn len(&self) -> usize {
        if self.unified { self.one.len() } else { self.rows.len() }
    }

    /// The side-by-side row that list row `i` stands for.
    fn base(&self, i: usize) -> Option<usize> {
        if self.unified { self.one.get(i).map(|o| o.row) } else { (i < self.rows.len()).then_some(i) }
    }

    pub fn go_to_hunk(&mut self, hunk: usize) {
        let Some(row) = self.result.row_of_hunk(&self.rows, hunk) else { return };
        self.current = Some(hunk);
        let at = if self.unified { self.one.iter().position(|o| o.row == row).unwrap_or(0) } else { row };
        self.top = at.saturating_sub(self.page() / 4);
        self.clamp();
    }

    /// To the next change, or the one before. Stays at the last (or first).
    pub fn step(&mut self, forward: bool) {
        let target = match self.current {
            Some(h) if forward => (h + 1 < self.result.hunks.len()).then_some(h + 1),
            Some(h) => h.checked_sub(1),
            None => {
                let from = self.base(self.top).unwrap_or(0);
                let row = if forward { next_hunk(&self.rows, from) } else { prev_hunk(&self.rows, from) };
                row.and_then(|r| self.rows.get(r)).and_then(|r| r.hunk)
            }
        };
        if let Some(h) = target {
            self.go_to_hunk(h);
        }
    }

    /// Brings a change into the old or the new text (which then has the other side's lines there), as one
    /// undoable edit. False when that side can't be changed, or the comparison is being made again.
    pub fn apply(&mut self, hunk: usize, into: Side) -> bool {
        if !self.is_current() || !self.can_change(into) {
            return false;
        }
        let direction = if into == Side::Old { ApplyDirection::NewToOld } else { ApplyDirection::OldToNew };
        let (a, b) = (self.old.editor.text().to_string(), self.new.editor.text().to_string());
        let Some(e) = self.result.hunk_edit(hunk, &a, &b, direction) else { return false };
        let done = self.pane_mut(into).editor.apply_edits(vec![(e.range, e.text)]);
        if done {
            self.edited(into);
        } else {
            let _ = self.pane_mut(into).editor.take_events();
        }
        done
    }

    /// Takes back the last change brought into a side.
    pub fn undo(&mut self, side: Side) {
        if self.can_change(side) && self.pane_mut(side).editor.undo() {
            self.edited(side);
        }
    }

    pub fn redo(&mut self, side: Side) {
        if self.can_change(side) && self.pane_mut(side).editor.redo() {
            self.edited(side);
        }
    }

    fn edited(&mut self, side: Side) {
        let p = self.pane_mut(side);
        let _ = p.editor.take_events();
        for e in p.editor.take_line_edits() {
            p.highlighter.edited(e.line, e.removed + 1, e.inserted + 1);
        }
        self.events.push(DiffEvent::Changed(side));
        self.compare();
    }

    /// The lines a change has on one side. `None` while the comparison is being made again.
    pub fn hunk_text(&self, hunk: usize, side: Side) -> Option<String> {
        if !self.is_current() {
            return None;
        }
        let (a, b) = (self.old.editor.text().to_string(), self.new.editor.text().to_string());
        Some(self.result.hunk_text(hunk, &a, &b, side))
    }

    /// The whole comparison as `diff -u` writes it. `None` while it is being made again, or when a changed line
    /// ends in a way a patch can't write (a carriage return alone).
    pub fn unified_text(&self) -> Option<String> {
        if !self.is_current() {
            return None;
        }
        let (a, b) = (self.old.editor.text().to_string(), self.new.editor.text().to_string());
        self.result.unified(&a, &b, &self.old.title, &self.new.title, 3)
    }

    /// Copies what is selected, or the current change's lines on the side the keyboard is in.
    pub fn copy(&mut self) {
        let e = &self.pane(self.side).editor;
        let text = if e.selection().primary().is_empty() {
            self.current.and_then(|h| self.hunk_text(h, self.side))
        } else {
            e.copy()
        };
        if let Some(t) = text.filter(|t| !t.is_empty()) {
            self.set_clipboard(&t);
        }
    }

    pub fn copy_unified(&mut self) {
        match self.unified_text() {
            Some(t) => self.set_clipboard(&t),
            None if self.is_current() => self.note = "no-patch",
            None => {}
        }
    }

    fn set_clipboard(&mut self, text: &str) {
        self.note = if self.clipboard.set(text).is_ok() { "" } else { "not-copied" };
    }

    // ---- moving ----

    fn page(&self) -> usize {
        ((self.size.1 / self.old.painter.metrics().cell_h as f32) as usize).max(1)
    }

    /// The furthest down the top can be: the last rows stay in view.
    fn last_top(&self) -> usize {
        self.len().saturating_sub(self.page() / 2)
    }

    fn clamp(&mut self) {
        self.top = self.top.min(self.last_top());
    }

    fn scroll(&mut self, rows: isize) {
        self.top = self.top.saturating_add_signed(rows);
        self.clamp();
    }

    pub fn scroll_to(&mut self, at: f32) {
        self.top = (f64::from(at.clamp(0.0, 1.0)) * self.last_top() as f64).round() as usize;
        self.clamp();
    }

    pub fn scroll_sideways_to(&mut self, at: f32) {
        self.scroll_x = (at.clamp(0.0, 1.0) * self.sideways_room() as f32) as usize;
    }

    fn sideways_room(&self) -> usize {
        (self.widest + 2).saturating_sub(self.cols())
    }

    fn gutter(&self) -> usize {
        let lines = self.old.editor.text().len_lines().max(self.new.editor.text().len_lines());
        Painter::gutter_cells(lines, true)
    }

    fn cols(&self) -> usize {
        let m = self.old.painter.metrics();
        ((self.size.0 / m.cell_w as f32) as usize).saturating_sub(self.gutter()).max(1)
    }

    pub fn wheel(&mut self, dx: f32, dy: f32, shift: bool) {
        let m = self.old.painter.metrics();
        let (dx, dy) = if shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        self.wheel.0 -= dx / m.cell_w as f32;
        self.wheel.1 -= dy / m.cell_h as f32;
        let (cols, rows) = (self.wheel.0.trunc(), self.wheel.1.trunc());
        self.wheel.0 -= cols;
        self.wheel.1 -= rows;
        self.scroll(rows as isize);
        if cols != 0.0 {
            self.scroll_x = self.scroll_x.saturating_add_signed(cols as isize).min(self.sideways_room());
        }
    }

    pub fn key(&mut self, k: &KeyPress) -> bool {
        let page = self.page().saturating_sub(1) as isize;
        let PressedKey::Named(n) = &k.key else {
            let PressedKey::Text(t) = &k.key else { return false };
            let editable = self.can_change(self.side);
            match (t.to_lowercase().as_str(), k.ctrl && !k.alt) {
                ("c", true) => self.copy(),
                ("a", true) => {
                    let side = self.side;
                    self.pane_mut(side).editor.select_all();
                }
                ("z", true) if editable && k.shift => self.redo(self.side),
                ("z", true) if editable => self.undo(self.side),
                ("y", true) if editable => self.redo(self.side),
                _ => return false,
            }
            return true;
        };
        match (*n, k.ctrl, k.alt) {
            ("Down", _, true) | ("F8", ..) if !k.shift => self.step(true),
            ("Up", _, true) | ("F8", ..) => self.step(false),
            ("Up", ..) => self.scroll(-1),
            ("Down", ..) => self.scroll(1),
            ("PageUp", ..) => self.scroll(-page),
            ("PageDown", ..) => self.scroll(page),
            ("Home", true, _) => self.top = 0,
            ("End", true, _) => {
                self.top = self.len();
                self.clamp();
            }
            ("Home", ..) => self.scroll_x = 0,
            ("Left", false, true) if self.current.is_some() => {
                return self.apply(self.current.unwrap_or(0), Side::Old);
            }
            ("Right", false, true) if self.current.is_some() => {
                return self.apply(self.current.unwrap_or(0), Side::New);
            }
            ("Left", ..) => self.scroll_x = self.scroll_x.saturating_sub(4),
            ("Right", ..) => self.scroll_x = (self.scroll_x + 4).min(self.sideways_room()),
            _ => return false,
        }
        true
    }

    // ---- the pointer ----

    /// Which side a point of a pane is on, and the position under it. `pane` is the side drawn there; the
    /// single list has both.
    fn at(&self, pane: Side, x: f32, y: f32) -> Option<(Side, usize)> {
        let m = self.old.painter.metrics();
        let i = self.top + (y / m.cell_h as f32).max(0.0) as usize;
        let i = i.min(self.len().checked_sub(1)?);
        let (side, row) = match self.one.get(i) {
            Some(o) if self.unified => (o.side, o.row),
            _ => (pane, i),
        };
        let r = self.rows.get(row)?;
        let line = if side == Side::Old { r.old } else { r.new }?;
        let e = &self.pane(side).editor;
        let vr = self.visual(side, line);
        let vp = Viewport { scroll_x: self.scroll_x, rows: 1, cols: self.cols(), ..Viewport::default() };
        let col = x / m.cell_w as f32 - self.gutter() as f32;
        Some((side, view::hit_test(e, &vp, std::slice::from_ref(&vr), 0, col)))
    }

    /// `kind`: 0 pressed, 1 let go, 2 moved while pressed.
    pub fn mouse(&mut self, pane: Side, kind: i32, x: f32, y: f32, shift: bool) {
        if kind == 1 {
            self.drag = None;
            return;
        }
        let Some((side, pos)) = self.at(pane, x, y) else { return };
        if kind == 0 {
            self.side = side;
            let other = if side == Side::Old { Side::New } else { Side::Old };
            self.pane_mut(other).editor.set_selection(Selection::point(0));
            let i = self.top + (y / self.old.painter.metrics().cell_h as f32).max(0.0) as usize;
            let hunk = self.base(i).and_then(|r| self.rows.get(r)).and_then(|r| r.hunk);
            self.current = hunk.or(self.current);
            let e = &mut self.pane_mut(side).editor;
            let anchor = if shift { e.selection().primary().anchor } else { pos };
            e.click(pos, shift, false);
            self.drag = Some((side, anchor));
        } else if let Some((from, anchor)) = self.drag
            && from == side
        {
            self.pane_mut(side).editor.drag(anchor, pos, DragUnit::Char);
        }
    }

    // ---- drawing ----

    /// The room for one pane's rows (both have the same), in physical pixels.
    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        if (scale - self.scale).abs() > 0.001 {
            self.scale = scale;
            for p in [&mut self.old, &mut self.new] {
                let c = &p.editor.config;
                p.painter.set_size(c.effective_font_size() * scale, c.line_height);
            }
        }
        let shown = self.size.1 > 0.0;
        self.size = (width.clamp(0.0, 16_384.0), height.clamp(0.0, 16_384.0));
        self.clamp();
        // Where the first change goes depends on the room there is, known only now.
        if let Some(h) = self.current.filter(|_| !shown) {
            self.go_to_hunk(h);
        }
    }

    pub fn set_palette(&mut self, p: &Palette) {
        self.old.painter.set_palette(p.clone());
        self.new.painter.set_palette(p.clone());
    }

    pub fn set_focused(&mut self, on: bool) {
        self.focused = on;
    }

    pub fn is_unified(&self) -> bool {
        self.unified
    }

    fn visual(&self, side: Side, line: usize) -> VisualRow {
        let e = &self.pane(side).editor;
        let (t, tab) = (e.text(), e.config.tab_width);
        let (start, end) = (t.line_start(line), t.line_end(line));
        let from = view::pos_at_col(t, line, self.scroll_x, tab).saturating_sub(start).saturating_sub(1);
        VisualRow {
            line,
            segment: 0,
            start,
            end,
            first_col: 0,
            cells: view::line_cells(t, line, from, end - start, tab, self.scroll_x + self.cols() + 1),
            last_segment: true,
            folded: false,
        }
    }

    fn deco(&self, side: Side, row: usize) -> RowDeco {
        let Some(r) = self.rows.get(row) else { return RowDeco::default() };
        let line = if side == Side::Old { r.old } else { r.new };
        let Some(line) = line else { return RowDeco { tint: RowTint::Missing, ..RowDeco::default() } };
        let start = self.pane(side).editor.text().line_start(line);
        let pair =
            r.hunk.and_then(|h| self.result.hunks.get(h)).and_then(|h| h.lines.get(*self.pair.get(row)?));
        let changed = match (pair, side) {
            (Some(p), Side::Old) if r.kind == RowKind::Modified => &p.inline_old[..],
            (Some(p), Side::New) if r.kind == RowKind::Modified => &p.inline_new[..],
            _ => &[],
        };
        RowDeco {
            tint: match (r.kind, side) {
                (RowKind::Equal, _) => RowTint::None,
                (RowKind::Modified, Side::Old) if !self.unified => RowTint::ModifiedOld,
                (RowKind::Modified, Side::New) if !self.unified => RowTint::Modified,
                (_, Side::Old) => RowTint::Removed,
                (_, Side::New) => RowTint::Added,
            },
            changed: changed.iter().map(|c| start + c.start..start + c.end).collect(),
            ..RowDeco::default()
        }
    }

    /// Paints what changed: the old side's rows and the new side's. As one list, all come first and the second
    /// is empty.
    pub fn render(&mut self) -> (Vec<RowImage>, Vec<RowImage>) {
        let n = self.visible();
        let unified = self.unified;
        let mut out = (Vec::new(), Vec::new());
        for pane in [Side::Old, Side::New] {
            if unified && pane == Side::New {
                break;
            }
            for i in 0..n {
                let Some((side, row)) = (if unified {
                    self.one.get(self.top + i).map(|o| (o.side, o.row))
                } else {
                    Some((pane, self.top + i))
                }) else {
                    break;
                };
                let img = self.paint(pane, side, row, i);
                let list = if pane == Side::Old { &mut out.0 } else { &mut out.1 };
                list.extend(img);
            }
            self.pane_mut(pane).painter.keep_rows(n);
        }
        out
    }

    /// Rows in view, the one cut off at the bottom included.
    pub fn visible(&self) -> usize {
        (self.page() + 1).min(self.len().saturating_sub(self.top))
    }

    /// Paints list row `i` in a pane, from `side`'s text.
    fn paint(&mut self, pane: Side, side: Side, row: usize, i: usize) -> Option<RowImage> {
        let frame = Frame {
            width: self.size.0 as usize,
            focused: self.focused && side == self.side,
            line_numbers: true,
            total_lines: self.old.editor.text().len_lines().max(self.new.editor.text().len_lines()),
            folding: false,
            show_carets: false,
            wrapped: false,
            brackets: None,
        };
        let r = self.rows.get(row)?;
        let line = if side == Side::Old { r.old } else { r.new };
        let mut deco = self.deco(side, row);
        let vr = match line {
            Some(l) => self.visual(side, l),
            None => VisualRow {
                line: usize::MAX,
                segment: 0,
                start: 0,
                end: 0,
                first_col: 0,
                cells: Vec::new(),
                last_segment: false,
                folded: false,
            },
        };
        let vp = Viewport { scroll_x: self.scroll_x, rows: 1, cols: self.cols(), ..Viewport::default() };
        let (old, new) = (&mut self.old, &mut self.new);
        if let Some(l) = line {
            let p = if side == Side::Old { &mut *old } else { &mut *new };
            deco.spans = p.highlighter.spans(p.editor.text(), l);
        }
        // The pane that draws and the side the text is from differ in the single list.
        let (painter, editor) = match (pane, side) {
            (Side::Old, Side::Old) => (&mut old.painter, &old.editor),
            (Side::Old, Side::New) => (&mut old.painter, &new.editor),
            (Side::New, Side::Old) => (&mut new.painter, &old.editor),
            (Side::New, Side::New) => (&mut new.painter, &new.editor),
        };
        painter.paint_one(i, editor, &vp, &vr, &deco, &frame)
    }

    pub fn view(&self) -> DiffView {
        let DiffStats { added, removed, modified, hunks } = self.stats;
        let int = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        let cell_h = self.old.painter.metrics().cell_h;
        let len = self.len().max(1) as f32;
        let last = self.last_top().max(1) as f32;
        let hunk_at = |i: usize| self.base(i).and_then(|r| self.rows.get(r)).and_then(|r| r.hunk);
        let marks = (0..self.visible())
            .filter_map(|i| {
                let at = self.top + i;
                let h = hunk_at(at)?;
                let first = i == 0 || hunk_at(at - 1) != Some(h);
                first.then(|| (int(h), int(i * cell_h)))
            })
            .collect();
        let room = self.sideways_room();
        DiffView {
            old_title: self.old.title.clone(),
            new_title: self.new.title.clone(),
            unified: self.unified,
            busy: self.busy(),
            is_current: self.is_current(),
            identical: self.result.identical && self.is_current(),
            note: self.note,
            degraded: match self.result.degraded {
                None => "",
                Some(Degraded::TooLarge) => "too-large",
                Some(Degraded::TimedOut) => "timed-out",
            },
            added: int(added),
            removed: int(removed),
            modified: int(modified),
            hunks: int(hunks),
            current: self.current.map_or(0, |c| int(c + 1)),
            whitespace: match self.options.ignore_whitespace {
                WhitespaceMode::None => 0,
                WhitespaceMode::Trailing => 1,
                WhitespaceMode::All => 2,
            },
            ignore_case: self.options.ignore_case,
            ignore_endings: self.options.ignore_line_endings,
            to_old: self.can_change(Side::Old),
            to_new: self.can_change(Side::New),
            cell_h: int(cell_h),
            top: self.top as f32 / last,
            shown: (self.page() as f32 / len).min(1.0),
            left: if room == 0 { 0.0 } else { self.scroll_x as f32 / room as f32 },
            shown_across: self.cols() as f32 / (self.cols() + room) as f32,
            marks,
            overview: self.overview.clone(),
        }
    }

    /// At most 400 marks: a very different pair would otherwise fill the window with them.
    fn make_overview(&self) -> Vec<(f32, f32, i32)> {
        let len = self.len().max(1) as f32;
        let mut out: Vec<(f32, f32, i32)> = Vec::new();
        let mut i = 0;
        while i < self.len() && out.len() < 400 {
            let row = self.base(i).and_then(|r| self.rows.get(r));
            let Some((hunk, kind)) = row.and_then(|r| r.hunk.map(|h| (h, r.kind))) else {
                i += 1;
                continue;
            };
            let same =
                |j: &usize| self.base(*j).and_then(|r| self.rows.get(r)).and_then(|r| r.hunk) == Some(hunk);
            let end = i + (i..self.len()).take_while(same).count();
            let kind = match kind {
                RowKind::Added => 0,
                RowKind::Removed => 1,
                _ => 2,
            };
            out.push((i as f32 / len, (end - i) as f32 / len, kind));
            i = end;
        }
        out
    }
}

impl DiffSession {
    /// What the window's controls do, by name. Unknown names do nothing.
    pub fn act(&mut self, what: &str, hunk: i32) {
        let hunk = usize::try_from(hunk).ok();
        match (what, hunk) {
            ("previous", _) => self.step(false),
            ("next", _) => self.step(true),
            ("copy", _) => self.copy(),
            ("copy-all", _) => self.copy_unified(),
            ("to-new", Some(h)) => {
                self.apply(h, Side::New);
            }
            ("to-old", Some(h)) => {
                self.apply(h, Side::Old);
            }
            _ => self.toggle(what),
        }
    }

    /// [`DiffSession::mouse`], with the side as the window gives it: 0 old, 1 new.
    pub fn mouse_on(&mut self, side: i32, kind: i32, x: f32, y: f32, shift: bool) {
        self.mouse(if side == 0 { Side::Old } else { Side::New }, kind, x, y, shift);
    }
}
