// SPDX-License-Identifier: GPL-3.0-only
//! The file finished executions are kept in: what is written, when, and what a crash left.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Folder;
use shellglow_script::execution::{ResourceUsage, Status, Trigger};
use shellglow_script::history::{History, HistoryEntry, HistoryQuery};
use std::path::Path;

const DAY: i64 = 86_400_000;
/// Some moment in 2026, in milliseconds since 1970.
const NOW: i64 = 1_790_000_000_000;

fn entry(id: usize, finished_at: i64) -> HistoryEntry {
    HistoryEntry {
        execution_id: format!("run-{id}"),
        script_id: "script".into(),
        script_name: "uptime".into(),
        script_version: "1.0.0".into(),
        content_hash: "00".repeat(32),
        status: Status::Completed,
        trigger: Trigger::Manual,
        started_at: Some(finished_at - 5),
        finished_at,
        elapsed_ms: 5,
        targets: vec!["web01".into()],
        capabilities: Vec::new(),
        usage: ResourceUsage::default(),
        error: None,
    }
}

/// `count` executions, a millisecond apart, the last one just before `NOW`.
fn many(count: usize) -> Vec<HistoryEntry> {
    (0..count).map(|i| entry(i, NOW - i64::try_from(count - i).unwrap())).collect()
}

fn lines(entries: &[HistoryEntry]) -> String {
    entries.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The runs listed, newest first.
fn ids(h: &History) -> Vec<String> {
    h.query(&HistoryQuery::default()).into_iter().map(|e| e.execution_id).collect()
}

#[test]
fn an_execution_adds_one_line_even_when_the_oldest_leaves_the_list() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    std::fs::write(&path, lines(&many(5000))).unwrap();
    let h = History::open(path.clone()).unwrap();
    let before = read(&path);
    let new = [entry(5000, NOW), entry(5001, NOW + 1)];
    for e in &new {
        h.add(e.clone(), 30).unwrap();
    }
    assert!(read(&path) == before + &lines(&new), "two lines at the end, and nothing else changed");
    let listed = ids(&h);
    assert_eq!((listed.len(), listed[0].as_str(), listed[4999].as_str()), (5000, "run-5001", "run-2"));
}

#[test]
fn the_file_is_cut_once_a_thousand_lines_are_no_longer_listed() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    std::fs::write(&path, lines(&many(5999))).unwrap();
    let h = History::open(path.clone()).unwrap();
    assert_eq!(ids(&h).len(), 5000);
    h.add(entry(5999, NOW), 30).unwrap();
    assert_eq!(read(&path).lines().count(), 6000);
    h.add(entry(6000, NOW + 1), 30).unwrap();
    assert_eq!(read(&path).lines().count(), 5000);
    let listed = ids(&h);
    drop(h);
    assert_eq!(ids(&History::open(path).unwrap()), listed);
}

#[test]
fn what_is_too_old_leaves_the_list_at_once_and_the_file_within_a_day() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    let h = History::open(path.clone()).unwrap();
    h.add(entry(0, NOW), 7).unwrap();
    h.add(entry(1, NOW + 7 * DAY + 1), 7).unwrap();
    assert_eq!(ids(&h), ["run-1"]);
    assert!(read(&path).contains("run-0"), "one line too many isn't worth writing the file again");
    h.add(entry(2, NOW + 8 * DAY + 1), 7).unwrap();
    assert!(!read(&path).contains("run-0"));
    assert_eq!(ids(&h), ["run-2", "run-1"]);

    // At the start nothing too old stays, however little it is.
    h.prune(7, NOW + 14 * DAY + 2).unwrap();
    assert_eq!(read(&path), lines(&[entry(2, NOW + 8 * DAY + 1)]));
}

#[test]
fn nothing_is_written_without_need() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    let h = History::open(path.clone()).unwrap();
    h.prune(30, NOW).unwrap();
    h.add(entry(0, NOW), 0).unwrap();
    assert!(ids(&h).is_empty() && !path.exists(), "a history that keeps nothing has no file");

    h.add(entry(1, NOW), 30).unwrap();
    std::fs::remove_file(&path).unwrap();
    h.prune(30, NOW).unwrap();
    assert!(!path.exists());
    assert_eq!(ids(&h), ["run-1"]);

    // A file that went away comes back with everything.
    h.add(entry(3, NOW + 1), 30).unwrap();
    assert_eq!(read(&path), lines(&[entry(1, NOW), entry(3, NOW + 1)]));
}

#[test]
fn keeping_nothing_any_more_empties_the_file() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    let h = History::open(path.clone()).unwrap();
    h.add(entry(0, NOW), 30).unwrap();
    h.add(entry(1, NOW + 1), 0).unwrap();
    assert_eq!((ids(&h).len(), read(&path).as_str()), (0, ""));

    h.add(entry(2, NOW + 2), 30).unwrap();
    h.clear().unwrap();
    assert_eq!((ids(&h).len(), read(&path).as_str()), (0, ""));

    // What comes after that grows old as usual.
    h.add(entry(3, NOW), 30).unwrap();
    h.add(entry(4, NOW + 32 * DAY), 30).unwrap();
    assert_eq!(read(&path), lines(&[entry(4, NOW + 32 * DAY)]));
}

#[test]
fn half_a_line_after_a_crash_is_left_out_and_the_next_one_stands_alone() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    let whole = lines(&many(2));
    std::fs::write(&path, format!("{whole}{{\"execution_id\":\"ru")).unwrap();
    let h = History::open(path.clone()).unwrap();
    assert_eq!(ids(&h), ["run-1", "run-0"]);
    h.add(entry(2, NOW), 30).unwrap();
    assert_eq!(read(&path), whole.clone() + &lines(&[entry(2, NOW)]));
    assert!(!dir.path("history.jsonl.damaged").exists(), "half a line is not worth keeping");

    // The first line of all was cut short.
    std::fs::write(&path, "{\"execution_id\":\"ru").unwrap();
    assert!(ids(&History::open(path.clone()).unwrap()).is_empty());
    assert!(!dir.path("history.jsonl.damaged").exists());

    // Only the line's end is missing.
    std::fs::write(&path, whole.trim_end()).unwrap();
    let h = History::open(path.clone()).unwrap();
    h.add(entry(2, NOW), 30).unwrap();
    assert_eq!(read(&path), whole + &lines(&[entry(2, NOW)]));
}

#[test]
fn damaged_lines_are_set_aside_and_the_others_stay() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    std::fs::write(&path, lines(&[entry(0, NOW)]) + "{}\n" + &lines(&[entry(1, NOW + 1)])).unwrap();
    let h = History::open(path.clone()).unwrap();
    assert_eq!(ids(&h), ["run-1", "run-0"]);
    assert_eq!(read(&dir.path("history.jsonl.damaged")), "{}\n");
    h.prune(30, NOW).unwrap();
    assert_eq!(read(&path), lines(&[entry(0, NOW), entry(1, NOW + 1)]));

    // The last line is whole but no run, and only its end is missing.
    std::fs::remove_file(dir.path("history.jsonl.damaged")).unwrap();
    std::fs::write(&path, lines(&[entry(0, NOW)]) + "{}").unwrap();
    assert_eq!(ids(&History::open(path.clone()).unwrap()), ["run-0"]);
    assert_eq!(read(&dir.path("history.jsonl.damaged")), "{}");

    // Not one line in it, as when a disk lost the content.
    std::fs::write(&path, [0; 64]).unwrap();
    assert!(ids(&History::open(path).unwrap()).is_empty());
    assert_eq!(read(&dir.path("history.jsonl.damaged")), "\0".repeat(64));
}

#[test]
fn a_history_that_cannot_be_read_is_an_error_and_not_an_empty_one() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    std::fs::create_dir(&path).unwrap();
    assert!(History::open(path).is_err());
}

#[test]
fn a_run_that_could_not_be_written_is_written_with_the_next() {
    let dir = Folder::new();
    let (path, away) = (dir.path("history.jsonl"), dir.path("away"));
    let h = History::open(path.clone()).unwrap();
    h.add(entry(0, NOW), 30).unwrap();
    // Nothing can be written where a folder is.
    std::fs::rename(&path, &away).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(h.add(entry(1, NOW + 1), 30).is_err());
    std::fs::remove_dir(&path).unwrap();
    // The failed write left half a line.
    std::fs::write(&path, read(&away) + "{\"execution_id\"").unwrap();
    h.add(entry(2, NOW + 2), 30).unwrap();
    assert_eq!(read(&path), lines(&[entry(0, NOW), entry(1, NOW + 1), entry(2, NOW + 2)]));
}

#[test]
fn runs_that_finish_together_are_each_written_once() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    let h = History::open(path.clone()).unwrap();
    // The one that finished first gets here last.
    for e in [entry(0, NOW), entry(2, NOW + 2), entry(1, NOW + 1)] {
        h.add(e, 30).unwrap();
    }
    assert_eq!(read(&path), lines(&[entry(0, NOW), entry(2, NOW + 2), entry(1, NOW + 1)]));
    assert_eq!(ids(&h), ["run-2", "run-1", "run-0"]);
    assert_eq!(ids(&History::open(path).unwrap()), ["run-2", "run-1", "run-0"]);
}

#[test]
fn a_run_from_a_clock_that_was_ahead_does_not_drop_the_later_ones() {
    let dir = Folder::new();
    let path = dir.path("history.jsonl");
    let h = History::open(path.clone()).unwrap();
    h.add(entry(0, NOW), 30).unwrap();
    h.add(entry(1, NOW + 1000 * DAY), 30).unwrap();
    h.add(entry(2, NOW + 1), 30).unwrap();
    assert_eq!(ids(&h).len(), 2, "only the run before the clock went ahead is gone");
    h.add(entry(3, NOW + 2), 30).unwrap();
    assert_eq!(ids(&h), ["run-1", "run-3", "run-2"]);
    assert_eq!(ids(&History::open(path).unwrap()), ids(&h));
}
