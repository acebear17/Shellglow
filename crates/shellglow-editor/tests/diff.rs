// SPDX-License-Identifier: GPL-3.0-only
//! The diff engine: hunks, rows, unified output, applying hunks, options and limits.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::single_range_in_vec_init)]

use std::time::Duration;

use proptest::prelude::*;
use shellglow_editor::diff::{
    Algorithm, ApplyDirection, ChangeKind, Degraded, DiffOptions, DiffResult, DiffStats, RowKind, Side,
    WhitespaceMode, diff, diff_text, next_hunk, prev_hunk,
};
use shellglow_editor::text::Text;

fn apply_all(d: &DiffResult, old: &str, new: &str, direction: ApplyDirection) -> String {
    let mut target: Vec<char> = match direction {
        ApplyDirection::NewToOld => old.chars().collect(),
        ApplyDirection::OldToNew => new.chars().collect(),
    };
    for h in (0..d.hunks.len()).rev() {
        let e = d.hunk_edit(h, old, new, direction).unwrap();
        target.splice(e.range, e.text.chars());
    }
    target.into_iter().collect()
}

fn check_rows(d: &DiffResult, old: &str, new: &str) {
    let rows = d.rows(old, new);
    let olds: Vec<usize> = rows.iter().filter_map(|r| r.old).collect();
    let news: Vec<usize> = rows.iter().filter_map(|r| r.new).collect();
    assert_eq!(olds, (0..d.old_lines).collect::<Vec<_>>());
    assert_eq!(news, (0..d.new_lines).collect::<Vec<_>>());
    for r in &rows {
        assert_eq!(r.kind == RowKind::Equal, r.hunk.is_none());
    }
}

const PIECES: &[&str] = &["a\n", "b\n", "c\n", "dd\n", "a\r\n", "\r", "é\n", "x", "\n"];

proptest! {
    #[test]
    fn hunks_rebuild_both_sides_and_rows_cover_every_line(
        old in proptest::collection::vec(0..PIECES.len(), 0..14),
        new in proptest::collection::vec(0..PIECES.len(), 0..14),
        patience in any::<bool>(),
    ) {
        let old: String = old.into_iter().map(|i| PIECES[i]).collect();
        let new: String = new.into_iter().map(|i| PIECES[i]).collect();
        let options = DiffOptions {
            algorithm: if patience { Algorithm::Patience } else { Algorithm::Myers },
            ..DiffOptions::default()
        };
        let d = diff(&old, &new, &options);
        prop_assert_eq!(d.identical, old == new);
        prop_assert_eq!(apply_all(&d, &old, &new, ApplyDirection::NewToOld), new.clone());
        prop_assert_eq!(apply_all(&d, &old, &new, ApplyDirection::OldToNew), old.clone());
        check_rows(&d, &old, &new);
    }
}

#[test]
fn identical_inputs() {
    let d = diff("a\nb\n", "a\nb\n", &DiffOptions::default());
    assert!(d.identical);
    assert!(d.hunks.is_empty());
    assert_eq!((d.old_lines, d.new_lines), (2, 2));
    assert_eq!(d.degraded, None);
    assert_eq!(d.unified("a\nb\n", "a\nb\n", "a", "b", 3).as_deref(), Some(""));
    assert_eq!(d.stats(), DiffStats::default());
    let d = diff("", "", &DiffOptions::default());
    assert!(d.identical);
    assert_eq!(d.rows("", ""), vec![]);
}

#[test]
fn empty_against_non_empty() {
    let new = "a\nb\n";
    let d = diff("", new, &DiffOptions::default());
    assert_eq!(d.hunks.len(), 1);
    let h = &d.hunks[0];
    assert_eq!((h.old.clone(), h.new.clone(), h.kind), (0..0, 0..2, ChangeKind::Added));
    assert_eq!(
        d.unified("", new, "old", "new", 3).as_deref(),
        Some("--- old\n+++ new\n@@ -0,0 +1,2 @@\n+a\n+b\n")
    );
    assert_eq!(d.stats(), DiffStats { added: 2, removed: 0, modified: 0, hunks: 1 });

    let d = diff(new, "", &DiffOptions::default());
    assert_eq!(d.hunks[0].kind, ChangeKind::Removed);
    assert_eq!(
        d.unified(new, "", "old", "new", 3).as_deref(),
        Some("--- old\n+++ new\n@@ -1,2 +0,0 @@\n-a\n-b\n")
    );
    let e = d.hunk_edit(0, new, "", ApplyDirection::NewToOld).unwrap();
    assert_eq!((e.range, e.text.as_str()), (0..4, ""));
    let e = d.hunk_edit(0, new, "", ApplyDirection::OldToNew).unwrap();
    assert_eq!((e.range, e.text.as_str()), (0..0, "a\nb\n"));
}

#[test]
fn unified_matches_hand_checked_output() {
    let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
    let new = "a\nb\nC\nd\ne\nf\ng\nh\ni\nj\nk";
    let d = diff(old, new, &DiffOptions::default());
    let expected = "\
--- a/file
+++ b/file
@@ -1,6 +1,6 @@
 a
 b
-c
+C
 d
 e
 f
@@ -8,3 +8,4 @@
 h
 i
 j
+k
\\ No newline at end of file
";
    assert_eq!(d.unified(old, new, "a/file", "b/file", 3).as_deref(), Some(expected));

    // Close hunks share one header.
    let expected = "\
--- a/file
+++ b/file
@@ -1,10 +1,11 @@
 a
 b
-c
+C
 d
 e
 f
 g
 h
 i
 j
+k
\\ No newline at end of file
";
    assert_eq!(d.unified(old, new, "a/file", "b/file", 4).as_deref(), Some(expected));

    // Only the missing final newline differs.
    let d = diff("x\ny", "x\ny\n", &DiffOptions::default());
    assert_eq!(
        d.unified("x\ny", "x\ny\n", "o", "n", 3).as_deref(),
        Some("--- o\n+++ n\n@@ -1,2 +1,2 @@\n x\n-y\n\\ No newline at end of file\n+y\n")
    );

    // Zero context: a deletion names the line before it.
    let d = diff("a\nb\nc\n", "a\nc\n", &DiffOptions::default());
    assert_eq!(
        d.unified("a\nb\nc\n", "a\nc\n", "o", "n", 0).as_deref(),
        Some("--- o\n+++ n\n@@ -2 +1,0 @@\n-b\n")
    );
}

#[test]
fn modified_hunk_pairs_lines_and_stats_count_them() {
    let old = "keep\none\ntwo\nkeep\n";
    let new = "keep\nONE\nTWO\nthree\nkeep\n";
    let d = diff(old, new, &DiffOptions::default());
    assert_eq!(d.hunks.len(), 1);
    let h = &d.hunks[0];
    assert_eq!((h.old.clone(), h.new.clone(), h.kind), (1..3, 1..4, ChangeKind::Modified));
    let pairs: Vec<_> = h.lines.iter().map(|p| (p.old, p.new)).collect();
    assert_eq!(pairs, vec![(Some(1), Some(1)), (Some(2), Some(2)), (None, Some(3))]);
    assert_eq!(d.stats(), DiffStats { added: 1, removed: 0, modified: 2, hunks: 1 });
    assert_eq!(d.hunk_text(0, old, new, Side::Old), "one\ntwo\n");
    assert_eq!(d.hunk_text(0, old, new, Side::New), "ONE\nTWO\nthree\n");
    assert_eq!(d.hunk_text(5, old, new, Side::New), "");
    assert!(d.hunk_edit(5, old, new, ApplyDirection::NewToOld).is_none());

    let rows = d.rows(old, new);
    let kinds: Vec<_> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        vec![RowKind::Equal, RowKind::Modified, RowKind::Modified, RowKind::Added, RowKind::Equal]
    );
}

#[test]
fn hunk_navigation() {
    let old = "a\nb\nc\nd\ne\nf\n";
    let new = "a\nB\nc\nd\nE\nf\n";
    let d = diff(old, new, &DiffOptions::default());
    let rows = d.rows(old, new);
    assert_eq!(d.row_of_hunk(&rows, 0), Some(1));
    assert_eq!(d.row_of_hunk(&rows, 1), Some(4));
    assert_eq!(d.row_of_hunk(&rows, 2), None);
    assert_eq!(next_hunk(&rows, 0), Some(1));
    assert_eq!(next_hunk(&rows, 1), Some(4));
    assert_eq!(next_hunk(&rows, 4), None);
    assert_eq!(prev_hunk(&rows, 5), Some(4));
    assert_eq!(prev_hunk(&rows, 4), Some(1));
    assert_eq!(prev_hunk(&rows, 1), None);
}

#[test]
fn hunks_at_the_start_and_end_apply() {
    let cases = [
        ("x\na\nb\n", "a\nb\n"),
        ("a\nb\n", "y\na\nb\n"),
        ("a\nb\n", "a\nb\nz"),
        ("a\nb", "a\nc"),
        ("a\nb", "a\nb\n"),
        ("a\r\nb\r\n", "a\nb\n"),
        ("only", ""),
    ];
    for (old, new) in cases {
        let d = diff(old, new, &DiffOptions::default());
        assert_eq!(apply_all(&d, old, new, ApplyDirection::NewToOld), new, "{old:?} -> {new:?}");
        assert_eq!(apply_all(&d, old, new, ApplyDirection::OldToNew), old, "{old:?} <- {new:?}");
    }
}

#[test]
fn whitespace_case_and_line_ending_options() {
    let none = DiffOptions::default();
    let trailing = DiffOptions { ignore_whitespace: WhitespaceMode::Trailing, ..DiffOptions::default() };
    let all = DiffOptions { ignore_whitespace: WhitespaceMode::All, ..DiffOptions::default() };
    assert!(!diff("a  \nb\n", "a\nb\n", &none).identical);
    assert!(diff("a  \nb\t\n", "a\nb\n", &trailing).identical);
    assert!(!diff("a b\n", "ab\n", &trailing).identical);
    assert!(diff("a b\n", "ab\n", &all).identical);
    assert!(diff("  a\t b \n", "a  b\n", &all).identical);

    let case = DiffOptions { ignore_case: true, ..DiffOptions::default() };
    assert!(!diff("Hello\n", "hello\n", &none).identical);
    assert!(diff("Hello ÉTÉ\n", "hello été\n", &case).identical);

    let eol = DiffOptions { ignore_line_endings: true, ..DiffOptions::default() };
    assert!(!diff("a\r\nb\r\n", "a\nb\n", &none).identical);
    assert!(diff("a\r\nb\r\n", "a\nb\n", &eol).identical);
    assert!(diff("a\rb", "a\nb\n", &eol).identical);

    // A line added after a last line without a break keeps the lines apart.
    let (old, new) = ("a\nb", "a\nb\nc\n");
    let d = diff(old, new, &eol);
    assert_eq!(d.hunks.len(), 1);
    assert_eq!(d.hunks[0].kind, ChangeKind::Added);
    assert_eq!(apply_all(&d, old, new, ApplyDirection::NewToOld), "a\nb\nc\n");
    let d = diff(new, old, &eol);
    assert_eq!(apply_all(&d, new, old, ApplyDirection::OldToNew), "a\nb\nc\n");
}

#[test]
fn inline_ranges_are_grapheme_aligned() {
    let d = diff("café ☕\n", "cafe ☕\n", &DiffOptions::default());
    let p = &d.hunks[0].lines[0];
    assert_eq!((p.inline_old.clone(), p.inline_new.clone()), (vec![3..4], vec![3..4]));

    // A decomposed é is one grapheme of two chars, and is never split.
    let d = diff("cafe\u{301} ☕\n", "cafe ☕\n", &DiffOptions::default());
    let p = &d.hunks[0].lines[0];
    assert_eq!((p.inline_old.clone(), p.inline_new.clone()), (vec![3..5], vec![3..4]));

    // Emoji with a modifier and an inserted word.
    let d = diff("👍🏽 ok\n", "👍🏽 very ok\n", &DiffOptions::default());
    let p = &d.hunks[0].lines[0];
    assert!(p.inline_old.is_empty());
    assert_eq!(p.inline_new.len(), 1);
    assert_eq!(p.inline_new[0].len(), 5);
    assert!(p.inline_new[0].start >= 2, "never inside the emoji");

    // Turned off, or past the length limit: no ranges.
    let off = DiffOptions { inline: false, ..DiffOptions::default() };
    assert!(diff("café\n", "cafe\n", &off).hunks[0].lines[0].inline_old.is_empty());
    let short = DiffOptions { max_inline_line_chars: 3, ..DiffOptions::default() };
    assert!(diff("café\n", "cafe\n", &short).hunks[0].lines[0].inline_old.is_empty());

    // Lines with little in common are marked whole.
    let d = diff("abcdef\n", "uvwxyz\n", &DiffOptions::default());
    let p = &d.hunks[0].lines[0];
    assert_eq!((p.inline_old.clone(), p.inline_new.clone()), (vec![0..6], vec![0..6]));
}

#[test]
fn diff_text_matches_diff() {
    let (old, new) = ("a\nb\n", "a\nc\n");
    let d = diff_text(&Text::from(old), &Text::from(new), &DiffOptions::default());
    assert_eq!(d, diff(old, new, &DiffOptions::default()));
}

fn numbered(n: usize) -> String {
    (0..n).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn large_input_with_few_changes_is_exact() {
    let old = numbered(200_000);
    let new = old.replacen("line 10\n", "line ten\n", 1).replacen("line 150000\n", "", 1) + "tail\n";
    // How long it takes is checked with the other limits, in the window's release tests.
    let d = diff(&old, &new, &DiffOptions { timeout: None, ..DiffOptions::default() });
    assert_eq!(d.degraded, None);
    assert_eq!(d.hunks.len(), 3);
    assert_eq!(d.stats(), DiffStats { added: 1, removed: 1, modified: 1, hunks: 3 });
}

#[test]
fn past_max_lines_is_degraded_but_correct() {
    let old = numbered(5_000);
    let new = old.replacen("line 10\n", "line ten\n", 1).replacen("line 4000\n", "", 1);
    let options = DiffOptions { max_lines: 1_000, ..DiffOptions::default() };
    let d = diff(&old, &new, &options);
    assert_eq!(d.degraded, Some(Degraded::TooLarge));
    assert_eq!(apply_all(&d, &old, &new, ApplyDirection::NewToOld), new);
    assert_eq!(apply_all(&d, &old, &new, ApplyDirection::OldToNew), old);
    check_rows(&d, &old, &new);
}

#[test]
fn deadline_gives_a_coarse_but_correct_diff() {
    let old: String = (0..3_000).map(|i| format!("{}\n", i % 7)).collect();
    let new: String = (0..3_000).map(|i| format!("{}\n", i % 5)).collect();
    let options = DiffOptions { timeout: Some(Duration::ZERO), ..DiffOptions::default() };
    let d = diff(&old, &new, &options);
    assert_eq!(d.degraded, Some(Degraded::TimedOut));
    assert_eq!(apply_all(&d, &old, &new, ApplyDirection::NewToOld), new);
    check_rows(&d, &old, &new);
}

#[test]
fn lines_ending_in_cr_alone_have_no_patch() {
    let whole = |old: &str, new: &str| diff(old, new, &DiffOptions::default()).unified(old, new, "o", "n", 3);
    assert_eq!(whole("a\rb\r", "a\rc\r"), None);
    assert!(whole("a\r\nb\r\n", "a\r\nc\r\n").is_some());
}

#[test]
fn unmatched_lines_are_not_compared_inside() {
    let old: String = (0..50).map(|i| format!("old {i}\n")).collect();
    let new: String = (0..50).map(|i| format!("new {i}\n")).collect();
    let d = diff(&old, &new, &DiffOptions { max_lines: 10, timeout: None, ..DiffOptions::default() });
    assert_eq!(d.hunks.len(), 1);
    assert!(d.hunks[0].lines.iter().all(|l| l.inline_old.is_empty() && l.inline_new.is_empty()));
}

/// Applied to lines that end another way, breaks that would join stay two.
#[test]
fn applying_never_joins_two_breaks() {
    let options = DiffOptions { ignore_line_endings: true, ..DiffOptions::default() };
    for (target, source) in [
        ("a\rb", "a\n\nb"),
        ("a\rb", "a\n\n\nb"),
        ("a\rx\n\nb", "a\r\r\nb"),
        ("x\n\nb", "x\r\r\rb"),
        ("a\n\nb", "a\rc\r\rb"),
    ] {
        let d = diff(target, source, &options);
        let mut t = Text::from(target);
        for h in (0..d.hunks.len()).rev() {
            let e = d.hunk_edit(h, target, source, ApplyDirection::NewToOld).unwrap();
            t.remove(e.range.clone());
            t.insert(e.range.start, &e.text);
        }
        assert!(
            diff(&t.to_string(), source, &options).identical,
            "{target:?} {source:?} {:?}",
            t.to_string()
        );
    }
}
