// SPDX-License-Identifier: GPL-3.0-only
//! Lists, grids, tabs and what they show of their state, driven by keys alone and read the way a screen reader
//! reads them.

use super::{
    MASTER, World, ask_before_closing, connected, goes_on, hands, has_keyboard, labelled, press, three_tabs,
    titles, wait_for, world,
};
use crate::ui::{Ui, with_ui};
use crate::{EditConflictData, JobRow, Keys};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::{Key, WindowEvent as E};
use slint::{ComponentHandle, Model};
use std::rc::Rc;

pub(super) fn key(ui: &Ui, key: impl Into<slint::SharedString>) {
    with(ui, &[], key);
}

/// A key pressed with others held: the modifiers first, let go of last.
pub(super) fn with(ui: &Ui, held: &[Key], key: impl Into<slint::SharedString>) {
    let win = ui.app.window();
    let key: slint::SharedString = key.into();
    for m in held {
        win.dispatch_event(E::KeyPressed { text: (*m).into() });
    }
    win.dispatch_event(E::KeyPressed { text: key.clone() });
    win.dispatch_event(E::KeyReleased { text: key });
    for m in held.iter().rev() {
        win.dispatch_event(E::KeyReleased { text: (*m).into() });
    }
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
}

/// Tab until the keyboard is on what is at `element`.
pub(super) fn tab_to(ui: &Ui, element: &ElementHandle) {
    let (y, tall) = (element.absolute_position().y, element.size().height);
    for _ in 0..120 {
        key(ui, Key::Tab);
        let k = ui.app.global::<Keys>();
        if (k.get_at() - y).abs() < 0.5 && (k.get_tall() - tall).abs() < 0.5 {
            return;
        }
    }
    panic!("Tab never reaches the element at {y}, {tall} high: {:?}", element.accessible_label());
}

/// The keyboard's stop in the left side's file list, which says it is the file list.
fn file_list(ui: &Ui) -> ElementHandle {
    ElementQuery::from_root(&ui.app)
        .match_predicate(|e| e.accessible_description().is_some_and(|d| d == "File list"))
        .find_first()
        .expect("no file list to stop at")
}

/// The Files page with a folder of this computer on the left: `sub/`, `a.txt`, `b.txt`, `c.txt`.
fn files(w: &World) -> std::path::PathBuf {
    let _in = w._rt.enter();
    let ui = &w.ui;
    let dir = std::env::temp_dir().join(format!("sy-keys-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    ui.go("files");
    let fs = ui.core.local_files();
    let path = dir.to_string_lossy().replace('\\', "/");
    let listed = w._rt.block_on(fs.list(&path)).unwrap();
    {
        let mut state = ui.state.borrow_mut();
        let side = state.sides.entry(0).or_default();
        side.fs = Some(fs);
        side.path = path;
        side.files = listed;
        side.busy = false;
        side.problem.clear();
        side.chosen.clear();
    }
    ui.show_side(0);
    dir
}

fn chosen(ui: &Ui) -> Vec<String> {
    ui.api().get_left().files.iter().filter(|f| f.chosen).map(|f| f.name.to_string()).collect()
}

#[test]
fn files_are_chosen_with_the_keyboard_alone() {
    let w = world();
    let ui = &w.ui;
    let dir = files(&w);
    tab_to(ui, &file_list(ui));
    key(ui, Key::DownArrow);
    assert_eq!(chosen(ui), ["a.txt"]);
    with(ui, &[Key::Shift], Key::DownArrow);
    assert_eq!(chosen(ui), ["a.txt", "b.txt"]);
    // Back again with Shift takes it out again.
    with(ui, &[Key::Shift], Key::UpArrow);
    assert_eq!(chosen(ui), ["a.txt"]);
    // Ctrl moves without choosing; Space adds the one the keys are on.
    with(ui, &[Key::Control], Key::DownArrow);
    with(ui, &[Key::Control], Key::DownArrow);
    assert_eq!(chosen(ui), ["a.txt"]);
    key(ui, " ");
    assert_eq!(chosen(ui), ["a.txt", "c.txt"]);
    key(ui, Key::Home);
    assert_eq!(chosen(ui), ["sub"]);
    key(ui, Key::End);
    assert_eq!(chosen(ui), ["c.txt"]);
    key(ui, Key::PageUp);
    assert_eq!(chosen(ui), ["sub"]);
    key(ui, Key::PageDown);
    assert_eq!(chosen(ui), ["c.txt"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn files_are_opened_deleted_and_have_their_menu_from_the_keyboard() {
    let w = world();
    let ui = &w.ui;
    let dir = files(&w);
    tab_to(ui, &file_list(ui));
    key(ui, Key::DownArrow);
    with(ui, &[Key::Shift], Key::F10);
    assert!(ui.api().get_menu_open(), "Shift+F10 opens the menu");
    assert!(ui.api().get_menu().iter().any(|m| m.id == "delete"));
    key(ui, Key::Escape);
    assert!(!ui.api().get_menu_open());
    key(ui, Key::Menu);
    assert!(ui.api().get_menu_open(), "so does the Menu key, and the list has the keyboard still");
    key(ui, Key::Escape);
    key(ui, Key::Delete);
    assert!(ui.api().get_prompt_open(), "Delete asks first");
    key(ui, Key::Escape);
    assert!(!ui.api().get_prompt_open());
    key(ui, Key::Home);
    let _in = w._rt.enter();
    key(ui, "\n");
    assert!(ui.state.borrow().sides.get(&0).is_some_and(|s| s.busy), "Enter opens the folder");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn columns_are_sorted_from_the_keyboard_and_rows_say_they_are_selected() {
    let w = world();
    let ui = &w.ui;
    let dir = files(&w);
    let head = labelled(ui, "Name").into_iter().next().unwrap();
    tab_to(ui, &head);
    assert!(!ui.api().get_left().down);
    key(ui, "\n");
    assert!(ui.api().get_left().down, "the column sorts");
    let row = || {
        labelled(ui, "a.txt")
            .into_iter()
            .find(|e| e.accessible_item_selectable() == Some(true))
            .expect("a row that can be selected")
    };
    assert_eq!(row().accessible_item_selected(), Some(false));
    let at = ui.api().get_left().files.iter().position(|f| f.name == "a.txt").unwrap();
    ui.file_pick(0, at as i32, false, false);
    assert_eq!(row().accessible_item_selected(), Some(true));
    let _ = std::fs::remove_dir_all(dir);
}

/// Delete pressed in the file list: the question it opens, answered with Escape.
fn delete_asks(ui: &Ui) -> String {
    key(ui, Key::Delete);
    assert!(ui.api().get_prompt_open(), "Delete asks first");
    let title = ui.api().get_prompt_title().to_string();
    key(ui, Key::Escape);
    assert!(!ui.api().get_prompt_open());
    title
}

/// The same folder with three more files in it, whose names start with a dot, all of them shown.
fn files_with_dots(w: &World) -> std::path::PathBuf {
    let dir = files(w);
    let _in = w._rt.enter();
    let ui = &w.ui;
    for name in [".x", ".y", ".z"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let path = dir.to_string_lossy().replace('\\', "/");
    let listed = w._rt.block_on(ui.core.local_files().list(&path)).unwrap();
    ui.state.borrow_mut().sides.entry(0).or_default().files = listed;
    ui.file_hidden(0);
    assert!(ui.api().get_left().hidden);
    dir
}

#[test]
fn what_a_filter_hides_is_no_longer_chosen() {
    let w = world();
    let ui = &w.ui;
    let dir = files(&w);
    tab_to(ui, &file_list(ui));
    key(ui, Key::DownArrow);
    with(ui, &[Key::Shift], Key::DownArrow);
    with(ui, &[Key::Shift], Key::DownArrow);
    assert_eq!(chosen(ui), ["a.txt", "b.txt", "c.txt"]);
    // Only the folder is left to see. Nothing is chosen, so Delete takes the row the keys are on.
    ui.file_filter(0, "sub");
    assert_eq!(delete_asks(ui), ui.say("remove-files", "sub", ""));
    ui.file_filter(0, "");
    assert_eq!(chosen(ui), ["sub"]);
    assert_eq!(ui.api().get_left().chosen, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_a_filter_still_shows_stays_chosen() {
    let w = world();
    let ui = &w.ui;
    let dir = files(&w);
    tab_to(ui, &file_list(ui));
    key(ui, Key::DownArrow);
    with(ui, &[Key::Shift], Key::DownArrow);
    assert_eq!(chosen(ui), ["a.txt", "b.txt"]);
    // "sub" and "b.txt" are left. The keys go to the folder, and Delete still means the chosen file.
    ui.file_filter(0, "b");
    with(ui, &[Key::Control], Key::UpArrow);
    assert_eq!(ui.api().get_left().cursor, 0);
    assert_eq!(delete_asks(ui), ui.say("remove-files", "b.txt", ""));
    ui.file_filter(0, "");
    assert_eq!(chosen(ui), ["b.txt"]);
    assert_eq!(ui.api().get_left().chosen, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dot_files_hidden_again_are_no_longer_chosen() {
    let w = world();
    let ui = &w.ui;
    let dir = files_with_dots(&w);
    tab_to(ui, &file_list(ui));
    key(ui, Key::DownArrow);
    with(ui, &[Key::Shift], Key::DownArrow);
    with(ui, &[Key::Shift], Key::DownArrow);
    assert_eq!(chosen(ui), [".x", ".y", ".z"]);
    ui.file_hidden(0);
    assert_eq!(delete_asks(ui), ui.say("remove-files", "sub", ""));
    ui.file_hidden(0);
    assert_eq!(chosen(ui), ["sub"]);
    assert_eq!(ui.api().get_left().chosen, 1);
    let _ = std::fs::remove_dir_all(dir);
}

fn hosts(w: &World, names: &[&str]) {
    let _in = w._rt.enter();
    for name in names {
        let h = shellglow_core::model::Host {
            label: (*name).into(),
            address: format!("{name}.example"),
            ..Default::default()
        };
        w.ui.core.save_host(h).unwrap();
    }
    w.ui.go("hosts");
    w.ui.refresh_hosts();
}

fn card(ui: &Ui, name: &str) -> ElementHandle {
    labelled(ui, name).into_iter().next().unwrap_or_else(|| panic!("no card {name}"))
}

#[test]
fn arrows_move_between_host_cards_and_the_grid_is_one_stop() {
    const NAMES: [&str; 4] = ["alpha", "bravo", "charlie", "delta"];
    let w = world();
    let ui = &w.ui;
    hosts(&w, &NAMES);
    let first = card(ui, "alpha");
    let top = first.absolute_position().y;
    let columns = NAMES.iter().filter(|n| card(ui, n).absolute_position().y == top).count();
    assert!((2..4).contains(&columns), "two rows of cards: {columns}");
    let below = card(ui, NAMES[columns]).absolute_position().y;
    tab_to(ui, &first);
    let at = || ui.app.global::<Keys>().get_at();
    // Down a row, and up again.
    key(ui, Key::DownArrow);
    assert_eq!(at(), below);
    key(ui, Key::UpArrow);
    assert_eq!(at(), top);
    // Past its Edit and More buttons, Tab leaves the grid: no other card is a stop.
    for _ in 0..3 {
        key(ui, Key::Tab);
    }
    assert!((at() - top).abs() > 1.0 && (at() - below).abs() > 1.0, "{}", at());
    for _ in 0..3 {
        key(ui, Key::Backtab);
    }
    let _in = w._rt.enter();
    key(ui, Key::RightArrow);
    key(ui, "\n");
    assert_eq!(titles(ui), ["bravo"], "Right went to the next card, and Enter opened it");
}

/// Many hosts at once, in groups when there are any, shown on the Hosts page.
fn many(w: &World, hosts: usize, groups: usize) {
    use shellglow_core::model::{Group, Host};
    let store = &w.ui.core.store;
    let groups: Vec<Group> = (0..groups)
        .map(|i| Group { id: format!("g{i:04}"), name: format!("site{i:04}"), ..Default::default() })
        .collect();
    let hosts: Vec<Host> = (0..hosts)
        .map(|i| Host {
            id: format!("h{i:05}"),
            label: format!("host{i:05}"),
            address: format!("10.0.{}.{}", i / 250, i % 250),
            group: groups.get(i % groups.len().max(1)).map(|g| g.id.clone()),
            ..Default::default()
        })
        .collect();
    if !groups.is_empty() {
        store.put_all(&groups, "").unwrap();
    }
    store.put_all(&hosts, "").unwrap();
    w.ui.go("hosts");
    w.ui.refresh_hosts();
}

/// Rows that remember which of them were read: a card reads its own when it is made.
struct Read<T>(slint::VecModel<T>, Rc<std::cell::RefCell<std::collections::BTreeSet<usize>>>);
impl<T: Clone + 'static> Model for Read<T> {
    type Data = T;
    fn row_count(&self) -> usize {
        self.0.row_count()
    }
    fn row_data(&self, row: usize) -> Option<T> {
        self.1.borrow_mut().insert(row);
        self.0.row_data(row)
    }
    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        self.0.model_tracker()
    }
}

#[test]
fn only_the_cards_near_the_view_are_made_however_many_hosts_there_are() {
    let w = world();
    let ui = &w.ui;
    many(&w, 2_000, 300);
    let (hosts, groups) = (Rc::default(), Rc::default());
    let a = ui.api();
    let all = a.get_hosts().iter().collect::<Vec<_>>();
    assert_eq!(all.len(), 2_000);
    a.set_hosts(Rc::new(Read(all.into(), Rc::clone(&hosts))).into());
    let all = a.get_groups().iter().collect::<Vec<_>>();
    assert_eq!(all.len(), 300);
    a.set_groups(Rc::new(Read(all.into(), Rc::clone(&groups))).into());
    let made = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
        assert!(!labelled(ui, "Groups").is_empty() || !labelled(ui, "Hosts").is_empty());
        (hosts.borrow().len(), groups.borrow().len())
    };
    let (h, g) = made();
    assert!(g > 0 && g < 150, "{g} of 300 group cards");
    assert!(h < 100, "{h} of 2000 host cards, all of them below the view");
    // A change to one row nobody sees makes nothing.
    let before = made();
    let mut row = a.get_hosts().row_data(1_500).unwrap();
    row.state = 1;
    hosts.borrow_mut().clear();
    a.get_hosts().set_row_data(1_500, row);
    assert_eq!(made().0, 0, "{before:?}");
}

#[test]
fn the_keyboard_reaches_every_card_of_a_long_list() {
    let w = world();
    let ui = &w.ui;
    many(&w, 2_000, 0);
    let top = |name: &str| card(ui, name).absolute_position().y;
    let focused = || ui.app.global::<Keys>().get_at();
    let (tall, first) = (ui.app.window().size().to_logical(1.0).height, top("host00000"));
    tab_to(ui, &card(ui, "host00000"));
    // The last one, which wasn't there yet: it is made, scrolled to, and has the keyboard.
    key(ui, Key::End);
    key(ui, Key::LeftArrow);
    key(ui, Key::RightArrow);
    let y = top("host01999");
    assert!(y > 0.0 && y < tall, "the last card is on screen: {y} of {tall}");
    assert!((focused() - y).abs() < 1.0, "and has the keyboard: {} {y}", focused());
    // Page by page, through cards made on the way.
    for _ in 0..30 {
        key(ui, Key::PageUp);
    }
    key(ui, Key::Home);
    assert_eq!(top("host00000"), first, "back at the top");
    // A card that has the keyboard is kept while the list is scrolled away from it, and Enter opens that one.
    key(ui, Key::RightArrow);
    let at = card(ui, "host00000").absolute_position();
    let position = slint::LogicalPosition::new(at.x + 20.0, at.y + 20.0);
    for _ in 0..40 {
        ui.app.window().dispatch_event(E::PointerScrolled { position, delta_x: 0.0, delta_y: -500.0 });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    }
    assert!(labelled(ui, "host00001").is_empty(), "scrolled far away");
    let _in = w._rt.enter();
    key(ui, "\n");
    assert_eq!(titles(ui), ["host00001"]);
}

#[test]
fn scrolling_to_cards_doesn_t_take_the_keyboard_from_the_search() {
    let w = world();
    let ui = &w.ui;
    many(&w, 2_000, 0);
    tab_to(ui, &card(ui, "host00000"));
    key(ui, Key::End);
    key(ui, Key::Home);
    let held = ui.app.global::<Keys>().get_turn();
    key(ui, Key::Backtab);
    let left = ui.app.global::<Keys>().get_turn();
    // Fewer hosts, then all of them again: cards are made anew, and none takes the keyboard.
    for text in ["host0000", "host01999", ""] {
        ui.api().set_host_search(text.into());
        ui.show_hosts();
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
        assert!(!labelled(ui, if text == "host01999" { text } else { "host00000" }).is_empty());
    }
    assert!(left >= held);
    assert_eq!(ui.app.global::<Keys>().get_turn(), left, "no card took the keyboard");
}

fn tab_element(ui: &Ui, title: &str) -> ElementHandle {
    labelled(ui, title).into_iter().find(|e| e.accessible_role() == Some(AccessibleRole::Tab)).unwrap()
}

fn active(ui: &Ui) -> Vec<String> {
    ui.api().get_tabs().iter().filter(|t| t.active).map(|t| t.title.to_string()).collect()
}

#[test]
fn tabs_are_picked_renamed_and_closed_from_the_keyboard() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.go("keys");
    assert_eq!(active(ui), ["three"]);
    // One stop, on the tab in front; arrows move along the strip.
    tab_to(ui, &tab_element(ui, "three"));
    key(ui, Key::LeftArrow);
    key(ui, "\n");
    assert_eq!(active(ui), ["two"]);
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "two"));
    with(ui, &[Key::Shift], Key::F10);
    assert!(ui.api().get_menu_open(), "Shift+F10 opens the tab's menu");
    assert!(ui.api().get_menu().iter().any(|m| m.id == "rename"));
    key(ui, Key::Escape);
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "two"));
    key(ui, Key::F2);
    assert!(ui.api().get_prompt_open(), "F2 asks for the new name");
    assert_eq!(ui.api().get_prompt_text(), "two");
    key(ui, Key::Escape);
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "two"));
    let _in = w._rt.enter();
    // What closing asks has a test of its own.
    ask_before_closing(ui, false);
    key(ui, Key::Delete);
    assert_eq!(titles(ui), ["one", "three"]);
}

/// Closing the pane in view, and nothing that is out of it.
#[test]
fn ctrl_shift_w_closes_only_a_terminal_in_view() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    three_tabs(&w);
    // Without the question, which would keep a terminal open as well.
    ask_before_closing(ui, false);
    for page in ["hosts", "files", "snippets", "settings"] {
        ui.go(page);
        with(ui, &[Key::Control, Key::Shift], "w");
        assert_eq!(titles(ui), ["one", "two", "three"], "on {page}");
        // The window does hear its keys there.
        with(ui, &[Key::Control], "k");
        assert!(ui.api().get_palette_open(), "on {page}");
        with(ui, &[Key::Control], "k");
        assert!(!ui.api().get_palette_open(), "on {page}");
    }
    ui.go("terminal");
    with(ui, &[Key::Control, Key::Shift], "w");
    assert_eq!(titles(ui), ["one", "two"]);
}

/// A new tab shows the hosts, and is closed with the same keys.
#[test]
fn ctrl_shift_w_closes_a_new_tab() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    three_tabs(&w);
    press(ui, "New tab");
    assert_eq!((titles(ui).len(), ui.api().get_page().as_str()), (4, "hosts"));
    // Only these: what else works on the Terminals page doesn't start here.
    with(ui, &[Key::Control, Key::Shift], "d");
    assert_eq!((titles(ui).len(), ui.core.sessions().len()), (4, 3));
    with(ui, &[Key::Control, Key::Shift], "w");
    assert_eq!(titles(ui), ["one", "two", "three"]);
    assert_eq!(ui.api().get_page(), "terminal");
}

#[test]
fn closing_a_connected_terminal_is_asked_about_and_answered_from_the_keyboard() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let s = connected(&w, "web");
    assert!(has_keyboard(ui, &s.id, "Terminal web"));
    let close = || with(ui, &[Key::Control, Key::Shift], "w");
    close();
    assert_eq!(ui.api().get_prompt_title(), "Close this tab?");
    assert!(ui.api().get_prompt_open());
    // The question has the keyboard: the same keys do nothing more, and Enter isn't yes.
    close();
    key(ui, "\n");
    assert!(ui.api().get_prompt_open() && goes_on(ui, &s));
    key(ui, Key::Escape);
    assert!(!ui.api().get_prompt_open(), "it was asked once, and Escape is no");
    assert!(goes_on(ui, &s));
    assert!(has_keyboard(ui, &s.id, "Terminal web"), "the terminal has the keyboard again");
    // Delete on its tab asks as well.
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "web"));
    key(ui, Key::Delete);
    assert!(ui.api().get_prompt_open() && goes_on(ui, &s));
    ui.api().invoke_prompt_done(true);
    assert!(titles(ui).is_empty() && ui.core.session(&s.id).is_none());
}

/// The question takes the keyboard from the tab. Away from the Terminals page no terminal takes it after that,
/// so a tab that stays has it again: that tab, not the one in front.
#[test]
fn a_tab_that_stays_open_has_the_keyboard_again() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "two"));
    key(ui, Key::LeftArrow);
    let ask = |when: &str| {
        key(ui, Key::Delete);
        assert!(ui.api().get_prompt_open(), "{when}: Delete doesn't reach the tab");
    };
    let kept = || !ui.api().get_prompt_open() && goes_on(ui, &one) && goes_on(ui, &two);
    ask("at first");
    key(ui, Key::Escape);
    assert!(kept(), "Escape is no");
    ask("after Escape");
    tab_to(ui, controls(ui, "Cancel").first().unwrap());
    key(ui, "\n");
    assert!(kept(), "Cancel is no");
    ask("after Cancel");
    ui.api().invoke_prompt_done(true);
    assert_eq!(titles(ui), ["two"], "the same tab was asked about each time");
    assert!(goes_on(ui, &two));
}

/// A connection's question waits for the one about the tab and opens as that closes. It has the keyboard then,
/// not the tab behind it, which has it again once that is answered too.
#[test]
fn a_connection_s_question_has_the_keyboard_before_the_tab_behind_it() {
    use shellglow_core::session::Question;
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "two"));
    key(ui, Key::LeftArrow);
    let sign_in = Question::SignIn { host: "web".into(), port: 22, user: String::new(), retry: false };
    let host_key = Question::HostKey {
        host: "web".into(),
        algorithm: "ed25519".into(),
        fingerprint: "SHA256:x".into(),
        previous: None,
    };
    for (what, question) in [("a sign-in", sign_in), ("a server's key", host_key)] {
        key(ui, Key::Delete);
        assert!(a.get_prompt_open(), "{what}: Delete doesn't reach the tab");
        let core = ui.core.clone();
        w._rt.spawn(async move { core.ask_for_test(question).await });
        wait_for("the question", &|| !ui.core.questions().is_empty());
        ui.show_question();
        assert!(!a.get_asking(), "{what} waits");
        key(ui, Key::Escape);
        assert!(!a.get_prompt_open() && a.get_asking(), "{what} opens as the other closes");
        key(ui, Key::Escape);
        assert!(!a.get_asking(), "{what}: Escape doesn't reach it");
        wait_for("the answer", &|| ui.core.questions().is_empty());
        assert!(goes_on(ui, &one) && goes_on(ui, &two), "{what}");
    }
    key(ui, Key::Delete);
    assert!(a.get_prompt_open(), "the tab has the keyboard again");
    a.invoke_prompt_done(true);
    assert_eq!(titles(ui), ["two"]);
}

/// The lock takes the question away, and the lock screen has the keyboard then, not the hidden tab.
#[test]
fn a_tab_whose_question_goes_with_the_lock_leaves_the_keyboard_to_the_lock_screen() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "one"));
    key(ui, Key::Delete);
    assert!(a.get_prompt_open());
    ui.cover(true);
    a.set_lock_mode(2);
    assert!(!labelled(ui, "Unlock").is_empty());
    assert!(!a.get_prompt_open());
    // Escape in its field goes from the PIN to the master password.
    key(ui, Key::Escape);
    assert_eq!(a.get_lock_mode(), 1, "the lock screen doesn't have the keyboard");
    ui.cover(false);
    window_keys_answer(ui, "unlocked");
    assert!(goes_on(ui, &one));
}

/// An update that was ready behind the lock is offered as the lock goes. It has the keyboard then, not the tab whose
/// question the lock took away, which has it again once the update is closed.
#[test]
fn an_update_offered_at_the_unlock_has_the_keyboard_before_the_tab_behind_it() {
    use shellglow_core::engine::UpdateStep;
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let _in = w._rt.enter();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    let one = connected(&w, "one");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "one"));
    key(ui, Key::Delete);
    assert!(a.get_prompt_open());
    ui.action("lock");
    assert!(a.get_locked() && !a.get_prompt_open());
    ui.core.update_step_for_test(UpdateStep::Ready("update".into()));
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && a.get_update_open(), "offered in the same step");
    key(ui, Key::Escape);
    assert!(!a.get_update_open(), "Escape doesn't reach the update");
    key(ui, Key::Delete);
    assert!(a.get_prompt_open(), "the tab has the keyboard again");
    assert!(goes_on(ui, &one));
}

/// What opens by itself under the question about a tab has the keyboard once that is answered, not the tab behind
/// it, which has it again once what opened is closed too.
#[test]
fn a_dialog_under_a_tab_s_question_has_the_keyboard_before_the_tab_behind_it() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "one"));
    // No script runs here: what it would ask has nothing to type in, and any answer closes it.
    a.set_script_form_first(-1);
    a.on_script_form_answer(|_| with_ui(|ui| ui.api().set_script_form_open(false)));
    let conflict = EditConflictData {
        open: true,
        id: "edit-1".into(),
        name: "notes.txt".into(),
        ..EditConflictData::default()
    };
    let opens: [(&str, &dyn Fn()); 4] = [
        ("a file changed on the server", &|| a.set_edit_conflict(conflict.clone())),
        ("what a script asks", &|| a.set_script_form_open(true)),
        ("hosts another start brings in", &|| ui.import_open()),
        ("Proton Pass's program", &|| ui.pass_install_open()),
    ];
    for (what, open) in opens {
        key(ui, Key::Delete);
        assert!(a.get_prompt_open(), "{what}: Delete doesn't reach the tab");
        open();
        key(ui, Key::Escape);
        assert!(!a.get_prompt_open() && a.get_covered(), "{what}: Escape is for the question over it");
        key(ui, Key::Escape);
        assert!(!a.get_covered(), "{what}: Escape doesn't reach it");
        assert!(goes_on(ui, &one), "{what}");
    }
    key(ui, Key::Delete);
    assert!(a.get_prompt_open(), "the tab has the keyboard again");
}

/// A tab's menu takes the keyboard from it as well. The question before sharing opens as the menu closes and has the
/// keyboard then, not the tab behind it, which has it again once that is answered.
#[test]
fn sharing_from_a_tab_s_menu_has_the_keyboard_before_the_tab_behind_it() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let _in = w._rt.enter();
    ui.core.set_ai(true).unwrap();
    let one = connected(&w, "one");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "one"));
    with(ui, &[Key::Shift], Key::F10);
    assert!(a.get_menu_open(), "Shift+F10 opens the tab's menu");
    assert_eq!(a.get_menu().row_data(0).unwrap().id, "share-ai");
    key(ui, Key::DownArrow);
    key(ui, "\n");
    assert!(!a.get_menu_open() && a.get_share_open(), "it opens as the menu closes");
    key(ui, Key::Escape);
    assert!(!a.get_share_open(), "Escape doesn't reach it");
    key(ui, Key::Delete);
    assert!(a.get_prompt_open(), "the tab has the keyboard again");
    assert!(goes_on(ui, &one));
}

/// A host's sheet lies beside the tabs, and a page's own dialog can be left open on that page: neither keeps the
/// keyboard from a tab that stays.
#[test]
fn a_tab_that_stays_open_has_the_keyboard_again_beside_a_host_s_sheet() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    ui.go("keys");
    tab_to(ui, &tab_element(ui, "one"));
    // Neither takes the keyboard here, as if the person had come from it to the tab.
    let opens: [(&str, &dyn Fn()); 2] = [
        ("another page's dialog", &|| a.set_forward_open(true)),
        ("a host's sheet", &|| a.set_sheet_open(true)),
    ];
    for (what, open) in opens {
        open();
        for _ in 0..2 {
            key(ui, Key::Delete);
            assert!(a.get_prompt_open(), "{what}: Delete doesn't reach the tab");
            key(ui, Key::Escape);
            assert!(!a.get_prompt_open() && goes_on(ui, &one), "{what}");
        }
    }
}

/// Nothing was asked, so there is nothing to come back from: a question about something else, later, doesn't
/// give the keyboard to a tab, where the next Delete would close it.
#[test]
fn a_tab_closed_at_once_gives_no_other_tab_the_keyboard_later() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let (link, end) = shellglow_core::session::link();
    let ended = ui.core.open_link("ended", link, (80, 24));
    ui.show_session(&ended);
    drop(end);
    wait_for("the connection to end", &|| matches!(ended.state(), shellglow_core::live::State::Ended(_)));
    connected(&w, "one");
    connected(&w, "two");
    ui.go("keys");
    let first_closes_at_once = |why: &str, left: &[&str]| {
        tab_to(ui, &tab_element(ui, "two"));
        key(ui, Key::Home);
        key(ui, Key::Delete);
        assert!(!ui.api().get_prompt_open(), "{why}: it was asked about");
        assert_eq!(titles(ui), left, "{why}");
        ui.prompt("Rename this?", "", Some("old"), "Rename", false, Box::new(|_, _, _| {}));
        shown(ui, "Rename this?");
        key(ui, Key::Escape);
        assert!(!ui.api().get_prompt_open(), "{why}");
        key(ui, Key::Delete);
        assert!(!ui.api().get_prompt_open(), "{why}: a tab has the keyboard");
        assert_eq!(titles(ui), left, "{why}: a tab has the keyboard");
        window_keys_answer(ui, why);
    };
    first_closes_at_once("nothing to lose", &["one", "two"]);
    ask_before_closing(ui, false);
    first_closes_at_once("told not to ask", &["two"]);
}

/// The palette and the shortcuts page offer what the tab's menu does, so a terminal's keys can't keep it away.
#[test]
fn renaming_a_tab_can_be_given_keys_and_is_in_the_palette() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    for id in ["tabs.rename", "tabs.menu"] {
        assert!(shellglow_core::shortcuts::action(id).is_some(), "{id}");
    }
    ui.palette_search("rename tab");
    let found: Vec<String> = ui.api().get_palette().iter().map(|p| p.title.to_string()).collect();
    assert!(found.iter().any(|t| t == "Rename tab"), "{found:?}");
}

/// Its field goes away with it, and the keyboard used to go nowhere until something was clicked.
#[test]
fn the_window_s_keys_go_on_working_once_the_palette_closes() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let palette = || with(ui, &[Key::Control], "k");
    ui.go("hosts");
    palette();
    assert!(a.get_palette_open());
    // Closed by its own keys, by Escape, and by choosing something.
    palette();
    assert!(!a.get_palette_open(), "its keys close it as well");
    palette();
    assert!(a.get_palette_open(), "after its own keys");
    key(ui, Key::Escape);
    assert!(!a.get_palette_open());
    palette();
    assert!(a.get_palette_open(), "after Escape");
    ui.palette_search("port scan");
    key(ui, "\n");
    assert_eq!((a.get_palette_open(), a.get_page().as_str()), (false, "tools"));
    palette();
    assert!(a.get_palette_open(), "after a choice");
    // What opens by a choice still takes the keyboard.
    ui.palette_search("new host");
    key(ui, "\n");
    assert!(a.get_sheet_open());
    for c in ["b", "o", "x"] {
        key(ui, c);
    }
    assert_eq!(a.get_form().label, "box");
}

#[test]
fn the_window_s_keys_go_on_working_once_it_is_unlocked() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
        labelled(ui, "Unlock").len()
    };
    ui.go("hosts");
    ui.cover(true);
    a.set_lock_mode(2);
    assert!(settle() > 0);
    a.set_lock_busy(true);
    settle();
    with(ui, &[Key::Control], "k");
    assert!(!a.get_palette_open(), "not from behind the lock");
    // As an unlock that worked does: uncovered, then no longer busy.
    ui.cover(false);
    a.set_lock_busy(false);
    assert_eq!(settle(), 0);
    with(ui, &[Key::Control], "k");
    assert!(a.get_palette_open());
}

/// The window's own keys answer: the palette's comes up, once, and goes again.
fn window_keys_answer(ui: &Ui, after: &str) {
    let a = ui.api();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    assert!(!a.get_palette_open(), "{after}: open before");
    with(ui, &[Key::Control], "k");
    assert!(a.get_palette_open(), "{after}: the window's keys don't answer");
    key(ui, Key::Escape);
    assert!(!a.get_palette_open(), "{after}");
}

/// Up and holding the keyboard, so that keys go to it and not to what is behind.
fn shown(ui: &Ui, title: &str) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    assert!(!labelled(ui, title).is_empty(), "{title} isn't shown");
}

/// The import dialog took the keyboard and went away with it; nothing gave it back until a click (#178).
#[test]
fn the_window_s_keys_go_on_working_once_the_import_dialog_closes_by_any_way_out() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let title = "Where are your hosts now?";
    ui.go("hosts");
    window_keys_answer(ui, "before");
    let ways: [(&str, &dyn Fn()); 4] = [
        ("Escape", &|| key(ui, Key::Escape)),
        ("Cancel", &|| press(ui, "Cancel")),
        ("closed by the window", &|| ui.import_close()),
        ("a click beside it", &|| {
            let win = ui.app.window();
            let at = slint::LogicalPosition::new(8.0, win.size().height as f32 / win.scale_factor() - 8.0);
            let button = slint::platform::PointerEventButton::Left;
            win.dispatch_event(E::PointerPressed { position: at, button });
            win.dispatch_event(E::PointerReleased { position: at, button });
        }),
    ];
    for (how, close) in ways {
        // Opened again and again: each time the same.
        for _ in 0..2 {
            ui.import_open();
            shown(ui, title);
            with(ui, &[Key::Control], "k");
            assert!(!a.get_palette_open(), "{how}: the window's keys wait while the dialog is up");
            close();
            assert_eq!(a.get_import_step(), 0, "{how}: still open");
            window_keys_answer(ui, how);
        }
    }
    // A step that goes wrong and is put right first: the dialog still gives the keyboard back.
    ui.import_open();
    shown(ui, title);
    a.set_import_step(2);
    shown(ui, "Cancel");
    a.set_import_step(1);
    key(ui, Key::Escape);
    window_keys_answer(ui, "after another step");
}

/// Every dialog over the window, by Escape and by the window closing it: its shortcuts work after, without a
/// click. Each is opened twice, so a second time is no different.
#[test]
fn the_window_s_keys_go_on_working_once_any_dialog_closes() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    // Opened (`true`) or closed by the window, as the code that owns each does it.
    let set = |name: &str, on: bool| match name {
        "paste" => a.set_paste_open(on),
        "passbolt" => a.set_passbolt_open(on),
        "bitwarden" => a.set_bitwarden_open(on),
        "proton pass" => a.set_pass_install_open(on),
        "reservations" => a.set_reservations_open(on),
        "ai program" => a.set_ai_add_open(on),
        "picker" => a.set_picker_open(on),
        "forward" => a.set_forward_open(on),
        "snippet" => a.set_snippet_open(on),
        "macro" => a.set_macro_open(on),
        "edit conflict" if on => a.set_edit_conflict(EditConflictData {
            open: true,
            id: "edit-1".into(),
            name: "notes.txt".into(),
            ..EditConflictData::default()
        }),
        "edit conflict" => ui.close_edit_conflict(),
        "prompt" if on => ui.prompt("Rename this?", "", Some("old"), "Rename", false, Box::new(|_, _, _| {})),
        "prompt" => ui.prompt_done(false),
        "keys" if on => ui.shortcut_record("app.palette"),
        "keys" => ui.shortcut_cancel(),
        other => panic!("no dialog {other}"),
    };
    let dialogs = [
        ("paste", "Paste this?"),
        ("passbolt", "Connect Passbolt"),
        ("bitwarden", "Connect Bitwarden"),
        ("proton pass", "Install Proton Pass's program"),
        ("reservations", "DHCP reservations"),
        ("ai program", "Add an AI program"),
        ("picker", "Choose a file"),
        ("forward", "New rule"),
        ("snippet", "New snippet"),
        ("macro", "Edit macro"),
        ("edit conflict", "File changed on the server"),
        ("prompt", "Rename this?"),
        ("keys", "Keys for Command palette"),
    ];
    for (name, title) in dialogs {
        // A page's own dialog is drawn on that page.
        ui.go(match name {
            "forward" => "forwards",
            "snippet" | "macro" => "snippets",
            _ => "hosts",
        });
        let open = || set(name, true);
        let close = || set(name, false);
        for (how, by_escape) in [("Escape", true), ("closed by the window", false)] {
            for _ in 0..2 {
                open();
                shown(ui, title);
                assert!(a.get_covered(), "{name}: not said to cover the window");
                if by_escape {
                    key(ui, Key::Escape);
                } else {
                    close();
                }
                i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
                assert!(!a.get_covered(), "{name}, {how}: still up");
                window_keys_answer(ui, &format!("{name}, {how}"));
            }
        }
    }
    // The Keys page's own, which only its buttons open.
    ui.go("keys");
    for (name, opener, title) in [("key", "New key", "New key"), ("sign-in", "New sign-in", "New sign-in")] {
        for (how, by_escape) in [("Escape", true), ("Cancel", false)] {
            controls(ui, opener).first().unwrap().invoke_accessible_default_action();
            shown(ui, title);
            assert!(a.get_covered(), "{name}: not said to cover the window");
            if by_escape {
                key(ui, Key::Escape);
            } else {
                press(ui, "Cancel");
            }
            assert!(!a.get_covered(), "{name}, {how}: still up");
            window_keys_answer(ui, &format!("{name}, {how}"));
        }
    }
    // Left open by going to another page, it doesn't stay over the window unseen.
    controls(ui, "New key").first().unwrap().invoke_accessible_default_action();
    shown(ui, "New key");
    ui.go("hosts");
    ui.app.window().dispatch_event(E::KeyReleased { text: Key::Shift.into() });
    assert!(!a.get_key_making() && !a.get_covered());
    window_keys_answer(ui, "another page");
}

/// A connection's question, answered with Escape or with its button: the window's keys work after.
#[test]
fn the_window_s_keys_go_on_working_once_a_connection_s_question_is_answered() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    ui.go("hosts");
    for how in ["Escape", "Cancel"] {
        super::a_question_comes(&w);
        ui.show_question();
        assert!(a.get_asking());
        shown(ui, "Username");
        if how == "Escape" {
            key(ui, Key::Escape);
        } else {
            press(ui, "Cancel");
        }
        assert!(!a.get_asking(), "{how}: still asked");
        window_keys_answer(ui, how);
    }
}

/// One dialog over another: closing the one on top gives the keyboard to the one below, not to the window.
#[test]
fn closing_a_dialog_over_another_gives_the_keyboard_to_the_one_below() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    ui.go("hosts");
    ui.import_open();
    shown(ui, "Where are your hosts now?");
    ui.prompt("Rename this?", "", None, "Yes", false, Box::new(|_, _, _| {}));
    shown(ui, "Rename this?");
    key(ui, Key::Escape);
    assert!(!a.get_prompt_open() && a.get_import_step() > 0);
    // The window's keys still wait: the import dialog has the keyboard, and Escape reaches it.
    with(ui, &[Key::Control], "k");
    assert!(!a.get_palette_open(), "the window's keys answered under a dialog");
    key(ui, Key::Escape);
    assert_eq!(a.get_import_step(), 0, "Escape didn't reach the dialog below");
    window_keys_answer(ui, "both closed");
}

fn controls(ui: &Ui, label: &str) -> Vec<ElementHandle> {
    labelled(ui, label).into_iter().filter(|e| e.accessible_enabled().is_some()).collect()
}

/// What takes the keyboard on purpose as it appears keeps it: the Hosts page's search, opened from the palette.
#[test]
fn a_page_opened_as_a_dialog_closes_keeps_the_keyboard_it_takes() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    // A page by the palette: the palette closes as the page opens.
    let page = |id: &str, words: &str| {
        with(ui, &[Key::Control], "k");
        assert!(a.get_palette_open(), "for {id}");
        ui.palette_search(words);
        let found: Vec<String> = a.get_palette().iter().map(|p| p.id.to_string()).collect();
        let at = found.iter().position(|t| t == id).unwrap_or_else(|| panic!("{found:?}"));
        a.set_palette_index(at as i32);
        key(ui, "\n");
        assert!(!a.get_palette_open());
    };
    ui.go("hosts");
    page("page:tools", "tools");
    assert_eq!(a.get_page(), "tools");
    page("page:hosts", "hosts");
    assert_eq!(a.get_page(), "hosts");
    for c in ["w", "e", "b"] {
        key(ui, c);
    }
    assert_eq!(a.get_host_search(), "web", "the search didn't keep the keyboard");
    window_keys_answer(ui, "the search");
}

/// A terminal behind a dialog takes the keyboard back by itself once it closes, and nothing is typed into it on the
/// way: the first bytes it gets are the key pressed after.
#[test]
fn a_terminal_gets_the_keyboard_back_after_a_dialog_and_nothing_is_typed_on_the_way() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let (s, end) = hands::linked(&w, "t");
    ui.go("terminal");
    // What the window does between one moment and the next: a terminal takes the keyboard a little after it
    // could, and only a window that has events makes what is newly shown.
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
        ui.app.window().dispatch_event(E::KeyReleased { text: Key::Shift.into() });
    };
    let rx = std::cell::RefCell::new(end.rx);
    let sent = || {
        let mut got = Vec::new();
        while let Ok(m) = rx.borrow_mut().try_recv() {
            if let shellglow_core::session::ToRemote::Data(d) = m {
                got.extend_from_slice(&d);
            }
        }
        got
    };
    settle();
    let typed = |c: &str| {
        key(ui, c);
        // Until the bytes are here, not until anything is: a terminal also says on this line that its size
        // changed, and that coming first ended the wait with nothing typed yet.
        let began = std::time::Instant::now();
        let mut got = sent();
        while got.is_empty() && began.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(5));
            got = sent();
        }
        got
    };
    // Made by the first, taken by its timer at the second.
    settle();
    assert_eq!(ui.state.borrow().typing_in.as_deref(), Some(s.id.as_str()), "the terminal has the keyboard");
    assert_eq!(typed("a"), b"a");
    for how in ["Escape", "closed by the window"] {
        a.set_reservations_open(true);
        shown(ui, "DHCP reservations");
        if how == "Escape" {
            key(ui, Key::Escape);
        } else {
            a.set_reservations_open(false);
        }
        settle();
        settle();
        assert!(sent().is_empty(), "{how}: something was typed into the terminal");
        assert_eq!(typed("b"), b"b", "{how}: the terminal didn't get the keyboard back");
        // Once, not twice.
        settle();
        assert!(sent().is_empty(), "{how}");
    }
}

#[test]
fn states_are_named_not_only_coloured() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    assert!(!labelled(ui, "Connected").is_empty(), "a tab says how its session is doing");
    ui.toast("Something happened", 2);
    assert!(!labelled(ui, "Error").is_empty(), "a toast says it is an error");
    ui.toast("Something else", 1);
    assert!(!labelled(ui, "Warning").is_empty());
}

/// Which of these is said to be checked.
fn checked(ui: &Ui, names: &[String]) -> Vec<bool> {
    names
        .iter()
        .map(|n| {
            labelled(ui, n)
                .into_iter()
                .find(|e| e.accessible_checkable() == Some(true))
                .unwrap_or_else(|| panic!("{n} can't be checked"))
                .accessible_checked()
                == Some(true)
        })
        .collect()
}

#[test]
fn the_tool_and_server_lists_say_which_is_selected() {
    let w = world();
    let ui = &w.ui;
    ui.go("tools");
    let tools = ["Port scan".to_string(), "Network scan".to_string()];
    assert_eq!(checked(ui, &tools), [true, false]);
    press(ui, "Network scan");
    assert_eq!(checked(ui, &tools), [false, true]);
    ui.go("servers");
    let servers: Vec<String> = ui.api().get_servers().iter().take(2).map(|s| s.title.to_string()).collect();
    assert_eq!(checked(ui, &servers), [true, false]);
}

/// A transfer running, one paused and one that failed, seen from the file pane beside a terminal.
#[test]
fn the_dock_s_transfers_can_be_paused_resumed_and_say_why_they_failed() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.toggle_dock();
    let job = |id, status: &str, detail: &str, state| JobRow {
        id,
        title: format!("file{id}  →  far").into(),
        status: status.into(),
        detail: detail.into(),
        part: 0.5,
        state,
        asks: 0,
        many: false,
        waiting: false,
        anyway: false,
    };
    let jobs =
        vec![job(1, "Running", "half", 0), job(2, "Paused", "half", 3), job(3, "Failed", "No room left", 2)];
    ui.api().set_jobs(Rc::new(slint::VecModel::from(jobs)).into());
    for button in ["Pause", "Go on", "Try again"] {
        assert!(!labelled(ui, button).is_empty(), "{button}");
    }
    assert!(!labelled(ui, "Failed  ·  No room left").is_empty(), "the reason is shown");
}

/// A long label is cut with an ellipsis, never mid-word, and pointing at it says all of it.
#[test]
fn a_cut_label_says_all_of_it_when_pointed_at() {
    use slint::LogicalPosition;
    let w = world();
    let ui = &w.ui;
    // Tall enough for the whole menu of Settings: the page pointed at is far down it.
    ui.app.window().set_size(slint::PhysicalSize::new(1280, 1000));
    ui.app.show().unwrap();
    slint::select_bundled_translation("fr").unwrap();
    ui.go("settings");
    let name = "Gestionnaires de mots de passe";
    let before = labelled(ui, name);
    let item = before
        .iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .expect("the page in the menu");
    let (at, size) = (item.absolute_position(), item.size());
    let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
    ui.app.window().dispatch_event(E::PointerMoved { position });
    for ms in [50, 400, 50] {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
    }
    assert_eq!(labelled(ui, name).len(), before.len() + 1, "said in full beside it");
    slint::select_bundled_translation("en").unwrap();
}

#[test]
fn release_rail_reveals_the_selected_page_at_large_text_sizes() {
    let w = world();
    let ui = &w.ui;
    ui.app.window().set_size(slint::PhysicalSize::new(1024, 600));
    for scale in [1.0, 1.5, 2.0] {
        ui.app.global::<crate::Theme>().set_scale(scale);
        for (page, label) in [("tools", "Tools"), ("hosts", "Hosts")] {
            ui.go(page);
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
            let rail = |name: &str| {
                labelled(ui, name)
                    .into_iter()
                    .find(|e| e.absolute_position().x < ui.app.global::<crate::Theme>().get_rail())
                    .unwrap_or_else(|| panic!("rail missing {name} at {scale}"))
            };
            let item = rail(label);
            let bottom =
                rail(if ui.api().get_ai_on() { "AI access: on" } else { "AI access" }).absolute_position().y;
            let y = item.absolute_position().y;
            assert!(
                y >= 0.0 && y + item.size().height <= bottom + 1.0,
                "{label} at {scale}: {y} above {bottom}"
            );
        }
    }
}
