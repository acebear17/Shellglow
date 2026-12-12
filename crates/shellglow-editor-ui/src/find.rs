// SPDX-License-Identifier: GPL-3.0-only
//! Find and replace: the bar's state, and the searches it runs on their own threads.

use crate::session::{EditorSession, PanelTab};
use shellglow_editor::search::{
    CancelToken, ReplacePlan, SearchHistory, SearchJob, SearchOutcomeError, SearchQuery, SearchResults,
    find_all, replacement_for,
};
use std::ops::Range;
use std::rc::Rc;

/// The most matches listed and highlighted. Past it the count says there are more; next and previous still go
/// through the ones listed.
pub const MATCH_LIMIT: usize = 200_000;
/// The most replacements one Replace all makes. More than this it refuses, rather than doing some.
pub const REPLACE_LIMIT: usize = 2_000_000;
/// Below this many bytes a search is quick enough to do at once, so highlights never lag behind typing.
const AT_ONCE: usize = 128 * 1024;

#[derive(Default)]
pub(crate) struct FindBar {
    pub open: bool,
    pub replacing: bool,
    pub query: SearchQuery,
    pub replacement: String,
    /// Only here (what was selected when "in selection" was turned on).
    pub within: Option<Range<usize>>,
    results: Rc<Vec<Range<usize>>>,
    pub truncated: bool,
    pub current: Option<usize>,
    /// The pattern can't be read (a regular expression half typed), in the regex parser's words.
    pub problem: Option<String>,
    job: Option<SearchJob<SearchResults>>,
    replace_job: Option<(SearchJob<ReplacePlan>, u64)>,
    /// Go to a match as soon as they are known: the first from the cursor, the next or the one before.
    go: Option<Go>,
    pub history: SearchHistory,
    pub replace_history: SearchHistory,
    /// The text's length when the matches were last looked for.
    pub len: usize,
    /// Counts openings, so the window knows to put the keyboard in the field again.
    pub turn: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Go {
    Here,
    Next,
    Previous,
}

impl FindBar {
    /// The matches to highlight: none while the bar is closed.
    pub fn shown(&self) -> Rc<Vec<Range<usize>>> {
        if self.open { self.results.clone() } else { Rc::default() }
    }

    pub fn results(&self) -> &[Range<usize>] {
        &self.results
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || self.replace_job.is_some()
    }

    pub fn replacing_all(&self) -> bool {
        self.replace_job.is_some()
    }

    /// Another document: its matches are unknown.
    pub fn forget(&mut self) {
        self.results = Rc::default();
        self.current = None;
        self.within = None;
        self.job = None;
        self.replace_job = None;
        self.go = None;
    }

    /// The current match is the one selected, if one is.
    pub fn cursor_moved(&mut self, selected: Range<usize>) {
        let i = self.results.partition_point(|m| m.start < selected.start);
        self.current = self.results.get(i).filter(|m| **m == selected).map(|_| i);
    }
}

impl EditorSession {
    /// Opens the bar, with what is selected (on one line) as the pattern.
    pub fn open_find(&mut self, replace: bool) {
        let r = self.editor.selection().primary();
        let t = self.editor.text();
        if !r.is_empty() && r.len() <= 1_000 && t.line_of(r.start()) == t.line_of(r.end()) {
            self.find.query.pattern = if self.find.query.regex {
                // As a pattern it has to match itself.
                escape_regex(&t.slice_string(r.span()))
            } else {
                t.slice_string(r.span())
            };
        }
        self.find.open = true;
        self.find.replacing = replace && !self.editor.is_read_only();
        self.find.turn += 1;
        self.start_find(Some(Go::Here));
    }

    pub fn close_find(&mut self) {
        self.find.history.push(&self.find.query.pattern.clone());
        self.find.open = false;
        self.find.within = None;
        self.find.job = None;
        self.find.current = None;
    }

    pub fn toggle_replace(&mut self) {
        self.find.replacing = !self.find.replacing && !self.editor.is_read_only();
    }

    pub fn set_find_text(&mut self, pattern: &str) {
        self.find.query.pattern = pattern.into();
        self.start_find(Some(Go::Here));
    }

    pub fn set_replacement(&mut self, text: &str) {
        self.find.replacement = text.into();
    }

    /// Turns `case`, `word`, `regex` or `selection` on or off.
    pub fn toggle_find_option(&mut self, name: &str) {
        let q = &mut self.find.query;
        match name {
            "case" => q.match_case = !q.match_case,
            "word" => q.whole_word = !q.whole_word,
            "regex" => q.regex = !q.regex,
            "selection" => {
                let r = self.editor.selection().primary();
                self.find.within = match self.find.within {
                    Some(_) => None,
                    None if r.is_empty() => None,
                    None => Some(r.span()),
                };
            }
            _ => {}
        }
        self.start_find(None);
    }

    /// Recalls an earlier pattern (or replacement): `older` goes back, otherwise forward.
    pub fn find_history(&mut self, replacement: bool, older: bool) {
        let f = &mut self.find;
        let (list, now) =
            if replacement { (&f.replace_history, &f.replacement) } else { (&f.history, &f.query.pattern) };
        let entries: Vec<&str> = list.entries().collect();
        let at = entries.iter().position(|e| e == now);
        let next = match (at, older) {
            (None, true) => Some(0),
            (Some(i), true) => Some(i + 1),
            (Some(i), false) => i.checked_sub(1),
            (None, false) => None,
        };
        let Some(text) = next.and_then(|i| entries.get(i)).map(|s| (*s).to_string()) else { return };
        if replacement {
            f.replacement = text;
        } else {
            self.set_find_text(&text);
        }
    }

    fn start_find(&mut self, go: Option<Go>) {
        let f = &mut self.find;
        f.go = go.or(f.go);
        f.problem = None;
        f.job = None;
        if f.query.pattern.is_empty() {
            f.results = Rc::default();
            f.current = None;
            f.truncated = false;
            f.go = None;
            return;
        }
        let text = self.editor.text();
        if text.len_bytes() <= AT_ONCE {
            let r = find_all(text.rope(), &f.query, f.within.clone(), &CancelToken::new(), MATCH_LIMIT);
            self.take_results(r);
        } else {
            f.job = Some(SearchJob::spawn_find(
                text.rope().clone(),
                f.query.clone(),
                f.within.clone(),
                MATCH_LIMIT,
            ));
        }
    }

    /// The text changed: matches are looked for again, without moving the cursor.
    pub(crate) fn refresh_find(&mut self) {
        let len = self.editor.text().len_chars();
        let before = std::mem::replace(&mut self.find.len, len);
        if let Some(w) = &mut self.find.within {
            // Where the search is kept to grows and moves with the text.
            let moved = |p: usize| (p + len).saturating_sub(before).min(len);
            let typed_before = self.editor.selection().primary().head < w.start;
            *w = if typed_before { moved(w.start)..moved(w.end) } else { w.start.min(len)..moved(w.end) };
        }
        if self.find.open && !self.find.query.pattern.is_empty() {
            if self.editor.text().len_bytes() > AT_ONCE {
                // The old places are wrong until the new ones are known.
                self.find.results = Rc::default();
                self.find.current = None;
            }
            self.start_find(None);
        }
    }

    fn take_results(&mut self, r: Result<SearchResults, SearchOutcomeError>) {
        let f = &mut self.find;
        match r {
            Ok(r) => {
                f.results = Rc::new(r.matches);
                f.truncated = r.truncated;
                f.cursor_moved(self.editor.selection().primary().span());
                if let Some(go) = f.go.take() {
                    self.go_to_match(go);
                }
            }
            Err(SearchOutcomeError::Invalid(e)) => {
                f.results = Rc::default();
                f.current = None;
                f.go = None;
                f.problem = Some(e.to_string());
            }
            Err(SearchOutcomeError::Cancelled) => {}
            Err(SearchOutcomeError::Unavailable) => f.go = None,
        }
    }

    /// To the next match, or the one before, going round at the ends.
    pub fn find_step(&mut self, forward: bool) {
        self.find.history.push(&self.find.query.pattern.clone());
        let go = if forward { Go::Next } else { Go::Previous };
        if !self.find.open {
            // The last pattern again, or what is selected.
            if self.find.query.pattern.is_empty() {
                self.open_find(false);
                return;
            }
            self.find.open = true;
            self.start_find(Some(go));
        } else if self.find.job.is_some() {
            self.find.go = Some(go);
        } else {
            self.go_to_match(go);
        }
    }

    fn go_to_match(&mut self, go: Go) {
        let sel = self.editor.selection().primary();
        let m = &self.find.results;
        if m.is_empty() {
            return;
        }
        let i = match go {
            Go::Here => m.partition_point(|r| r.start < sel.start()),
            Go::Next => m.partition_point(|r| r.start < sel.end() || *r == sel.span()),
            Go::Previous => {
                m.partition_point(|r| r.start < sel.start()).checked_sub(1).unwrap_or(m.len() - 1)
            }
        };
        let i = if i >= m.len() { 0 } else { i };
        if let Some(r) = m.get(i).cloned() {
            self.select(r);
            self.find.current = Some(i);
        }
    }

    /// Goes to match `i` of the list.
    pub fn select_match(&mut self, i: usize) {
        if let Some(r) = self.find.results.get(i).cloned() {
            self.select(r);
            self.find.current = Some(i);
        }
    }

    /// What the current match would become, for the preview.
    pub(crate) fn replace_preview(&self) -> Option<(String, String)> {
        if !self.find.open || !self.find.replacing {
            return None;
        }
        let r = self.find.results.get(self.find.current?)?;
        let matched = self.editor.text().slice_string(r.start..r.end.min(r.start + 2_000));
        let new = replacement_for(&self.find.query, &matched, &self.find.replacement).ok()?;
        Some((one_line(&matched), one_line(&new)))
    }

    /// Replaces the current match and goes to the next one. With none current, only goes there.
    pub fn replace_one(&mut self) {
        let Some(r) = self.find.current.and_then(|i| self.find.results.get(i)).cloned() else {
            self.find_step(true);
            return;
        };
        let matched = self.editor.text().slice_string(r.clone());
        let Ok(new) = replacement_for(&self.find.query, &matched, &self.find.replacement) else { return };
        self.find.replace_history.push(&self.find.replacement.clone());
        let end = r.start + new.chars().count();
        if self.editor.apply_edits(vec![(r, new)]) {
            self.editor.set_selection(shellglow_editor::selection::Selection::point(end));
            self.find.go = Some(Go::Here);
        }
        self.after();
    }

    /// Replaces every match as one undoable edit, worked out on another thread.
    pub fn replace_all(&mut self) {
        if self.find.query.pattern.is_empty() || self.find.replace_job.is_some() || self.editor.is_read_only()
        {
            return;
        }
        self.find.history.push(&self.find.query.pattern.clone());
        self.find.replace_history.push(&self.find.replacement.clone());
        let job = SearchJob::spawn_replace(
            self.editor.text().rope().clone(),
            self.find.query.clone(),
            self.find.replacement.clone(),
            self.find.within.clone(),
            REPLACE_LIMIT,
        );
        self.find.replace_job = Some((job, self.document().version()));
    }

    /// Stops a search or a Replace all that is still being worked out. Nothing was changed by it.
    pub fn cancel_find(&mut self) {
        self.find.job = None;
        self.find.replace_job = None;
        self.find.go = None;
    }

    pub(crate) fn pump_find(&mut self) -> bool {
        let mut changed = false;
        if let Some(r) = self.find.job.as_ref().and_then(SearchJob::poll) {
            self.find.job = None;
            self.take_results(r);
            changed = true;
        }
        let Some((r, version)) = self.find.replace_job.as_ref().and_then(|(j, v)| j.poll().map(|r| (r, *v)))
        else {
            return changed;
        };
        self.find.replace_job = None;
        if version != self.document().version() {
            // Typed on meanwhile: the plan is for another text.
            self.replace_all();
            return true;
        }
        match r {
            Ok(plan) if plan.truncated => self.note("replace-too-many", REPLACE_LIMIT.to_string(), 1),
            Ok(plan) => {
                let n = plan.edits.len();
                if n > 0 {
                    self.editor.apply_edits(plan.edits);
                    self.after();
                }
                self.note("replaced", n.to_string(), 0);
            }
            Err(SearchOutcomeError::Invalid(e)) => self.find.problem = Some(e.to_string()),
            Err(_) => {}
        }
        true
    }

    /// Lists the matches in the panel.
    pub fn list_matches(&mut self) {
        if self.panels {
            self.panel.open = true;
            self.panel.tab = PanelTab::Results;
        }
    }
}

/// A text as a pattern that matches exactly it.
fn escape_regex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A short text on one line, for a preview.
pub(crate) fn one_line(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(80)
        .map(|c| match c {
            '\n' | '\r' => '⏎',
            '\t' => '→',
            c if c.is_control() => '\u{FFFD}',
            c => c,
        })
        .collect();
    if s.chars().nth(80).is_some() {
        out.push('…');
    }
    out
}
