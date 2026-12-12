// SPDX-License-Identifier: GPL-3.0-only
//! Find and replace over a document.
//!
//! Every position is a `char` index from the start of the document, like everywhere else in the editor.
//!
//! **How a search runs.** The searched range of the rope is copied into one `String` (plus the one character
//! before it, so `^` and word boundaries see what precedes the range), and the regex engine runs over that
//! string in segments of a few MiB, checking the [`CancelToken`] between segments and every few hundred
//! matches. Byte offsets are turned into `char` offsets in one forward pass. For a large document this copy
//! and the scan are meant to run off the UI thread on a clone of the rope (cheap: ropes share their nodes),
//! which is what [`SearchJob`] does.
//!
//! **Literal searches are exact.** A literal pattern (the default) is matched exactly as typed, Unicode-aware
//! when case is ignored, and a line break in it matches any line break in the text (`\n`, `\r\n` or `\r`).
//! **Regex searches** use the `regex` crate's syntax with `^` and `$` per line (CRLF aware). A regex match
//! longer than [`REGEX_OVERLAP`] bytes that runs across a segment edge can be shortened or missed; nothing
//! people search for interactively comes close.
//!
//! **Replace all** is planned before anything changes: [`plan_replace_all`] returns every edit, in original
//! coordinates, and the editor applies the plan as one undo group. A cancelled or failed plan returns no
//! edits, so it can never be applied halfway.
//!
//! Document text is never logged and never part of an error.

use crate::text::{Text, is_word_char};
use regex::{Regex, RegexBuilder};
use ropey::Rope;
use std::collections::VecDeque;
use std::ops::{ControlFlow, Range};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// The longest pattern accepted, in bytes.
pub const MAX_PATTERN_LEN: usize = 64 * 1024;
/// How far past a segment a regex match may run and still be found exactly, in bytes.
pub const REGEX_OVERLAP: usize = 1024 * 1024;
/// The size of one segment of a scan, in bytes: the cancel token is checked at least this often.
const SEGMENT: usize = 4 * 1024 * 1024;
/// The cancel token is also checked every this many matches.
const CHECK_EVERY: usize = 256;
/// The compiled program may take at most this much memory.
const SIZE_LIMIT: usize = 8 * 1024 * 1024;
/// The lazy DFA's cache may take at most this much memory.
const DFA_SIZE_LIMIT: usize = 16 * 1024 * 1024;
/// How deeply groups and repetitions may nest.
const NEST_LIMIT: u32 = 128;
/// The first window [`find_next`] and [`find_prev`] search, in chars, before searching further.
const STEP_WINDOW: usize = 64 * 1024;

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub pattern: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl SearchQuery {
    /// A case-sensitive literal search for `pattern`.
    pub fn literal(pattern: &str) -> Self {
        Self { pattern: pattern.to_string(), match_case: true, ..Self::default() }
    }

    /// A case-sensitive regex search for `pattern`.
    pub fn regex(pattern: &str) -> Self {
        Self { pattern: pattern.to_string(), match_case: true, regex: true, ..Self::default() }
    }
}

/// Why a query cannot run. The message never contains document text.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    #[error("invalid search pattern: {0}")]
    InvalidPattern(String),
}

/// Why a search or a replace plan produced no result.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SearchOutcomeError {
    #[error("the search was cancelled")]
    Cancelled,
    #[error(transparent)]
    Invalid(#[from] SearchError),
    /// The job's result was already taken by [`SearchJob::poll`], or its thread stopped without one.
    #[error("the search result is no longer available")]
    Unavailable,
}

/// Stops a running search. Clones share the same flag.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The matches of a search, as sorted, non-overlapping `char` ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub matches: Vec<Range<usize>>,
    /// More matches exist than the limit allowed.
    pub truncated: bool,
}

impl SearchResults {
    /// How many matches were found (at most the limit).
    pub fn count(&self) -> usize {
        self.matches.len()
    }

    /// Which match the cursor is on, for "match i of n".
    pub fn index_at(&self, cursor: usize) -> Option<usize> {
        match_index(&self.matches, cursor)
    }
}

/// The edits a replace-all would make: sorted, non-overlapping, in the coordinates of the text before any of
/// them is applied. This is also the replace preview.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplacePlan {
    pub edits: Vec<(Range<usize>, String)>,
    /// More matches exist than the limit allowed; only the first ones are planned.
    pub truncated: bool,
}

/// Which match of `matches` (sorted, non-overlapping) the cursor is in or at the edge of, from 0. A cursor at
/// the boundary of two adjacent matches belongs to the first, which is where a selected match leaves it.
pub fn match_index(matches: &[Range<usize>], cursor: usize) -> Option<usize> {
    let i = matches.partition_point(|m| m.end < cursor);
    matches.get(i).filter(|m| m.start <= cursor).map(|_| i)
}

/// A query compiled for searching.
struct Matcher {
    regex: Regex,
    whole_word: bool,
    /// How far past a segment a match may run, in bytes.
    overlap: usize,
}

fn build(source: &str, query: &SearchQuery) -> Result<Regex, SearchError> {
    RegexBuilder::new(source)
        .case_insensitive(!query.match_case)
        .multi_line(true)
        .crlf(true)
        .size_limit(SIZE_LIMIT)
        .dfa_size_limit(DFA_SIZE_LIMIT)
        .nest_limit(NEST_LIMIT)
        .build()
        .map_err(|e| SearchError::InvalidPattern(e.to_string()))
}

impl Matcher {
    fn new(query: &SearchQuery) -> Result<Option<Self>, SearchError> {
        if query.pattern.is_empty() {
            return Ok(None);
        }
        if query.pattern.len() > MAX_PATTERN_LEN {
            return Err(SearchError::InvalidPattern("the pattern is too long".to_string()));
        }
        let (source, overlap) = if query.regex {
            (query.pattern.clone(), REGEX_OVERLAP)
        } else {
            // Every char takes at most 4 bytes, whatever its case, and a line break at most 2.
            (literal_source(&query.pattern), query.pattern.chars().count() * 4 + 16)
        };
        let regex = build(&source, query)?;
        Ok(Some(Self { regex, whole_word: query.whole_word, overlap }))
    }
}

/// The regex for a literal pattern: escaped, with each line break matching any line break.
fn literal_source(pattern: &str) -> String {
    let normalized = pattern.replace("\r\n", "\n").replace('\r', "\n");
    normalized.split('\n').map(regex::escape).collect::<Vec<_>>().join(r"(?:\r\n|\n|\r)")
}

/// One match, as the scan hands it over.
struct Found<'h> {
    chars: Range<usize>,
    /// The haystack the match was found in, and where in it, for capture groups.
    hay: &'h str,
    bytes: Range<usize>,
}

/// Turns byte offsets of one string into `char` offsets, walking from the last answer.
struct CharCounter<'s> {
    s: &'s str,
    byte: usize,
    chars: usize,
}

impl CharCounter<'_> {
    fn chars_at(&mut self, byte: usize) -> usize {
        if byte >= self.byte {
            self.chars += self.s.get(self.byte..byte).map_or(0, |p| p.chars().count());
        } else {
            self.chars -= self.s.get(byte..self.byte).map_or(0, |p| p.chars().count());
        }
        self.byte = byte;
        self.chars
    }
}

fn ceil_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn next_char_len(s: &str, at: usize) -> usize {
    s.get(at..).and_then(|r| r.chars().next()).map_or(1, char::len_utf8)
}

fn clamp_range(rope: &Rope, within: Option<Range<usize>>) -> Range<usize> {
    let len = rope.len_chars();
    match within {
        Some(r) => {
            let end = r.end.min(len);
            r.start.min(end)..end
        }
        None => 0..len,
    }
}

fn is_whole_word(rope: &Rope, chars: &Range<usize>) -> bool {
    let before = chars.start.checked_sub(1).and_then(|p| rope.get_char(p));
    let after = rope.get_char(chars.end);
    !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
}

/// Runs `matcher` over `range` of the rope, calling `f` with each accepted match in order until it breaks.
fn scan(
    rope: &Rope,
    matcher: &Matcher,
    range: Range<usize>,
    cancel: &CancelToken,
    mut f: impl FnMut(Found<'_>) -> ControlFlow<()>,
) -> Result<(), SearchOutcomeError> {
    if cancel.is_cancelled() {
        return Err(SearchOutcomeError::Cancelled);
    }
    // One char of context before the range, so `^` and `\b` see what precedes it.
    let ctx_start = range.start.saturating_sub(1);
    let s = rope.slice(ctx_start..range.end).to_string();
    let len = s.len();
    let mut pos = if range.start > ctx_start { next_char_len(&s, 0).min(len) } else { 0 };
    let mut counter = CharCounter { s: &s, byte: 0, chars: 0 };
    let mut seen = 0usize;
    while pos < len {
        if cancel.is_cancelled() {
            return Err(SearchOutcomeError::Cancelled);
        }
        let seg_end = ceil_boundary(&s, pos.saturating_add(SEGMENT));
        let hay_end = ceil_boundary(&s, seg_end.saturating_add(matcher.overlap));
        let window = s.get(..hay_end).unwrap_or(&s);
        let mut next_segment = seg_end;
        while let Some(mut m) = matcher.regex.find_at(window, pos) {
            let mut hay = window;
            if m.end() == hay_end && hay_end < len {
                // The match reaches the end of the window: it may be longer, or an artefact of the window's
                // end. Find it again in the whole text.
                hay = &s;
                match matcher.regex.find_at(&s, m.start()) {
                    Some(full) => m = full,
                    None => break,
                }
            }
            if m.start() >= seg_end {
                next_segment = m.start();
                break;
            }
            seen += 1;
            if seen.is_multiple_of(CHECK_EVERY) && cancel.is_cancelled() {
                return Err(SearchOutcomeError::Cancelled);
            }
            if m.is_empty() {
                pos = m.start() + next_char_len(&s, m.start());
                continue;
            }
            let start = ctx_start + counter.chars_at(m.start());
            let end = ctx_start + counter.chars_at(m.end());
            let chars = start..end;
            if matcher.whole_word && !is_whole_word(rope, &chars) {
                pos = m.start() + next_char_len(&s, m.start());
                continue;
            }
            pos = m.end();
            if f(Found { chars, hay, bytes: m.start()..m.end() }).is_break() {
                return Ok(());
            }
        }
        pos = pos.max(next_segment);
    }
    Ok(())
}

/// Every match of `query` in `within` (or the whole rope), at most `limit` of them.
///
/// Meant to run off the UI thread on a clone of the rope for large documents: see [`SearchJob`]. An empty
/// pattern finds nothing.
pub fn find_all(
    rope: &Rope,
    query: &SearchQuery,
    within: Option<Range<usize>>,
    cancel: &CancelToken,
    limit: usize,
) -> Result<SearchResults, SearchOutcomeError> {
    let Some(matcher) = Matcher::new(query)? else { return Ok(SearchResults::default()) };
    let mut out = SearchResults::default();
    scan(rope, &matcher, clamp_range(rope, within), cancel, |found| {
        if out.matches.len() >= limit {
            out.truncated = true;
            return ControlFlow::Break(());
        }
        out.matches.push(found.chars);
        ControlFlow::Continue(())
    })?;
    Ok(out)
}

/// The first match at or after `from` (and inside `within`); with `wrap`, the first match from the start
/// when there is none after `from`.
///
/// For interactive stepping: it searches a window after `from` first and widens it only when needed.
pub fn find_next(
    text: &Text,
    from: usize,
    query: &SearchQuery,
    within: Option<Range<usize>>,
    wrap: bool,
) -> Result<Option<Range<usize>>, SearchError> {
    let Some(matcher) = Matcher::new(query)? else { return Ok(None) };
    let rope = text.rope();
    let range = clamp_range(rope, within);
    let from = from.clamp(range.start, range.end);
    if let Some(m) = first_from(rope, &matcher, from, range.end) {
        return Ok(Some(m));
    }
    if wrap && from > range.start {
        return Ok(first_from(rope, &matcher, range.start, range.end));
    }
    Ok(None)
}

/// The last match that starts before `from` (and inside `within`); with `wrap`, the last match of all when
/// there is none before `from`.
pub fn find_prev(
    text: &Text,
    from: usize,
    query: &SearchQuery,
    within: Option<Range<usize>>,
    wrap: bool,
) -> Result<Option<Range<usize>>, SearchError> {
    let Some(matcher) = Matcher::new(query)? else { return Ok(None) };
    let rope = text.rope();
    let range = clamp_range(rope, within);
    let from = from.clamp(range.start, range.end);
    if let Some(m) = last_before(rope, &matcher, range.clone(), from) {
        return Ok(Some(m));
    }
    if wrap && from < range.end {
        return Ok(last_before(rope, &matcher, range.clone(), range.end.saturating_add(1)));
    }
    Ok(None)
}

/// The first match in `from..end`, searching growing windows.
fn first_from(rope: &Rope, matcher: &Matcher, from: usize, end: usize) -> Option<Range<usize>> {
    let never = CancelToken::new();
    let mut size = STEP_WINDOW;
    loop {
        let window_end = from.saturating_add(size).min(end);
        let mut first = None;
        // The token is never cancelled, so the scan cannot fail.
        let _ = scan(rope, matcher, from..window_end, &never, |found| {
            first = Some(found.chars);
            ControlFlow::Break(())
        });
        match first {
            // A match that reaches the window's edge may go on past it: look again with a wider window.
            Some(m) if m.end < window_end || window_end == end => return Some(m),
            None if window_end == end => return None,
            _ => size = size.saturating_mul(4),
        }
    }
}

/// The last match in `range` that starts before `before`, searching growing windows around it.
fn last_before(rope: &Rope, matcher: &Matcher, range: Range<usize>, before: usize) -> Option<Range<usize>> {
    let never = CancelToken::new();
    let mut size = STEP_WINDOW;
    loop {
        let window_start = before.saturating_sub(size).max(range.start);
        let window_end = before.saturating_add(size).min(range.end);
        let mut last = None;
        let _ = scan(rope, matcher, window_start..window_end, &never, |found| {
            if found.chars.start >= before {
                return ControlFlow::Break(());
            }
            last = Some(found.chars);
            ControlFlow::Continue(())
        });
        let whole = window_start == range.start && window_end == range.end;
        match last {
            // A match at the window's start may really start earlier, and one at its end may go on further.
            Some(m)
                if whole || (m.start > window_start && (m.end < window_end || window_end == range.end)) =>
            {
                return Some(m);
            }
            None if whole => return None,
            _ => size = size.saturating_mul(4),
        }
    }
}

/// Turns `\n`, `\t` and `\\` in a regex-mode replacement into a line break, a tab and a backslash. Any other
/// backslash stays as it is.
fn unescape_template(template: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// What replaces `matched` (a match of `query`) given the user's `template`.
///
/// In regex mode, `$1`, `${1}`, `${name}` and `$$` refer to capture groups (as in `regex::Captures::expand`;
/// write `${1}a`, since `$1a` names a group called `1a`), and `\n`, `\t`, `\\` are a line break, a tab and a
/// backslash. In literal mode the template is used as it is.
///
/// Only `matched` is seen, not the text around it. A pattern that needs that text (such as `\Bfoo`) gives
/// `matched` back unchanged; [`plan_replace_all`] sees the whole text and handles those.
pub fn replacement_for(query: &SearchQuery, matched: &str, template: &str) -> Result<String, SearchError> {
    if !query.regex {
        return Ok(template.to_string());
    }
    let Some(matcher) = Matcher::new(query)? else { return Ok(template.to_string()) };
    Ok(match matcher.regex.captures(matched) {
        Some(caps) => {
            let mut out = String::new();
            caps.expand(&unescape_template(template), &mut out);
            out
        }
        None => matched.to_string(),
    })
}

/// Plans replacing every match of `query` in `within` (or the whole rope) with `template` (see
/// [`replacement_for`]), at most `limit` edits.
///
/// Nothing is changed here: the editor applies the returned plan as one undo group. If the plan is cancelled
/// it returns [`SearchOutcomeError::Cancelled`] and no edits, so a cancelled replace-all changes nothing.
pub fn plan_replace_all(
    rope: &Rope,
    query: &SearchQuery,
    template: &str,
    within: Option<Range<usize>>,
    cancel: &CancelToken,
    limit: usize,
) -> Result<ReplacePlan, SearchOutcomeError> {
    let Some(matcher) = Matcher::new(query)? else { return Ok(ReplacePlan::default()) };
    let template = if query.regex { unescape_template(template) } else { template.to_string() };
    let mut plan = ReplacePlan::default();
    scan(rope, &matcher, clamp_range(rope, within), cancel, |found| {
        if plan.edits.len() >= limit {
            plan.truncated = true;
            return ControlFlow::Break(());
        }
        let replacement = if query.regex {
            let mut out = String::new();
            // The match was just found at this place, so the groups are always there.
            let Some(caps) = matcher.regex.captures_at(found.hay, found.bytes.start) else {
                return ControlFlow::Continue(());
            };
            caps.expand(&template, &mut out);
            out
        } else {
            template.clone()
        };
        plan.edits.push((found.chars, replacement));
        ControlFlow::Continue(())
    })?;
    if cancel.is_cancelled() {
        return Err(SearchOutcomeError::Cancelled);
    }
    Ok(plan)
}

/// Recent search (or replace) strings, most recent first, without repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHistory {
    entries: VecDeque<String>,
    capacity: usize,
}

impl Default for SearchHistory {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}

impl SearchHistory {
    pub const DEFAULT_CAPACITY: usize = 50;

    pub fn new(capacity: usize) -> Self {
        Self { entries: VecDeque::new(), capacity }
    }

    /// Puts `entry` first, removing an earlier copy of it and the oldest entry past the capacity. Empty
    /// strings are not kept.
    pub fn push(&mut self, entry: &str) {
        if entry.is_empty() || self.capacity == 0 {
            return;
        }
        self.entries.retain(|e| e != entry);
        self.entries.push_front(entry.to_string());
        self.entries.truncate(self.capacity);
    }

    /// The entries, most recent first.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &str> + '_ {
        self.entries.iter().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// A search or a replace plan running on its own thread, on a clone of the rope. Dropping the job cancels it.
pub struct SearchJob<T> {
    cancel: CancelToken,
    rx: mpsc::Receiver<Result<T, SearchOutcomeError>>,
}

impl<T: Send + 'static> SearchJob<T> {
    fn spawn(f: impl FnOnce(&CancelToken) -> Result<T, SearchOutcomeError> + Send + 'static) -> Self {
        let cancel = CancelToken::new();
        let (tx, rx) = mpsc::channel();
        let token = cancel.clone();
        // If no thread can be started, the sender is dropped with the closure and the job reports
        // `Unavailable`.
        let _ = std::thread::Builder::new().name("editor-search".to_string()).spawn(move || {
            // The receiver is gone if the job was dropped: then nobody wants the result.
            let _ = tx.send(f(&token));
        });
        Self { cancel, rx }
    }

    /// The result, if the job has finished. It is handed over once; later calls return `None`.
    pub fn poll(&self) -> Option<Result<T, SearchOutcomeError>> {
        self.rx.try_recv().ok()
    }

    /// Asks the job to stop. It then finishes with [`SearchOutcomeError::Cancelled`] (unless it had already
    /// finished).
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Waits for the result.
    pub fn wait(self) -> Result<T, SearchOutcomeError> {
        self.rx.recv().unwrap_or(Err(SearchOutcomeError::Unavailable))
    }
}

impl SearchJob<SearchResults> {
    /// Starts [`find_all`] on its own thread. `rope` is a clone of the document's rope.
    pub fn spawn_find(rope: Rope, query: SearchQuery, within: Option<Range<usize>>, limit: usize) -> Self {
        Self::spawn(move |cancel| find_all(&rope, &query, within, cancel, limit))
    }
}

impl SearchJob<ReplacePlan> {
    /// Starts [`plan_replace_all`] on its own thread. `rope` is a clone of the document's rope.
    pub fn spawn_replace(
        rope: Rope,
        query: SearchQuery,
        template: String,
        within: Option<Range<usize>>,
        limit: usize,
    ) -> Self {
        Self::spawn(move |cancel| plan_replace_all(&rope, &query, &template, within, cancel, limit))
    }
}

impl<T> Drop for SearchJob<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_index_finds_the_match_under_the_cursor() {
        let m = vec![0..2, 2..4, 10..12];
        assert_eq!(match_index(&m, 0), Some(0));
        assert_eq!(match_index(&m, 2), Some(0));
        assert_eq!(match_index(&m, 3), Some(1));
        assert_eq!(match_index(&m, 5), None);
        assert_eq!(match_index(&m, 12), Some(2));
        assert_eq!(match_index(&m, 13), None);
    }

    #[test]
    fn template_escapes() {
        assert_eq!(unescape_template(r"a\nb\tc\\d\x"), "a\nb\tc\\d\\x");
    }
}
