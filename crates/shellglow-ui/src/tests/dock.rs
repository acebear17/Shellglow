// SPDX-License-Identifier: GPL-3.0-only
//! The files beside the terminal: they come with the connection, go with it, and say why when there are none.

use super::{World, labelled, press, world};
use crate::sides::dock_empty;
use shellglow_core::live::{Notice, State};
use shellglow_core::model::Protocol;
use slint::Model;

/// An SSH terminal from a recording: nothing connects, so its state is whatever the test says.
fn ssh(w: &World, title: &str) -> String {
    let _in = w._rt.enter();
    let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
    let s = w.ui.core.open_link_as(title, link, (80, 24), Protocol::Ssh);
    // The recording says it is connected as soon as it plays; from then on only the test changes it.
    for _ in 0..1000 {
        if s.state() == State::Ready {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.set_state(State::Connecting(String::new()));
    w.ui.show_session(&s);
    s.id.clone()
}
/// The terminal's state changes, and the window is told, as the engine's events would.
fn becomes(w: &World, id: &str, state: State) {
    let _in = w._rt.enter();
    w.ui.core.session(id).unwrap().set_state(state.clone());
    w.ui.session_event(id, Notice::State(state));
}
fn side_of(w: &World, id: &str) -> Option<i32> {
    w.ui.state.borrow().docks.get(id).copied()
}
/// Something was asked of the server for the pane, or it shows what it found.
fn opening(w: &World, which: i32) -> bool {
    w.ui.state.borrow().sides.get(&which).is_some_and(|s| s.busy || s.fs.is_some() || !s.problem.is_empty())
}
fn open_dock(w: &World) {
    if !w.ui.api().get_dock_open() {
        w.ui.toggle_dock();
    }
}

#[test]
fn each_reason_for_no_files_is_its_own() {
    use State as S;
    assert_eq!(dock_empty(None), "none");
    assert_eq!(dock_empty(Some((S::Ready, false))), "");
    assert_eq!(dock_empty(Some((S::Connecting(String::new()), true))), "waiting");
    assert_eq!(dock_empty(Some((S::Retrying(5), true))), "waiting");
    assert_eq!(dock_empty(Some((S::Ended(String::new()), true))), "retry");
    assert_eq!(dock_empty(Some((S::Ended(String::new()), false))), "ended");
}

#[test]
fn with_no_ssh_terminal_it_says_where_to_go() {
    let w = world();
    let a = w.ui.api();
    a.set_page("terminal".into());
    open_dock(&w);
    assert!(!a.get_dock_ready());
    assert_eq!(a.get_dock_empty(), "none");
    assert!(!labelled(&w.ui, "This computer's files").is_empty());
    press(&w.ui, "Choose a host");
    assert_eq!(a.get_page(), "hosts");
}

#[test]
fn a_dock_left_open_fills_once_the_terminal_connects() {
    let w = world();
    open_dock(&w);
    let id = ssh(&w, "web");
    w.ui.refresh_dock();
    let a = w.ui.api();
    assert_eq!(a.get_dock_empty(), "waiting");
    assert!(!a.get_dock_ready());
    // Connected while the pane was open: it opens by itself, nobody has to close and open it again.
    becomes(&w, &id, State::Ready);
    assert!(a.get_dock_ready());
    assert_eq!(a.get_dock_empty(), "");
    let which = side_of(&w, &id).expect("a pane for this terminal");
    assert!(opening(&w, which));
}

#[test]
fn a_lost_connection_takes_its_files_and_a_new_one_brings_them_back() {
    use shellglow_core::fs::{Entry, EntryKind};
    let w = world();
    open_dock(&w);
    let id = ssh(&w, "web");
    becomes(&w, &id, State::Ready);
    let which = side_of(&w, &id).unwrap();
    // What the pane showed while connected.
    {
        let mut st = w.ui.state.borrow_mut();
        let s = st.sides.get_mut(&which).unwrap();
        s.fs = Some(w.ui.core.local_files());
        s.busy = false;
        s.path = "/srv".into();
        s.files = vec![Entry {
            name: "old.txt".into(),
            kind: EntryKind::File,
            size: 1,
            modified: None,
            mode: None,
            owner: None,
        }];
    }
    w.ui.show_side(which);
    becomes(&w, &id, State::Ended("the server went away".into()));
    let a = w.ui.api();
    assert!(!a.get_dock_ready(), "nothing of the old connection is shown");
    assert_eq!(a.get_dock_empty(), "ended");
    {
        let st = w.ui.state.borrow();
        let s = st.sides.get(&which).unwrap();
        assert!(s.fs.is_none() && s.files.is_empty() && s.path.is_empty());
        assert_eq!(s.session.as_deref(), Some(id.as_str()), "still the pane of that terminal");
    }
    // Reconnecting, then connected: a fresh look at the server.
    becomes(&w, &id, State::Retrying(1));
    assert_eq!(a.get_dock_empty(), "waiting");
    becomes(&w, &id, State::Ready);
    assert!(a.get_dock_ready());
    assert!(opening(&w, which));
    assert!(w.ui.state.borrow().sides.get(&which).unwrap().files.is_empty(), "never the old list");
}

#[test]
fn each_terminal_shows_its_own_server_and_a_closed_one_takes_its_pane() {
    let w = world();
    open_dock(&w);
    let one = ssh(&w, "one");
    becomes(&w, &one, State::Ready);
    let two = ssh(&w, "two");
    // The terminal in front isn't connected yet: the first one's files aren't shown for it.
    w.ui.refresh_dock();
    assert_eq!(w.ui.api().get_dock_empty(), "waiting");
    assert_eq!(w.ui.api().get_dock_for(), two.as_str());
    // A terminal behind connects: what is in front doesn't change.
    becomes(&w, &one, State::Ready);
    assert_eq!(w.ui.api().get_dock_empty(), "waiting");
    // Back to the first tab: its own pane.
    w.ui.pick_tab(0);
    w.ui.refresh_dock();
    assert!(w.ui.api().get_dock_ready());
    assert_eq!(w.ui.api().get_dock_for(), one.as_str());
    // A closed terminal takes its pane with it.
    let gone = side_of(&w, &one).unwrap();
    w.ui.core.close_session(&one);
    w.ui.refresh_dock();
    assert!(!w.ui.state.borrow().sides.contains_key(&gone));
    assert!(side_of(&w, &one).is_none());
}

#[test]
fn a_terminal_in_its_own_window_fills_the_pane_there() {
    let w = world();
    let id = ssh(&w, "web");
    let tab = w.ui.state.borrow().tabs.iter().find(|t| t.active == id).unwrap().id.clone();
    w.ui.detach_tab(&tab, None);
    let win = *w.ui.wins.borrow().keys().next().unwrap();
    w.ui.within(win, || open_dock(&w));
    assert!(w.ui.within(win, || !w.ui.api().get_dock_ready()));
    becomes(&w, &id, State::Ready);
    assert!(w.ui.within(win, || w.ui.api().get_dock_ready()));
    assert!(opening(&w, side_of(&w, &id).unwrap()));
    // The main window has no terminal: nothing changed there.
    assert!(!w.ui.api().get_dock_ready());
    assert_eq!(w.ui.api().get_tabs().row_count(), 0);
}

/// A shell of this computer that ends at once: the pane beside it doesn't depend on it running.
fn local_shell(w: &World, folder: &std::path::Path, path: &str) -> String {
    let _in = w._rt.enter();
    let p = shellglow_core::session::local::Program {
        label: "here".into(),
        path: path.into(),
        folder: Some(folder.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let s = w.ui.core.open_program(p, (80, 24)).unwrap();
    w.ui.show_session(&s);
    s.id.clone()
}

#[test]
fn a_shell_of_this_computer_has_this_computers_files_beside_it() {
    let w = world();
    let a = w.ui.api();
    a.set_page("terminal".into());
    open_dock(&w);
    let id = local_shell(&w, &std::env::temp_dir(), "no-such-shell-here");
    w.ui.refresh_dock();
    assert!(a.get_dock_here());
    assert!(a.get_dock_ready());
    let which = side_of(&w, &id).expect("a pane for this terminal");
    assert!(opening(&w, which));
    // The shell ended: its files are this computer's, and stay.
    becomes(&w, &id, State::Ended("the program ended".into()));
    assert!(a.get_dock_ready());
    assert!(opening(&w, which));
    // Nothing to download from this computer to itself.
    w.ui.file_menu(which);
    assert!(a.get_menu().iter().all(|r| r.id != "download"));
    assert!(a.get_menu().iter().any(|r| r.id == "open"));
    assert!(labelled(&w.ui, "Download").is_empty());
    // A server's terminal in front again: its own pane, with its own rules.
    ssh(&w, "web");
    w.ui.refresh_dock();
    assert!(!a.get_dock_here());
    assert_eq!(a.get_dock_empty(), "waiting");
}

#[cfg(windows)]
#[test]
fn wsl_has_files_of_its_own() {
    let w = world();
    open_dock(&w);
    // Only its name counts: this one doesn't exist, so nothing starts.
    local_shell(&w, &std::env::temp_dir(), "C:/no-such-folder/wsl.exe");
    w.ui.refresh_dock();
    assert!(!w.ui.api().get_dock_ready());
    assert_eq!(w.ui.api().get_dock_empty(), "none");
}

#[test]
fn only_the_pane_beside_it_follows_a_shell_of_this_computer() {
    let w = world();
    w.ui.api().set_page("terminal".into());
    open_dock(&w);
    let id = local_shell(&w, &std::env::temp_dir(), "no-such-shell-here");
    w.ui.refresh_dock();
    let which = side_of(&w, &id).unwrap();
    // The Files page shows this computer too.
    for n in [0, which] {
        let mut st = w.ui.state.borrow_mut();
        let s = st.sides.entry(n).or_default();
        s.fs = Some(w.ui.core.local_files());
        s.busy = false;
        s.path = "/before".into();
        s.followed = None;
    }
    w.ui.follow_folder(&id, "/after");
    let st = w.ui.state.borrow();
    assert_eq!(st.sides.get(&which).unwrap().followed.as_deref(), Some("/after"));
    assert_eq!(st.sides.get(&0).unwrap().followed, None);
}
