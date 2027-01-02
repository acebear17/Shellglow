// SPDX-License-Identifier: GPL-3.0-only
//! Find and replace: the bar's state, and the searches it runs on their own threads.

use crate::session::{EditorSession, MOST_MOVES, PanelTab};
use shellglow_editor::change::LineEdit;
use shellglow_editor::search::{
    CancelToken, ReplacePlan, SearchError, SearchHistory, SearchJob, SearchOutcomeError, SearchQuery,
    SearchResults, escape, find_all, replacement_at,
};
use std::ops::Range;
use std::rc::Rc;

/// The most matches listed and highlighted. Past it the count says there are more; next and previous still go
/// through the ones listed.
pub const MATCH_LIMIT: usize = 200_000;
/// The most replacements one Replace all makes. More than this it refuses, rather than doing some.
pub const REPLACE_LIMIT: usize = 2_000_000;
/// The longest match, in characters, whose replacement is shown before it is made.
const PREVIEW_MOST: usize = 64 * 1024;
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
    /// Why the pattern can't be used, as a code the window has words for, and the regex parser's own words.
    pub problem: Option<(&'static str, String)>,
    job: Option<SearchJob<SearchResults>>,
    replace_job: Option<ReplaceAll>,
    /// Go to a match as soon as they are known: the first from the cursor, the next or the one before.
    go: Option<Go>,
    pub history: SearchHistory,
    pub replace_history: SearchHistory,
    /// Counts openings, so the window knows to put the keyboard in the field again.
    pub turn: i32,
}

/// A Replace all being worked out, with what it was started with: what is typed in the bar meanwhile isn't for it.
struct ReplaceAll {
    job: SearchJob<ReplacePlan>,
    version: u64,
    query: SearchQuery,
    template: String,
    within: Option<Range<usize>>,
    /// The part of the text it was kept to is gone.
    lost: bool,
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

    /// Moves the matches and the part searched along with edits, so what is listed stays on its text.
    pub fn follow(&mut self, edits: &[LineEdit]) {
        let kept = |r: &Range<usize>| edits.iter().try_fold(r.clone(), |r, e| e.chars.keep(&r));
        self.within = self.within.take().and_then(|w| kept(&w));
        if let Some(all) = &mut self.replace_job
            && let Some(w) = &all.within
        {
            let moved = kept(w);
            all.lost |= moved.is_none();
            all.within = moved.or_else(|| all.within.take());
        }
        if self.results.is_empty() {
            return;
        }
        let most = edits.len().saturating_mul(self.results.len()) > MOST_MOVES;
        let moved = if most { Vec::new() } else { self.results.iter().filter_map(kept).collect() };
        self.results = Rc::new(moved);
        self.current = None;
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
                escape(&t.slice_string(r.span()))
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
        // The matches of another pattern, or in another part, are nothing to go to or replace.
        f.results = Rc::default();
        f.current = None;
        if f.query.pattern.is_empty() {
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

    /// The text changed: matches are looked for again, without moving the cursor. While the bar is closed, those
    /// listed only move along with their text.
    pub(crate) fn refresh_find(&mut self) {
        if self.find.open && !self.find.query.pattern.is_empty() {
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
                f.problem = Some(problem(e));
            }
            Err(SearchOutcomeError::Cancelled) => {}
            Err(SearchOutcomeError::Unavailable | SearchOutcomeError::TooMuchText) => f.go = None,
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
        if r.len() > PREVIEW_MOST {
            return None;
        }
        // From the whole match where it stands, or it could show something else than what will be put in.
        let text = self.editor.text();
        let new = replacement_at(text, r.clone(), &self.find.query, &self.find.replacement).ok()?;
        let matched = text.slice_string(r.start..r.end.min(r.start + 100));
        Some((one_line(&matched), one_line(&new)))
    }

    /// Replaces the current match and goes to the next one. With none current, only goes there.
    pub fn replace_one(&mut self) {
        let Some(r) = self.find.current.and_then(|i| self.find.results.get(i)).cloned() else {
            self.find_step(true);
            return;
        };
        let made = replacement_at(self.editor.text(), r.clone(), &self.find.query, &self.find.replacement);
        let new = match made {
            Ok(new) => new,
            Err(SearchOutcomeError::TooMuchText) => {
                self.note("replace-too-long", String::new(), 1);
                return;
            }
            Err(_) => return,
        };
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
        let f = &self.find;
        self.start_replace(f.query.clone(), f.replacement.clone(), f.within.clone());
    }

    fn start_replace(&mut self, query: SearchQuery, template: String, within: Option<Range<usize>>) {
        let job = SearchJob::spawn_replace(
            self.editor.text().rope().clone(),
            query.clone(),
            template.clone(),
            within.clone(),
            REPLACE_LIMIT,
        );
        let version = self.document().version();
        self.find.replace_job = Some(ReplaceAll { job, version, query, template, within, lost: false });
    }

    /// Whether the work of a Replace all has ended and the next [`EditorSession::pump`] will take in what came of
    /// it. Looking changes nothing.
    pub fn replace_all_ready(&self) -> bool {
        self.find.replace_job.as_ref().is_some_and(|a| a.job.is_finished())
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
        let Some(r) = self.find.replace_job.as_ref().and_then(|a| a.job.poll()) else { return changed };
        let Some(all) = self.find.replace_job.take() else { return changed };
        if all.version != self.document().version() {
            // Typed on meanwhile: the plan is for another text. The same is worked out again for this one.
            if all.lost || self.editor.is_read_only() {
                self.note("replace-stopped", String::new(), 1);
            } else {
                self.start_replace(all.query, all.template, all.within);
            }
            return true;
        }
        match r {
            Ok(plan) if plan.truncated => self.note("replace-too-many", REPLACE_LIMIT.to_string(), 1),
            Ok(plan) => {
                let n = plan.edits.len();
                // Refused, the document says why itself.
                let done = n == 0 || self.editor.apply_edits(plan.edits);
                self.after();
                if done {
                    self.note("replaced", n.to_string(), 0);
                }
            }
            Err(SearchOutcomeError::Invalid(e)) => self.find.problem = Some(problem(e)),
            Err(SearchOutcomeError::TooMuchText) => self.note("replace-too-long", String::new(), 1),
            Err(SearchOutcomeError::Unavailable) => self.note("replace-stopped", String::new(), 1),
            Err(SearchOutcomeError::Cancelled) => {}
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

/// What is wrong with a pattern: a code, and the parser's own words.
fn problem(e: SearchError) -> (&'static str, String) {
    match e {
        SearchError::InvalidPattern(why) => ("invalid", why),
        SearchError::PatternTooLong => ("too-long", String::new()),
        SearchError::PatternTooComplex => ("too-complex", String::new()),
    }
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
