// SPDX-License-Identifier: GPL-3.0-only
//! Compare texts line by line.

use super::Cancel;
use crate::{Error, Result};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    pub ignore_case: bool,
    /// Treat any run of spaces as one, and ignore it at the start and end of lines.
    pub ignore_space: bool,
}

/// A stretch of lines that is the same on both sides, or differs. An empty range means "nothing there".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub same: bool,
    pub left: Range<usize>,
    pub right: Range<usize>,
}

/// Two texts cut into lines, and how they line up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub blocks: Vec<Block>,
    /// The texts were too different to line up exactly in reasonable time, so some lines that are on both
    /// sides may show as changed.
    pub rough: bool,
    /// Each text ends with a line break (or is empty).
    left_ends: bool,
    right_ends: bool,
}

fn cut(text: &str) -> (Vec<String>, bool) {
    (text.lines().map(String::from).collect(), text.is_empty() || text.ends_with('\n'))
}

/// Compare two texts line by line. Line endings are not compared.
pub fn diff(left: &str, right: &str, options: DiffOptions) -> Diff {
    let ((left, left_ends), (right, right_ends)) = (cut(left), cut(right));
    let (blocks, rough) = match blocks(&left, &right, options, None) {
        Ok(found) => found,
        // Without a stop button nothing cancels it; show everything as different all the same.
        Err(_) => (whole(left.len(), right.len()), true),
    };
    Diff { left, right, blocks, rough, left_ends, right_ends }
}

/// [`diff`], giving up as soon as `cancel` is pressed. Call it off the async threads: big texts take a while.
pub fn diff_until(left: &str, right: &str, options: DiffOptions, cancel: &Cancel) -> Result<Diff> {
    let ((left, left_ends), (right, right_ends)) = (cut(left), cut(right));
    let (blocks, rough) = blocks(&left, &right, options, Some(cancel))?;
    Ok(Diff { left, right, blocks, rough, left_ends, right_ends })
}

impl Diff {
    pub fn is_same(&self) -> bool {
        self.blocks.iter().all(|b| b.same)
    }
    /// The blocks that differ, in order.
    pub fn changes(&self) -> impl Iterator<Item = &Block> {
        self.blocks.iter().filter(|b| !b.same)
    }
    fn left_lines(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        self.left.get(range).unwrap_or_default().iter().map(String::as_str)
    }
    fn right_lines(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        self.right.get(range).unwrap_or_default().iter().map(String::as_str)
    }
}

fn whole(a: usize, b: usize) -> Vec<Block> {
    if a == 0 && b == 0 { Vec::new() } else { vec![Block { same: false, left: 0..a, right: 0..b }] }
}

/// What a line is compared by. Only the options that change it make a copy.
fn key(line: &str, options: DiffOptions) -> Cow<'_, str> {
    let mut key = Cow::Borrowed(line);
    if options.ignore_space {
        key = Cow::Owned(key.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    if options.ignore_case { Cow::Owned(key.to_lowercase()) } else { key }
}

/// Line up two lists of lines, as alternating same and different blocks, and whether it was cut short.
fn blocks(
    a: &[String],
    b: &[String],
    options: DiffOptions,
    cancel: Option<&Cancel>,
) -> Result<(Vec<Block>, bool)> {
    let mut ids: HashMap<Cow<'_, str>, u32> = HashMap::new();
    let (mut na, mut nb) = (Vec::with_capacity(a.len()), Vec::with_capacity(b.len()));
    for (lines, out) in [(a, &mut na), (b, &mut nb)] {
        for line in lines {
            let next = u32::try_from(ids.len()).unwrap_or(u32::MAX);
            out.push(*ids.entry(key(line, options)).or_insert(next));
        }
    }
    let (a, b) = (na, nb);
    let mut work = Work { left: MOST_WORK, cancel, rough: false };
    let pairs = line_up(&a, &b, &mut work)?;
    let mut out: Vec<Block> = Vec::new();
    let (mut x, mut y) = (0, 0);
    for (i, j) in pairs.into_iter().chain([(a.len(), b.len())]) {
        if x < i || y < j {
            out.push(Block { same: false, left: x..i, right: y..j });
        }
        if i == a.len() && j == b.len() {
            break;
        }
        let (next_i, next_j) = (i.saturating_add(1), j.saturating_add(1));
        match out.last_mut().filter(|last| last.same) {
            Some(last) => {
                last.left.end = next_i;
                last.right.end = next_j;
            }
            None => out.push(Block { same: true, left: i..next_i, right: j..next_j }),
        }
        (x, y) = (next_i, next_j);
    }
    Ok((out, work.rough))
}

/// How much one comparison may do before the rest is shown as different. Measured, it is a few seconds at
/// most, whatever the texts.
const MOST_WORK: u64 = 60_000_000;

/// What is left to spend, and the stop button.
struct Work<'a> {
    left: u64,
    cancel: Option<&'a Cancel>,
    /// Something was given up on.
    rough: bool,
}

impl Work<'_> {
    /// Spend `n`; false once there is not enough left.
    fn spend(&mut self, n: usize) -> bool {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        match self.left.checked_sub(n) {
            Some(rest) => {
                self.left = rest;
                true
            }
            None => {
                self.left = 0;
                self.rough = true;
                false
            }
        }
    }
    fn check(&self) -> Result<()> {
        match self.cancel {
            Some(c) if c.is_cancelled() => Err(Error::Cancelled),
            _ => Ok(()),
        }
    }
}

type Pairs = Vec<(usize, usize)>;

/// What is still to be done, kept in a list rather than by calling itself, so no text is too long for it.
enum Task {
    /// Line up these two stretches.
    Align(Range<usize>, Range<usize>),
    /// These lines match.
    Pair(usize, usize),
    /// So many lines match from here on both sides.
    Run(usize, usize, usize),
}

/// The positions of matching items, in order.
fn line_up(a: &[u32], b: &[u32], work: &mut Work<'_>) -> Result<Pairs> {
    let mut pairs = Vec::new();
    let mut todo = vec![Task::Align(0..a.len(), 0..b.len())];
    while let Some(task) = todo.pop() {
        let (mut ra, mut rb) = match task {
            Task::Pair(i, j) => {
                pairs.push((i, j));
                continue;
            }
            Task::Run(i, j, n) => {
                pairs.extend((0..n).map(|k| (i.saturating_add(k), j.saturating_add(k))));
                continue;
            }
            Task::Align(ra, rb) => (ra, rb),
        };
        work.check()?;
        while ra.start < ra.end && rb.start < rb.end && a.get(ra.start) == b.get(rb.start) {
            pairs.push((ra.start, rb.start));
            (ra.start, rb.start) = (ra.start + 1, rb.start + 1);
        }
        let mut tail = 0;
        while ra.start < ra.end && rb.start < rb.end && a.get(ra.end - 1) == b.get(rb.end - 1) {
            (ra.end, rb.end, tail) = (ra.end - 1, rb.end - 1, tail + 1);
        }
        if tail > 0 {
            todo.push(Task::Run(ra.end, rb.end, tail));
        }
        let (sa, sb) = (a.get(ra.clone()).unwrap_or_default(), b.get(rb.clone()).unwrap_or_default());
        if sa.is_empty() || sb.is_empty() {
            continue;
        }
        if let Some(found) = shortest(sa, sb, work)? {
            pairs.extend(found.into_iter().map(|(i, j)| (ra.start + i, rb.start + j)));
            continue;
        }
        // Too different for the exact method: hold on to the lines found once on each side, and line up
        // what is between them. Tasks are taken from the end, so they go in backwards.
        let anchors = unique_matches(sa, sb, work);
        let Some(&(last_i, last_j)) = anchors.last() else { continue };
        todo.push(Task::Align(ra.start + last_i + 1..ra.end, rb.start + last_j + 1..rb.end));
        for (n, &(i, j)) in anchors.iter().enumerate().rev() {
            let (from_i, from_j) = match n.checked_sub(1).and_then(|p| anchors.get(p)) {
                Some(&(pi, pj)) => (pi + 1, pj + 1),
                None => (0, 0),
            };
            todo.push(Task::Pair(ra.start + i, rb.start + j));
            todo.push(Task::Align(ra.start + from_i..ra.start + i, rb.start + from_j..rb.start + j));
        }
    }
    Ok(pairs)
}

/// The most differences the exact method looks for before giving up (its memory grows with the square).
const MOST_EDITS: usize = 3000;

/// Myers' method: the matches that leave the fewest differences, or nothing when there are too many.
fn shortest(a: &[u32], b: &[u32], work: &mut Work<'_>) -> Result<Option<Pairs>> {
    if a.len().abs_diff(b.len()) > MOST_EDITS {
        work.rough = true;
        return Ok(None);
    }
    // rows[d][i]: how far into `a` one gets with d differences on diagonal k = 2i - d.
    let mut rows: Vec<Vec<u32>> = Vec::new();
    let mut found = None;
    'search: for d in 0..=a.len().saturating_add(b.len()).min(MOST_EDITS) {
        work.check()?;
        let mut row = Vec::with_capacity(d + 1);
        let mut steps = d + 1;
        for i in 0..=d {
            let mut x = enter(&rows, d, i).map_or(0, |(x, _)| x);
            // y = x - k, and k = 2i - d; a diagonal above the corner has nothing on it.
            let Some(mut y) = (x + d).checked_sub(2 * i) else {
                row.push(u32::try_from(x).unwrap_or(u32::MAX));
                continue;
            };
            while let (Some(p), Some(q)) = (a.get(x), b.get(y))
                && p == q
            {
                (x, y, steps) = (x + 1, y + 1, steps + 1);
            }
            row.push(u32::try_from(x).unwrap_or(u32::MAX));
            if x == a.len() && y == b.len() {
                found = Some((d, i));
                rows.push(row);
                break 'search;
            }
        }
        rows.push(row);
        if !work.spend(steps) {
            return Ok(None);
        }
    }
    let Some((mut d, mut i)) = found else {
        work.rough = true;
        return Ok(None);
    };
    let mut pairs = Vec::new();
    let mut x = a.len();
    loop {
        let entered = enter(&rows, d, i);
        let from = entered.map_or(0, |(x, _)| x);
        while x > from {
            x -= 1;
            let Some(y) = (x + d).checked_sub(2 * i) else { return Ok(None) };
            pairs.push((x, y));
        }
        let Some((_, above)) = entered else { break };
        // Step back over one difference.
        if !above {
            let (Some(back_x), Some(back_i)) = (x.checked_sub(1), i.checked_sub(1)) else { return Ok(None) };
            (x, i) = (back_x, back_i);
        }
        let Some(back_d) = d.checked_sub(1) else { return Ok(None) };
        d = back_d;
    }
    pairs.reverse();
    Ok(Some(pairs))
}

/// Where diagonal `i` of row `d` starts, and whether it was reached by taking an item of `b`.
fn enter(rows: &[Vec<u32>], d: usize, i: usize) -> Option<(usize, bool)> {
    let before = rows.get(d.checked_sub(1)?)?;
    let above = before.get(i).map(|x| *x as usize);
    let beside = i.checked_sub(1).and_then(|i| before.get(i)).map(|x| *x as usize);
    match (above, beside) {
        (Some(above), Some(beside)) if beside < above => Some((above, true)),
        (_, Some(beside)) => Some((beside + 1, false)),
        (Some(above), None) => Some((above, true)),
        (None, None) => None,
    }
}

/// Items found exactly once on each side, kept where they are in the same order on both.
fn unique_matches(a: &[u32], b: &[u32], work: &mut Work<'_>) -> Pairs {
    if !work.spend(a.len().saturating_add(b.len())) {
        return Vec::new();
    }
    let mut seen: HashMap<u32, (usize, usize, usize, usize)> = HashMap::new();
    for (i, item) in a.iter().enumerate() {
        let entry = seen.entry(*item).or_default();
        (entry.0, entry.1) = (entry.0.saturating_add(1), i);
    }
    for (j, item) in b.iter().enumerate() {
        let entry = seen.entry(*item).or_default();
        (entry.2, entry.3) = (entry.2.saturating_add(1), j);
    }
    let mut all: Pairs =
        seen.into_values().filter(|s| s.0 == 1 && s.2 == 1).map(|(_, i, _, j)| (i, j)).collect();
    all.sort_unstable();
    // Longest run of growing right positions.
    let mut ends: Vec<usize> = Vec::new(); // best last element (index into `all`) for each length
    let mut before: Vec<Option<usize>> = Vec::with_capacity(all.len());
    let right = |at: &usize| all.get(*at).map_or(usize::MAX, |p| p.1);
    for (at, (_, j)) in all.iter().enumerate() {
        let place = ends.partition_point(|end| right(end) < *j);
        before.push(place.checked_sub(1).and_then(|p| ends.get(p)).copied());
        match ends.get_mut(place) {
            Some(end) => *end = at,
            None => ends.push(at),
        }
    }
    let mut run = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied();
    while let Some(n) = at {
        run.extend(all.get(n).copied());
        at = before.get(n).copied().flatten();
    }
    run.reverse();
    run
}

/// The usual patch format, with `context` unchanged lines around each change. Empty when nothing differs.
pub fn unified(diff: &Diff, left_name: &str, right_name: &str, context: usize) -> String {
    let changes: Vec<&Block> = diff.changes().collect();
    let ends_differ = diff.left_ends != diff.right_ends;
    if changes.is_empty() && !ends_differ {
        return String::new();
    }
    let near = context.saturating_mul(2);
    let mut out = format!("--- {left_name}\n+++ {right_name}\n");
    let mut groups: Vec<Vec<&Block>> = Vec::new();
    for change in changes {
        match groups.last_mut() {
            Some(group)
                if group.last().is_some_and(|l| change.left.start.saturating_sub(l.left.end) <= near) =>
            {
                group.push(change);
            }
            _ => groups.push(vec![change]),
        }
    }
    // A missing line break at the very end is a change of the last line.
    let (a_end, b_end) = (diff.left.len(), diff.right.len());
    let last_line =
        Block { same: false, left: a_end.saturating_sub(1)..a_end, right: b_end.saturating_sub(1)..b_end };
    if ends_differ && !diff.blocks.last().is_some_and(|b| !b.same) {
        match groups.last_mut() {
            Some(group)
                if group.last().is_some_and(|l| last_line.left.start.saturating_sub(l.left.end) <= near) =>
            {
                group.push(&last_line);
            }
            _ => groups.push(vec![&last_line]),
        }
    }
    for group in groups {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { continue };
        let before = first.left.start.min(context);
        let after = a_end.saturating_sub(last.left.end).min(context);
        let (l, r) = (
            first.left.start.saturating_sub(before)..last.left.end.saturating_add(after),
            first.right.start.saturating_sub(before)..last.right.end.saturating_add(after),
        );
        let side = |r: &Range<usize>| {
            let start = if r.is_empty() { r.start } else { r.start.saturating_add(1) };
            if r.len() == 1 { start.to_string() } else { format!("{start},{}", r.len()) }
        };
        out.push_str(&format!("@@ -{} +{} @@\n", side(&l), side(&r)));
        let mut add = |mark: char, line: &str, last_without_break: bool| {
            out.push(mark);
            out.push_str(line);
            out.push_str(if last_without_break { "\n\\ No newline at end of file\n" } else { "\n" });
        };
        let mut at = l.start;
        let no_break_a = |n: usize| n.saturating_add(1) == a_end && !diff.left_ends;
        let no_break_b = |n: usize| n.saturating_add(1) == b_end && !diff.right_ends;
        for change in group {
            for (line, n) in diff.left_lines(at..change.left.start).zip(at..) {
                add(' ', line, no_break_a(n));
            }
            for (line, n) in diff.left_lines(change.left.clone()).zip(change.left.start..) {
                add('-', line, no_break_a(n));
            }
            for (line, n) in diff.right_lines(change.right.clone()).zip(change.right.start..) {
                add('+', line, no_break_b(n));
            }
            at = change.left.end;
        }
        for (line, n) in diff.left_lines(at..l.end).zip(at..) {
            add(' ', line, no_break_a(n));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(left: &str, right: &str) -> Diff {
        diff(left, right, DiffOptions::default())
    }

    /// Every block lines up, and the lines said to be the same are.
    fn check(left: &str, right: &str) -> Diff {
        let d = plain(left, right);
        let (mut x, mut y) = (0, 0);
        for block in &d.blocks {
            assert_eq!((block.left.start, block.right.start), (x, y));
            assert!(!block.left.is_empty() || !block.right.is_empty());
            if block.same {
                assert_eq!(d.left[block.left.clone()], d.right[block.right.clone()]);
            }
            (x, y) = (block.left.end, block.right.end);
        }
        assert_eq!((x, y), (d.left.len(), d.right.len()));
        d
    }

    fn kept(d: &Diff) -> usize {
        d.blocks.iter().filter(|b| b.same).map(|b| b.left.len()).sum()
    }

    /// The most lines two texts can share, the slow and sure way.
    fn most_shared(a: &[String], b: &[String]) -> usize {
        let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                table[i][j] =
                    if a[i] == b[j] { table[i + 1][j + 1] + 1 } else { table[i + 1][j].max(table[i][j + 1]) };
            }
        }
        table[0][0]
    }

    #[test]
    fn finds_the_smallest_difference() {
        let d = check("a\nb\nc\na\nb\nb\na\n", "c\nb\na\nb\na\nc\n");
        assert_eq!(kept(&d), 4, "the textbook example keeps four lines");
        assert!(check("", "").is_same());
        assert!(check("x\n", "x\n").is_same());
        check("", "a\nb\n");
        check("a\nb\n", "");
        check("a\nb\n", "c\nd\n");
        check("a\nb\nc\n", "a\nc\n");
    }

    #[test]
    fn random_edits_always_line_up() {
        let mut seed = 7u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % n
        };
        for _ in 0..300 {
            let mut make = |n| (0..next(n)).map(|_| format!("{}\n", next(4))).collect::<String>();
            let (a, b) = (make(14), make(14));
            let d = check(&a, &b);
            assert_eq!(kept(&d), most_shared(&d.left, &d.right), "{a:?} {b:?}");
            assert!(!d.rough);
        }
    }

    #[test]
    fn very_different_large_texts_are_quick() {
        let left: String = (0..20_000).map(|n| format!("left {n}\n")).collect();
        let mut right: String = (0..20_000).map(|n| format!("right {n}\n")).collect();
        right.push_str("left 10000\nleft 10001\n");
        let start = std::time::Instant::now();
        let d = check(&left, &right);
        assert!(d.blocks.iter().any(|b| b.same && b.left == (10_000..10_002)));
        // A debug build on a busy CI machine takes many seconds; a comparison gone quadratic takes hours.
        assert!(start.elapsed().as_secs() < 120, "took {:?}", start.elapsed());
    }

    #[test]
    fn lines_that_swap_places_neither_hang_nor_overflow() {
        // Every line trades places with the one before it, so almost nothing is found once on each side.
        let n = 50_000;
        let mut left = String::from("x2\nx1\n");
        for k in 3..n + 3 {
            left.push_str(&format!("x{k}\nx{}\n", k - 1));
        }
        let right: String = (1..=n + 2).map(|k| format!("x{k}\n")).collect();
        let start = std::time::Instant::now();
        let d = check(&left, &right);
        assert!(d.blocks.iter().any(|b| b.same));
        // A debug build on a busy CI machine takes many seconds; a comparison gone quadratic takes hours.
        assert!(start.elapsed().as_secs() < 120, "took {:?}", start.elapsed());
    }

    #[test]
    fn a_comparison_stops_when_cancelled() {
        let left: String = (0..20_000).map(|n| format!("left {n}\n")).collect();
        let right: String = (0..20_000).map(|n| format!("right {n}\n")).collect();
        let cancel = Cancel::new();
        cancel.cancel();
        let found = diff_until(&left, &right, DiffOptions::default(), &cancel);
        assert!(matches!(found, Err(Error::Cancelled)));
        assert!(diff_until("a\n", "a\n", DiffOptions::default(), &Cancel::new()).unwrap().is_same());
    }

    #[test]
    fn case_and_space_can_be_ignored() {
        let options = DiffOptions { ignore_case: true, ignore_space: true };
        assert!(diff("Hello   World\n", " hello world \n", options).is_same());
        assert!(!diff("Hello\n", "hello\n", DiffOptions::default()).is_same());
        assert!(plain("a\r\nb\r\n", "a\nb\n").is_same());
    }

    #[test]
    fn patches_look_like_everyone_elses() {
        let left = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let right = "1\n2\nthree\n4\n5\n6\n7\n8\n9\nten\n";
        assert_eq!(
            unified(&plain(left, right), "a.txt", "b.txt", 1),
            "--- a.txt\n+++ b.txt\n@@ -2,3 +2,3 @@\n 2\n-3\n+three\n 4\n@@ -9 +9,2 @@\n 9\n+ten\n"
        );
        assert_eq!(unified(&plain("", "x\n"), "a", "b", 3), "--- a\n+++ b\n@@ -0,0 +1 @@\n+x\n");
        assert_eq!(
            unified(&plain("x\n", "x"), "a", "b", 3),
            "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+x\n\\ No newline at end of file\n"
        );
        assert_eq!(unified(&plain(left, left), "a", "b", 3), "");
        // A huge context neither overflows nor goes past the ends.
        assert!(
            unified(&plain(left, right), "a", "b", usize::MAX).starts_with("--- a\n+++ b\n@@ -1,9 +1,10 @@")
        );
    }
}
