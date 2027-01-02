// SPDX-License-Identifier: GPL-3.0-only
//! Find and replace over a document.
//!
//! Every position is a `char` index from the start of the document, like everywhere else in the editor.
//!
//! **How a search runs.** The searched range of the rope is copied into one `String`, with the characters just
//! before and after it: a match never takes them in, but `^`, `$` and word boundaries see them. The regex engine
//! runs over that string in segments of a few MiB, checking the [`CancelToken`] between segments and every few
//! hundred matches. Byte offsets are turned into `char` offsets in one forward pass. For a large document this
//! copy and the scan are meant to run off the UI thread on a clone of the rope (cheap: ropes share their nodes),
//! which is what [`SearchJob`] does.
//!
//! **Literal searches are exact.** A literal pattern (the default) is matched exactly as typed, Unicode-aware
//! when case is ignored, and a line break in it matches any line break in the text (`\n`, `\r\n` or `\r`), whole:
//! never half of a `\r\n`.
//! **Regex searches** use the `regex` crate's syntax with `^` and `$` per line (CRLF aware). A regex match
//! longer than [`REGEX_OVERLAP`] bytes that runs across a segment edge can be shortened or missed; nothing
//! people search for interactively comes close.
//!
//! **Replace all** is planned before anything changes: [`plan_replace_all`] returns every edit, in original
//! coordinates, and the editor applies the plan as one undo group. A cancelled or failed plan returns no
//! edits, so it can never be applied halfway.
//!
//! Document text is never logged and never part of an error.

use crate::text::Text;
use regex_automata::meta::{Config, Regex};
use regex_automata::{Anchored, Input};
use regex_syntax::ParserBuilder;
use regex_syntax::hir::{Hir, Look};
use ropey::Rope;
use std::cell::{Cell, RefCell};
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
/// The text a replace plan puts in may take at most this much memory.
const MAX_REPLACEMENT: usize = 256 * 1024 * 1024;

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
    /// Longer than [`MAX_PATTERN_LEN`].
    #[error("the search pattern is too long")]
    PatternTooLong,
    /// It would take too much memory to run.
    #[error("the search pattern is too complex")]
    PatternTooComplex,
}

/// Why a search or a replace plan produced no result.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SearchOutcomeError {
    #[error("the search was cancelled")]
    Cancelled,
    #[error(transparent)]
    Invalid(#[from] SearchError),
    /// The replacements together are longer than a plan may hold.
    #[error("the replacements are too long")]
    TooMuchText,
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
    /// How far past a segment a match may run, in bytes.
    overlap: usize,
}

fn build(source: &str, query: &SearchQuery) -> Result<Regex, SearchError> {
    let hir = ParserBuilder::new()
        .case_insensitive(!query.match_case)
        .multi_line(true)
        .crlf(true)
        .nest_limit(NEST_LIMIT)
        .build()
        .parse(source)
        .map_err(|e| SearchError::InvalidPattern(e.to_string()))?;
    let hir = if query.whole_word {
        // Part of the pattern, so no time goes to matches that start or end inside a word.
        Hir::concat(vec![Hir::look(Look::WordStartHalfUnicode), hir, Hir::look(Look::WordEndHalfUnicode)])
    } else {
        hir
    };
    let config = Config::new().nfa_size_limit(Some(SIZE_LIMIT)).hybrid_cache_capacity(DFA_SIZE_LIMIT);
    Regex::builder().configure(config).build_from_hir(&hir).map_err(|_| SearchError::PatternTooComplex)
}

impl Matcher {
    fn new(query: &SearchQuery) -> Result<Option<Self>, SearchError> {
        if query.pattern.is_empty() {
            return Ok(None);
        }
        if query.pattern.len() > MAX_PATTERN_LEN {
            return Err(SearchError::PatternTooLong);
        }
        let (source, overlap) = if query.regex {
            (query.pattern.clone(), REGEX_OVERLAP)
        } else {
            // Every char takes at most 4 bytes, whatever its case, and a line break at most 2.
            (literal_source(&query.pattern), query.pattern.chars().count() * 4 + 16)
        };
        let regex = build(&source, query)?;
        Ok(Some(Self { regex, overlap }))
    }
}

/// The regex for a literal pattern: escaped, with each line break matching any line break. `^` and `$` don't
/// match between a `\r` and its `\n`, which keeps half of one from counting as a break.
fn literal_source(pattern: &str) -> String {
    let normalized = pattern.replace("\r\n", "\n").replace('\r', "\n");
    normalized.split('\n').map(regex_syntax::escape).collect::<Vec<_>>().join(r"(?:\r\n|$\n|\r^)")
}

/// A text as a regex that matches exactly it.
pub fn escape(text: &str) -> String {
    regex_syntax::escape(text)
}

/// One match, as the scan hands it over.
struct Found<'h> {
    chars: Range<usize>,
    /// What was searched, with what is around it, and where in it the match is, for capture groups.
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
    let (s, inside) = with_context(rope, &range);
    let end = inside.end;
    let mut pos = inside.start;
    let mut counter = CharCounter { s: &s, byte: pos, chars: range.start };
    let mut seen = 0usize;
    while pos < end {
        let seg_end = ceil_boundary(&s, pos.saturating_add(SEGMENT)).min(end);
        let window = pos..ceil_boundary(&s, seg_end.saturating_add(matcher.overlap)).min(end);
        let mut found = matcher.regex.find(Input::new(&s).span(window.clone()));
        if let Some(m) = found.filter(|m| m.end() == window.end && window.end < end) {
            // It reaches the end of the window and may go on after it.
            found = matcher.regex.find(Input::new(&s).span(m.start()..end)).or(found);
        }
        // One that starts past the segment was found with less to see ahead than it should have.
        let Some(m) = found.filter(|m| m.start() < seg_end) else {
            pos = seg_end;
            if cancel.is_cancelled() {
                return Err(SearchOutcomeError::Cancelled);
            }
            continue;
        };
        seen += 1;
        if seen.is_multiple_of(CHECK_EVERY) && cancel.is_cancelled() {
            return Err(SearchOutcomeError::Cancelled);
        }
        if m.is_empty() {
            pos = m.start() + next_char_len(&s, m.start());
            continue;
        }
        pos = m.end();
        let chars = counter.chars_at(m.start())..counter.chars_at(m.end());
        if f(Found { chars, hay: &s, bytes: m.range() }).is_break() {
            break;
        }
    }
    // Stopped while the last of it was searched: what was found may not be all.
    if cancel.is_cancelled() { Err(SearchOutcomeError::Cancelled) } else { Ok(()) }
}

/// A range of the text with the characters beside it, and where in that the range is, in bytes.
fn with_context(rope: &Rope, range: &Range<usize>) -> (String, Range<usize>) {
    let from = range.start.saturating_sub(1);
    let to = range.end.saturating_add(1).min(rope.len_chars());
    let byte = |p: usize| rope.char_to_byte(p) - rope.char_to_byte(from);
    (rope.slice(from..to).to_string(), byte(range.start)..byte(range.end))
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

/// What replaces the match of `query` at `range`, given the user's `template`.
///
/// In regex mode, `$1`, `${1}`, `${name}` and `$$` refer to capture groups (as in `regex::Captures::expand`;
/// write `${1}a`, since `$1a` names a group called `1a`), and `\n`, `\t`, `\\` are a line break, a tab and a
/// backslash. In literal mode the template is used as it is. Where the query doesn't match, the text stays.
pub fn replacement_at(
    text: &Text,
    range: Range<usize>,
    query: &SearchQuery,
    template: &str,
) -> Result<String, SearchOutcomeError> {
    if !query.regex {
        return Ok(template.to_string());
    }
    let Some(matcher) = Matcher::new(query)? else { return Ok(template.to_string()) };
    let range = clamp_range(text.rope(), Some(range));
    let (hay, inside) = with_context(text.rope(), &range);
    expand(&matcher, &hay, inside.clone(), &unescape_template(template), MAX_REPLACEMENT)
        .map(|new| new.unwrap_or_else(|| hay.get(inside).unwrap_or_default().to_string()))
}

/// The template with the groups of the match at `bytes` put in. `None` when there is no such match.
fn expand(
    matcher: &Matcher,
    hay: &str,
    bytes: Range<usize>,
    template: &str,
    room: usize,
) -> Result<Option<String>, SearchOutcomeError> {
    // The most it can come to, before any of it is written: every group is at most the whole match.
    let groups = template.bytes().filter(|b| *b == b'$').count();
    if groups.saturating_mul(bytes.len()).saturating_add(template.len()) > room {
        return Err(SearchOutcomeError::TooMuchText);
    }
    let mut caps = matcher.regex.create_captures();
    matcher.regex.captures(Input::new(hay).span(bytes).anchored(Anchored::Yes), &mut caps);
    if !caps.is_match() {
        return Ok(None);
    }
    let mut out = String::new();
    caps.interpolate_string_into(hay, template, &mut out);
    Ok(Some(out))
}

/// Plans replacing every match of `query` in `within` (or the whole rope) with `template` (see
/// [`replacement_at`]), at most `limit` edits and 256 MiB of text put in.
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
    let mut room = MAX_REPLACEMENT;
    let mut failed = None;
    scan(rope, &matcher, clamp_range(rope, within), cancel, |found| {
        if plan.edits.len() >= limit {
            plan.truncated = true;
            return ControlFlow::Break(());
        }
        let replacement = if query.regex {
            match expand(&matcher, found.hay, found.bytes, &template, room) {
                Ok(Some(new)) => new,
                // It was just found there.
                Ok(None) => return ControlFlow::Continue(()),
                Err(e) => {
                    failed = Some(e);
                    return ControlFlow::Break(());
                }
            }
        } else if template.len() > room {
            failed = Some(SearchOutcomeError::TooMuchText);
            return ControlFlow::Break(());
        } else {
            template.clone()
        };
        room -= replacement.len();
        plan.edits.push((found.chars, replacement));
        ControlFlow::Continue(())
    })?;
    failed.map_or(Ok(plan), Err)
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
    /// The result, or that there is none, from when it was first seen until it is handed over.
    here: RefCell<Option<Result<T, SearchOutcomeError>>>,
    /// It was handed over.
    over: Cell<bool>,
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
        Self { cancel, rx, here: RefCell::new(None), over: Cell::new(false) }
    }

    /// The result, if the job has finished. It is handed over once; later calls return `None`. A job whose thread
    /// died, or never started, ends with [`SearchOutcomeError::Unavailable`].
    pub fn poll(&self) -> Option<Result<T, SearchOutcomeError>> {
        if self.over.get() || !self.is_finished() {
            return None;
        }
        self.over.set(true);
        self.here.take()
    }

    /// Whether the job has finished. Nothing is handed over by looking: [`SearchJob::poll`] and
    /// [`SearchJob::wait`] still give the result.
    pub fn is_finished(&self) -> bool {
        if self.over.get() {
            return true;
        }
        let mut here = self.here.borrow_mut();
        if here.is_none() {
            *here = match self.rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(SearchOutcomeError::Unavailable)),
            };
        }
        here.is_some()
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
        if let Some(r) = self.here.take() {
            return r;
        }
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

    /// Cancelled in the middle, by the search's own first match: nothing depends on how fast anything is.
    #[test]
    fn cancelled_in_the_middle_it_gives_nothing() {
        let rope = Rope::from_str(&"word ".repeat(10));
        let matcher = Matcher::new(&SearchQuery::literal("word")).unwrap().unwrap();
        let cancel = CancelToken::new();
        let mut seen = 0;
        let r = scan(&rope, &matcher, 0..rope.len_chars(), &cancel, |_| {
            seen += 1;
            cancel.cancel();
            ControlFlow::Continue(())
        });
        assert_eq!((r, seen > 0), (Err(SearchOutcomeError::Cancelled), true));
    }

    #[test]
    fn a_job_cancelled_while_running_plans_nothing() {
        let (started, wait_started) = mpsc::channel();
        let (go_on, wait_go_on) = mpsc::channel();
        let job = SearchJob::spawn(move |cancel| {
            started.send(()).unwrap();
            wait_go_on.recv().unwrap();
            plan_replace_all(&Rope::from_str("a"), &SearchQuery::literal("a"), "b", None, cancel, 9)
        });
        wait_started.recv().unwrap();
        assert!(!job.is_finished(), "it is still held");
        job.cancel();
        go_on.send(()).unwrap();
        assert_eq!(job.wait(), Err(SearchOutcomeError::Cancelled));
    }

    #[test]
    fn a_job_that_dies_says_so_once() {
        let job: SearchJob<()> = SearchJob::spawn(|_| std::panic::resume_unwind(Box::new(())));
        let result = loop {
            if let Some(r) = job.poll() {
                break r;
            }
            std::thread::yield_now();
        };
        assert_eq!(result, Err(SearchOutcomeError::Unavailable));
        assert!(job.is_finished() && job.poll().is_none());
    }

    #[test]
    fn template_escapes() {
        assert_eq!(unescape_template(r"a\nb\tc\\d\x"), "a\nb\tc\\d\\x");
    }
}
