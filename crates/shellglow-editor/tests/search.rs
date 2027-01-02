// SPDX-License-Identifier: GPL-3.0-only
//! Find and replace, through the public interface.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use proptest::prelude::*;
use ropey::Rope;
use shellglow_editor::search::{
    CancelToken, SearchError, SearchHistory, SearchJob, SearchOutcomeError, SearchQuery, find_all,
    match_index, plan_replace_all, replacement_at,
};
use shellglow_editor::text::Text;
use std::ops::Range;
use std::time::{Duration, Instant};

fn all(text: &str, query: &SearchQuery) -> Vec<Range<usize>> {
    find_all(&Rope::from_str(text), query, None, &CancelToken::new(), usize::MAX)
        .expect("a valid search")
        .matches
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

    let new = |q: &SearchQuery, text: &str, template: &str| {
        let t = Text::from(text);
        replacement_at(&t, 0..t.len_chars(), q, template).unwrap()
    };
    assert_eq!(new(&q, "Ada Lovelace", "${2}_$$_$first"), "Lovelace_$_Ada");
    assert_eq!(new(&q, "Ada Lovelace", r"$2\n\t$first"), "Lovelace\n\tAda");
    // In literal mode the template is literal, escapes and all.
    let lit = SearchQuery::literal("Ada");
    assert_eq!(new(&lit, "Ada", r"$1\n"), r"$1\n");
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
    let long = SearchQuery::literal(&"x".repeat(65 * 1024));
    let err = find_all(&rope, &long, None, &CancelToken::new(), 10).unwrap_err();
    assert_eq!(err, SearchOutcomeError::Invalid(SearchError::PatternTooLong));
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
fn a_job_is_seen_to_have_finished_without_taking_its_result() {
    let finished = || {
        let job = SearchJob::spawn_find(Rope::from_str("a b a"), SearchQuery::literal("b"), None, 10);
        let started = Instant::now();
        while !job.is_finished() {
            assert!(started.elapsed() < Duration::from_secs(30), "the job never finished");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(job.is_finished(), "looked at twice, it is the same");
        job
    };
    let job = finished();
    assert_eq!(job.poll().unwrap().unwrap().matches, vec![2..3]);
    assert!(job.is_finished() && job.poll().is_none());
    assert_eq!(finished().wait().unwrap().matches, vec![2..3]);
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
fn replacements_keep_the_pattern_as_written() {
    // A verbose pattern ending in a comment, and one that needs the text around the match.
    let verbose = SearchQuery::regex("(?x) (a+) # letters");
    assert_eq!(replacement_at(&Text::from("aa"), 0..2, &verbose, "<$1>").unwrap(), "<aa>");
    let inside = SearchQuery::regex(r"\B(b)");
    let t = Text::from("ab b");
    assert_eq!(replacement_at(&t, 1..2, &inside, "<$1>").unwrap(), "<b>");
    assert_eq!(replacement_at(&t, 3..4, &inside, "<$1>").unwrap(), "b", "no match there");
    let plan =
        plan_replace_all(&Rope::from_str("ab b"), &inside, "<$1>", None, &CancelToken::new(), 9).unwrap();
    assert_eq!(plan.edits, vec![(1..2, "<b>".to_string())]);
}

#[test]
fn a_break_of_two_characters_is_one_break() {
    let q = SearchQuery::literal("foo\n\nbar");
    assert!(all("foo\r\nbar", &q).is_empty());
    assert_eq!(all("foo\r\n\r\nbar foo\n\nbar foo\r\rbar", &q), vec![0..10, 11..19, 20..28]);
    assert_eq!(all("a\r\nb\rc\n", &SearchQuery::literal("\n")), vec![1..3, 4..5, 6..7]);
}

#[test]
fn a_selection_ends_the_match_and_not_the_line() {
    let find = |text: &str, pattern: &str, within: Range<usize>| {
        find_all(&Rope::from_str(text), &SearchQuery::regex(pattern), Some(within), &CancelToken::new(), 9)
            .unwrap()
            .matches
    };
    assert!(find("foobar", "foo$", 0..3).is_empty());
    assert!(find("foobar", r"foo\b", 0..3).is_empty());
    assert!(find("xfoo", "^foo", 1..4).is_empty());
    assert_eq!(find("foo\r\nbar", "foo$", 0..3), vec![0..3]);
    assert_eq!(find("aaaa", "a+", 1..3), vec![1..3]);
}

#[test]
fn whole_words_are_found_in_one_pass() {
    let text = format!("x{}! aa", "a".repeat(100_000));
    let q = SearchQuery { whole_word: true, ..SearchQuery::regex("a+") };
    let t = Instant::now();
    assert_eq!(all(&text, &q), vec![100_003..100_005]);
    assert!(t.elapsed() < Duration::from_secs(5));
    let either = SearchQuery { whole_word: true, ..SearchQuery::regex("foo|foobar") };
    assert_eq!(all("foobar", &either), vec![0..6]);
}

#[test]
fn a_match_longer_than_the_window_ends_the_search_well() {
    let n = 5 * 1024 * 1024 + 2;
    assert_eq!(all(&"a".repeat(n), &SearchQuery::regex("a+")), vec![0..n]);
}

#[test]
fn a_plan_too_big_to_hold_is_refused() {
    let rope = Rope::from_str(&"a".repeat(100_000));
    let long = "b".repeat(4096);
    let plan = |q: &SearchQuery, template: &str| {
        plan_replace_all(&rope, q, template, None, &CancelToken::new(), usize::MAX)
    };
    assert_eq!(plan(&SearchQuery::literal("a"), &long), Err(SearchOutcomeError::TooMuchText));
    assert_eq!(plan(&SearchQuery::regex("a+"), &"$0".repeat(3_000)), Err(SearchOutcomeError::TooMuchText));
    assert_eq!(plan(&SearchQuery::regex("(a)"), "$1$1").unwrap().edits.len(), 100_000);
}
