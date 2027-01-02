// SPDX-License-Identifier: GPL-3.0-only
//! Managing transfers on the Files page: permissions only where a place has them, files dropped from other programs
//! going to the side meant and no other, Stop all, and how each row says where a transfer is.

use super::{World, far_side, labelled, world};
use crate::Api;
use shellglow_core::Result;
use shellglow_core::fs::{BoxFuture, Capabilities, Capability, Entry, EntryKind, FileSystem};
use shellglow_core::transfer::queue::{ConflictPolicy, JobId, JobState, TransferRequest};
use slint::{ComponentHandle, Model};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// This computer's files, as a place that has Unix permissions or not, whatever the system the tests run on. The
/// permissions asked for are written down instead of set.
pub(super) struct Moded {
    inner: Arc<dyn FileSystem>,
    modes: bool,
    pub set: Mutex<Vec<(String, u32)>>,
}
impl Moded {
    pub fn new(inner: Arc<dyn FileSystem>, modes: bool) -> Arc<Self> {
        Arc::new(Self { inner, modes, set: Mutex::new(Vec::new()) })
    }
}
impl FileSystem for Moded {
    fn label(&self) -> String {
        self.inner.label()
    }
    fn identity(&self) -> String {
        format!("moded:{}", self.modes)
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        self.inner.home()
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        self.inner.list(path)
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        self.inner.stat(path)
    }
    fn read<'a>(&'a self, path: &'a str, offset: u64, len: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.inner.read(path, offset, len)
    }
    fn write<'a>(&'a self, path: &'a str, offset: u64, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        self.inner.write(path, offset, data)
    }
    fn finish<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.finish(path)
    }
    fn mkdir<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.mkdir(path)
    }
    fn rename<'a>(&'a self, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.rename(from, to)
    }
    fn remove<'a>(&'a self, path: &'a str, is_folder: bool) -> BoxFuture<'a, Result<()>> {
        self.inner.remove(path, is_folder)
    }
    fn chmod<'a>(&'a self, path: &'a str, mode: u32) -> BoxFuture<'a, Result<()>> {
        self.set.lock().unwrap().push((path.to_string(), mode));
        Box::pin(async { Ok(()) })
    }
    fn set_modified<'a>(&'a self, path: &'a str, seconds: i64) -> BoxFuture<'a, Result<()>> {
        self.inner.set_modified(path, seconds)
    }
    fn capabilities(&self) -> Capabilities {
        if self.modes { Capabilities::basic().with([Capability::Permissions]) } else { Capabilities::basic() }
    }
}

fn file(name: &str, mode: u32) -> Entry {
    Entry { name: name.into(), kind: EntryKind::File, size: 1, modified: None, mode: Some(mode), owner: None }
}

/// The right side shows `files` of a place that has permissions or not, all of them chosen.
fn chosen_on(w: &World, dir: &std::path::Path, modes: bool, files: Vec<Entry>) -> Arc<Moded> {
    let ui = &w.ui;
    far_side(ui, dir);
    let fs = Moded::new(ui.core.local_files(), modes);
    let mut state = ui.state.borrow_mut();
    let side = state.sides.entry(1).or_default();
    side.fs = Some(fs.clone());
    side.chosen = (0..files.len()).collect();
    side.files = files;
    fs
}

fn menu(w: &World) -> Vec<String> {
    w.ui.api().get_menu().iter().map(|r| r.title.to_string()).collect()
}

fn toasts(w: &World) -> Vec<String> {
    w.ui.state.borrow().toasts.iter().map(|t| t.1.clone()).collect()
}

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-moves-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(dir.join("left")).unwrap();
        std::fs::create_dir_all(dir.join("right")).unwrap();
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

#[test]
fn permissions_are_offered_only_where_the_place_has_them() {
    let w = world();
    let dir = Folder::new();
    chosen_on(&w, &dir.0.join("right"), false, vec![file("a", 0o644)]);
    w.ui.file_menu(1);
    assert!(!menu(&w).contains(&"Permissions".to_string()), "{:?}", menu(&w));
    // Asked for all the same (a shortcut, an older menu): it says why, and asks nothing.
    w.ui.side_action(1, "mode");
    assert!(!w.ui.api().get_prompt_open());
    assert!(!toasts(&w).is_empty());
    chosen_on(&w, &dir.0.join("right"), true, vec![file("a", 0o644)]);
    w.ui.file_menu(1);
    assert!(menu(&w).contains(&"Permissions".to_string()), "{:?}", menu(&w));
}

#[test]
fn permissions_of_several_items_start_from_what_they_share_and_are_set_on_each() {
    let w = world();
    let dir = Folder::new();
    let a = w.ui.api();
    let fs = chosen_on(&w, &dir.0.join("right"), true, vec![file("a", 0o100644), file("b", 0o100644)]);
    w.ui.side_action(1, "mode");
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "Permissions of 2 items");
    assert_eq!(a.get_prompt_text(), "644");
    // What isn't permissions changes nothing, and says what is.
    super::answer(&w.ui, "9z", true);
    assert!(fs.set.lock().unwrap().is_empty());
    assert!(toasts(&w).iter().any(|t| t.contains("such as 644 or 0755")), "{:?}", toasts(&w));
    w.ui.side_action(1, "mode");
    super::answer(&w.ui, "600", true);
    super::wait_until(|| fs.set.lock().unwrap().len() == 2);
    let set = fs.set.lock().unwrap().clone();
    assert_eq!(set, vec![(dir.at("right/a"), 0o600), (dir.at("right/b"), 0o600)]);
    // Different permissions: the box starts empty rather than with one of them.
    chosen_on(&w, &dir.0.join("right"), true, vec![file("a", 0o644), file("b", 0o755)]);
    w.ui.side_action(1, "mode");
    assert_eq!(a.get_prompt_text(), "");
}

#[test]
fn permissions_and_copy_leave_filtered_files_alone() {
    let w = world();
    let dir = Folder::new();
    let a = w.ui.api();
    two_sides(&w, &dir);

    // Permissions: sort downwards first so pruning runs while visible indices are still in order, then
    // filter to a non-zero entry; only that visible file is asked about and changed.
    let entries = vec![file("a", 0o100644), file("b", 0o100644), file("c", 0o100755)];
    let fs = chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.file_sort(1, 0);
    w.ui.file_filter(1, "c");
    w.ui.side_action(1, "mode");
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "Permissions");
    assert_eq!(a.get_prompt_text(), "755");
    assert_eq!(a.get_right().chosen, 1);
    super::answer(&w.ui, "600", true);
    // Install the next fixture so side 1 drops `fs` and the wait covers the whole worker loop.
    let all = chosen_on(&w, &dir.0.join("right"), true, vec![file("a", 0o100644), file("b", 0o100644)]);
    super::wait_until(|| Arc::strong_count(&fs) == 1);
    let set = fs.set.lock().unwrap().clone();
    assert_eq!(set, vec![(dir.at("right/c"), 0o600)]);

    // Control: without a filter, permissions still apply to every chosen file even when sorted downwards.
    w.ui.file_filter(1, "");
    assert_eq!(a.get_right().chosen, 2);
    w.ui.side_action(1, "mode");
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "Permissions of 2 items");
    assert_eq!(a.get_prompt_text(), "644");
    super::answer(&w.ui, "600", true);
    // Install the copy fixture so side 1 drops `all` and the wait covers the whole worker loop.
    chosen_on(&w, &dir.0.join("right"), true, vec![file("a", 0o100644), file("b", 0o100755)]);
    super::wait_until(|| Arc::strong_count(&all) == 1);
    let set = all.set.lock().unwrap().clone();
    assert_eq!(set, vec![(dir.at("right/a"), 0o600), (dir.at("right/b"), 0o600)]);

    // Copy: with a filter active on a later entry, only the matching chosen file is queued.
    w.ui.file_filter(1, "b");
    assert_eq!(a.get_right().chosen, 1);
    w.ui.file_copy(1);
    assert_eq!(targets(&w), vec![dir.at("left/b")]);

    // Clearing the filter brings hidden rows back without restoring them to the choice.
    chosen_on(&w, &dir.0.join("right"), true, vec![file("a", 0o100644), file("b", 0o100755)]);
    w.ui.file_filter(1, "b");
    w.ui.file_filter(1, "");
    assert_eq!(a.get_right().files.row_count(), 2);
    assert_eq!(a.get_right().chosen, 1);
    let chosen: Vec<String> =
        a.get_right().files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect();
    assert_eq!(chosen, ["b"]);

    // Control: without a filter, copy queues every chosen file.
    chosen_on(&w, &dir.0.join("right"), true, vec![file("c", 0o100644), file("d", 0o100755)]);
    w.ui.file_filter(1, "");
    assert_eq!(a.get_right().chosen, 2);
    w.ui.file_copy(1);
    assert_eq!(targets(&w), vec![dir.at("left/b"), dir.at("left/c"), dir.at("left/d")]);
    w.ui.core.transfers.close();
}

#[test]
fn shift_selection_follows_the_anchor_file_after_sorting() {
    let w = world();
    let dir = Folder::new();
    let a = w.ui.api();
    let rows = || a.get_right().files.iter().map(|f| f.name.to_string()).collect::<Vec<_>>();
    let chosen =
        || a.get_right().files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect::<Vec<_>>();
    let entries = ["f", "e", "d", "c", "a", "b"].into_iter().map(|n| file(n, 0o100644)).collect();
    chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.show_side(1);
    assert_eq!(rows(), ["a", "b", "c", "d", "e", "f"]);

    // Select "b" at ascending row 1 (backing index 5), then reverse the sort so "e" occupies row 1
    // while "b" moves to row 4; Shift-selecting "d" at row 2 must span "d".."b" and leave "e" out.
    w.ui.file_pick(1, 1, false, false);
    assert_eq!(a.get_right().chosen, 1);
    assert_eq!(chosen(), ["b"]);
    w.ui.file_sort(1, 0);
    assert_eq!(rows(), ["f", "e", "d", "c", "b", "a"]);
    assert_eq!(a.get_right().chosen, 1);
    assert_eq!(chosen(), ["b"]);
    w.ui.file_pick(1, 2, false, true);
    assert_eq!(a.get_right().chosen, 3);
    assert_eq!(chosen(), ["d", "c", "b"]);

    // Control: a plain click in the reversed list sets a fresh anchor for a later Shift-click.
    w.ui.file_pick(1, 1, false, false);
    assert_eq!(a.get_right().chosen, 1);
    assert_eq!(chosen(), ["e"]);
    w.ui.file_pick(1, 3, false, true);
    assert_eq!(a.get_right().chosen, 3);
    assert_eq!(chosen(), ["e", "d", "c"]);
}

#[test]
fn keyboard_selection_keeps_its_anchor_across_sorting_and_ctrl_moves() {
    let w = world();
    let dir = Folder::new();
    let a = w.ui.api();
    let rows = || a.get_right().files.iter().map(|f| f.name.to_string()).collect::<Vec<_>>();
    let check = |cursor: i32, expected: &[&str]| {
        let side = a.get_right();
        assert_eq!(side.cursor, cursor);
        let chosen: Vec<_> = side.files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect();
        assert_eq!(chosen.as_slice(), expected, "cursor at row {cursor}");
        assert_eq!(side.chosen, expected.len() as i32);
    };
    let entries = ["f", "e", "d", "c", "a", "b"].into_iter().map(|n| file(n, 0o100644)).collect();
    chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.show_side(1);
    assert_eq!(rows(), ["a", "b", "c", "d", "e", "f"]);
    w.ui.file_cursor(1, 1, false, false);
    check(1, &["b"]);
    w.ui.file_sort(1, 0);
    assert_eq!(rows(), ["f", "e", "d", "c", "b", "a"]);
    check(4, &["b"]);

    // Ctrl-Up frames "c". Shift-Up still starts at "b", whose old row now holds "e".
    w.ui.file_cursor(1, 3, true, false);
    check(3, &["b"]);
    w.ui.file_cursor(1, 2, false, true);
    check(2, &["d", "c", "b"]);
    w.ui.file_cursor(1, 1, false, true);
    check(1, &["e", "d", "c", "b"]);
    w.ui.file_cursor(1, 2, false, true);
    check(2, &["d", "c", "b"]);

    // Plain End starts a new range at "a". Ctrl-Up moves the frame back to the old anchor.
    w.ui.file_cursor(1, 5, false, false);
    check(5, &["a"]);
    w.ui.file_cursor(1, 4, true, false);
    check(4, &["a"]);
    w.ui.file_cursor(1, 3, false, true);
    check(3, &["c", "b", "a"]);
}

#[test]
fn shift_click_starts_at_the_frame_when_a_filter_hides_the_anchor() {
    let w = world();
    let dir = Folder::new();
    let a = w.ui.api();
    let rows = || a.get_right().files.iter().map(|f| f.name.to_string()).collect::<Vec<_>>();
    let check = |cursor: i32, expected: &[&str]| {
        let side = a.get_right();
        assert_eq!(side.cursor, cursor);
        let chosen: Vec<_> = side.files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect();
        assert_eq!(chosen.as_slice(), expected, "cursor at row {cursor}");
        assert_eq!(side.chosen, expected.len() as i32);
    };
    let all = ["a.txt", "b.log", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt"];
    let entries = all.into_iter().rev().map(|name| file(name, 0o100644)).collect();
    chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.show_side(1);
    let hide_anchor = || {
        assert_eq!(rows(), all);
        w.ui.file_pick(1, 1, false, false);
        check(1, &["b.log"]);
        w.ui.file_cursor(1, 6, true, false);
        check(6, &["b.log"]);
        w.ui.file_filter(1, ".txt");
        assert_eq!(rows(), ["a.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt"]);
        check(5, &[]);
    };

    // The frame follows "g.txt". Starting at the old row 1 would select "c.txt" through "e.txt".
    hide_anchor();
    w.ui.file_pick(1, 3, false, true);
    check(3, &["e.txt", "f.txt", "g.txt"]);
    w.ui.file_filter(1, "");
    check(4, &["e.txt", "f.txt", "g.txt"]);

    // Bring "b.log" back before Shift-clicking. The frame can still move freely with Ctrl.
    let hide_then_clear = || {
        hide_anchor();
        w.ui.file_filter(1, "");
        assert_eq!(rows(), all);
        check(6, &[]);
    };
    hide_then_clear();
    w.ui.file_cursor(1, 5, true, false);
    check(5, &[]);
    w.ui.file_pick(1, 3, false, true);
    check(3, &["d.txt", "e.txt", "f.txt"]);

    // Click the old filtered row 5 from "h.txt". A stale row anchor would choose only "f.txt".
    hide_then_clear();
    w.ui.file_cursor(1, 7, true, false);
    check(7, &[]);
    w.ui.file_pick(1, 5, false, true);
    check(5, &["f.txt", "g.txt", "h.txt"]);
}

fn right_file_names(w: &World) -> Vec<String> {
    w.ui.api().get_right().files.iter().map(|f| f.name.to_string()).collect()
}

fn files_with_dotfile(w: &World, dir: &Folder) {
    let names = [".draft", "skip.log", "a.txt", "keep.txt"];
    let entries = names.into_iter().map(|name| file(name, 0o100644)).collect();
    chosen_on(w, &dir.0.join("right"), true, entries);
    w.ui.file_hidden(1);
    assert!(w.ui.api().get_right().hidden);
    assert_eq!(right_file_names(w), [".draft", "a.txt", "keep.txt", "skip.log"]);
}

fn check_file_choice(w: &World, expected: &[&str]) {
    let side = w.ui.api().get_right();
    let chosen: Vec<_> = side.files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect();
    assert_eq!(chosen.as_slice(), expected);
    assert_eq!(side.chosen, expected.len() as i32);
}

// Capture and cancel even a prompt that should never have opened.
fn cancel_file_prompt(w: &World) -> Option<(String, Option<String>, bool)> {
    let a = w.ui.api();
    if !a.get_prompt_open() {
        return None;
    }
    let title = a.get_prompt_title().to_string();
    let field = a.get_prompt_field().then(|| a.get_prompt_text().to_string());
    let danger = a.get_prompt_danger();
    w.ui.prompt_done(false);
    assert!(!a.get_prompt_open());
    Some((title, field, danger))
}

fn expected_rename_prompt(w: &World, name: &str) -> (String, Option<String>, bool) {
    (w.ui.say("rename", "", ""), Some(name.to_string()), false)
}

fn check_delete_and_rename(w: &World, target: Option<&str>) {
    let a = w.ui.api();
    assert!(!a.get_prompt_open());
    let count_before_actions = a.get_right().chosen;
    w.ui.file_remove(1);
    let delete = cancel_file_prompt(w);
    w.ui.side_action(1, "rename");
    let rename = cancel_file_prompt(w);
    let expected_delete = target.map(|name| {
        let title = w.ui.say("remove-files", name, "");
        assert!(title.contains(name), "the translated question {title:?} must name {name:?}");
        (title, None, true)
    });
    let expected_rename = target.map(|name| expected_rename_prompt(w, name));
    assert_eq!((delete, rename), (expected_delete, expected_rename));
    assert_eq!(count_before_actions, target.as_slice().len() as i32);
    check_file_choice(w, target.as_slice());
}

#[test]
fn delete_and_rename_keep_only_the_visible_choice_when_dotfiles_are_hidden() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 2, false, false);
    w.ui.file_pick(1, 0, true, false);
    check_file_choice(&w, &[".draft", "keep.txt"]);

    // The frame falls back to "a.txt" when ".draft" disappears. Only "keep.txt" was also chosen.
    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt", "skip.log"]);
    assert_eq!(w.ui.api().get_right().cursor, 0);
    check_delete_and_rename(&w, Some("keep.txt"));
    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), [".draft", "a.txt", "keep.txt", "skip.log"]);
    check_file_choice(&w, &["keep.txt"]);
}

#[test]
fn delete_and_rename_ask_nothing_when_the_only_choice_is_hidden() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 0, false, false);
    check_file_choice(&w, &[".draft"]);
    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt", "skip.log"]);
    check_delete_and_rename(&w, None);
    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), [".draft", "a.txt", "keep.txt", "skip.log"]);
    check_file_choice(&w, &[]);
}

#[test]
fn delete_and_rename_keep_the_selected_match_when_filtering() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 2, false, false);
    w.ui.file_filter(1, ".txt");
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt"]);
    check_delete_and_rename(&w, Some("keep.txt"));

    // Repeat with a second chosen file that the filter excludes.
    w.ui.file_filter(1, "");
    w.ui.file_pick(1, 3, true, false);
    check_file_choice(&w, &["keep.txt", "skip.log"]);
    w.ui.file_filter(1, ".txt");
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt"]);
    check_delete_and_rename(&w, Some("keep.txt"));
    w.ui.file_filter(1, "");
    assert_eq!(right_file_names(&w), [".draft", "a.txt", "keep.txt", "skip.log"]);
    check_file_choice(&w, &["keep.txt"]);

    // "skip.log" is visible again but has lost its selection. Now hide the only remaining choice.
    w.ui.file_filter(1, ".log");
    assert_eq!(right_file_names(&w), ["skip.log"]);
    check_delete_and_rename(&w, None);
}

// Exercise Rename before any other action can change the selection or the frame.
fn check_rename_first(w: &World, target: Option<&str>) {
    let a = w.ui.api();
    assert!(!a.get_prompt_open());
    let count_before = a.get_right().chosen;
    w.ui.side_action(1, "rename");
    let rename = cancel_file_prompt(w);
    assert_eq!(rename, target.map(|name| expected_rename_prompt(w, name)));
    assert_eq!(count_before, target.as_slice().len() as i32);
    check_file_choice(w, target.as_slice());
}

#[test]
fn rename_uses_the_visible_choice_after_hiding_dotfiles() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 2, false, false);
    w.ui.file_pick(1, 0, true, false);
    check_file_choice(&w, &[".draft", "keep.txt"]);
    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt", "skip.log"]);
    assert_eq!(w.ui.api().get_right().cursor, 0);
    check_rename_first(&w, Some("keep.txt"));
}

#[test]
fn rename_asks_nothing_after_hiding_the_only_chosen_dotfile() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 0, false, false);
    check_file_choice(&w, &[".draft"]);
    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt", "skip.log"]);
    check_rename_first(&w, None);
}

#[test]
fn rename_uses_the_selected_match_after_filtering_out_another_choice() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 2, false, false);
    w.ui.file_pick(1, 3, true, false);
    check_file_choice(&w, &["keep.txt", "skip.log"]);
    w.ui.file_filter(1, ".txt");
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt"]);
    assert_eq!(w.ui.api().get_right().cursor, 0);
    check_rename_first(&w, Some("keep.txt"));
}

#[test]
fn rename_asks_nothing_after_filtering_out_the_only_choice() {
    let w = world();
    let dir = Folder::new();
    files_with_dotfile(&w, &dir);
    w.ui.file_pick(1, 2, false, false);
    check_file_choice(&w, &["keep.txt"]);
    w.ui.file_filter(1, ".log");
    assert_eq!(right_file_names(&w), ["skip.log"]);
    check_rename_first(&w, None);

    // The same filtered row can be renamed when it was explicitly chosen.
    w.ui.file_filter(1, "");
    check_file_choice(&w, &[]);
    w.ui.file_pick(1, 3, false, false);
    check_file_choice(&w, &["skip.log"]);
    w.ui.file_filter(1, ".log");
    assert_eq!(right_file_names(&w), ["skip.log"]);
    check_rename_first(&w, Some("skip.log"));
}

#[test]
fn shift_up_starts_at_the_frame_after_hiding_the_anchor_dotfile() {
    let w = world();
    let dir = Folder::new();
    let a = w.ui.api();
    files_with_dotfile(&w, &dir);
    w.ui.file_cursor(1, 0, false, false);
    check_file_choice(&w, &[".draft"]);
    w.ui.file_cursor(1, 3, true, false);
    assert_eq!(a.get_right().cursor, 3);
    check_file_choice(&w, &[".draft"]);

    w.ui.file_hidden(1);
    assert_eq!(right_file_names(&w), ["a.txt", "keep.txt", "skip.log"]);
    assert_eq!(a.get_right().cursor, 2);

    // Shift-Up starts at "skip.log". The old anchor row now holds "a.txt".
    w.ui.file_cursor(1, 1, false, true);
    assert_eq!(a.get_right().cursor, 1);
    check_file_choice(&w, &["keep.txt", "skip.log"]);
}

#[test]
fn copy_queues_only_matching_files_when_names_are_sorted_descending() {
    let w = world();
    let dir = Folder::new();
    two_sides(&w, &dir);
    let entries = vec![file("a.txt", 0o100644), file("b.log", 0o100644), file("c.txt", 0o100644)];
    chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.file_sort(1, 0);
    w.ui.file_filter(1, ".txt");
    let shown = right_file_names(&w);

    w.ui.file_copy(1);
    let queued = targets(&w);
    w.ui.core.transfers.close();

    // The visible rows refer to entries 2 and 0. Copy queues them in the original file order.
    assert_eq!(queued, vec![dir.at("left/a.txt"), dir.at("left/c.txt")]);
    assert_eq!(shown, ["c.txt", "a.txt"]);
}

#[test]
fn permissions_change_only_matching_files_when_names_are_sorted_descending() {
    let w = world();
    let dir = Folder::new();
    let right = dir.0.join("right");
    let entries = vec![file("a.txt", 0o100644), file("b.log", 0o100644), file("c.txt", 0o100644)];
    let fs = chosen_on(&w, &right, true, entries);
    w.ui.file_sort(1, 0);
    w.ui.file_filter(1, ".txt");
    let shown = right_file_names(&w);

    w.ui.side_action(1, "mode");
    super::answer(&w.ui, "600", true);

    // Drop the side's reference and wait for the worker to finish every chmod before reading the log.
    chosen_on(&w, &right, true, Vec::new());
    super::wait_until(|| Arc::strong_count(&fs) == 1);
    // A poisoned log means the fake failed while recording a call.
    let set = fs.set.lock().unwrap().clone();
    assert_eq!(set, vec![(dir.at("right/a.txt"), 0o600), (dir.at("right/c.txt"), 0o600)]);
    assert_eq!(shown, ["c.txt", "a.txt"]);
}

#[test]
fn filtering_enables_edit_only_for_one_visible_choice() {
    let w = world();
    let dir = Folder::new();
    let entries = vec![file("a.log", 0o100644), file("b.txt", 0o100644)];
    chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.show_side(1);
    let both = ["a.log", "b.txt"];
    let filter = |text: &str, visible: &[&str]| {
        w.ui.file_filter(1, text);
        assert_eq!(right_file_names(&w).as_slice(), visible);
        let side = w.ui.api().get_right();
        let chosen: Vec<_> = side.files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect();
        (side.can_edit, side.chosen, chosen)
    };

    check_file_choice(&w, &both);
    assert!(!w.ui.api().get_right().can_edit);
    let kept = filter(".txt", &["b.txt"]);
    let kept_after_clear = filter("", &both);

    // Choose only a.log, then hide it with the same filter. The remaining row is unselected.
    w.ui.file_pick(1, 0, false, false);
    check_file_choice(&w, &["a.log"]);
    assert!(w.ui.api().get_right().can_edit);
    let hidden = filter(".txt", &["b.txt"]);
    let hidden_after_clear = filter("", &both);

    let one = (true, 1, vec!["b.txt".to_string()]);
    let none = (false, 0, Vec::<String>::new());
    assert_eq!(kept, one);
    assert_eq!(kept_after_clear, one);
    assert_eq!(hidden, none);
    assert_eq!(hidden_after_clear, none);
}

#[test]
fn filtering_out_the_chosen_folder_removes_the_terminal_destination() {
    let w = world();
    let dir = Folder::new();
    let folder = |name| Entry { kind: EntryKind::Folder, ..file(name, 0o40755) };
    chosen_on(&w, &dir.0.join("right"), true, vec![folder("docs"), folder("logs")]);
    // The destination lookup only needs a session ID. No terminal is opened.
    w.ui.state.borrow_mut().sides.entry(1).or_default().session = Some(shellglow_core::model::new_id());
    w.ui.show_side(1);
    assert_eq!(right_file_names(&w), ["docs", "logs"]);
    w.ui.file_pick(1, 0, false, false);
    check_file_choice(&w, &["docs"]);
    assert!(w.ui.cd_to(1).is_some());

    w.ui.file_filter(1, "logs");
    assert_eq!(right_file_names(&w), ["logs"]);
    let filtered = w.ui.cd_to(1);
    w.ui.file_filter(1, "");
    assert_eq!(right_file_names(&w), ["docs", "logs"]);
    let after_clear = w.ui.cd_to(1);
    assert!(filtered.is_none());
    assert!(after_clear.is_none());
    check_file_choice(&w, &[]);
}

#[test]
fn shift_selection_keeps_a_visible_anchor_when_filtering_moves_it() {
    let w = world();
    let dir = Folder::new();
    let names = ["a.log", "b.log", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt"];
    let entries = names.into_iter().map(|name| file(name, 0o100644)).collect();
    chosen_on(&w, &dir.0.join("right"), true, entries);
    w.ui.show_side(1);
    assert_eq!(right_file_names(&w), names);
    let check = |cursor: i32, selected: &[&str]| {
        assert_eq!(w.ui.api().get_right().cursor, cursor);
        check_file_choice(&w, selected);
    };

    w.ui.file_cursor(1, 3, false, false);
    check(3, &["c.txt"]);
    w.ui.file_cursor(1, 6, true, false);
    check(6, &["c.txt"]);
    w.ui.file_filter(1, ".txt");
    assert_eq!(right_file_names(&w), ["b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt"]);
    check(4, &["c.txt"]);

    // Shift-Up starts at c.txt on row 1. Row 0 holds b.txt and the old anchor row 3 holds e.txt.
    w.ui.file_cursor(1, 3, false, true);
    check(3, &["c.txt", "d.txt", "e.txt"]);
}

fn fresh_right_file_list(w: &World) {
    let files = ["f", "e", "d", "c", "b", "a"].into_iter().map(|name| file(name, 0o100644)).collect();
    let side = crate::ui::Side { files, ..Default::default() };
    w.ui.state.borrow_mut().sides.insert(1, side);
    w.ui.show_side(1);
    assert_eq!(right_file_names(w), ["a", "b", "c", "d", "e", "f"]);
    assert_eq!(w.ui.api().get_right().cursor, 0);
    check_file_choice(w, &[]);
}

#[test]
fn the_first_shift_selection_starts_at_the_frame_after_a_ctrl_move() {
    let w = world();
    // The current default can also mean row zero. Check that Ctrl hasn't set the anchor to e.
    let check_default_last = || {
        let last = w.ui.state.borrow().sides.get(&1).map(|side| side.last);
        assert_eq!(last, Some(crate::ui::Side::default().last));
    };

    // With the frame untouched, the first range to d includes the top row.
    fresh_right_file_list(&w);
    check_default_last();
    w.ui.file_cursor(1, 3, false, true);
    assert_eq!(w.ui.api().get_right().cursor, 3);
    check_file_choice(&w, &["a", "b", "c", "d"]);

    // Ctrl moves the frame to e without choosing a file. Shift-Up to d starts at e.
    fresh_right_file_list(&w);
    w.ui.file_cursor(1, 4, true, false);
    assert_eq!(w.ui.api().get_right().cursor, 4);
    check_file_choice(&w, &[]);
    check_default_last();
    w.ui.file_cursor(1, 3, false, true);
    assert_eq!(w.ui.api().get_right().cursor, 3);
    check_file_choice(&w, &["d", "e"]);
}

#[test]
fn shift_selection_keeps_an_explicit_first_row_anchor_after_a_ctrl_move() {
    let w = world();
    fresh_right_file_list(&w);
    w.ui.file_cursor(1, 0, false, false);
    assert_eq!(w.ui.api().get_right().cursor, 0);
    check_file_choice(&w, &["a"]);
    w.ui.file_cursor(1, 4, true, false);
    assert_eq!(w.ui.api().get_right().cursor, 4);
    check_file_choice(&w, &["a"]);
    w.ui.file_cursor(1, 3, false, true);
    assert_eq!(w.ui.api().get_right().cursor, 3);
    check_file_choice(&w, &["a", "b", "c", "d"]);
}

#[test]
fn a_run_with_no_start_keeps_the_row_it_began_on() {
    let w = world();
    let shift_to = |row: i32, selected: &[&str]| {
        w.ui.file_cursor(1, row, false, true);
        assert_eq!(w.ui.api().get_right().cursor, row);
        check_file_choice(&w, selected);
    };

    // Nobody has picked in this list, so the run begins on the top row. The next move with Shift keeps that row.
    fresh_right_file_list(&w);
    shift_to(1, &["a", "b"]);
    shift_to(2, &["a", "b", "c"]);
    shift_to(1, &["a", "b"]);

    // The same from e, where Ctrl moved the frame.
    fresh_right_file_list(&w);
    w.ui.file_cursor(1, 4, true, false);
    shift_to(3, &["d", "e"]);
    shift_to(2, &["c", "d", "e"]);
    shift_to(5, &["e", "f"]);
}

#[test]
fn the_first_shift_click_in_a_list_starts_at_the_frame() {
    let w = world();
    fresh_right_file_list(&w);
    w.ui.file_pick(1, 3, false, true);
    check_file_choice(&w, &["a", "b", "c", "d"]);

    fresh_right_file_list(&w);
    w.ui.file_cursor(1, 4, true, false);
    w.ui.file_pick(1, 3, false, true);
    check_file_choice(&w, &["d", "e"]);
}

#[test]
fn what_is_typed_as_permissions_is_read_strictly() {
    use crate::sides::{mode_start, parse_mode};
    assert_eq!(parse_mode("644"), Some(0o644));
    assert_eq!(parse_mode(" 0755 "), Some(0o755));
    assert_eq!(parse_mode("4755"), Some(0o4755));
    for bad in ["", "64", "648", "12345", "rwx", "-644", "6 4"] {
        assert_eq!(parse_mode(bad), None, "{bad}");
    }
    assert_eq!(mode_start(&[Some(0o100644)]), "644");
    assert_eq!(mode_start(&[Some(0o40755), Some(0o100755)]), "755", "a folder and a file alike");
    assert_eq!(mode_start(&[Some(0o104755)]), "4755");
    assert_eq!(mode_start(&[Some(0o644), None]), "");
    assert_eq!(mode_start(&[]), "");
}

#[test]
fn time_left_is_said_in_the_largest_units_that_fit() {
    use crate::sides::span;
    use std::time::Duration;
    assert_eq!(span(Duration::from_secs(42)), "42 s");
    assert_eq!(span(Duration::from_secs(150)), "3 min");
    assert_eq!(span(Duration::from_secs(2 * 3600 + 5 * 60)), "2 h 05 min");
    assert_eq!(span(Duration::from_secs(200 * 3600)), "> 99 h");
}

/// Both sides of the Files page show a folder of this computer.
fn two_sides(w: &World, dir: &Folder) {
    let ui = &w.ui;
    ui.api().set_page("files".into());
    for (which, name) in [(0, "left"), (1, "right")] {
        let mut st = ui.state.borrow_mut();
        let side = st.sides.entry(which).or_default();
        side.host = None;
        side.fs = Some(ui.core.local_files());
        side.path = dir.at(name);
        side.busy = false;
    }
}

fn dropped(w: &World, dir: &Folder, names: &[&str]) {
    for n in names {
        std::fs::write(dir.0.join(n), n).unwrap();
        w.ui.dropped(dir.0.join(n));
    }
    // The system tells each file on its own: they are gathered a moment, then go together.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(60));
}

fn targets(w: &World) -> Vec<String> {
    w.ui.core.transfers.jobs().iter().map(|j| j.to.clone()).collect()
}

/// The transfers of a drop, once they are made: each dropped path is looked at first, away from the window.
fn targets_of(w: &World, n: usize) -> Vec<String> {
    super::wait_until(|| w.ui.core.transfers.jobs().len() >= n);
    let mut to = targets(w);
    to.sort();
    to
}

#[test]
fn files_dropped_where_the_side_is_known_go_into_its_folder() {
    let w = world();
    let dir = Folder::new();
    two_sides(&w, &dir);
    // Where the pointer was is what drop_point says; here it is set as it would be.
    std::fs::write(dir.0.join("x"), "x").unwrap();
    w.ui.state.borrow_mut().drop_side = Some(0);
    w.ui.state.borrow_mut().drop_batch = vec![dir.0.join("x")];
    w.ui.drop_done();
    assert_eq!(targets_of(&w, 1), vec![dir.at("left/x")]);
    w.ui.core.transfers.close();
}

#[test]
fn when_the_side_isn_t_known_the_person_picks_it_once_for_all_the_files() {
    let w = world();
    let dir = Folder::new();
    two_sides(&w, &dir);
    dropped(&w, &dir, &["a", "b"]);
    assert!(w.ui.core.transfers.jobs().is_empty(), "nothing goes anywhere before the side is chosen");
    let shown = menu(&w);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.iter().any(|t| t.starts_with("Left: ")) && shown.iter().any(|t| t.starts_with("Right: ")));
    w.ui.drop_to(1);
    assert_eq!(targets_of(&w, 2), vec![dir.at("right/a"), dir.at("right/b")]);
    // Asked once: picking again does nothing more.
    w.ui.drop_to(1);
    assert_eq!(targets(&w).len(), 2);
    w.ui.core.transfers.close();
}

#[test]
fn a_side_that_changed_folder_meanwhile_gets_nothing() {
    let w = world();
    let dir = Folder::new();
    two_sides(&w, &dir);
    dropped(&w, &dir, &["a"]);
    w.ui.state.borrow_mut().sides.entry(1).or_default().path = dir.at("left");
    w.ui.drop_to(1);
    assert!(w.ui.core.transfers.jobs().is_empty());
    assert!(toasts(&w).iter().any(|t| t.contains("another folder now")), "{:?}", toasts(&w));
}

#[test]
fn a_folder_dropped_into_itself_is_refused_before_anything_starts() {
    let w = world();
    let dir = Folder::new();
    two_sides(&w, &dir);
    std::fs::create_dir_all(dir.0.join("left/inner")).unwrap();
    w.ui.state.borrow_mut().sides.entry(0).or_default().path = dir.at("left/inner");
    w.ui.state.borrow_mut().drop_side = Some(0);
    w.ui.state.borrow_mut().drop_batch = vec![dir.0.join("left")];
    w.ui.drop_done();
    // Given time to be made, nothing is.
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(w.ui.core.transfers.jobs().is_empty());
}

#[test]
fn a_side_still_opening_or_without_a_folder_is_not_dropped_on() {
    let w = world();
    let dir = Folder::new();
    two_sides(&w, &dir);
    w.ui.state.borrow_mut().sides.entry(1).or_default().busy = true;
    w.ui.state.borrow_mut().drop_side = Some(1);
    w.ui.state.borrow_mut().drop_batch = vec![dir.0.join("a")];
    w.ui.drop_done();
    assert!(w.ui.core.transfers.jobs().is_empty());
    assert!(toasts(&w).iter().any(|t| t.contains("still opening its folder")), "{:?}", toasts(&w));
    // With the side unknown, only the side that is ready is offered.
    dropped(&w, &dir, &["a"]);
    assert_eq!(menu(&w).len(), 1);
    assert!(menu(&w)[0].starts_with("Left: "), "{:?}", menu(&w));
    // Neither ready: it says so, and asks nothing.
    w.ui.state.borrow_mut().drop_offer = None;
    w.ui.api().set_menu(Default::default());
    w.ui.state.borrow_mut().sides.entry(0).or_default().path = String::new();
    dropped(&w, &dir, &["a"]);
    assert!(menu(&w).is_empty());
    assert!(w.ui.core.transfers.jobs().is_empty());
}

/// Copies that wait on a question, so they never end by themselves.
fn waiting(w: &World, dir: &Folder, n: usize) -> Vec<JobId> {
    let ui = &w.ui;
    let ids: Vec<JobId> = (0..n)
        .map(|i| {
            std::fs::write(dir.0.join(format!("left/f{i}")), "new").unwrap();
            std::fs::write(dir.0.join(format!("right/f{i}")), "old").unwrap();
            ui.core.transfers.add(TransferRequest {
                from: ui.core.local_files(),
                from_path: dir.at(&format!("left/f{i}")),
                to: ui.core.local_files(),
                to_path: dir.at(&format!("right/f{i}")),
                policy: ConflictPolicy::Ask,
                preserve_dates: false,
            })
        })
        .collect();
    for id in &ids {
        super::wait_until(|| {
            ui.core.transfers.status(*id).is_ok_and(|s| s.state == JobState::AwaitingConflictResolution)
        });
    }
    ids
}

#[test]
fn stop_all_asks_first_then_stops_every_transfer_and_keeps_the_files() {
    let w = world();
    let dir = Folder::new();
    let ids = waiting(&w, &dir, 3);
    let a = w.ui.app.global::<Api>();
    w.ui.refresh_jobs();
    assert_eq!(a.get_jobs_going(), 3);
    w.ui.jobs_all("stop-all");
    assert_eq!(a.get_prompt_title(), "Stop every transfer?");
    w.ui.prompt_done(false);
    assert!(ids.iter().all(|id| !w.ui.core.transfers.status(*id).unwrap().state.is_over()), "no means no");
    w.ui.jobs_all("stop-all");
    w.ui.prompt_done(true);
    for id in &ids {
        super::wait_until(|| w.ui.core.transfers.status(*id).unwrap().state == JobState::Cancelled);
    }
    // The list follows the queue's changes, which may come a moment after each state.
    super::wait_until(|| {
        w.ui.refresh_jobs();
        (a.get_jobs_going(), a.get_jobs_failed()) == (0, 3)
    });
    assert_eq!(std::fs::read_to_string(dir.0.join("right/f0")).unwrap(), "old", "what was there stays");
    let row = a.get_jobs().row_data(0).unwrap();
    assert_eq!((row.status.as_str(), row.state), ("Stopped before the end", 2));
    w.ui.go("files");
    assert!(!labelled(&w.ui, "Try all again").is_empty());
}

#[test]
fn a_paused_transfer_lets_the_next_one_finish_and_each_row_says_which() {
    let w = world();
    let dir = Folder::new();
    w.ui.core.transfers.set_parallel(1);
    let ids = waiting(&w, &dir, 1);
    std::fs::write(dir.0.join("left/g"), "g").unwrap();
    let next = w.ui.core.transfers.add(TransferRequest {
        from: w.ui.core.local_files(),
        from_path: dir.at("left/g"),
        to: w.ui.core.local_files(),
        to_path: dir.at("right/g"),
        policy: ConflictPolicy::Overwrite,
        preserve_dates: false,
    });
    w.ui.core.transfers.pause(ids[0]).unwrap();
    let row =
        |id: JobId| w.ui.app.global::<Api>().get_jobs().iter().find(|r| crate::ui::big(r.id) == Some(id));
    // The list follows the queue's changes, which may come a moment after each state.
    super::wait_until(|| {
        w.ui.refresh_jobs();
        row(next).is_some_and(|r| r.state == 1) && row(ids[0]).is_some_and(|r| r.state == 3)
    });
    let rows = w.ui.app.global::<Api>().get_jobs();
    let done = rows.iter().find(|r| crate::ui::big(r.id) == Some(next)).unwrap();
    assert_eq!((done.status.as_str(), done.state), ("Finished", 1));
    let paused = rows.iter().find(|r| crate::ui::big(r.id) == Some(ids[0])).unwrap();
    assert_eq!(paused.state, 3);
    w.ui.core.transfers.close();
}

/// The organisation sets the checking of copies; everything else about transfers is the person's.
struct Checking;
impl shellglow_policy::Source for Checking {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        [("transfer.minimum_verification".to_string(), shellglow_policy::RawValue::Str("always".into()))]
            .into()
    }
}

fn transfer_settings(w: &World) -> Vec<crate::SettingRow> {
    w.ui.open_settings("File transfer");
    w.ui.refresh_settings();
    w.ui.api().get_settings().iter().collect()
}

#[test]
fn limits_checking_and_keeping_are_the_person_s_settings_until_the_organisation_sets_them() {
    use shellglow_core::transfer::verify::VerifyPolicy;
    let w = world();
    let rows = transfer_settings(&w);
    let titles: Vec<String> = rows.iter().map(|r| r.title.to_string()).collect();
    for wanted in [
        "Keep transfers across restarts",
        "Days to keep the transfer history",
        "Parallel transfers for each server",
        "Speed limit for all transfers (KiB/s)",
        "Speed limit for uploads (KiB/s)",
        "Speed limit for downloads (KiB/s)",
        "Speed limit for each server (KiB/s)",
        "Check copied files",
        "Automatic retries",
    ] {
        assert!(titles.iter().any(|t| t == wanted), "{wanted} in {titles:?}");
    }
    assert!(rows.iter().all(|r| !r.locked));
    // What is set reaches the queue at once.
    w.ui.set_setting("transfer.bandwidth_kib", "512");
    w.ui.set_setting("transfer.max_per_host", "2");
    w.ui.set_setting("transfer.minimum_verification", "when_supported");
    let p = w.ui.core.transfers.policy();
    assert_eq!((p.bandwidth.total, p.max_per_host), (512 * 1024, 2));
    assert_eq!(p.minimum_verification, VerifyPolicy::WhenSupported);
    assert_eq!(w.ui.core.settings.int("transfer.bandwidth_kib"), 512, "and is kept");
}

#[test]
fn the_organisation_s_checking_of_copies_is_shown_locked_and_wins() {
    use shellglow_core::transfer::verify::VerifyPolicy;
    let w = super::world_with(shellglow_policy::Policy::load(&Checking));
    let rows = transfer_settings(&w);
    let check = rows.iter().find(|r| r.key == "transfer.minimum_verification").unwrap();
    assert!(check.locked);
    assert!(
        w.ui.core
            .settings
            .set("transfer.minimum_verification", shellglow_policy::Value::Str("never".into()))
            .is_err()
    );
    assert_eq!(w.ui.core.transfers.policy().minimum_verification, VerifyPolicy::Always);
    assert!(!rows.iter().find(|r| r.key == "transfer.bandwidth_kib").unwrap().locked);
}
