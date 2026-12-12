// SPDX-License-Identifier: GPL-3.0-only
//! Find and replace, through the public interface.

use proptest::prelude::*;
use ropey::Rope;
use shellglow_editor::search::{
    CancelToken, SearchError, SearchHistory, SearchJob, SearchOutcomeError, SearchQuery, find_all, find_next,
    find_prev, match_index, plan_replace_all, replacement_for,
};
use shellglow_editor::text::Text;
use std::ops::Range;
use std::time::{Duration, Instant};

fn all(text: &str, query: &SearchQuery) -> Vec<Range<usize>> {
    find_all(&Rope::from_str(text), query, None, &CancelToken::new(), usize::MAX)
        .map(|r| r.matches)
        .unwrap_or_default()
}

fn apply(text: &str, edits: &[(Range<usize>, String)]) -> String {
    let mut t = Text::from(text);
    for (range, with) in edits.iter().rev() {
        t.remove(range.clone());
        t.insert(range.start, with);
    }
    t.to_string()
}

#[test]
fn regex_replace_expands_numbered_and_named_groups() {
    let text = "John Smith, Jane Doe";
    let rope = Rope::from_str(text);
    let q = SearchQuery::regex(r"(?P<first>\w+) (\w+)");
    let plan = plan_replace_all(&rope, &q, "$2 ${first}", None, &CancelToken::new(), 100).unwrap();
    assert_eq!(plan.edits.len(), 2);
    assert!(!plan.truncated);
    assert_eq!(apply(text, &plan.edits), "Smith John, Doe Jane");

    assert_eq!(replacement_for(&q, "Ada Lovelace", "${2}_$$_$first").unwrap(), "Lovelace_$_Ada");
    assert_eq!(replacement_for(&q, "Ada Lovelace", r"$2\n\t$first").unwrap(), "Lovelace\n\tAda");
    // In literal mode the template is literal, escapes and all.
    let lit = SearchQuery::literal("Ada");
    assert_eq!(replacement_for(&lit, "Ada", r"$1\n").unwrap(), r"$1\n");
}

#[test]
fn literal_replace_plan_is_in_original_coordinates() {
    let text = "a-b-c";
    let rope = Rope::from_str(text);
    let plan =
        plan_replace_all(&rope, &SearchQuery::literal("-"), "--", None, &CancelToken::new(), 10).unwrap();
    assert_eq!(plan.edits, vec![(1..2, "--".to_string()), (3..4, "--".to_string())]);
    assert_eq!(apply(text, &plan.edits), "a--b--c");
}

#[test]
fn whole_word_is_unicode_aware() {
    let q = SearchQuery { whole_word: true, ..SearchQuery::literal("café") };
    assert_eq!(all("café cafés écafé café", &q), vec![0..4, 17..21]);
    let r = SearchQuery { whole_word: true, ..SearchQuery::regex("o+") };
    assert_eq!(all("foo oo o", &r), vec![4..6, 7..8]);
}

#[test]
fn ignoring_case_folds_non_ascii() {
    let q = SearchQuery { match_case: false, ..SearchQuery::literal("äpfel") };
    assert_eq!(all("Äpfel äpfel ÄPFEL apfel", &q), vec![0..5, 6..11, 12..17]);
    assert_eq!(all("Äpfel äpfel", &SearchQuery::literal("äpfel")), vec![6..11]);
}

#[test]
fn a_literal_line_break_matches_any_line_break() {
    let q = SearchQuery::literal("foo\nbar");
    assert_eq!(all("foo\r\nbar\nfoo\nbar\rfoo\rbar", &q), vec![0..8, 9..16, 17..24]);
}

#[test]
fn regex_anchors_work_per_line_with_crlf() {
    assert_eq!(all("abc\r\nbcd\r\nxbz", &SearchQuery::regex("^b.*$")), vec![5..8]);
}

#[test]
fn searches_inside_a_selection_only() {
    let rope = Rope::from_str("aaa bbb aaa bbb aaa");
    let q = SearchQuery::literal("aaa");
    let r = find_all(&rope, &q, Some(4..15), &CancelToken::new(), 100).unwrap();
    assert_eq!(r.matches, vec![8..11]);
    // A match running past the selection's end is not found.
    let r = find_all(&rope, &q, Some(4..10), &CancelToken::new(), 100).unwrap();
    assert!(r.matches.is_empty());
}

#[test]
fn empty_matches_are_skipped_and_never_loop() {
    assert!(all("abc\ndef", &SearchQuery::regex("^")).is_empty());
    assert_eq!(all("baab", &SearchQuery::regex("a*")), vec![1..3]);
    assert!(all("abc", &SearchQuery::literal("")).is_empty());
}

#[test]
fn an_invalid_regex_is_an_error_without_document_text() {
    let rope = Rope::from_str("secret");
    let err = find_all(&rope, &SearchQuery::regex("(unclosed"), None, &CancelToken::new(), 10).unwrap_err();
    let SearchOutcomeError::Invalid(SearchError::InvalidPattern(msg)) = err else { panic!("{err:?}") };
    assert!(!msg.contains("secret"));
    assert!(find_next(&Text::from("x"), 0, &SearchQuery::regex("["), None, true).is_err());
}

#[test]
fn a_pathological_regex_is_refused() {
    let q = SearchQuery::regex(r"(\w{100}){100}");
    let r = find_all(&Rope::from_str("x"), &q, None, &CancelToken::new(), 10);
    assert!(matches!(r, Err(SearchOutcomeError::Invalid(_))));
}

#[test]
fn the_limit_truncates() {
    let q = SearchQuery::literal("a");
    let r = find_all(&Rope::from_str("a a a a"), &q, None, &CancelToken::new(), 2).unwrap();
    assert_eq!(r.matches, vec![0..1, 2..3]);
    assert!(r.truncated);
    let r = find_all(&Rope::from_str("a a"), &q, None, &CancelToken::new(), 2).unwrap();
    assert!(!r.truncated);
}

#[test]
fn stepping_forward_and_back_wraps() {
    let t = Text::from("one two one two one");
    let q = SearchQuery::literal("one");
    assert_eq!(find_next(&t, 1, &q, None, false).unwrap(), Some(8..11));
    assert_eq!(find_next(&t, 17, &q, None, false).unwrap(), None);
    assert_eq!(find_next(&t, 17, &q, None, true).unwrap(), Some(0..3));
    assert_eq!(find_prev(&t, 16, &q, None, false).unwrap(), Some(8..11));
    assert_eq!(find_prev(&t, 0, &q, None, false).unwrap(), None);
    assert_eq!(find_prev(&t, 0, &q, None, true).unwrap(), Some(16..19));
    assert_eq!(find_next(&t, 0, &q, Some(4..19), false).unwrap(), Some(8..11));
}

#[test]
fn stepping_crosses_the_first_window() {
    let s = format!("{}needle{}", "x".repeat(200_000), "y".repeat(200_000));
    let t = Text::from(s);
    let q = SearchQuery::literal("needle");
    assert_eq!(find_next(&t, 0, &q, None, false).unwrap(), Some(200_000..200_006));
    assert_eq!(find_prev(&t, t.len_chars(), &q, None, false).unwrap(), Some(200_000..200_006));
}

#[test]
fn match_index_says_which_match() {
    let m = all("ab ab ab", &SearchQuery::literal("ab"));
    assert_eq!(m.len(), 3);
    assert_eq!(match_index(&m, 3), Some(1));
    assert_eq!(match_index(&m, 5), Some(1));
    assert_eq!(match_index(&m, 2), Some(0));
}

#[test]
fn cancelled_before_it_starts() {
    let cancel = CancelToken::new();
    cancel.cancel();
    let rope = Rope::from_str("abc");
    let q = SearchQuery::literal("a");
    assert_eq!(find_all(&rope, &q, None, &cancel, 10), Err(SearchOutcomeError::Cancelled));
    assert_eq!(plan_replace_all(&rope, &q, "b", None, &cancel, 10), Err(SearchOutcomeError::Cancelled));
}

#[test]
fn a_job_cancelled_while_running_plans_nothing() {
    // 50 MB with ten million matches: far more work than the time before the cancel below.
    let rope = Rope::from_str(&"word ".repeat(10_000_000));
    let job = SearchJob::spawn_replace(rope, SearchQuery::literal("word"), "w".to_string(), None, usize::MAX);
    std::thread::sleep(Duration::from_millis(5));
    job.cancel();
    assert_eq!(job.wait(), Err(SearchOutcomeError::Cancelled));
}

#[test]
fn a_job_hands_its_result_over_once() {
    let job = SearchJob::spawn_find(Rope::from_str("a b a"), SearchQuery::literal("a"), None, 10);
    let started = Instant::now();
    let result = loop {
        if let Some(r) = job.poll() {
            break r;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "the job never finished");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(result.unwrap().matches, vec![0..1, 4..5]);
    assert!(job.poll().is_none());
    assert_eq!(job.wait(), Err(SearchOutcomeError::Unavailable));

    let job = SearchJob::spawn_find(Rope::from_str("a b a"), SearchQuery::literal("b"), None, 10);
    assert_eq!(job.wait().unwrap().matches, vec![2..3]);
}

#[test]
fn ten_megabytes_are_searched_correctly() {
    let line = "lorem ipsum needle dolor sit amet, consectetur adipiscing elit é\n";
    let n = 10 * 1024 * 1024 / line.len() + 1;
    let rope = Rope::from_str(&line.repeat(n));
    let none = CancelToken::new();
    let start = Instant::now();
    let r = find_all(&rope, &SearchQuery::literal("needle"), None, &none, usize::MAX).unwrap();
    assert_eq!(r.count(), n);
    let per_line = line.chars().count();
    let last = (n - 1) * per_line + 12;
    assert_eq!(r.matches.last(), Some(&(last..last + 6)));
    let ci = SearchQuery { match_case: false, ..SearchQuery::literal("É") };
    assert_eq!(find_all(&rope, &ci, None, &none, usize::MAX).unwrap().count(), n);
    let re = SearchQuery::regex(r"^lorem");
    assert_eq!(find_all(&rope, &re, None, &none, usize::MAX).unwrap().count(), n);
    assert!(start.elapsed() < Duration::from_secs(60), "took {:?}", start.elapsed());
}

#[test]
fn history_is_bounded_recent_first_and_unique() {
    let mut h = SearchHistory::new(3);
    for e in ["a", "b", "c", "a", "d", ""] {
        h.push(e);
    }
    assert_eq!(h.entries().collect::<Vec<_>>(), vec!["d", "a", "c"]);
    let mut d = SearchHistory::default();
    for i in 0..100 {
        d.push(&i.to_string());
    }
    assert_eq!(d.len(), SearchHistory::DEFAULT_CAPACITY);
    assert_eq!(d.entries().next(), Some("99"));
    d.clear();
    assert!(d.is_empty());
}

fn naive(hay: &[char], needle: &[char]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while !needle.is_empty() && i + needle.len() <= hay.len() {
        if hay.get(i..i + needle.len()) == Some(needle) {
            out.push(i..i + needle.len());
            i += needle.len();
        } else {
            i += 1;
        }
    }
    out
}

fn letters(len: std::ops::Range<usize>) -> impl Strategy<Value = Vec<char>> {
    proptest::collection::vec(prop_oneof![Just('a'), Just('b'), Just('é'), Just('\n'), Just('.')], len)
}

proptest! {
    #[test]
    fn literal_search_equals_a_naive_scan(hay in letters(0..60), needle in letters(1..4)) {
        let h: String = hay.iter().collect();
        let n: String = needle.iter().collect();
        prop_assert_eq!(all(&h, &SearchQuery::literal(&n)), naive(&hay, &needle));
    }
}

#[test]
fn matches_across_segment_edges_are_found_whole() {
    // The scan works in segments of 4 MiB: put a match over the edge, with multi-byte characters around it.
    let edge = 4 * 1024 * 1024;
    for shift in 0..8 {
        let before = edge - shift;
        let text = format!("{}néedle {}\nnéedle", " ".repeat(before), "é ".repeat(2_000_000));
        let last = text.chars().count() - 6;
        let expected = vec![before..before + 6, last..last + 6];
        assert_eq!(all(&text, &SearchQuery::literal("néedle")), expected);
        assert_eq!(all(&text, &SearchQuery::regex(r"\bn\w+$|n\w+\b")), expected);
    }
}

#[test]
fn a_match_at_the_very_end_is_found_backwards() {
    let t = Text::from(format!("{}end", "x ".repeat(200_000)));
    let q = SearchQuery::literal("end");
    assert_eq!(find_prev(&t, 0, &q, None, true).unwrap(), Some(400_000..400_003));
}

#[test]
fn replacements_keep_the_pattern_as_written() {
    // A verbose pattern ending in a comment, and one that needs the text around the match.
    let verbose = SearchQuery::regex("(?x) (a+) # letters");
    assert_eq!(replacement_for(&verbose, "aa", "<$1>").unwrap(), "<aa>");
    let inside = SearchQuery::regex(r"\B(b)");
    assert_eq!(replacement_for(&inside, "b", "<$1>").unwrap(), "b");
    let plan =
        plan_replace_all(&Rope::from_str("ab b"), &inside, "<$1>", None, &CancelToken::new(), 9).unwrap();
    assert_eq!(plan.edits, vec![(1..2, "<b>".to_string())]);
}
