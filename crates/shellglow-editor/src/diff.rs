// SPDX-License-Identifier: GPL-3.0-only
//! Line-based comparison of two texts, with no UI and no protocol.
//!
//! The engine takes contents in memory only, never paths. Each side is split into lines that keep their own
//! line break (LF, CRLF or CR); a final line without a break is a line too, and an empty text has no lines.
//! Lines are compared by a normalised key (see [`DiffOptions`]), while every result refers to the original
//! line indices, so a viewer can show the texts exactly as they are.
//!
//! The work is bounded: past [`DiffOptions::max_lines`] lines on a side, or once the deadline passes, the
//! result is still a correct line diff, only coarser, and [`DiffResult::degraded`] says why. Contents are
//! untrusted and are never logged.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use similar::DiffTag;
use similar::algorithms::Capture;
use unicode_segmentation::UnicodeSegmentation;

use crate::text::Text;

/// Which whitespace differences to ignore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WhitespaceMode {
    /// Whitespace counts.
    #[default]
    None,
    /// Whitespace at the end of a line (before its break) is ignored.
    Trailing,
    /// All whitespace inside a line is ignored, so `a b` equals `ab` and `a  b`.
    All,
}

/// The line matching algorithm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Algorithm {
    #[default]
    Myers,
    Patience,
}

impl Algorithm {
    fn similar(self) -> similar::Algorithm {
        match self {
            Self::Myers => similar::Algorithm::Myers,
            Self::Patience => similar::Algorithm::Patience,
        }
    }
}

/// How to compare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffOptions {
    pub ignore_whitespace: WhitespaceMode,
    pub ignore_case: bool,
    /// When set, `a\r\n`, `a\n`, `a\r` and a final `a` with no break are equal.
    pub ignore_line_endings: bool,
    /// Work out the changed characters of each modified line.
    pub inline: bool,
    pub algorithm: Algorithm,
    /// Past this many lines on either side the diff is coarser and marked [`Degraded::TooLarge`].
    pub max_lines: usize,
    /// Lines longer than this (in chars, on either side) get no inline ranges.
    pub max_inline_line_chars: usize,
    /// How long the comparison may take before it settles for a coarser result.
    pub timeout: Option<Duration>,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            ignore_whitespace: WhitespaceMode::None,
            ignore_case: false,
            ignore_line_endings: false,
            inline: true,
            algorithm: Algorithm::Myers,
            max_lines: 200_000,
            max_inline_line_chars: 2_000,
            timeout: Some(Duration::from_secs(2)),
        }
    }
}

/// Why a result is coarser than it could be. It is still correct: applying it turns one side into the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Degraded {
    /// A side had more than [`DiffOptions::max_lines`] lines.
    TooLarge,
    /// The deadline passed.
    TimedOut,
}

/// What a hunk does to the old text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    /// Lines only in the new text.
    Added,
    /// Lines only in the old text.
    Removed,
    /// Old lines replaced by new ones.
    Modified,
}

/// One line of a hunk: an old line, a new line, or a pair of them in a modified hunk.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LinePair {
    pub old: Option<usize>,
    pub new: Option<usize>,
    /// The changed `char` ranges within the old line's text (without its break), on grapheme boundaries.
    pub inline_old: Vec<Range<usize>>,
    /// The changed `char` ranges within the new line's text (without its break), on grapheme boundaries.
    pub inline_new: Vec<Range<usize>>,
}

/// A run of changed lines between two runs of equal ones.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hunk {
    /// Old line indices.
    pub old: Range<usize>,
    /// New line indices.
    pub new: Range<usize>,
    pub kind: ChangeKind,
    /// In order: the i-th old line is paired with the i-th new line, and the rest of the longer side follows
    /// on its own.
    pub lines: Vec<LinePair>,
}

/// The comparison of two texts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffResult {
    pub old_lines: usize,
    pub new_lines: usize,
    pub hunks: Vec<Hunk>,
    /// Equal under the options used (so not necessarily byte for byte).
    pub identical: bool,
    pub degraded: Option<Degraded>,
}

/// How a side-by-side row looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Equal,
    Added,
    Removed,
    Modified,
}

/// One visual line of a side-by-side view: what each pane shows on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub kind: RowKind,
    /// The hunk this row belongs to, if it is not an equal row.
    pub hunk: Option<usize>,
}

/// Which way to apply a hunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ApplyDirection {
    /// Edit the new text so this hunk takes the old side's text: reverts the change in the new document.
    OldToNew,
    /// Edit the old text so this hunk takes the new side's text: copies the change into the old document.
    NewToOld,
}

/// One side of a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Old,
    New,
}

/// One replacement in a target text, to be applied as a single undoable edit.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HunkEdit {
    /// A `char` range in the target text.
    pub range: Range<usize>,
    pub text: String,
}

/// Counts of changed lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DiffStats {
    /// New lines with no old counterpart.
    pub added: usize,
    /// Old lines with no new counterpart.
    pub removed: usize,
    /// Old lines replaced by a paired new line.
    pub modified: usize,
    pub hunks: usize,
}

/// A line of one side: its text without the break, the break itself, and where it starts in `char`s.
#[derive(Clone, Copy, Debug)]
struct Line<'a> {
    text: &'a str,
    brk: &'a str,
    start: usize,
}

/// The lines of a text plus its length in `char`s.
struct Lines<'a> {
    lines: Vec<Line<'a>>,
    len_chars: usize,
}

impl<'a> Lines<'a> {
    fn split(s: &'a str) -> Self {
        let bytes = s.as_bytes();
        let mut lines = Vec::new();
        let mut start = 0usize;
        let mut chars = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            let next = match bytes.get(i) {
                Some(b'\n') => i + 1,
                Some(b'\r') if bytes.get(i + 1) == Some(&b'\n') => i + 2,
                Some(b'\r') => i + 1,
                _ => {
                    i += 1;
                    continue;
                }
            };
            let text = s.get(start..i).unwrap_or("");
            let brk = s.get(i..next).unwrap_or("");
            lines.push(Line { text, brk, start: chars });
            chars += text.chars().count() + brk.len();
            start = next;
            i = next;
        }
        if start < bytes.len() {
            let text = s.get(start..).unwrap_or("");
            lines.push(Line { text, brk: "", start: chars });
            chars += text.chars().count();
        }
        Self { lines, len_chars: chars }
    }

    fn len(&self) -> usize {
        self.lines.len()
    }

    /// The `char` offset where line `i` starts; the text's length for `i` at or past the end.
    fn char_start(&self, i: usize) -> usize {
        self.lines.get(i).map_or(self.len_chars, |l| l.start)
    }

    fn char_range(&self, lines: &Range<usize>) -> Range<usize> {
        self.char_start(lines.start)..self.char_start(lines.end)
    }

    /// The text of lines `range`, with their breaks.
    fn concat(&self, range: &Range<usize>) -> String {
        let mut out = String::new();
        for l in self.lines.get(range.clone()).unwrap_or(&[]) {
            out.push_str(l.text);
            out.push_str(l.brk);
        }
        out
    }

    fn ends_with_break(&self) -> bool {
        self.lines.last().is_none_or(|l| !l.brk.is_empty())
    }
}

fn key<'a>(line: &Line<'a>, o: &DiffOptions) -> Cow<'a, str> {
    let text: Cow<'a, str> = match o.ignore_whitespace {
        WhitespaceMode::None => Cow::Borrowed(line.text),
        WhitespaceMode::Trailing => Cow::Borrowed(line.text.trim_end()),
        WhitespaceMode::All => {
            if line.text.chars().any(char::is_whitespace) {
                Cow::Owned(line.text.chars().filter(|c| !c.is_whitespace()).collect())
            } else {
                Cow::Borrowed(line.text)
            }
        }
    };
    let text = if o.ignore_case && text.chars().any(|c| c.to_lowercase().ne(std::iter::once(c))) {
        Cow::Owned(text.to_lowercase())
    } else {
        text
    };
    if o.ignore_line_endings || line.brk.is_empty() {
        text
    } else {
        let mut s = text.into_owned();
        s.push_str(line.brk);
        Cow::Owned(s)
    }
}

/// Maps each line to a small id, equal ids for equal keys, so the diff compares integers.
fn intern<'a>(old: &Lines<'a>, new: &Lines<'a>, o: &DiffOptions) -> (Vec<u32>, Vec<u32>) {
    let mut ids: HashMap<Cow<'a, str>, u32> = HashMap::new();
    let mut id_of = |l: &Line<'a>| {
        let next = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        *ids.entry(key(l, o)).or_insert(next)
    };
    let a = old.lines.iter().map(&mut id_of).collect();
    let b = new.lines.iter().map(&mut id_of).collect();
    (a, b)
}

type Region = (Range<usize>, Range<usize>);

/// The changed regions of `a[ar]` against `b[br]`, in order, and how many items matched.
///
/// The regions are the gaps between the equal runs the algorithm finds, and each run is checked before it is
/// used (it must lie past the previous one and really be equal), so the result is correct whatever the
/// algorithm reports; ops are captured raw, as compacting them can misplace a deletion's new index.
fn gaps<T: Eq + std::hash::Hash + Ord>(
    alg: similar::Algorithm,
    a: &[T],
    ar: Range<usize>,
    b: &[T],
    br: Range<usize>,
    deadline: Option<Instant>,
) -> (Vec<Region>, usize) {
    let mut capture = Capture::new();
    let _ = similar::algorithms::diff_deadline(alg, &mut capture, a, ar.clone(), b, br.clone(), deadline);
    let (mut co, mut cn) = (ar.start, br.start);
    let mut out: Vec<Region> = Vec::new();
    let mut matched = 0usize;
    let gap = |out: &mut Vec<Region>, old: Range<usize>, new: Range<usize>| {
        if !old.is_empty() || !new.is_empty() {
            out.push((old, new));
        }
    };
    for op in capture.into_ops() {
        let (tag, r_old, r_new) = op.as_tag_tuple();
        if tag != DiffTag::Equal
            || r_old.start < co
            || r_new.start < cn
            || r_old.end > ar.end
            || r_new.end > br.end
        {
            continue;
        }
        let same = a.get(r_old.clone()).zip(b.get(r_new.clone())).is_some_and(|(x, y)| x == y);
        if !same || r_old.is_empty() {
            continue;
        }
        gap(&mut out, co..r_old.start, cn..r_new.start);
        matched += r_old.len();
        co = r_old.end;
        cn = r_new.end;
    }
    gap(&mut out, co..ar.end, cn..br.end);
    (out, matched)
}

/// Changed regions `(old lines, new lines)`, in order, with equal runs between them, and whether they were matched
/// line by line at all.
fn changes(
    a: &[u32],
    b: &[u32],
    o: &DiffOptions,
    deadline: Option<Instant>,
) -> (Vec<Region>, Option<Degraded>, bool) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(a.len().min(b.len()) - prefix)
        .take_while(|(x, y)| x == y)
        .count();
    let old_mid = prefix..a.len() - suffix;
    let new_mid = prefix..b.len() - suffix;
    if old_mid.is_empty() && new_mid.is_empty() {
        return (Vec::new(), None, true);
    }
    let too_large = a.len() > o.max_lines || b.len() > o.max_lines;
    let degraded = too_large.then_some(Degraded::TooLarge);
    if old_mid.is_empty() || new_mid.is_empty() || old_mid.len() > o.max_lines || new_mid.len() > o.max_lines
    {
        // A pure insertion or deletion, or too much to match line by line: one region.
        return (vec![(old_mid, new_mid)], degraded, false);
    }
    let (out, _) = gaps(o.algorithm.similar(), a, old_mid, b, new_mid, deadline);
    let timed_out = deadline.is_some_and(|d| Instant::now() >= d);
    (out, degraded.or(timed_out.then_some(Degraded::TimedOut)), true)
}

/// Graphemes of `s`, and the `char` offset where each starts plus the total at the end.
fn grapheme_bounds(s: &str) -> (Vec<&str>, Vec<usize>) {
    let gs: Vec<&str> = s.graphemes(true).collect();
    let mut starts = Vec::with_capacity(gs.len() + 1);
    let mut at = 0usize;
    for g in &gs {
        starts.push(at);
        at += g.chars().count();
    }
    starts.push(at);
    (gs, starts)
}

fn push_range(out: &mut Vec<Range<usize>>, starts: &[usize], r: Range<usize>) {
    if r.is_empty() {
        return;
    }
    let (Some(&s), Some(&e)) = (starts.get(r.start), starts.get(r.end)) else { return };
    match out.last_mut() {
        Some(last) if last.end == s => last.end = e,
        _ => out.push(s..e),
    }
}

fn whole_line(starts: &[usize]) -> Vec<Range<usize>> {
    match starts.last() {
        Some(&end) if end > 0 => std::iter::once(0..end).collect(),
        _ => Vec::new(),
    }
}

/// The changed `char` ranges of two lines, on grapheme boundaries.
fn inline_ranges(a: &str, b: &str, deadline: Option<Instant>) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (ga, sa) = grapheme_bounds(a);
    let (gb, sb) = grapheme_bounds(b);
    let (regions, equal) = gaps(similar::Algorithm::Myers, &ga, 0..ga.len(), &gb, 0..gb.len(), deadline);
    let mut ra = Vec::new();
    let mut rb = Vec::new();
    for (r_old, r_new) in regions {
        push_range(&mut ra, &sa, r_old);
        push_range(&mut rb, &sb, r_new);
    }
    // Lines that share little are shown as changed throughout, rather than as confetti.
    if equal * 3 < ga.len().max(gb.len()) {
        return (whole_line(&sa), whole_line(&sb));
    }
    (ra, rb)
}

/// Compares two texts.
pub fn diff(old: &str, new: &str, options: &DiffOptions) -> DiffResult {
    let deadline = options.timeout.and_then(|t| Instant::now().checked_add(t));
    let a = Lines::split(old);
    let b = Lines::split(new);
    let (ka, kb) = intern(&a, &b, options);
    let (regions, mut degraded, matched) = changes(&ka, &kb, options, deadline);
    drop((ka, kb));
    let fits = |s: &str| {
        s.len() <= options.max_inline_line_chars || s.chars().count() <= options.max_inline_line_chars
    };
    let mut hunks = Vec::with_capacity(regions.len());
    for (ro, rn) in regions {
        let kind = match (ro.is_empty(), rn.is_empty()) {
            (true, _) => ChangeKind::Added,
            (_, true) => ChangeKind::Removed,
            _ => ChangeKind::Modified,
        };
        let n = ro.len().max(rn.len());
        let mut lines = Vec::with_capacity(n);
        for i in 0..n {
            let old_i = (i < ro.len()).then_some(ro.start + i);
            let new_i = (i < rn.len()).then_some(rn.start + i);
            let mut pair = LinePair { old: old_i, new: new_i, ..LinePair::default() };
            // Lines only paired by number say nothing about each other.
            if let (true, Some(oi), Some(ni)) = (options.inline && matched, old_i, new_i) {
                let lo = a.lines.get(oi).map_or("", |l| l.text);
                let ln = b.lines.get(ni).map_or("", |l| l.text);
                if fits(lo) && fits(ln) {
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        degraded = degraded.or(Some(Degraded::TimedOut));
                    } else {
                        (pair.inline_old, pair.inline_new) = inline_ranges(lo, ln, deadline);
                    }
                }
            }
            lines.push(pair);
        }
        hunks.push(Hunk { old: ro, new: rn, kind, lines });
    }
    DiffResult { old_lines: a.len(), new_lines: b.len(), identical: hunks.is_empty(), hunks, degraded }
}

/// Compares two documents.
pub fn diff_text(old: &Text, new: &Text, options: &DiffOptions) -> DiffResult {
    diff(&old.to_string(), &new.to_string(), options)
}

/// The first row of the next hunk after `from_row`.
pub fn next_hunk(rows: &[Row], from_row: usize) -> Option<usize> {
    hunk_starts(rows).find(|&r| r > from_row)
}

/// The first row of the hunk before `from_row`; from inside a hunk, that hunk's first row.
pub fn prev_hunk(rows: &[Row], from_row: usize) -> Option<usize> {
    hunk_starts(rows).take_while(|&r| r < from_row).last()
}

fn hunk_starts(rows: &[Row]) -> impl Iterator<Item = usize> + '_ {
    rows.iter().enumerate().filter_map(move |(i, r)| {
        let prev = i.checked_sub(1).and_then(|p| rows.get(p)).and_then(|p| p.hunk);
        (r.hunk.is_some() && r.hunk != prev).then_some(i)
    })
}

fn range_header(start: usize, count: usize) -> String {
    match count {
        0 => format!("{start},0"),
        1 => format!("{}", start + 1),
        _ => format!("{},{count}", start + 1),
    }
}

/// False for a line the format can't hold: one that ends with `\r` alone.
fn push_unified_line(out: &mut String, prefix: char, line: Option<&Line<'_>>) -> bool {
    let Some(l) = line else { return true };
    out.push(prefix);
    out.push_str(l.text);
    if l.brk.is_empty() {
        out.push_str("\n\\ No newline at end of file\n");
    } else {
        out.push_str(l.brk);
    }
    l.brk != "\r"
}

impl DiffResult {
    /// Side-by-side rows covering every line of both texts once, in order: equal lines side by side, and each
    /// hunk's pairs as in [`Hunk::lines`]. The rows come from the line indices alone; the texts are taken so
    /// the call matches the others.
    pub fn rows(&self, _old: &str, _new: &str) -> Vec<Row> {
        let mut rows = Vec::with_capacity(self.old_lines.max(self.new_lines));
        let (mut i, mut j) = (0usize, 0usize);
        let equal_until = |rows: &mut Vec<Row>, i: &mut usize, j: &mut usize, end_old: usize| {
            while *i < end_old {
                rows.push(Row { old: Some(*i), new: Some(*j), kind: RowKind::Equal, hunk: None });
                *i += 1;
                *j += 1;
            }
        };
        for (h, hunk) in self.hunks.iter().enumerate() {
            equal_until(&mut rows, &mut i, &mut j, hunk.old.start);
            for p in &hunk.lines {
                let kind = match (p.old, p.new) {
                    (Some(_), Some(_)) => RowKind::Modified,
                    (Some(_), None) => RowKind::Removed,
                    _ => RowKind::Added,
                };
                rows.push(Row { old: p.old, new: p.new, kind, hunk: Some(h) });
            }
            i = hunk.old.end;
            j = hunk.new.end;
        }
        equal_until(&mut rows, &mut i, &mut j, self.old_lines);
        rows
    }

    /// The first row of `hunk`.
    pub fn row_of_hunk(&self, rows: &[Row], hunk: usize) -> Option<usize> {
        rows.iter().position(|r| r.hunk == Some(hunk))
    }

    /// A unified diff, as `diff -u` writes it, with `context` equal lines around each change. Empty when the
    /// texts are identical. Line breaks are written as they are in the texts. `None` when a line in it ends with
    /// `\r` alone, as on old Macs: the format has no such lines, and `patch` would misread them.
    pub fn unified(
        &self,
        old: &str,
        new: &str,
        old_name: &str,
        new_name: &str,
        context: usize,
    ) -> Option<String> {
        if self.hunks.is_empty() {
            return Some(String::new());
        }
        let a = Lines::split(old);
        let b = Lines::split(new);
        let mut fits = true;
        let mut out = format!("--- {old_name}\n+++ {new_name}\n");
        let mut groups: Vec<Range<usize>> = Vec::new();
        for (h, hunk) in self.hunks.iter().enumerate() {
            let joins = groups
                .last()
                .and_then(|g| self.hunks.get(g.end.saturating_sub(1)))
                .is_some_and(|last| hunk.old.start.saturating_sub(last.old.end) <= context.saturating_mul(2));
            match groups.last_mut() {
                Some(g) if joins => g.end = h + 1,
                _ => groups.push(h..h + 1),
            }
        }
        for g in groups {
            let hunks = self.hunks.get(g).unwrap_or(&[]);
            let (Some(first), Some(last)) = (hunks.first(), hunks.last()) else { continue };
            let old_start = first.old.start.saturating_sub(context);
            let new_start = first.new.start.saturating_sub(first.old.start - old_start);
            let old_end = last.old.end.saturating_add(context).min(a.len());
            let new_end = last.new.end + (old_end.saturating_sub(last.old.end));
            out.push_str(&format!(
                "@@ -{} +{} @@\n",
                range_header(old_start, old_end - old_start),
                range_header(new_start, new_end.saturating_sub(new_start))
            ));
            let mut at = old_start;
            for hunk in hunks {
                for i in at..hunk.old.start {
                    fits &= push_unified_line(&mut out, ' ', a.lines.get(i));
                }
                for i in hunk.old.clone() {
                    fits &= push_unified_line(&mut out, '-', a.lines.get(i));
                }
                for i in hunk.new.clone() {
                    fits &= push_unified_line(&mut out, '+', b.lines.get(i));
                }
                at = hunk.old.end;
            }
            for i in at..old_end {
                fits &= push_unified_line(&mut out, ' ', a.lines.get(i));
            }
        }
        fits.then_some(out)
    }

    /// The edit that makes one side's lines of `hunk` equal to the other side's. Apply several from the last
    /// hunk to the first, as each one shifts the text after it.
    pub fn hunk_edit(
        &self,
        hunk: usize,
        old: &str,
        new: &str,
        direction: ApplyDirection,
    ) -> Option<HunkEdit> {
        let h = self.hunks.get(hunk)?;
        let a = Lines::split(old);
        let b = Lines::split(new);
        let (target, target_lines, source, source_lines) = match direction {
            ApplyDirection::NewToOld => (&a, &h.old, &b, &h.new),
            ApplyDirection::OldToNew => (&b, &h.new, &a, &h.old),
        };
        let mut range = target.char_range(target_lines);
        let mut text = source.concat(source_lines);
        if !text.is_empty() {
            // With line endings ignored, the target's last line may lack a break the source has, or the other
            // way round: keep the lines apart.
            let brk = source_lines
                .start
                .checked_sub(1)
                .and_then(|i| source.lines.get(i))
                .map(|l| l.brk)
                .filter(|b| !b.is_empty())
                .unwrap_or("\n");
            if range.start == target.len_chars && range.start > 0 && !target.ends_with_break() {
                text.insert_str(0, brk);
            }
            if range.end < target.len_chars && !text.ends_with(['\n', '\r']) {
                text.push_str(brk);
            }
        }
        // A `\r` and a `\n` put side by side become one break: give each its own other half.
        let before = target_lines.start.checked_sub(1).and_then(|i| target.lines.get(i));
        let after_lf = target.lines.get(target_lines.end).is_some_and(|l| l.text.is_empty() && l.brk == "\n");
        let before_cr = before.is_some_and(|l| l.brk == "\r");
        if text.is_empty() {
            if before_cr && after_lf && !range.is_empty() {
                range.end += 1;
                text.push_str("\r\n");
            }
        } else {
            if before_cr && text.starts_with('\n') {
                text.insert(0, '\r');
            }
            if after_lf && text.ends_with('\r') {
                text.push('\n');
            }
        }
        Some(HunkEdit { range, text })
    }

    /// The text of one side of `hunk`, with line breaks, for copying.
    pub fn hunk_text(&self, hunk: usize, old: &str, new: &str, side: Side) -> String {
        let Some(h) = self.hunks.get(hunk) else { return String::new() };
        match side {
            Side::Old => Lines::split(old).concat(&h.old),
            Side::New => Lines::split(new).concat(&h.new),
        }
    }

    pub fn stats(&self) -> DiffStats {
        let mut s = DiffStats { hunks: self.hunks.len(), ..DiffStats::default() };
        for p in self.hunks.iter().flat_map(|h| &h.lines) {
            match (p.old, p.new) {
                (Some(_), Some(_)) => s.modified += 1,
                (Some(_), None) => s.removed += 1,
                (None, Some(_)) => s.added += 1,
                (None, None) => {}
            }
        }
        s
    }
}
