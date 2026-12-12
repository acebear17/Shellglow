// SPDX-License-Identifier: GPL-3.0-only
//! The editing engine: a document, its cursors, and every command a person can give.
//!
//! Commands never touch a clipboard, a window or a file: `copy` returns text, `paste` takes it; saving is the
//! document's (through its provider). What changed is reported through [`EditorEvent`]s and line edits the
//! embedding application drains after each command.

use crate::change::{Assoc, ChangeSet, Edit, LineEdit, Splice};
use crate::config::EditorConfig;
use crate::document::{Document, Mode, ReadOnlyError};
use crate::folds::{self, Folds};
use crate::history::EditKind;
use crate::literal::Needle;
use crate::rules::LanguageRules;
use crate::selection::{Range, Selection};
use crate::text::{LineCol, Text, is_word_char};
use crate::view;
use std::ops::Range as Span;

/// How far bracket matching looks, in chars.
const BRACKET_SCAN: usize = 200_000;

/// Where a movement goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movement {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    /// To the first non-blank character, or the line's start if already there.
    LineStart,
    LineEnd,
    PageUp,
    PageDown,
    DocStart,
    DocEnd,
    /// To the bracket matching the one at the cursor.
    Bracket,
}

/// Something the embedding application should know about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    /// Unsaved changes appeared or went away.
    DirtyChanged(bool),
    /// The text changed (new version).
    TextChanged(u64),
    SelectionChanged,
    /// An edit was refused because the document is read-only.
    ReadOnlyRefused,
}

/// A document being edited, with its cursors and view state.
pub struct Editor {
    doc: Document,
    sel: Selection,
    pub config: EditorConfig,
    rules: LanguageRules,
    folds: Folds,
    /// Visible text rows (for page movement).
    page_rows: usize,
    events: Vec<EditorEvent>,
    line_edits: Vec<LineEdit>,
    was_dirty: bool,
}

impl Editor {
    pub fn new(mut doc: Document, config: EditorConfig) -> Self {
        doc.set_history_limits(config.history);
        let was_dirty = doc.is_dirty();
        let mut e = Self {
            doc,
            sel: Selection::point(0),
            config,
            rules: LanguageRules::default(),
            folds: Folds::default(),
            page_rows: 30,
            events: Vec::new(),
            line_edits: Vec::new(),
            was_dirty,
        };
        if e.config.detect_indentation {
            e.detect_indentation();
        }
        e
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The document, for operations that don't change the text (saving, checking for external changes). Text
    /// changed through it bypasses the cursors: call [`Editor::document_replaced`] after.
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }

    /// Takes a different document (or the same one after a reload).
    pub fn set_document(&mut self, doc: Document) {
        self.doc = doc;
        self.doc.set_history_limits(self.config.history);
        self.document_replaced();
    }

    /// After the text was replaced underneath (a reload): clamps the cursors and forgets per-line state.
    pub fn document_replaced(&mut self) {
        self.sel = self.sel.clamp(self.doc.text().len_chars()).transform(|r| Range::new(r.anchor, r.head));
        self.folds.unfold_all();
        self.line_edits.push(LineEdit {
            line: 0,
            removed: usize::MAX / 2,
            inserted: 0,
            chars: Splice { at: 0, removed: usize::MAX / 2, inserted: 0 },
        });
        self.events.push(EditorEvent::TextChanged(self.doc.version()));
        self.check_dirty();
    }

    pub fn text(&self) -> &Text {
        self.doc.text()
    }

    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    pub fn set_selection(&mut self, sel: Selection) {
        self.sel = sel.clamp(self.text().len_chars());
        self.reveal_cursors();
        self.doc.seal_undo();
        self.events.push(EditorEvent::SelectionChanged);
    }

    pub fn rules(&self) -> &LanguageRules {
        &self.rules
    }

    pub fn set_rules(&mut self, rules: LanguageRules) {
        self.rules = rules;
    }

    pub fn folds(&self) -> &Folds {
        &self.folds
    }

    pub fn set_page_rows(&mut self, rows: usize) {
        self.page_rows = rows.max(1);
    }

    /// Events since the last call.
    pub fn take_events(&mut self) -> Vec<EditorEvent> {
        std::mem::take(&mut self.events)
    }

    /// Line edits since the last call, in the order they were applied (for highlighting and markers).
    pub fn take_line_edits(&mut self) -> Vec<LineEdit> {
        std::mem::take(&mut self.line_edits)
    }

    pub fn is_read_only(&self) -> bool {
        self.doc.read_only().is_some()
    }

    /// Whether the features costly on large documents are on.
    pub fn full_features(&self) -> bool {
        self.doc.mode() == Mode::Full
    }

    fn check_dirty(&mut self) {
        let d = self.doc.is_dirty();
        if d != self.was_dirty {
            self.was_dirty = d;
            self.events.push(EditorEvent::DirtyChanged(d));
        }
    }

    /// Re-reads the dirty state (after a save) and reports a change.
    pub fn refresh_dirty(&mut self) {
        self.check_dirty();
    }

    // ---- editing primitives ----

    /// Applies edits (in current coordinates) and puts cursors where `after` says. Returns false if refused.
    fn apply(
        &mut self,
        edits: Vec<Edit>,
        after: impl FnOnce(&ChangeSet) -> Selection,
        kind: EditKind,
    ) -> bool {
        let cs = ChangeSet::new(edits);
        if cs.is_empty() {
            return true;
        }
        let after = after(&cs);
        match self.doc.apply(&cs, self.sel.clone(), after.clone(), kind) {
            Ok(lines) => {
                for l in &lines {
                    self.folds.edited(*l);
                }
                self.line_edits.extend(lines);
                self.sel = self.whole(after);
                self.doc.set_undo_after(self.sel.clone());
                self.events.push(EditorEvent::TextChanged(self.doc.version()));
                self.events.push(EditorEvent::SelectionChanged);
                self.check_dirty();
                true
            }
            Err(ReadOnlyError(_)) => {
                self.events.push(EditorEvent::ReadOnlyRefused);
                false
            }
        }
    }

    /// The cursors, off the inside of characters: an edit can join what was beside it to it (a letter typed
    /// before an accent, a carriage return before a line feed).
    fn whole(&self, sel: Selection) -> Selection {
        let t = self.text();
        sel.clamp(t.len_chars()).transform(|r| {
            let (start, end) = (t.snap(r.start()), t.snap_forward(r.end()));
            match r.anchor.cmp(&r.head) {
                std::cmp::Ordering::Equal => Range::point(end),
                std::cmp::Ordering::Less => Range::new(start, end),
                std::cmp::Ordering::Greater => Range::new(end, start),
            }
        })
    }

    /// Replaces each cursor's selection with a text; the cursor goes after it.
    fn replace_each(&mut self, texts: Vec<String>, kind: EditKind) -> bool {
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let edits: Vec<Edit> =
            ranges.iter().zip(&texts).map(|(r, t)| Edit::new(r.span(), t.clone())).collect();
        let primary = self.sel.primary_index();
        // Counted up rather than mapped: where one selection ends another may start, with a text of its own there.
        let mut delta = 0isize;
        let after = ranges
            .iter()
            .zip(&texts)
            .map(|(r, t)| {
                let n = t.chars().count();
                let end = r.start().saturating_add_signed(delta) + n;
                delta += n as isize - r.len() as isize;
                Range::point(end)
            })
            .collect();
        self.apply(edits, |_| Selection::new(after, primary), kind)
    }

    /// Types text at every cursor (with bracket closing and over-typing of closers).
    pub fn insert_text(&mut self, s: &str) -> bool {
        if s.is_empty() {
            return true;
        }
        if s == "\n" || s == "\r" || s == "\r\n" {
            return self.newline();
        }
        let mut chars = s.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if self.config.auto_close_brackets {
                if self.over_type(c) {
                    return true;
                }
                if let Some(close) = self.rules.closer_of(c) {
                    return self.type_pair(c, close);
                }
            }
            if self.rules.dedents(&c.to_string()) || c.is_alphabetic() {
                let r = self.replace_each(vec![s.to_string(); self.sel.len()], EditKind::Typing);
                self.auto_dedent();
                return r;
            }
        }
        self.replace_each(vec![s.to_string(); self.sel.len()], EditKind::Typing)
    }

    /// Typing a closer right before the same closer moves over it instead.
    fn over_type(&mut self, c: char) -> bool {
        if !self.rules.is_auto_closer(c) {
            return false;
        }
        let t = self.text();
        if !self.sel.ranges().iter().all(|r| r.is_empty() && t.char_at(r.head) == Some(c)) {
            return false;
        }
        self.sel = self.sel.transform(|r| Range::point(r.head + 1));
        self.doc.seal_undo();
        self.events.push(EditorEvent::SelectionChanged);
        true
    }

    fn type_pair(&mut self, open: char, close: char) -> bool {
        let t = self.text();
        let quote = open == close;
        // Wrap selections; for empty cursors, only pair before whitespace, a closer or the end, and for quotes
        // not right after a word character (an apostrophe).
        let ok = |r: &Range| {
            if !r.is_empty() {
                return true;
            }
            let next = t.char_at(r.head);
            let prev = r.head.checked_sub(1).and_then(|p| t.char_at(p));
            let next_ok = next
                .is_none_or(|n| n.is_whitespace() || self.rules.is_auto_closer(n) || n == ',' || n == ';');
            let prev_ok = !quote || prev.is_none_or(|p| !is_word_char(p) && p != open);
            next_ok && prev_ok
        };
        if !self.sel.ranges().iter().all(ok) {
            return self.replace_each(vec![open.to_string(); self.sel.len()], EditKind::Typing);
        }
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let mut edits = Vec::new();
        for r in &ranges {
            if r.is_empty() {
                edits.push(Edit::insert(r.head, format!("{open}{close}")));
            } else {
                edits.push(Edit::insert(r.start(), open.to_string()));
                edits.push(Edit::insert(r.end(), close.to_string()));
            }
        }
        let primary = self.sel.primary_index();
        self.apply(
            edits,
            |cs| {
                let rs = ranges
                    .iter()
                    .map(|r| {
                        if r.is_empty() {
                            Range::point(cs.map(r.head, Assoc::Before) + 1)
                        } else {
                            let s = cs.map(r.start(), Assoc::After);
                            let e = cs.map(r.end(), Assoc::Before);
                            Range::new(s, e)
                        }
                    })
                    .collect();
                Selection::new(rs, primary)
            },
            EditKind::Typing,
        )
    }

    /// After typing at the start of a line, a word like `end` or `}` moves the line back one level.
    fn auto_dedent(&mut self) {
        if !self.config.auto_indent || self.sel.len() != 1 {
            return;
        }
        let head = self.sel.primary().head;
        let t = self.text();
        let line = t.line_of(head);
        let s = t.line_string(line);
        let trimmed = s.trim_start();
        let lead = s.len() - trimmed.len();
        if lead == 0 || !self.rules.dedents(trimmed) {
            return;
        }
        // Only when the word just typed is the line's whole content so far.
        let col = head - t.line_start(line);
        let typed_len = trimmed.chars().count();
        if col != s.get(..lead).map_or(0, |x| x.chars().count()) + typed_len {
            return;
        }
        let is_exact = self.rules.dedent_words.iter().any(|w| w == trimmed);
        if !is_exact {
            return;
        }
        // The previous non-blank line's indentation, unless it opened a block.
        let mut prev = line;
        let target = loop {
            let Some(p) = prev.checked_sub(1) else { break 0 };
            prev = p;
            if let Some(i) = folds::indent_of(t, p, self.config.tab_width) {
                let prev_text = t.line_string(p);
                break if self.rules.indents_after(prev_text.trim_start()) {
                    i
                } else {
                    i.saturating_sub(self.config.tab_width)
                };
            }
        };
        let current = folds::indent_of(t, line, self.config.tab_width).unwrap_or(0);
        if target >= current {
            return;
        }
        let start = t.line_start(line);
        let lead_chars = s.get(..lead).map_or(0, |x| x.chars().count());
        let indent = self.indent_string(target);
        let new_len = indent.chars().count();
        self.apply(
            vec![Edit::new(start..start + lead_chars, indent)],
            |_| Selection::point(start + new_len + typed_len),
            EditKind::Typing,
        );
    }

    fn indent_string(&self, cells: usize) -> String {
        if self.config.insert_spaces {
            " ".repeat(cells)
        } else {
            let tab = self.config.tab_width.max(1);
            format!("{}{}", "\t".repeat(cells / tab), " ".repeat(cells % tab))
        }
    }

    /// Enter: a line break in the document's style, keeping the indentation and adding a level after an opener.
    pub fn newline(&mut self) -> bool {
        let nl = self.doc.line_ending().as_str().to_string();
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let t = self.text();
        let mut edits = Vec::new();
        let mut offsets = Vec::new();
        for r in &ranges {
            let line = t.line_of(r.start());
            let line_start = t.line_start(line);
            let before: String = t.slice_string(line_start..r.start());
            let lead: String = before.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let mut text = nl.clone();
            let mut cursor;
            if self.config.auto_indent {
                text.push_str(&lead);
                let opens = self.rules.indents_after(before.trim_start());
                if opens {
                    text.push_str(&self.config.indent_unit());
                }
                cursor = text.chars().count();
                // Between a bracket pair: the closer goes on its own line.
                let prev = r.start().checked_sub(1).and_then(|p| t.char_at(p));
                let next = t.char_at(r.end());
                if opens && prev.zip(next).is_some_and(|(p, n)| self.rules.partner(p) == Some((n, true))) {
                    text.push_str(&nl);
                    text.push_str(&lead);
                }
            } else {
                cursor = text.chars().count();
            }
            if cursor > text.chars().count() {
                cursor = text.chars().count();
            }
            offsets.push(cursor);
            edits.push(Edit::new(r.span(), text));
        }
        let primary = self.sel.primary_index();
        self.apply(
            edits,
            |cs| {
                let rs = ranges
                    .iter()
                    .zip(&offsets)
                    .map(|(r, &o)| Range::point(cs.map(r.start(), Assoc::Before) + o))
                    .collect();
                Selection::new(rs, primary)
            },
            EditKind::Other,
        )
    }

    /// Backspace: the selection, else the grapheme before (a whole indentation step in leading spaces, both
    /// halves of an empty bracket pair).
    pub fn backspace(&mut self) -> bool {
        let t = self.text();
        let tab = self.config.tab_width.max(1);
        let ranges: Vec<Span<usize>> = self
            .sel
            .ranges()
            .iter()
            .map(|r| {
                if !r.is_empty() {
                    return r.span();
                }
                let p = r.head;
                if p == 0 {
                    return p..p;
                }
                let lc = t.to_line_col(p);
                let before = t.slice_string(t.line_start(lc.line)..p);
                if self.config.insert_spaces && !before.is_empty() && before.chars().all(|c| c == ' ') {
                    let n = before.chars().count();
                    let back = match n % tab {
                        0 => tab,
                        m => m,
                    };
                    return p - back.min(n)..p;
                }
                let prev = t.char_at(p - 1);
                let next = t.char_at(p);
                if self.config.auto_close_brackets
                    && let (Some(a), Some(b)) = (prev, next)
                    && self.rules.closer_of(a) == Some(b)
                {
                    return p - 1..p + 1;
                }
                t.prev_grapheme(p)..p
            })
            .collect();
        self.delete_spans(ranges, EditKind::Deleting)
    }

    /// Delete: the selection, else the grapheme after.
    pub fn delete_forward(&mut self) -> bool {
        let t = self.text();
        let spans = self
            .sel
            .ranges()
            .iter()
            .map(|r| if r.is_empty() { r.head..t.next_grapheme(r.head) } else { r.span() })
            .collect();
        self.delete_spans(spans, EditKind::Deleting)
    }

    pub fn delete_word_back(&mut self) -> bool {
        let t = self.text();
        let spans = self
            .sel
            .ranges()
            .iter()
            .map(|r| if r.is_empty() { t.prev_word(r.head)..r.head } else { r.span() })
            .collect();
        self.delete_spans(spans, EditKind::Deleting)
    }

    pub fn delete_word_forward(&mut self) -> bool {
        let t = self.text();
        let spans = self
            .sel
            .ranges()
            .iter()
            .map(|r| if r.is_empty() { r.head..t.next_word(r.head) } else { r.span() })
            .collect();
        self.delete_spans(spans, EditKind::Deleting)
    }

    fn delete_spans(&mut self, spans: Vec<Span<usize>>, kind: EditKind) -> bool {
        if spans.iter().all(|s| s.is_empty()) {
            return true;
        }
        let primary = self.sel.primary_index();
        let edits: Vec<Edit> = spans.iter().map(|s| Edit::delete(s.clone())).collect();
        self.apply(
            edits,
            |cs| {
                Selection::new(
                    spans.iter().map(|s| Range::point(cs.map(s.start, Assoc::Before))).collect(),
                    primary,
                )
            },
            kind,
        )
    }

    // ---- clipboard ----

    /// The selected text, cursors joined by line breaks. With nothing selected, the cursors' whole lines.
    pub fn copy(&self) -> Option<String> {
        let t = self.text();
        let nl = self.doc.line_ending().as_str();
        if self.sel.is_empty() {
            let mut lines: Vec<usize> = self.sel.ranges().iter().map(|r| t.line_of(r.head)).collect();
            lines.dedup();
            let mut out = String::new();
            for l in lines {
                out.push_str(&t.line_string(l));
                out.push_str(nl);
            }
            return Some(out);
        }
        let parts: Vec<String> = self.sel.ranges().iter().map(|r| t.slice_string(r.span())).collect();
        Some(parts.join(nl))
    }

    /// Copies and deletes. With nothing selected, cuts the cursors' whole lines.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.copy()?;
        if self.is_read_only() {
            self.events.push(EditorEvent::ReadOnlyRefused);
            return Some(text);
        }
        if self.sel.is_empty() {
            self.delete_lines();
        } else {
            let spans = self.sel.ranges().iter().map(Range::span).collect();
            self.delete_spans(spans, EditKind::Other);
        }
        Some(text)
    }

    /// Pastes. With as many lines as cursors, each cursor gets one line.
    pub fn paste(&mut self, s: &str) -> bool {
        let n = self.sel.len();
        let normalized = s.replace("\r\n", "\n").replace('\r', "\n");
        let nl = self.doc.line_ending().as_str();
        let lines: Vec<&str> = normalized.strip_suffix('\n').unwrap_or(&normalized).split('\n').collect();
        let texts: Vec<String> = if n > 1 && lines.len() == n {
            lines.iter().map(|l| l.to_string()).collect()
        } else {
            vec![normalized.replace('\n', nl); n]
        };
        self.doc.seal_undo();
        self.replace_each(texts, EditKind::Other)
    }

    // ---- movement and selection ----

    fn head_after(&self, r: &Range, m: Movement) -> (usize, Option<usize>) {
        let t = self.text();
        let tab = self.config.tab_width;
        let len = t.len_chars();
        match m {
            Movement::Left => (t.prev_grapheme(r.head), None),
            Movement::Right => (t.next_grapheme(r.head), None),
            Movement::WordLeft => (t.prev_word(r.head), None),
            Movement::WordRight => (t.next_word(r.head), None),
            Movement::LineStart => {
                let line = t.line_of(r.head);
                let start = t.line_start(line);
                let first = start + t.line(line).chars().take_while(|c| *c == ' ' || *c == '\t').count();
                (if r.head == first { start } else { first }, None)
            }
            Movement::LineEnd => (t.line_end(t.line_of(r.head)), None),
            Movement::DocStart => (0, None),
            Movement::DocEnd => (len, None),
            Movement::Bracket => (self.matching_bracket(r.head).unwrap_or(r.head), None),
            Movement::Up | Movement::Down | Movement::PageUp | Movement::PageDown => {
                let line = t.line_of(r.head);
                let goal = r.goal.unwrap_or_else(|| view::col_of(t, r.head, tab));
                let steps =
                    if matches!(m, Movement::PageUp | Movement::PageDown) { self.page_rows } else { 1 };
                let up = matches!(m, Movement::Up | Movement::PageUp);
                let mut target = line;
                for _ in 0..steps {
                    target = if up {
                        match self.folds.prev_visible(target) {
                            Some(l) => l,
                            None => {
                                if steps == 1 {
                                    return (0, Some(goal));
                                }
                                0
                            }
                        }
                    } else {
                        let n = self.folds.next_visible(target);
                        if n >= t.len_lines() {
                            if steps == 1 {
                                return (len, Some(goal));
                            }
                            break;
                        }
                        n
                    };
                }
                (view::pos_at_col(t, target, goal, tab), Some(goal))
            }
        }
    }

    /// Moves every cursor; `extend` keeps the anchors (Shift). Without `extend`, Left/Right first collapse a
    /// selection to its edge.
    pub fn move_cursors(&mut self, m: Movement, extend: bool) {
        let ranges: Vec<Range> = self
            .sel
            .ranges()
            .iter()
            .map(|r| {
                if !extend && !r.is_empty() && matches!(m, Movement::Left | Movement::Right) {
                    return Range::point(if m == Movement::Left { r.start() } else { r.end() });
                }
                let (head, goal) = self.head_after(r, m);
                let anchor = if extend { r.anchor } else { head };
                Range { anchor, head, goal }
            })
            .collect();
        let primary = self.sel.primary_index();
        self.sel = Selection::new(ranges, primary);
        self.reveal_cursors();
        self.doc.seal_undo();
        self.events.push(EditorEvent::SelectionChanged);
    }

    fn reveal_cursors(&mut self) {
        if self.folds.is_empty() {
            return;
        }
        let lines: Vec<usize> = self.sel.ranges().iter().map(|r| self.text().line_of(r.head)).collect();
        for l in lines {
            self.folds.reveal(l);
        }
    }

    pub fn select_all(&mut self) {
        let len = self.text().len_chars();
        self.set_selection(Selection::single(Range::new(0, len)));
    }

    /// Extends each cursor to whole lines (repeating takes the next line too).
    pub fn select_line(&mut self) {
        let t = self.text();
        let sel = self.sel.transform(|r| {
            let first = t.line_of(r.start());
            let mut last = t.line_of(r.end());
            if !r.is_empty() && r.end() == t.line_start(last) && last > first {
                last -= 1;
            }
            let start = t.line_start(first);
            let full = r.start() == start && r.end() == t.line_start(last + 1);
            let end = if full { t.line_start(last + 2) } else { t.line_start(last + 1) };
            Range::new(start, end)
        });
        self.set_selection(sel);
    }

    /// Selects the word at each cursor.
    pub fn select_word(&mut self) {
        let t = self.text();
        let sel = self.sel.transform(|r| {
            let w = t.word_at(r.head);
            if w.is_empty() { r } else { Range::new(w.start, w.end) }
        });
        self.set_selection(sel);
    }

    /// Places the cursor (a click), or extends the primary selection to it (Shift+click).
    pub fn click(&mut self, pos: usize, extend: bool, add_cursor: bool) {
        let pos = self.text().snap(pos);
        if add_cursor {
            let mut sel = self.sel.clone();
            sel.push(Range::point(pos));
            self.set_selection(sel);
        } else if extend {
            let a = self.sel.primary().anchor;
            self.set_selection(Selection::single(Range::new(a, pos)));
        } else {
            self.set_selection(Selection::point(pos));
        }
    }

    /// Dragging from `anchor`: by chars, words (after a double-click) or lines (after a triple-click).
    pub fn drag(&mut self, anchor: usize, pos: usize, unit: DragUnit) {
        let t = self.text();
        let pos = t.snap(pos);
        let r = match unit {
            DragUnit::Char => Range::new(anchor, pos),
            DragUnit::Word => {
                let a = t.word_at(anchor);
                let p = t.word_at(pos);
                if pos >= anchor {
                    Range::new(a.start, p.end.max(pos))
                } else {
                    Range::new(a.end, p.start.min(pos))
                }
            }
            DragUnit::Line => {
                let (la, lp) = (t.line_of(anchor), t.line_of(pos));
                if lp >= la {
                    Range::new(t.line_start(la), t.line_start(lp + 1))
                } else {
                    Range::new(t.line_start(la + 1), t.line_start(lp))
                }
            }
        };
        self.set_selection(Selection::single(r));
    }

    /// A rectangular (column) selection between two positions: one cursor per line, between their screen
    /// columns.
    pub fn block_select(&mut self, anchor: usize, head: usize) {
        let t = self.text();
        let tab = self.config.tab_width;
        let (la, lh) = (t.line_of(anchor), t.line_of(head));
        let (ca, ch) = (t.display_col(anchor, tab), t.display_col(head, tab));
        let lines: Vec<usize> = if la <= lh { (la..=lh).collect() } else { (lh..=la).rev().collect() };
        let ranges: Vec<Range> = lines
            .iter()
            .map(|&l| Range::new(t.pos_at_display_col(l, ca, tab), t.pos_at_display_col(l, ch, tab)))
            .collect();
        let primary = ranges.len().saturating_sub(1);
        self.set_selection(Selection::new(ranges, primary));
    }

    /// Adds a cursor on the line above or below the primary one, at the same screen column.
    pub fn add_cursor_vertical(&mut self, down: bool) {
        let t = self.text();
        let tab = self.config.tab_width;
        let p = self.sel.primary();
        let line = t.line_of(p.head);
        let target = if down {
            if line + 1 >= t.len_lines() {
                return;
            }
            line + 1
        } else {
            match line.checked_sub(1) {
                Some(l) => l,
                None => return,
            }
        };
        let goal = p.goal.unwrap_or_else(|| view::col_of(t, p.head, tab));
        let pos = t.snap(view::pos_at_col(t, target, goal, tab));
        let mut sel = self.sel.clone();
        sel.push(Range { anchor: pos, head: pos, goal: Some(goal) });
        self.set_selection(sel);
    }

    /// Drops every cursor but the primary (Escape).
    pub fn single_cursor(&mut self) {
        if self.sel.len() > 1 {
            self.set_selection(self.sel.only_primary());
        } else if !self.sel.primary().is_empty() {
            self.set_selection(Selection::point(self.sel.primary().head));
        }
    }

    /// Selects the word at the cursor, or adds the next occurrence of the selected text (Ctrl+D).
    pub fn select_next_occurrence(&mut self) {
        let p = self.sel.primary();
        if p.is_empty() {
            self.select_word();
            return;
        }
        let t = self.text();
        let needle = Needle::new(t.slice(p.span()).chars().collect());
        let taken: Vec<Range> = self.sel.ranges().to_vec();
        // On from the last one selected, then from the top, past those selected already.
        let last_end = taken.iter().map(Range::end).max().unwrap_or(0);
        for (mut from, until) in [(last_end, t.len_chars()), (0, last_end)] {
            while let Some(start) = find_literal(t, &needle, from).filter(|s| *s < until) {
                let r = Range::new(start, start + needle.len());
                let next = taken.partition_point(|x| x.end() <= start);
                if taken.get(next).is_none_or(|x| x.start() >= r.end()) {
                    let mut sel = self.sel.clone();
                    sel.push(r);
                    self.set_selection(sel);
                    return;
                }
                from = taken.get(next).map_or(r.end(), Range::end);
            }
        }
    }

    /// Selects every occurrence of the selected text (or the word at the cursor). At most `limit` cursors.
    pub fn select_all_occurrences(&mut self, limit: usize) {
        if self.sel.primary().is_empty() {
            self.select_word();
        }
        let p = self.sel.primary();
        if p.is_empty() {
            return;
        }
        let t = self.text();
        let needle = Needle::new(t.slice(p.span()).chars().collect());
        let n = needle.len();
        let mut ranges = Vec::new();
        let mut from = 0;
        let mut primary = 0;
        while let Some(s) = find_literal(t, &needle, from) {
            if s == p.start() {
                primary = ranges.len();
            }
            ranges.push(Range::new(s, s + n));
            if ranges.len() >= limit {
                break;
            }
            from = s + n.max(1);
        }
        if !ranges.is_empty() {
            self.set_selection(Selection::new(ranges, primary));
        }
    }

    /// Moves to a line and column (both from 1, as people count them).
    pub fn go_to(&mut self, line: usize, column: usize) {
        let pos = self.text().from_line_col(LineCol::new(line.saturating_sub(1), column.saturating_sub(1)));
        let pos = self.text().snap(pos);
        self.set_selection(Selection::point(pos));
    }

    /// The bracket matching the one at `pos` or just before it.
    pub fn matching_bracket(&self, pos: usize) -> Option<usize> {
        let t = self.text();
        let at = |p: usize| t.char_at(p).and_then(|c| self.rules.partner(c).map(|x| (p, c, x)));
        let (p, c, (other, opens)) = at(pos).or_else(|| pos.checked_sub(1).and_then(at))?;
        let mut depth = 0usize;
        if opens {
            for (i, ch) in t.rope().chars_at(p).enumerate().take(BRACKET_SCAN) {
                if ch == c {
                    depth += 1;
                } else if ch == other {
                    depth -= 1;
                    if depth == 0 {
                        return Some(p + i);
                    }
                }
            }
        } else {
            let mut chars = t.rope().chars_at(p + 1);
            let mut i = p + 1;
            for _ in 0..BRACKET_SCAN {
                let ch = chars.prev()?;
                i -= 1;
                if ch == c {
                    depth += 1;
                } else if ch == other {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
        }
        None
    }

    /// The bracket pair to highlight for the primary cursor.
    pub fn bracket_pair(&self) -> Option<(usize, usize)> {
        if !self.config.match_brackets {
            return None;
        }
        let head = self.sel.primary().head;
        let t = self.text();
        let here = t.char_at(head).filter(|c| self.rules.partner(*c).is_some()).map(|_| head);
        let before =
            head.checked_sub(1).filter(|&p| t.char_at(p).is_some_and(|c| self.rules.partner(c).is_some()));
        let p = here.or(before)?;
        let m = self.matching_bracket(p)?;
        Some((p.min(m), p.max(m)))
    }

    // ---- lines ----

    /// The line blocks the cursors are on: sorted, merged ranges of whole lines.
    fn line_blocks(&self) -> Vec<(usize, usize)> {
        let t = self.text();
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        for r in self.sel.ranges() {
            let first = t.line_of(r.start());
            let mut last = t.line_of(r.end());
            if !r.is_empty() && last > first && r.end() == t.line_start(last) {
                last -= 1;
            }
            match blocks.last_mut() {
                Some(b) if first <= b.1 + 1 => b.1 = b.1.max(last),
                _ => blocks.push((first, last)),
            }
        }
        blocks
    }

    /// The text of whole lines `first..=last` with their breaks, and whether the last one had a break.
    fn lines_text(&self, first: usize, last: usize) -> (Span<usize>, String, bool) {
        let t = self.text();
        let start = t.line_start(first);
        let end = t.line_start(last + 1);
        let s = t.slice_string(start..end);
        let has_break = t.line_break(last).is_some();
        (start..end, s, has_break)
    }

    /// Duplicates the cursors' lines below them; the cursors move onto the copies.
    pub fn duplicate_lines(&mut self) -> bool {
        let nl = self.doc.line_ending().as_str().to_string();
        let blocks = self.line_blocks();
        let mut edits = Vec::new();
        for &(first, last) in &blocks {
            let (span, s, has_break) = self.lines_text(first, last);
            edits.push(Edit::insert(span.end, if has_break { s } else { format!("{nl}{s}") }));
        }
        let before = self.text().clone();
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let primary = self.sel.primary_index();
        let current = self.sel.clone();
        if !self.apply(edits, |cs| current.map(cs), EditKind::Other) {
            return false;
        }
        // Each line moves down by the copies made above it, plus its own block's copy.
        let moved = |p: usize| {
            let lc = before.to_line_col(p);
            let mut add = 0;
            for &(f, l) in &blocks {
                if lc.line < f {
                    break;
                }
                add += l - f + 1;
            }
            LineCol::new(lc.line + add, lc.col)
        };
        let t = self.text();
        let rs = ranges
            .iter()
            .map(|r| Range::new(t.from_line_col(moved(r.anchor)), t.from_line_col(moved(r.head))));
        self.put_cursors(Selection::new(rs.collect(), primary));
        true
    }

    /// Where the cursors end up after the change just made, now and when it is made again.
    fn put_cursors(&mut self, sel: Selection) {
        self.sel = self.whole(sel);
        self.doc.set_undo_after(self.sel.clone());
    }

    /// Deletes the cursors' whole lines.
    pub fn delete_lines(&mut self) -> bool {
        let t = self.text();
        let mut edits = Vec::new();
        let mut targets = Vec::new();
        for (first, last) in self.line_blocks() {
            let mut start = t.line_start(first);
            let end = t.line_start(last + 1);
            // The last line has no break after it: take the one before.
            if t.line_break(last).is_none() && first > 0 {
                start = t.line_end(first - 1);
            }
            edits.push(Edit::delete(start..end));
            targets.push(start);
        }
        let primary = self.sel.primary_index();
        let goals: Vec<usize> =
            self.sel.ranges().iter().map(|r| view::col_of(t, r.head, self.config.tab_width)).collect();
        let before = self.doc.version();
        let done = self.apply(
            edits,
            |cs| {
                Selection::new(
                    targets.iter().map(|&s| Range::point(cs.map(s, Assoc::Before))).collect(),
                    primary,
                )
            },
            EditKind::Other,
        );
        if !done || self.doc.version() == before {
            return done;
        }
        // Keep the column on the line that took the deleted lines' place.
        let tab = self.config.tab_width;
        let t = self.text().clone();
        let goal = goals.get(primary).copied().unwrap_or(0);
        let moved = self.sel.transform(|r| {
            let line = t.line_of(r.head);
            let line = if t.line_start(line) != r.head && line + 1 < t.len_lines() { line + 1 } else { line };
            Range::point(view::pos_at_col(&t, line, goal, tab))
        });
        self.put_cursors(moved);
        true
    }

    /// Moves the cursors' lines up or down by one, past the neighbouring line.
    pub fn move_lines(&mut self, down: bool) -> bool {
        let t = self.text().clone();
        let blocks = self.line_blocks();
        let n_lines = t.len_lines();
        if down && blocks.last().is_some_and(|b| b.1 + 1 >= n_lines) {
            return false;
        }
        if !down && blocks.first().is_some_and(|b| b.0 == 0) {
            return false;
        }
        let nl = self.doc.line_ending().as_str().to_string();
        let mut edits = Vec::new();
        for &(first, last) in &blocks {
            let (lo, hi) = if down { (first, last + 1) } else { (first - 1, last) };
            let start = t.line_start(lo);
            let end = t.line_end(hi);
            let block: Vec<String> = (lo..=hi).map(|l| t.line_string(l)).collect();
            let mut rotated = block.clone();
            if down {
                rotated.rotate_right(1);
            } else {
                rotated.rotate_left(1);
            }
            // Keep each line's own break between them: use the document's for the rebuilt block.
            edits.push(Edit::new(start..end, rotated.join(&nl)));
        }
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let primary = self.sel.primary_index();
        let ok = self.apply(edits, |_| Selection::new(ranges.clone(), primary), EditKind::Other);
        if ok {
            let t2 = self.text().clone();
            let moved = Selection::new(
                ranges
                    .iter()
                    .map(|r| {
                        let mv = |p: usize| {
                            let lc = t.to_line_col(p);
                            let line = if down { lc.line + 1 } else { lc.line.saturating_sub(1) };
                            // A selection that ended where the next line starts, and has none after it now.
                            if line >= t2.len_lines() {
                                return t2.len_chars();
                            }
                            t2.from_line_col(LineCol::new(line, lc.col))
                        };
                        Range::new(mv(r.anchor), mv(r.head))
                    })
                    .collect(),
                primary,
            );
            self.put_cursors(moved);
        }
        ok
    }

    /// Tab: indents selected lines, or inserts indentation at each cursor.
    pub fn indent(&mut self) -> bool {
        let t = self.text();
        let multi_line = self.sel.ranges().iter().any(|r| t.line_of(r.start()) != t.line_of(r.end()));
        if !multi_line {
            let tab = self.config.tab_width.max(1);
            let texts = self
                .sel
                .ranges()
                .iter()
                .map(|r| {
                    if self.config.insert_spaces {
                        " ".repeat(tab - t.display_col(r.start(), tab) % tab)
                    } else {
                        "\t".to_string()
                    }
                })
                .collect();
            return self.replace_each(texts, EditKind::Typing);
        }
        let unit = self.config.indent_unit();
        let mut edits = Vec::new();
        for (first, last) in self.line_blocks() {
            for l in first..=last {
                if t.line_len(l) > 0 {
                    edits.push(Edit::insert(t.line_start(l), unit.clone()));
                }
            }
        }
        self.shift_lines(edits)
    }

    /// Shift+Tab: removes one level of indentation from the cursors' lines.
    pub fn outdent(&mut self) -> bool {
        let t = self.text();
        let tab = self.config.tab_width.max(1);
        let mut edits = Vec::new();
        for (first, last) in self.line_blocks() {
            for l in first..=last {
                let start = t.line_start(l);
                let mut n = 0;
                let mut cells = 0;
                for c in t.line(l).chars() {
                    if cells >= tab {
                        break;
                    }
                    match c {
                        ' ' => cells += 1,
                        '\t' => cells = tab,
                        _ => break,
                    }
                    n += 1;
                }
                if n > 0 {
                    edits.push(Edit::delete(start..start + n));
                }
            }
        }
        self.shift_lines(edits)
    }

    /// Applies edits at line starts, keeping selections over the same text.
    fn shift_lines(&mut self, edits: Vec<Edit>) -> bool {
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let primary = self.sel.primary_index();
        self.apply(
            edits,
            |cs| {
                let rs = ranges
                    .iter()
                    .map(|r| {
                        let a =
                            cs.map(r.anchor, if r.anchor <= r.head { Assoc::Before } else { Assoc::After });
                        let h = cs.map(r.head, if r.head < r.anchor { Assoc::Before } else { Assoc::After });
                        Range::new(a, h)
                    })
                    .collect();
                Selection::new(rs, primary)
            },
            EditKind::Other,
        )
    }

    /// Rewrites every line's leading indentation as spaces or as tabs (as far as tab stops allow).
    pub fn convert_indentation(&mut self, to_spaces: bool) -> bool {
        let t = self.text();
        let tab = self.config.tab_width.max(1);
        let mut edits = Vec::new();
        for l in 0..t.len_lines() {
            let line = t.line(l);
            let lead: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            if lead.is_empty() {
                continue;
            }
            let mut cells = 0;
            for c in lead.chars() {
                cells += if c == '\t' { crate::text::tab_width(cells, tab) } else { 1 };
            }
            let new = if to_spaces {
                " ".repeat(cells)
            } else {
                format!("{}{}", "\t".repeat(cells / tab), " ".repeat(cells % tab))
            };
            if new != lead {
                let s = t.line_start(l);
                edits.push(Edit::new(s..s + lead.chars().count(), new));
            }
        }
        self.config.insert_spaces = to_spaces;
        self.shift_lines(edits)
    }

    /// Removes spaces and tabs at the ends of lines.
    pub fn trim_trailing_whitespace(&mut self) -> bool {
        let t = self.text();
        let mut edits = Vec::new();
        for l in 0..t.len_lines() {
            let s = t.line_string(l);
            let trimmed = s.trim_end_matches([' ', '\t']);
            if trimmed.len() != s.len() {
                let start = t.line_start(l) + trimmed.chars().count();
                edits.push(Edit::delete(start..t.line_end(l)));
            }
        }
        self.shift_lines(edits)
    }

    /// Comments the cursors' lines out, or back in if all of them are commented.
    pub fn toggle_comment(&mut self) -> bool {
        let t = self.text();
        let Some(prefix) = self.rules.line_comment.clone() else {
            return self.toggle_block_comment();
        };
        let blocks = self.line_blocks();
        let all_commented = blocks.iter().all(|&(f, l)| {
            (f..=l).all(|x| {
                let s = t.line_string(x);
                s.trim().is_empty() || s.trim_start().starts_with(prefix.as_str())
            })
        });
        self.set_line_comments(!all_commented)
    }

    /// Comments the cursors' lines out (`comment` true) or back in.
    pub fn set_line_comments(&mut self, comment: bool) -> bool {
        let t = self.text();
        let Some(prefix) = self.rules.line_comment.clone() else {
            return if comment { self.toggle_block_comment() } else { false };
        };
        let mut edits = Vec::new();
        for (first, last) in self.line_blocks() {
            let min_indent = (first..=last)
                .filter_map(|l| {
                    let s = t.line_string(l);
                    (!s.trim().is_empty()).then(|| s.chars().take_while(|c| *c == ' ' || *c == '\t').count())
                })
                .min()
                .unwrap_or(0);
            for l in first..=last {
                let s = t.line_string(l);
                if s.trim().is_empty() {
                    continue;
                }
                let start = t.line_start(l);
                if comment {
                    edits.push(Edit::insert(start + min_indent, format!("{prefix} ")));
                } else if let Some(i) = s.find(prefix.as_str())
                    && s.get(..i).is_some_and(|b| b.trim().is_empty())
                {
                    let at = start + s.get(..i).map_or(0, |b| b.chars().count());
                    let mut n = prefix.chars().count();
                    if s.get(i + prefix.len()..).is_some_and(|r| r.starts_with(' ')) {
                        n += 1;
                    }
                    edits.push(Edit::delete(at..at + n));
                }
            }
        }
        self.shift_lines(edits)
    }

    /// Wraps each selection in the language's block comment, or unwraps it.
    pub fn toggle_block_comment(&mut self) -> bool {
        let Some((open, close)) = self.rules.block_comment.clone() else { return false };
        let t = self.text();
        let mut edits = Vec::new();
        for r in self.sel.ranges() {
            let s = t.slice_string(r.span());
            let (o, c) = (open.chars().count(), close.chars().count());
            if s.starts_with(open.as_str()) && s.ends_with(close.as_str()) && s.chars().count() >= o + c {
                edits.push(Edit::delete(r.start()..r.start() + o));
                edits.push(Edit::delete(r.end() - c..r.end()));
            } else {
                edits.push(Edit::insert(r.start(), open.clone()));
                edits.push(Edit::insert(r.end(), close.clone()));
            }
        }
        self.shift_lines(edits)
    }

    // ---- undo ----

    pub fn undo(&mut self) -> bool {
        self.undo_redo(true)
    }

    pub fn redo(&mut self) -> bool {
        self.undo_redo(false)
    }

    fn undo_redo(&mut self, undo: bool) -> bool {
        if self.is_read_only() {
            self.events.push(EditorEvent::ReadOnlyRefused);
            return false;
        }
        let r = if undo { self.doc.undo() } else { self.doc.redo() };
        let Some((sel, lines)) = r else { return false };
        for l in &lines {
            self.folds.edited(*l);
        }
        self.line_edits.extend(lines);
        self.sel = self.whole(sel);
        self.reveal_cursors();
        self.events.push(EditorEvent::TextChanged(self.doc.version()));
        self.events.push(EditorEvent::SelectionChanged);
        self.check_dirty();
        true
    }

    /// Applies a set of replacements (a replace-all plan, a formatter's edits, a diff hunk) as one undo entry.
    pub fn apply_edits(&mut self, edits: Vec<(Span<usize>, String)>) -> bool {
        let edits: Vec<Edit> = edits.into_iter().map(|(r, s)| Edit::new(r, s)).collect();
        let ranges: Vec<Range> = self.sel.ranges().to_vec();
        let primary = self.sel.primary_index();
        self.doc.seal_undo();
        self.apply(
            edits,
            |cs| Selection::new(ranges.iter().map(|r| r.map(cs)).collect(), primary),
            EditKind::Other,
        )
    }

    /// What new line breaks are from now on, with every existing one rewritten (one undoable edit).
    pub fn set_line_ending(&mut self, ending: crate::encoding::LineEnding) -> bool {
        match self.doc.set_line_ending(ending, true, self.sel.clone()) {
            Ok(lines) if lines.is_empty() => true,
            Ok(lines) => {
                let at = self.sel.ranges().iter().map(|r| r.head).next().unwrap_or(0);
                self.line_edits.extend(lines);
                self.sel = self.whole(Selection::point(at));
                self.events.push(EditorEvent::TextChanged(self.doc.version()));
                self.events.push(EditorEvent::SelectionChanged);
                self.check_dirty();
                true
            }
            Err(_) => {
                self.events.push(EditorEvent::ReadOnlyRefused);
                false
            }
        }
    }

    // ---- folding ----

    pub fn toggle_fold(&mut self, line: usize) -> bool {
        // One that is folded can always be opened.
        if !self.folds.is_folded(line) && !self.may_fold() {
            return false;
        }
        let tab = self.config.tab_width;
        let changed = self.folds.toggle(self.doc.text(), line, tab);
        if changed {
            self.move_out_of_folds();
        }
        changed
    }

    pub fn fold_all(&mut self) {
        if !self.may_fold() {
            return;
        }
        let tab = self.config.tab_width;
        self.folds.fold_all(self.doc.text(), tab);
        self.move_out_of_folds();
    }

    pub fn unfold_all(&mut self) {
        self.folds.unfold_all();
    }

    fn may_fold(&self) -> bool {
        self.config.folding && self.full_features()
    }

    /// Whether a line can fold.
    pub fn can_fold(&self, line: usize) -> bool {
        self.may_fold() && folds::fold_end(self.text(), line, self.config.tab_width).is_some()
    }

    fn move_out_of_folds(&mut self) {
        let t = self.doc.text();
        let folds = &self.folds;
        self.sel = self.sel.transform(|r| {
            let line = t.line_of(r.head);
            if folds.is_hidden(line) { Range::point(t.line_end(folds.shown_at(line))) } else { r }
        });
    }

    /// Guesses tab width and spaces-or-tabs from the first lines that are indented.
    pub fn detect_indentation(&mut self) {
        let t = self.doc.text();
        let (mut tabs, mut spaces) = (0, 0);
        let mut widths = [0usize; 9];
        let mut prev = 0usize;
        for l in 0..t.len_lines().min(2000) {
            let s = t.line(l);
            let mut chars = s.chars();
            match chars.next() {
                Some('\t') => tabs += 1,
                Some(' ') => {
                    spaces += 1;
                    let n = 1 + chars.take_while(|c| *c == ' ').count();
                    let d = n.abs_diff(prev);
                    if (2..=8).contains(&d)
                        && let Some(w) = widths.get_mut(d)
                    {
                        *w += 1;
                    }
                    prev = n;
                    continue;
                }
                _ => {}
            }
            prev = 0;
        }
        if tabs + spaces < 3 {
            return;
        }
        self.config.insert_spaces = spaces >= tabs;
        if self.config.insert_spaces
            && let Some((w, _)) =
                widths.iter().enumerate().filter(|(_, n)| **n > 0).max_by_key(|(w, n)| (**n, usize::MAX - w))
        {
            self.config.tab_width = w;
        }
    }

    // ---- status ----

    /// What the status bar shows for the primary cursor.
    pub fn status(&self) -> Status {
        let t = self.text();
        let p = self.sel.primary();
        let lc = t.to_line_col(p.head);
        let line_text = t.line(lc.line);
        // A very long line is counted in chars, as it is drawn (view.rs): counting characters takes the whole line.
        let col_graphemes = if lc.col > view::LONG_LINE {
            lc.col
        } else {
            crate::text::graphemes(line_text.slice(..lc.col.min(line_text.len_chars()))).count()
        };
        Status {
            line: lc.line + 1,
            column: col_graphemes + 1,
            selected_chars: self.sel.ranges().iter().map(Range::len).sum(),
            selected_lines: self
                .sel
                .ranges()
                .iter()
                .filter(|r| !r.is_empty())
                .map(|r| t.line_of(r.end()) - t.line_of(r.start()) + 1)
                .sum(),
            cursors: self.sel.len(),
            lines: t.len_lines(),
        }
    }
}

/// What a drag selects by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragUnit {
    Char,
    Word,
    Line,
}

/// The primary cursor's place, for the status bar. Line and column count from 1; the column counts graphemes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Status {
    pub line: usize,
    pub column: usize,
    pub selected_chars: usize,
    pub selected_lines: usize,
    pub cursors: usize,
    pub lines: usize,
}

/// The first occurrence at or after `from`, of whole characters: an `e` isn't found in an `é` written as a letter
/// and an accent.
fn find_literal(t: &Text, needle: &Needle<char>, from: usize) -> Option<usize> {
    let from = from.min(t.len_chars());
    let mut n = 0;
    for (i, c) in t.rope().chars_at(from).enumerate() {
        n = needle.step(n, &c);
        if n > 0 && n == needle.len() {
            let end = from + i + 1;
            if t.is_grapheme_boundary(end - n) && t.is_grapheme_boundary(end) {
                return Some(end - n);
            }
            n = needle.overlap();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed(s: &str) -> Editor {
        let c = EditorConfig { detect_indentation: false, ..EditorConfig::default() };
        let mut d = Document::from_text("t", s);
        d.set_line_ending(crate::encoding::LineEnding::Lf, false, Selection::point(0)).expect("writable");
        Editor::new(d, c)
    }

    #[test]
    fn neighbouring_selections_each_keep_their_cursor() {
        let mut e = ed("ab");
        e.set_selection(Selection::new(vec![Range::new(0, 1), Range::new(1, 2)], 0));
        e.insert_text("x");
        e.insert_text("y");
        assert_eq!(e.text().to_string(), "xyxy");
    }

    #[test]
    fn empty_rows_are_pasted_too() {
        let mut e = ed("a\n");
        e.set_selection(Selection::new(vec![Range::point(0), Range::point(2)], 0));
        let copied = e.copy().expect("lines");
        assert_eq!(copied, "a\n\n");
        e.paste(&copied);
        assert_eq!(e.text().to_string(), "aa\n");
    }

    #[test]
    fn next_occurrence_goes_on_past_those_selected() {
        let mut e = ed("foo foo foo foo");
        e.set_selection(Selection::single(Range::new(8, 11)));
        for _ in 0..5 {
            e.select_next_occurrence();
        }
        let starts: Vec<usize> = e.selection().ranges().iter().map(Range::start).collect();
        assert_eq!(starts, [0, 4, 8, 12]);
    }

    #[test]
    fn nearly_matching_text_is_searched_in_one_pass() {
        let mut s = "a".repeat(200_000);
        s.push_str("xb");
        s.push_str(&"a".repeat(50_000));
        s.push('b');
        let t = Text::from(s.as_str());
        let l = Needle::new(std::iter::repeat_n('a', 50_000).chain(['b']).collect());
        assert_eq!(find_literal(&t, &l, 0), Some(200_002));
        let l = Needle::new("aab".chars().collect());
        assert_eq!(find_literal(&Text::from("aaab"), &l, 0), Some(1));
    }

    #[test]
    fn redo_puts_the_cursors_where_the_command_did() {
        for what in 0..3 {
            let mut e = ed("x\ny\nz");
            let ok = match what {
                0 => e.duplicate_lines(),
                1 => e.move_lines(true),
                _ => {
                    e.set_selection(Selection::point(2));
                    e.delete_lines()
                }
            };
            assert!(ok);
            let there = e.selection().clone();
            e.undo();
            e.redo();
            assert_eq!(*e.selection(), there, "{what}");
        }
    }

    #[test]
    fn a_refused_deletion_moves_nothing() {
        let mut e = ed("abc\ndef");
        e.set_selection(Selection::point(1));
        e.document_mut().set_read_only(true);
        assert!(!e.delete_lines());
        assert_eq!(*e.selection(), Selection::point(1));
    }

    #[test]
    fn a_whole_line_moved_to_the_end_stays_selected() {
        let mut e = ed("a\nb");
        e.set_selection(Selection::single(Range::new(0, 2)));
        assert!(e.move_lines(true));
        assert_eq!(e.text().to_string(), "b\na");
        assert_eq!(e.selection().primary().span(), 2..3);
    }

    #[test]
    fn nothing_folds_where_folding_is_off() {
        let mut e = ed("a\n  b\nc");
        assert!(e.toggle_fold(0));
        e.config.folding = false;
        assert!(e.toggle_fold(0), "one that is folded opens");
        assert!(!e.toggle_fold(0));
        e.fold_all();
        assert!(e.folds().is_empty());
    }

    fn with_rules(s: &str, comment: &str) -> Editor {
        let mut e = ed(s);
        e.set_rules(LanguageRules {
            line_comment: Some(comment.into()),
            indent_after: vec!["{".into(), "then".into(), "do".into()],
            dedent_words: vec!["}".into(), "end".into()],
            ..LanguageRules::default()
        });
        e
    }

    #[test]
    fn typing_closing_and_overtyping_brackets() {
        let mut e = ed("");
        e.insert_text("(");
        assert_eq!(e.text().to_string(), "()");
        e.insert_text("a");
        e.insert_text(")");
        assert_eq!(e.text().to_string(), "(a)");
        assert_eq!(e.selection().primary().head, 3);
        e.backspace();
        e.backspace();
        assert_eq!(e.text().to_string(), "(");
    }

    #[test]
    fn enter_keeps_and_adds_indentation() {
        let mut e = with_rules("    if x then", "--");
        e.move_cursors(Movement::DocEnd, false);
        e.newline();
        assert_eq!(e.text().to_string(), "    if x then\n        ");
        e.insert_text("e");
        e.insert_text("n");
        e.insert_text("d");
        assert_eq!(e.text().to_string(), "    if x then\n    end");
        let mut e = with_rules("f() {}", "//");
        e.go_to(1, 6);
        e.newline();
        assert_eq!(e.text().to_string(), "f() {\n    \n}");
        assert_eq!(e.selection().primary().head, 10);
    }

    #[test]
    fn grapheme_safe_deletion() {
        let mut e = ed("a👨‍👩‍👧b");
        e.go_to(1, 2);
        e.move_cursors(Movement::Right, false);
        assert_eq!(e.selection().primary().head, 6);
        e.backspace();
        assert_eq!(e.text().to_string(), "ab");
    }

    #[test]
    fn multi_cursor_typing_and_undo() {
        let mut e = ed("one\ntwo\nthree");
        e.add_cursor_vertical(true);
        e.add_cursor_vertical(true);
        assert_eq!(e.selection().len(), 3);
        e.insert_text("x");
        e.insert_text("y");
        assert_eq!(e.text().to_string(), "xyone\nxytwo\nxythree");
        e.undo();
        assert_eq!(e.text().to_string(), "one\ntwo\nthree");
        e.redo();
        assert_eq!(e.text().to_string(), "xyone\nxytwo\nxythree");
    }

    #[test]
    fn select_next_and_all_occurrences() {
        let mut e = ed("foo bar foo baz foo");
        e.select_next_occurrence();
        assert_eq!(e.selection().primary().span(), 0..3);
        e.select_next_occurrence();
        e.select_next_occurrence();
        assert_eq!(e.selection().len(), 3);
        e.insert_text("x");
        assert_eq!(e.text().to_string(), "x bar x baz x");
        let mut e = ed("a b a b a");
        e.select_all_occurrences(100);
        assert_eq!(e.selection().len(), 3);
    }

    #[test]
    fn line_operations() {
        let mut e = ed("a\nb\nc");
        e.go_to(2, 1);
        e.duplicate_lines();
        assert_eq!(e.text().to_string(), "a\nb\nb\nc");
        assert_eq!(e.text().line_of(e.selection().primary().head), 2);
        e.move_lines(false);
        assert_eq!(e.text().to_string(), "a\nb\nb\nc");
        e.go_to(1, 1);
        e.move_lines(true);
        assert_eq!(e.text().to_string(), "b\na\nb\nc");
        assert_eq!(e.text().line_of(e.selection().primary().head), 1);
        e.delete_lines();
        assert_eq!(e.text().to_string(), "b\nb\nc");
        e.go_to(3, 1);
        e.delete_lines();
        assert_eq!(e.text().to_string(), "b\nb");
    }

    #[test]
    fn comments_toggle() {
        let mut e = with_rules("  a\n  b", "--");
        e.select_all();
        e.toggle_comment();
        assert_eq!(e.text().to_string(), "  -- a\n  -- b");
        e.toggle_comment();
        assert_eq!(e.text().to_string(), "  a\n  b");
        let mut e = ed("x");
        e.set_rules(LanguageRules {
            block_comment: Some(("<!--".into(), "-->".into())),
            ..LanguageRules::default()
        });
        e.select_all();
        e.toggle_comment();
        assert_eq!(e.text().to_string(), "<!--x-->");
    }

    #[test]
    fn indent_outdent_and_convert() {
        let mut e = ed("a\nb");
        e.select_all();
        e.indent();
        assert_eq!(e.text().to_string(), "    a\n    b");
        e.outdent();
        assert_eq!(e.text().to_string(), "a\nb");
        let mut e = ed("\tx\n  \ty");
        e.convert_indentation(true);
        assert_eq!(e.text().to_string(), "    x\n    y");
        e.convert_indentation(false);
        assert_eq!(e.text().to_string(), "\tx\n\ty");
    }

    #[test]
    fn rectangular_selection() {
        let mut e = ed("abcd\nef\nghij");
        e.block_select(1, 10);
        assert_eq!(e.selection().len(), 3);
        e.insert_text("_");
        assert_eq!(e.text().to_string(), "a_cd\ne_\ng_ij");
    }

    #[test]
    fn clipboard_with_multiple_cursors() {
        let mut e = ed("a\nb");
        e.add_cursor_vertical(true);
        assert_eq!(e.copy().as_deref(), Some("a\nb\n"));
        e.paste("1\n2");
        assert_eq!(e.text().to_string(), "1a\n2b");
    }

    #[test]
    fn brackets_match() {
        let e = ed("f(a[1], {b})");
        assert_eq!(e.matching_bracket(1), Some(11));
        assert_eq!(e.matching_bracket(11), Some(1));
        assert_eq!(e.matching_bracket(3), Some(5));
    }

    #[test]
    fn read_only_refuses() {
        let mut d = Document::from_text("r", "x");
        d.set_read_only(true);
        let mut e = Editor::new(d, EditorConfig::default());
        assert!(!e.insert_text("y"));
        assert!(e.take_events().contains(&EditorEvent::ReadOnlyRefused));
        assert_eq!(e.text().to_string(), "x");
    }

    #[test]
    fn indentation_is_detected() {
        let e = Editor::new(Document::from_text("i", "a\n  b\n    c\n  d\n"), EditorConfig::default());
        assert!(e.config.insert_spaces);
        assert_eq!(e.config.tab_width, 2);
        let e = Editor::new(Document::from_text("i", "a\n\tb\n\t\tc\n\td\n"), EditorConfig::default());
        assert!(!e.config.insert_spaces);
    }
}
