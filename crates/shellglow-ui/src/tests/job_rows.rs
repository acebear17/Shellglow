// SPDX-License-Identifier: GPL-3.0-only
//! The ✕ of a finished transfer takes that row away and no other; "Clear completed" takes those that finished
//! well, and leaves the ones that can still be tried again.

use super::{World, labelled, press, world};
use crate::Api;
use shellglow_core::transfer::queue::{ConflictPolicy, JobId, JobState, TransferRequest};
use slint::{ComponentHandle, Model};
use std::path::PathBuf;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-rows-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(dir.join("to")).unwrap();
        Self(dir)
    }
    fn at(&self, path: &str) -> String {
        self.0.join(path).to_string_lossy().replace('\\', "/")
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copies `name` into `to/`, and waits until it is over. A name that isn't there fails.
fn copy(w: &World, dir: &Folder, name: &str) -> (JobId, JobState) {
    let ui = &w.ui;
    let id = ui.core.transfers.add(TransferRequest {
        from: ui.core.local_files(),
        from_path: dir.at(name),
        to: ui.core.local_files(),
        to_path: dir.at(&format!("to/{name}")),
        policy: ConflictPolicy::Overwrite,
        preserve_dates: false,
    });
    for _ in 0..1000 {
        let s = ui.core.transfers.status(id).unwrap();
        if s.state.is_over() {
            return (id, s.state);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{:?}", ui.core.transfers.status(id));
}

/// Three copies that finished well, oldest first.
fn three_done(w: &World, dir: &Folder) -> Vec<JobId> {
    ["a", "b", "c"]
        .into_iter()
        .map(|n| {
            std::fs::write(dir.0.join(n), n).unwrap();
            let (id, state) = copy(w, dir, n);
            assert_eq!(state, JobState::Completed);
            id
        })
        .collect()
}

/// The rows as the list shows them, newest first.
fn rows(w: &World) -> Vec<JobId> {
    w.ui.refresh_jobs();
    w.ui.app.global::<Api>().get_jobs().iter().map(|r| crate::ui::big(r.id).unwrap()).collect()
}

fn row_id(id: JobId) -> i32 {
    i32::try_from(id).unwrap()
}

#[test]
fn the_cross_of_one_finished_row_takes_only_that_row() {
    let w = world();
    let dir = Folder::new();
    let mut done = three_done(&w, &dir);
    done.extend(three_done(&w, &dir));
    let mut shown = rows(&w);
    assert_eq!(shown, done.iter().rev().copied().collect::<Vec<_>>());
    // The first row, the last, then one in the middle: each time that one, and the others stay as they were.
    for at in [0, 4, 2] {
        let id = *shown.get(at).unwrap();
        w.ui.job(row_id(id), "remove");
        shown.remove(at);
        assert_eq!(rows(&w), shown, "row {at}");
    }
    assert_eq!(shown.len(), 3);
    // What was copied is still where it was copied, and where it came from.
    for n in ["a", "b", "c"] {
        assert!(dir.0.join(n).is_file() && dir.0.join("to").join(n).is_file());
    }
}

#[test]
fn a_cross_pressed_twice_or_for_a_row_gone_meanwhile_changes_nothing_else() {
    let w = world();
    let dir = Folder::new();
    let done = three_done(&w, &dir);
    rows(&w);
    w.ui.job(row_id(done[1]), "remove");
    w.ui.job(row_id(done[1]), "remove");
    // Taken away elsewhere (another window, the engine) before the list caught up.
    w.ui.core.transfers.remove(done[0]).unwrap();
    w.ui.job(row_id(done[0]), "remove");
    assert_eq!(rows(&w), [done[2]]);
    let toasts = w.ui.app.global::<Api>().get_toasts();
    assert_eq!(toasts.row_count(), 0, "nothing to say: it is gone, as asked");
}

#[test]
fn the_cross_of_a_row_still_going_on_stops_it_and_keeps_it() {
    let w = world();
    let dir = Folder::new();
    let done = three_done(&w, &dir);
    // A file in the way: it waits for an answer, and isn't over.
    std::fs::write(dir.0.join("d"), "new").unwrap();
    std::fs::write(dir.0.join("to/d"), "old").unwrap();
    let ui = &w.ui;
    let asking = ui.core.transfers.add(TransferRequest {
        from: ui.core.local_files(),
        from_path: dir.at("d"),
        to: ui.core.local_files(),
        to_path: dir.at("to/d"),
        policy: ConflictPolicy::Ask,
        preserve_dates: false,
    });
    for _ in 0..1000 {
        if ui.core.transfers.status(asking).unwrap().state == JobState::AwaitingConflictResolution {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // A finished row taken away while it waits leaves it, and it, everyone else.
    ui.job(row_id(done[1]), "remove");
    assert_eq!(rows(&w), [asking, done[2], done[0]]);
    ui.job(row_id(asking), "cancel");
    for _ in 0..1000 {
        if ui.core.transfers.status(asking).unwrap().state.is_over() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(ui.core.transfers.status(asking).unwrap().state, JobState::Cancelled);
    assert_eq!(rows(&w), [asking, done[2], done[0]], "stopped, not taken away");
    assert_eq!(std::fs::read_to_string(dir.0.join("to/d")).unwrap(), "old");
}

#[test]
fn clear_completed_keeps_failed_and_stopped_transfers() {
    let w = world();
    let dir = Folder::new();
    let done = three_done(&w, &dir);
    let (failed, state) = copy(&w, &dir, "not-there");
    assert_eq!(state, JobState::Failed);
    rows(&w);
    let a = w.ui.app.global::<Api>();
    assert_eq!(a.get_jobs_done(), 3, "the button counts only the rows that finished well");
    w.ui.job(-1, "clear-done");
    assert_eq!(rows(&w), [failed]);
    assert_eq!(a.get_jobs_done(), 0);
    assert!(done.iter().all(|id| w.ui.core.transfers.status(*id).is_err()));
}

#[test]
fn the_buttons_in_the_list_do_what_they_say() {
    let w = world();
    let dir = Folder::new();
    let done = three_done(&w, &dir);
    w.ui.go("files");
    rows(&w);
    // Each finished row offers to be removed, and the list offers to clear them all, in words.
    assert_eq!(labelled(&w.ui, "Remove from the list").len(), 3);
    assert!(!labelled(&w.ui, "Clear completed").is_empty());
    assert!(labelled(&w.ui, "Stop").is_empty());
    // The top row is the newest.
    press(&w.ui, "Remove from the list");
    assert_eq!(rows(&w), [done[1], done[0]]);
    press(&w.ui, "Clear completed");
    assert!(rows(&w).is_empty());
    assert!(labelled(&w.ui, "Clear completed").is_empty());
}
