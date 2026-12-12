// SPDX-License-Identifier: GPL-3.0-only
//! What the person does to a session: keys, typed and composed text, the wheel and the pointer.

use crate::keys::{KeyPress, PressedKey};
use crate::session::EditorSession;
use crate::worker::Ask;
use shellglow_editor::actions::ids;
use shellglow_editor::editor::{DragUnit, Movement};
use shellglow_editor::text::is_word_char;
use shellglow_editor::view;
use std::time::{Duration, Instant};

const HOVER_AFTER: Duration = Duration::from_millis(500);
const DOUBLE_CLICK: Duration = Duration::from_millis(450);
/// Rows Page Up and Page Down move in the completion list.
const LIST_PAGE: usize = 8;

#[derive(Default)]
pub(crate) struct Pointer {
    drag: Option<Drag>,
    last_click: Option<(Instant, f32, f32, u32)>,
    resting: Option<(f32, f32)>,
    pub hover_at: Option<Instant>,
    /// Parts of rows and columns the wheel turned that don't make a whole one yet.
    wheel: (f32, f32),
}

struct Drag {
    /// Where the press was, as a document position.
    anchor: usize,
    /// The word or line pressed stays selected while dragging.
    unit: DragUnit,
    block: bool,
    last: (f32, f32),
}

impl EditorSession {
    // ---- keys ----

    /// A key press in the text. False when the editor has no use for it, so the window may.
    pub fn key(&mut self, k: &KeyPress) -> bool {
        self.dismiss_hover();
        if self.completion.is_some() && self.completion_key(k) {
            return true;
        }
        let plain = !k.ctrl && !k.alt && !k.meta;
        if plain && k.key == PressedKey::Named("Esc") {
            return self.escape();
        }
        let action = k.chords().iter().find_map(|c| self.actions.action_for(c).map(str::to_string));
        if let Some(id) = action {
            // A shortcut that can't be used now still isn't text.
            self.run(&id);
            return true;
        }
        if self.movement_key(k) {
            return true;
        }
        if let Some(t) = k.typed() {
            self.type_text(t);
            return true;
        }
        let PressedKey::Named(n) = &k.key else { return false };
        if k.alt || k.meta {
            return false;
        }
        match (*n, k.ctrl) {
            ("Enter", _) => self.editor.newline(),
            ("Tab", false) if self.tab_leaves || self.editor.is_read_only() => return false,
            ("Tab", false) if k.shift => self.editor.outdent(),
            ("Tab", false) => self.editor.indent(),
            ("Backspace", true) => self.editor.delete_word_back(),
            ("Backspace", false) => self.editor.backspace(),
            ("Delete", true) => self.editor.delete_word_forward(),
            ("Delete", false) => self.editor.delete_forward(),
            _ => return false,
        };
        self.after();
        if self.dismiss_completion() && *n == "Backspace" {
            self.complete();
        }
        self.follow_signature();
        true
    }

    /// Text typed, or composed by an input method.
    pub fn type_text(&mut self, t: &str) {
        if t.chars().count() > 1 && t.contains(['\n', '\r']) {
            self.editor.paste(t);
        } else {
            self.editor.insert_text(t);
        }
        self.after();
        let Some(c) = t.chars().next_back() else { return };
        if self.editor.is_read_only() || !self.editor.full_features() {
            return;
        }
        let head = self.editor.selection().primary().head;
        let typed = head - self.editor.text().word_at(head).start;
        let wants = self.services.completion_triggers(&self.language).contains(&c)
            || (is_word_char(c) && (self.completion.is_some() || typed >= 2));
        if wants {
            self.narrow_completions();
            self.complete();
        } else {
            self.dismiss_completion();
        }
        if self.services.signature_triggers(&self.language).contains(&c) {
            self.ask(Ask::Signature, head);
        } else {
            self.follow_signature();
        }
    }

    /// The parameters shown follow the cursor, and go when it leaves the call.
    fn follow_signature(&mut self) {
        if self.signature.is_some() {
            self.ask(Ask::Signature, self.editor.selection().primary().head);
        }
    }

    fn completion_key(&mut self, k: &KeyPress) -> bool {
        if k.ctrl || k.alt || k.meta || k.shift {
            return false;
        }
        let Some(list) = &mut self.completion else { return false };
        let last = list.items.len().saturating_sub(1);
        match &k.key {
            PressedKey::Named("Down") => {
                list.selected = if list.selected >= last { 0 } else { list.selected + 1 };
            }
            PressedKey::Named("Up") => list.selected = list.selected.checked_sub(1).unwrap_or(last),
            PressedKey::Named("PageDown") => list.selected = (list.selected + LIST_PAGE).min(last),
            PressedKey::Named("PageUp") => list.selected = list.selected.saturating_sub(LIST_PAGE),
            PressedKey::Named("Enter" | "Tab") => self.accept_completion(None),
            PressedKey::Named("Esc") => {
                self.dismiss_completion();
            }
            _ => return false,
        }
        true
    }

    /// Escape closes one thing at a time: the parameters, the find bar, extra cursors and selections, a message.
    fn escape(&mut self) -> bool {
        // Suggestions asked for and not here yet must not open after this.
        self.dismiss_completion();
        if self.dismiss_signature() {
            return true;
        }
        if self.find.open {
            self.close_find();
            return true;
        }
        if self.editor.selection().len() > 1 || !self.editor.selection().primary().is_empty() {
            self.editor.single_cursor();
            self.after();
            return true;
        }
        self.clear_banner()
    }

    fn movement_key(&mut self, k: &KeyPress) -> bool {
        let PressedKey::Named(n) = &k.key else { return false };
        if k.alt || k.meta {
            return false;
        }
        let m = match (*n, k.ctrl) {
            ("Left", false) => Movement::Left,
            ("Right", false) => Movement::Right,
            ("Left", true) => Movement::WordLeft,
            ("Right", true) => Movement::WordRight,
            ("Up", false) => Movement::Up,
            ("Down", false) => Movement::Down,
            ("Up", true) => {
                self.scroll_rows(-1);
                return true;
            }
            ("Down", true) => {
                self.scroll_rows(1);
                return true;
            }
            ("Home", false) => Movement::LineStart,
            ("End", false) => Movement::LineEnd,
            ("Home", true) => Movement::DocStart,
            ("End", true) => Movement::DocEnd,
            ("PageUp", _) => Movement::PageUp,
            ("PageDown", _) => Movement::PageDown,
            _ => return false,
        };
        self.editor.move_cursors(m, k.shift);
        self.dismiss_completion();
        self.after();
        self.follow_signature();
        true
    }

    // ---- scrolling ----

    pub fn scroll_rows(&mut self, rows: isize) {
        view::scroll_by(&self.editor, &mut self.vp, rows);
        self.dismiss_completion();
        self.dismiss_hover();
    }

    /// Puts a share of the document (0 to 1) at the top, for the scroll bar.
    pub fn scroll_to(&mut self, at: f32) {
        let lines = self.editor.text().len_lines();
        let line = (f64::from(at.clamp(0.0, 1.0)) * lines.saturating_sub(1) as f64).round() as usize;
        view::scroll_to_line(&self.editor, &mut self.vp, line);
        self.dismiss_completion();
        self.dismiss_hover();
    }

    pub fn scroll_sideways_to(&mut self, at: f32) {
        self.vp.scroll_x = (at.clamp(0.0, 1.0) * self.sideways_room() as f32).round() as usize;
    }

    /// Cells that don't fit in the view's width.
    pub(crate) fn sideways_room(&self) -> usize {
        if self.wrapped() { 0 } else { (self.widest + 2).saturating_sub(self.vp.cols) }
    }

    /// The wheel or a touchpad, in physical pixels (down and right are negative, as the window says them).
    pub fn wheel(&mut self, dx: f32, dy: f32, ctrl: bool, shift: bool) {
        if ctrl {
            if dy != 0.0 {
                self.run(if dy > 0.0 { ids::ZOOM_IN } else { ids::ZOOM_OUT });
            }
            return;
        }
        let m = self.painter.metrics();
        let (dx, dy) = if shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        let w = &mut self.pointer.wheel;
        w.0 -= dx / m.cell_w as f32;
        w.1 -= dy / m.cell_h as f32;
        let (cols, rows) = (w.0.trunc(), w.1.trunc());
        w.0 -= cols;
        w.1 -= rows;
        if rows != 0.0 {
            self.scroll_rows(rows as isize);
        }
        if cols != 0.0 {
            let room = self.sideways_room();
            self.vp.scroll_x = self.vp.scroll_x.saturating_add_signed(cols as isize).min(room);
        }
    }

    // ---- the pointer ----

    /// The document position under a point of the rows, in physical pixels.
    pub fn position_at(&self, x: f32, y: f32) -> usize {
        let m = self.painter.metrics();
        let col = x / m.cell_w as f32 - self.gutter() as f32;
        let row = (y / m.cell_h as f32).max(0.0) as usize;
        view::hit_test(&self.editor, &self.vp, &self.rows, row, col)
    }

    /// The position of the character under a point, if there is one right there.
    fn over_text(&self, x: f32, y: f32) -> Option<usize> {
        let m = self.painter.metrics();
        let row = self.rows.get((y / m.cell_h as f32).max(0.0) as usize)?;
        let left = if self.wrapped() { row.first_col } else { self.vp.scroll_x };
        let col = x / m.cell_w as f32 - self.gutter() as f32;
        if col < 0.0 {
            return None;
        }
        let col = col as usize + left;
        row.cells.iter().find(|c| col >= c.col && col < c.col + c.width).map(|c| c.pos)
    }

    /// A press of the main button. Twice selects a word, three times a line; Alt adds a cursor, Shift goes on
    /// from the last one, both with a drag select a rectangle, Ctrl goes to the definition.
    pub fn mouse_down(&mut self, x: f32, y: f32, ctrl: bool, alt: bool, shift: bool) {
        self.dismiss_completion();
        self.dismiss_signature();
        self.dismiss_hover();
        self.pointer.hover_at = None;
        let now = Instant::now();
        let near = |a: f32, b: f32| (a - b).abs() < 4.0 * self.scale;
        let clicks = match self.pointer.last_click {
            Some((t, lx, ly, n)) if now - t < DOUBLE_CLICK && near(lx, x) && near(ly, y) => n % 3 + 1,
            _ => 1,
        };
        self.pointer.last_click = Some((now, x, y, clicks));
        let m = self.painter.metrics();
        let col = x / m.cell_w as f32;
        let gutter = self.gutter() as f32;
        if col < gutter - 0.5 && self.editor.config.line_numbers {
            let line = self.rows.get((y / m.cell_h as f32).max(0.0) as usize).map(|r| r.line);
            if let Some(line) = line {
                self.gutter_down(line, col >= gutter - 2.5, shift, (x, y));
            }
            return;
        }
        let pos = self.position_at(x, y);
        if ctrl && !alt {
            self.editor.click(pos, false, false);
            self.after();
            if self.services.has_definition(&self.language) {
                self.ask(Ask::Definition, pos);
            }
            return;
        }
        let anchor = if shift { self.editor.selection().primary().anchor } else { pos };
        let unit = match clicks {
            2 => DragUnit::Word,
            3 => DragUnit::Line,
            _ => DragUnit::Char,
        };
        let block = alt && shift;
        self.pointer.drag = Some(Drag { anchor, unit, block, last: (x, y) });
        if block {
            self.editor.block_select(anchor, pos);
        } else if unit != DragUnit::Char {
            self.editor.drag(anchor, pos, unit);
        } else {
            self.editor.click(pos, shift, alt);
        }
        self.after_pointer();
    }

    /// A press beside the text: on an arrow it folds, on a number it selects the line.
    fn gutter_down(&mut self, line: usize, on_arrow: bool, shift: bool, at: (f32, f32)) {
        if on_arrow && self.editor.can_fold(line) {
            self.editor.toggle_fold(line);
            self.after();
            return;
        }
        let start = self.editor.text().line_start(line);
        let anchor = if shift { self.editor.selection().primary().anchor } else { start };
        self.pointer.drag = Some(Drag { anchor, unit: DragUnit::Line, block: false, last: at });
        self.editor.drag(anchor, start, DragUnit::Line);
        self.after_pointer();
    }

    /// The view stays where it is: the pointer says where the person looks.
    fn after_pointer(&mut self) {
        let vp = self.vp;
        self.after();
        self.vp = vp;
    }

    /// The main button held and moved.
    pub fn mouse_drag(&mut self, x: f32, y: f32) {
        if self.pointer.drag.is_none() {
            return;
        }
        // Past an edge, the text scrolls under the pointer.
        if y < 0.0 || y > self.size.1 {
            self.scroll_rows(if y < 0.0 { -1 } else { 1 });
            self.lay_out();
        }
        let pos = self.position_at(x, y.clamp(0.0, (self.size.1 - 1.0).max(0.0)));
        let head = self.editor.selection().primary().head;
        let Some(d) = &mut self.pointer.drag else { return };
        d.last = (x, y);
        if d.block {
            self.editor.block_select(d.anchor, pos);
        } else if d.unit != DragUnit::Char || pos != head {
            self.editor.drag(d.anchor, pos, d.unit);
        }
        self.after_pointer();
    }

    pub fn mouse_up(&mut self) {
        self.pointer.drag = None;
    }

    pub(crate) fn dragging_outside(&self) -> bool {
        self.pointer.drag.as_ref().is_some_and(|d| d.last.1 < 0.0 || d.last.1 > self.size.1)
    }

    /// The pointer moves over the text with no button held; `None` when it left.
    pub fn mouse_over(&mut self, at: Option<(f32, f32)>) {
        if at == self.pointer.resting {
            return;
        }
        self.pointer.resting = at;
        // Only where there is something to say is it worth waking up for.
        let says = self.services.has_hover(&self.language) || !self.diagnostics.is_empty();
        self.pointer.hover_at = at.filter(|_| says).map(|_| Instant::now() + HOVER_AFTER);
        if at.is_none() {
            self.dismiss_hover();
        } else {
            // What was asked about is no longer under the pointer.
            self.forget_hover();
        }
    }

    pub(crate) fn pump_pointer(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self.pointer.hover_at.is_some_and(|t| t <= now) {
            self.pointer.hover_at = None;
            self.dismiss_hover();
            if let Some(pos) = self.pointer.resting.and_then(|(x, y)| self.over_text(x, y)) {
                self.show_hover(pos);
            }
            changed = true;
        }
        if self.dragging_outside()
            && let Some((x, y)) = self.pointer.drag.as_ref().map(|d| d.last)
        {
            self.mouse_drag(x, y);
            changed = true;
        }
        changed
    }
}
