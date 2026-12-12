// SPDX-License-Identifier: GPL-3.0-only
//! The incremental highlighter: keeps the lexer's state at the start of every line it has reached, and lexes
//! only what an edit can have changed.
//!
//! `states[l]` is the state line `l` starts in. The first `valid` of them are right. Those after are left over
//! from before an edit, and are kept because they are usually still right: each follows from the one before it,
//! unless the line between is in `dirty`. So when a line lexed again ends in the state it ended in before, every
//! state up to the next dirty line is right too, and the work stops there.

use super::{Language, Mode, Span, State, lex_line};
use crate::text::Text;
use std::collections::HashMap;

/// Lines lexed by one call to [`Highlighter::spans`] unless set otherwise.
pub const DEFAULT_BUDGET: usize = 1_000;
/// Characters of a line that are lexed unless set otherwise; the rest is plain.
pub const DEFAULT_MAX_LINE_CHARS: usize = 10_000;
/// Lines whose spans are kept.
const CACHED_LINES: usize = 4_096;
/// How many characters of a line are read to know how the next line starts (a comment may close far along a line
/// whose end is plain). A longer line is taken to leave things as it found them.
const MAX_STATE_CHARS: usize = 200_000;
/// Separate dirty ranges kept before they are joined into one.
const MAX_DIRTY_RANGES: usize = 256;

#[derive(Debug)]
struct CachedLine {
    spans: Vec<Span>,
    used: u64,
}

/// Highlights a document line by line. The caller reports every edit through [`edited`](Self::edited).
#[derive(Debug)]
pub struct Highlighter {
    language: Language,
    budget: usize,
    max_line_chars: usize,
    disabled: bool,
    states: Vec<State>,
    /// How many of `states` are right; at least 1, as line 0 starts in the initial state.
    valid: usize,
    /// Lines to lex again before the states after them can be trusted: sorted, disjoint `start..end` pairs.
    dirty: Vec<(usize, usize)>,
    cache: HashMap<usize, CachedLine>,
    clock: u64,
    /// The furthest line asked for that was out of reach.
    wanted: Option<usize>,
    lexed: u64,
    line: String,
    scratch: Vec<Span>,
}

impl Highlighter {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            budget: DEFAULT_BUDGET,
            max_line_chars: DEFAULT_MAX_LINE_CHARS,
            disabled: false,
            states: vec![State::INITIAL],
            valid: 1,
            dirty: Vec::new(),
            cache: HashMap::new(),
            clock: 0,
            wanted: None,
            lexed: 0,
            line: String::new(),
            scratch: Vec::new(),
        }
    }

    pub fn language(&self) -> &Language {
        &self.language
    }

    /// Changes the language and starts over.
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
        self.reset();
    }

    /// Forgets everything known about the text, for when it is replaced as a whole.
    pub fn reset(&mut self) {
        self.states = vec![State::INITIAL];
        self.valid = 1;
        self.dirty.clear();
        self.cache.clear();
        self.wanted = None;
    }

    /// How many lines one call to [`spans`](Self::spans) may lex to reach the line asked for.
    pub fn set_budget(&mut self, lines: usize) {
        self.budget = lines.max(1);
    }

    /// How many characters of a line are coloured; the rest is plain.
    pub fn set_max_line_chars(&mut self, chars: usize) {
        if self.max_line_chars != chars {
            self.max_line_chars = chars;
            self.reset();
        }
    }

    /// Turns highlighting off (large files) or on again. While off, every line is plain and edits cost nothing.
    pub fn set_disabled(&mut self, disabled: bool) {
        if self.disabled != disabled {
            self.disabled = disabled;
            self.reset();
        }
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Whether there is nothing to do: every line is plain, whatever is before it.
    fn idle(&self) -> bool {
        self.disabled || self.language.lexical.mode == Mode::Plain
    }

    /// Reports that lines `first_line..first_line + old_lines` became `first_line..first_line + new_lines`.
    /// Both counts include a line that changed only in part: typing in a line is `(line, 1, 1)`, pressing Enter
    /// in it is `(line, 1, 2)`. Report several edits one by one, in the order they were applied.
    pub fn edited(&mut self, first_line: usize, old_lines: usize, new_lines: usize) {
        if self.idle() {
            return;
        }
        let old_end = first_line.saturating_add(old_lines);
        let new_end = first_line.saturating_add(new_lines);
        let moved = |line: usize| if line >= old_end { line - old_end + new_end } else { line };

        self.cache.retain(|&line, _| line < first_line);
        self.wanted = self.wanted.map(moved);

        // The line at `first_line` still starts in the state it did; the lines after the edit keep theirs as
        // a guess. New lines in between get a placeholder, which counts for nothing as they are dirty.
        if old_lines != new_lines && self.states.len() > first_line.saturating_add(1) {
            let start = self.states.get(first_line).copied().unwrap_or_default();
            let after = self.states.split_off(old_end.min(self.states.len()));
            self.states.truncate(first_line);
            if after.is_empty() {
                self.states.push(start);
            } else {
                self.states.resize(new_end, State::INITIAL);
                self.states.extend(after);
                if let Some(state) = self.states.get_mut(first_line) {
                    *state = start;
                }
            }
        }

        let mut dirty = Vec::with_capacity(2 * self.dirty.len() + 1);
        for &(start, end) in &self.dirty {
            dirty.push((start, end.min(first_line)));
            dirty.push((moved(start.max(old_end)), moved(end.max(old_end))));
        }
        // At least one line: when lines were only removed, the one now at `first_line` starts in another state.
        dirty.push((first_line, new_end.max(first_line.saturating_add(1))));
        self.dirty = joined(dirty);
        self.valid = self.valid.min(first_line.saturating_add(1));
    }

    /// The spans of a line, lexing forward from the last line known. Empty (plain) when that is more than the
    /// budget away: then [`pending`](Self::pending) is true until [`advance`](Self::advance) has caught up.
    pub fn spans(&mut self, text: &Text, line: usize) -> Vec<Span> {
        if self.idle() || line >= text.len_lines() {
            return Vec::new();
        }
        self.clock += 1;
        if let Some(hit) = self.cache.get_mut(&line) {
            hit.used = self.clock;
            return hit.spans.clone();
        }
        // Once a frame fell short, the rows after it don't each spend the budget again: `advance` catches up.
        let budget = if self.wanted.is_some() { 0 } else { self.budget };
        if !self.reach(text, line, budget) {
            self.wanted = Some(self.wanted.map_or(line, |w| w.max(line)));
            return Vec::new();
        }
        if self.wanted.is_some_and(|w| w < self.valid) {
            self.wanted = None;
        }
        self.lex(text, line);
        self.remember(line);
        self.scratch.clone()
    }

    /// Whether a line was asked for that is not reached yet.
    pub fn pending(&self) -> bool {
        self.wanted.is_some()
    }

    /// Lexes up to `max_lines` more lines towards the line last asked for. True while more remain.
    pub fn advance(&mut self, text: &Text, max_lines: usize) -> bool {
        let Some(line) = self.wanted else { return false };
        // The text may have become shorter since.
        if self.reach(text, line.min(text.len_lines().saturating_sub(1)), max_lines) {
            self.wanted = None;
        }
        self.pending()
    }

    /// How many lines have been lexed since this was created, for tests and diagnostics.
    pub fn lexed_lines(&self) -> u64 {
        self.lexed
    }

    /// Lexes until the start state of `line` is known. False if that takes more than `budget` lines.
    fn reach(&mut self, text: &Text, line: usize, budget: usize) -> bool {
        for _ in 0..budget {
            if line < self.valid {
                return true;
            }
            self.lex(text, self.valid - 1);
        }
        line < self.valid
    }

    /// Lexes a line whose start state is known, into `scratch`, and records the state it ends in.
    fn lex(&mut self, text: &Text, line: usize) {
        self.lexed += 1;
        self.line.clear();
        let whole = text.line(line);
        let known = whole.len_chars() <= MAX_STATE_CHARS.max(self.max_line_chars);
        self.line.extend(whole.chars().take(if known { usize::MAX } else { self.max_line_chars }));
        let start = self.states.get(line).copied().unwrap_or_default();
        let mut end = lex_line(&self.language, &self.line, start, &mut self.scratch);
        if !known {
            end = start;
        }
        // Only the start of a long line is coloured.
        let max = self.max_line_chars;
        self.scratch.retain(|s| s.start < max);
        if let Some(last) = self.scratch.last_mut() {
            last.end = last.end.min(max);
        }
        let next = line + 1;
        if next != self.valid {
            return; // Known already.
        }
        self.clean_before(next);
        match self.states.get_mut(next) {
            Some(state) if *state == end => {
                let dirty = self.dirty.first().map_or(usize::MAX, |&(start, _)| start);
                self.valid = self.states.len().min(dirty.saturating_add(1));
            }
            Some(state) => {
                *state = end;
                self.valid = next + 1;
                // The state after the next line follows from the old one, so it can't be trusted until that
                // line is lexed, even if the work stops here and another edit comes first.
                match self.dirty.first_mut() {
                    Some(first) if first.0 <= next + 1 => first.0 = next,
                    _ => self.dirty.insert(0, (next, next + 1)),
                }
            }
            None => {
                self.states.push(end);
                self.valid = next + 1;
            }
        }
    }

    /// Takes the lines before `line` off the dirty ones.
    fn clean_before(&mut self, line: usize) {
        let done = self.dirty.iter().take_while(|&&(_, end)| end <= line).count();
        self.dirty.drain(..done);
        if let Some(first) = self.dirty.first_mut() {
            first.0 = first.0.max(line);
        }
    }

    /// Keeps `scratch` as the spans of `line`.
    fn remember(&mut self, line: usize) {
        if self.cache.len() >= CACHED_LINES {
            // Drop the less recently used half at once, so most calls drop nothing.
            let mut used: Vec<u64> = self.cache.values().map(|c| c.used).collect();
            used.sort_unstable();
            let cut = used.get(used.len() / 2).copied().unwrap_or(0);
            self.cache.retain(|_, c| c.used >= cut);
        }
        self.cache.insert(line, CachedLine { spans: self.scratch.clone(), used: self.clock });
    }
}

/// Sorted ranges without the empty ones, touching ones joined. Past a limit they all become one, which only
/// means more lines are lexed again.
fn joined(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.retain(|&(start, end)| start < end);
    ranges.sort_unstable();
    let gap = if ranges.len() > MAX_DIRTY_RANGES { usize::MAX } else { 0 };
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match out.last_mut() {
            Some(last) if start <= last.1.saturating_add(gap) => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::languages;

    #[test]
    fn cache_stays_bounded() {
        let text = Text::from("x = 1\n".repeat(3 * CACHED_LINES));
        let mut h = Highlighter::new(languages::LUA);
        for line in 0..text.len_lines() {
            h.spans(&text, line);
        }
        assert!(h.cache.len() <= CACHED_LINES);
    }

    #[test]
    fn dirty_ranges_are_joined_and_capped() {
        assert_eq!(joined(vec![(5, 6), (1, 3), (3, 4), (9, 9)]), vec![(1, 4), (5, 6)]);
        let many: Vec<_> = (0..1000).map(|i| (i * 2, i * 2 + 1)).collect();
        assert_eq!(joined(many), vec![(0, 1999)]);
    }
}
