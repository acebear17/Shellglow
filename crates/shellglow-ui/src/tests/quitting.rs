// SPDX-License-Identifier: GPL-3.0-only
//! Closing Shellglow while something would be lost: one question, the same for every way out (quit.rs).

use super::{World, answer, labelled, world};
use crate::Api;
use crate::quit::Activity;
use shellglow_core::live::State;
use shellglow_core::transfer::queue::{ConflictPolicy, JobId, JobState, TransferRequest};
use slint::{ComponentHandle, Model};
use std::path::PathBuf;

/// A folder of this computer to copy in, gone with the test.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-quit-{}", shellglow_core::model::new_id()));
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

/// Transfers that wait on a question (a file of the same name is already there): going on, and never ending by
/// themselves, whatever the machine's speed.
fn waiting_transfers(w: &World, dir: &Folder, n: usize) -> Vec<JobId> {
    let ui = &w.ui;
    let first = ui.core.transfers.jobs().len();
    let ids: Vec<JobId> = (first..first + n)
        .map(|i| {
            std::fs::write(dir.0.join(format!("f{i}")), "new").unwrap();
            std::fs::write(dir.0.join(format!("to/f{i}")), "old").unwrap();
            ui.core.transfers.add(TransferRequest {
                from: ui.core.local_files(),
                from_path: dir.at(&format!("f{i}")),
                to: ui.core.local_files(),
                to_path: dir.at(&format!("to/f{i}")),
                policy: ConflictPolicy::Ask,
                preserve_dates: false,
            })
        })
        .collect();
    for id in &ids {
        until_state(w, *id, |s| s == JobState::AwaitingConflictResolution);
    }
    ids
}

fn until_state(w: &World, id: JobId, wanted: impl Fn(JobState) -> bool) {
    for _ in 0..1000 {
        if w.ui.core.transfers.status(id).is_ok_and(|s| wanted(s.state)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{:?}", w.ui.core.transfers.status(id));
}

/// A terminal that is connected.
fn terminal(w: &World) -> String {
    let _in = w._rt.enter();
    let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
    let s = w.ui.core.open_link("t", link, (80, 24));
    s.set_state(State::Ready);
    w.ui.show_session(&s);
    s.id.clone()
}

fn asked(w: &World) -> Option<String> {
    let a = w.ui.app.global::<Api>();
    (a.get_prompt_open() && a.get_prompt_title() == "Close Shellglow?")
        .then(|| a.get_prompt_note().to_string())
}

fn waiting_prompts(w: &World) -> usize {
    w.ui.state.borrow().prompts_waiting.values().map(|q| q.len()).sum()
}

const WAITING: &str = "Shellglow closes when the transfers finish.";

#[test]
fn with_nothing_going_on_closing_asks_nothing() {
    let w = world();
    assert!(w.ui.activity().is_empty());
    assert!(w.ui.closing_loses_nothing());
    assert!(w.ui.may_quit());
    assert_eq!(asked(&w), None);
}

#[test]
fn one_transfer_going_on_is_named_and_can_be_waited_for() {
    let w = world();
    let dir = Folder::new();
    waiting_transfers(&w, &dir, 1);
    assert_eq!(w.ui.activity(), Activity { transfers: 1, ..Default::default() });
    assert!(!w.ui.may_quit());
    let note = asked(&w).expect("asked");
    assert!(note.contains("1 transfer in progress or waiting"), "{note}");
    assert!(note.contains("go on from where they stopped"), "{note}");
    assert!(!labelled(&w.ui, "Close when transfers finish").is_empty(), "only transfers: waiting is offered");
}

#[test]
fn every_kind_going_on_is_named_with_how_many() {
    let w = world();
    let dir = Folder::new();
    waiting_transfers(&w, &dir, 3);
    terminal(&w);
    terminal(&w);
    assert_eq!(w.ui.activity(), Activity { terminals: 2, transfers: 3, ..Default::default() });
    assert!(!w.ui.may_quit());
    let note = asked(&w).expect("asked");
    assert!(note.contains("2 connected terminals"), "{note}");
    assert!(note.contains("3 transfers in progress or waiting"), "{note}");
    // A terminal doesn't end by itself: there is nothing to wait for.
    assert!(labelled(&w.ui, "Close when transfers finish").is_empty());
}

#[test]
fn turning_the_terminal_question_off_leaves_transfers_asked_about() {
    let w = world();
    let dir = Folder::new();
    terminal(&w);
    w.ui.core.settings.set("terminal.confirm_close_running", shellglow_policy::Value::Bool(false)).unwrap();
    assert!(w.ui.closing_loses_nothing(), "the person chose not to be asked about terminals");
    waiting_transfers(&w, &dir, 1);
    assert_eq!(w.ui.activity(), Activity { transfers: 1, ..Default::default() });
    assert!(!w.ui.closing_loses_nothing());
}

#[test]
fn asking_again_while_the_question_is_open_shows_it_once() {
    let w = world();
    let dir = Folder::new();
    waiting_transfers(&w, &dir, 2);
    assert!(!w.ui.may_quit());
    assert!(!w.ui.may_quit());
    assert!(!w.ui.may_quit());
    assert!(asked(&w).is_some());
    assert_eq!(waiting_prompts(&w), 0, "no second question behind the first");
    // An installer that tries meanwhile doesn't add one either.
    assert!(!w.ui.setup_may_close());
    assert_eq!(waiting_prompts(&w), 0);
}

#[test]
fn cancelling_leaves_everything_going_on_and_asks_again_next_time() {
    let w = world();
    let dir = Folder::new();
    let ids = waiting_transfers(&w, &dir, 2);
    assert!(!w.ui.may_quit());
    answer(&w.ui, "", false);
    assert_eq!(asked(&w), None);
    // Nothing was stopped, and what each was waiting for is still there.
    for id in &ids {
        let s = w.ui.core.transfers.status(*id).unwrap();
        assert_eq!(s.state, JobState::AwaitingConflictResolution);
        assert!(s.question.is_some());
    }
    assert!(!w.ui.quit_waiting.get());
    assert!(!w.ui.may_quit());
    assert!(asked(&w).is_some(), "asked again");
}

#[test]
fn waiting_for_transfers_closes_once_they_end_and_can_be_taken_back() {
    let w = world();
    let dir = Folder::new();
    let ids = waiting_transfers(&w, &dir, 2);
    let toasts = || w.ui.app.global::<Api>().get_toasts();
    assert!(!w.ui.may_quit());
    w.ui.prompt_other();
    assert!(w.ui.quit_waiting.get());
    let shown = toasts().iter().find(|t| t.text == WAITING).expect("said");
    assert_eq!(shown.action, "Keep open");
    // Taken back from the toast: nothing closes.
    w.ui.toast_action(shown.id);
    assert!(!w.ui.quit_waiting.get());
    assert!(!toasts().iter().any(|t| t.text == WAITING));
    // Chosen again; one transfer ends, then the other.
    assert!(!w.ui.may_quit());
    w.ui.prompt_other();
    w.ui.core.transfers.cancel(ids[0]).unwrap();
    until_state(&w, ids[0], |s| s.is_over());
    w.ui.check_quit_wait();
    assert!(w.ui.quit_waiting.get(), "one is still going on");
    w.ui.core.transfers.cancel(ids[1]).unwrap();
    until_state(&w, ids[1], |s| s.is_over());
    w.ui.check_quit_wait();
    assert!(!w.ui.quit_waiting.get(), "nothing left: it closes");
    assert!(!toasts().iter().any(|t| t.text == WAITING));
    assert_eq!(asked(&w), None);
}

#[test]
fn something_new_by_the_time_transfers_end_is_asked_about() {
    let w = world();
    let dir = Folder::new();
    let ids = waiting_transfers(&w, &dir, 1);
    assert!(!w.ui.may_quit());
    w.ui.prompt_other();
    terminal(&w);
    w.ui.core.transfers.cancel(ids[0]).unwrap();
    until_state(&w, ids[0], |s| s.is_over());
    w.ui.check_quit_wait();
    assert!(!w.ui.quit_waiting.get());
    let note = asked(&w).expect("asked again, about what is there now");
    assert!(note.contains("1 connected terminal"), "{note}");
}

#[test]
fn work_that_ends_while_asked_is_not_asked_about_again() {
    let w = world();
    let dir = Folder::new();
    let ids = waiting_transfers(&w, &dir, 1);
    assert!(!w.ui.may_quit());
    w.ui.core.transfers.cancel(ids[0]).unwrap();
    until_state(&w, ids[0], |s| s.is_over());
    // The answer stands: Close closes, and nothing else is asked.
    answer(&w.ui, "", true);
    assert_eq!(asked(&w), None);
    assert!(w.ui.closing_loses_nothing());
    // Waiting, chosen once nothing is left, closes at once.
    let more = waiting_transfers(&w, &dir, 1);
    assert!(!w.ui.may_quit());
    w.ui.core.transfers.cancel(more[0]).unwrap();
    until_state(&w, more[0], |s| s.is_over());
    w.ui.prompt_other();
    assert!(!w.ui.quit_waiting.get());
    assert_eq!(asked(&w), None);
}

#[test]
fn paused_and_finished_transfers_lose_nothing_by_closing() {
    let w = world();
    let dir = Folder::new();
    let ids = waiting_transfers(&w, &dir, 2);
    w.ui.core.transfers.pause(ids[0]).unwrap();
    until_state(&w, ids[0], |s| s == JobState::Paused);
    w.ui.core.transfers.cancel(ids[1]).unwrap();
    until_state(&w, ids[1], |s| s.is_over());
    assert!(w.ui.closing_loses_nothing(), "{:?}", w.ui.activity());
}

#[test]
fn a_file_edited_elsewhere_and_not_sent_back_is_named() {
    use shellglow_core::transfer::queue::EditSession;
    let w = world();
    let dir = Folder::new();
    std::fs::write(dir.0.join("app.conf"), "one").unwrap();
    std::fs::create_dir_all(dir.0.join("editing")).unwrap();
    let mut edit = w
        ._rt
        .block_on(EditSession::open(
            w.ui.core.local_files(),
            &dir.at("app.conf"),
            &dir.0.join("editing"),
            &shellglow_core::tools::Cancel::new(),
        ))
        .unwrap()
        .counted(&w.ui.core.edits);
    assert!(w.ui.closing_loses_nothing());
    std::fs::write(edit.local_path(), "two!").unwrap();
    w._rt.block_on(edit.check());
    assert_eq!(w.ui.activity(), Activity { edits: 1, ..Default::default() });
    assert!(!w.ui.may_quit());
    let note = asked(&w).expect("asked");
    assert!(note.contains("1 edited file not sent back to its server yet"), "{note}");
    assert!(note.contains("stay on this computer"), "{note}");
    assert!(labelled(&w.ui, "Close when transfers finish").is_empty());
    answer(&w.ui, "", false);
    // Sent: nothing to ask about any more.
    w._rt.block_on(edit.upload()).unwrap();
    assert!(w.ui.closing_loses_nothing());
}

#[test]
fn the_lock_screen_asks_twice_while_transfers_go_on() {
    let w = world();
    let dir = Folder::new();
    waiting_transfers(&w, &dir, 1);
    let a = w.ui.app.global::<Api>();
    a.set_locked(true);
    a.set_lock_quit(true);
    w.ui.lock_quit();
    assert!(w.ui.quit_armed.get(), "the first click only warns");
    assert_eq!(a.get_lock_problem(), "Something is still running: select Quit Shellglow again to end it.");
}

#[test]
fn quitting_from_outside_ends_at_once_only_where_quit_in_the_tray_would() {
    let w = world();
    assert!(w.ui.ends_unasked(), "nothing going on");
    terminal(&w);
    assert!(!w.ui.ends_unasked(), "a connected terminal is asked about");
    assert_eq!(asked(&w), None, "deciding asks nothing");
    let a = w.ui.app.global::<Api>();
    a.set_locked(true);
    assert!(!w.ui.ends_unasked(), "locked, the first Quit only warns");
    w.ui.tray_do("quit");
    assert!(w.ui.quit_armed.get());
    assert!(w.ui.ends_unasked(), "the second ends it");
    a.set_lock_busy(true);
    assert!(!w.ui.ends_unasked(), "never while the vault is being opened or written");
}

#[test]
fn with_keeping_off_unfinished_transfers_are_named_as_lost() {
    let w = world();
    let dir = Folder::new();
    w.ui.core.settings.set("transfer.keep_queue", shellglow_policy::Value::Bool(false)).unwrap();
    w.ui.core.transfer_settings_changed();
    let ids = waiting_transfers(&w, &dir, 2);
    w.ui.core.transfers.pause(ids[0]).unwrap();
    until_state(&w, ids[0], |s| s == JobState::Paused);
    // The paused one is lost too: nothing is kept for the next start.
    assert_eq!(w.ui.activity(), Activity { transfers: 1, lost: 2, ..Default::default() });
    assert!(!w.ui.closing_loses_nothing());
    assert!(!w.ui.may_quit());
    let note = asked(&w).expect("asked");
    assert!(note.contains("2 transfers that can't go on after a restart"), "{note}");
    assert!(!note.contains("go on from where they stopped"), "{note}");
    assert!(labelled(&w.ui, "Close when transfers finish").is_empty(), "the paused one never ends by itself");
}
