// SPDX-License-Identifier: GPL-3.0-only
//! Change Directory Here: a folder beside a terminal, typed into that terminal and no other.

use super::transfers::Moded;
use super::{World, world};
use shellglow_core::fs::{Entry, EntryKind, FileSystem};
use shellglow_core::live::{Live, State};
use shellglow_core::model::Protocol;
use shellglow_core::session::cd::{How, Outcome, QUIET, Refused, Wait};
use shellglow_core::session::{LinkEnd, ToRemote, local::Program};
use slint::Model;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A folder of its own for a test, with two folders in it, gone with it.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-cd-{}", shellglow_core::model::new_id()));
        for name in ["my logs", "data"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        Self(dir)
    }
    fn path(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Wait until something is so, or fail.
fn until(what: &str, mut so: impl FnMut() -> bool) {
    let from = Instant::now();
    while !so() {
        assert!(from.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// An SSH terminal whose server end the test holds, at what looks like an empty prompt.
fn terminal(w: &World, title: &str) -> (Arc<Live>, LinkEnd) {
    let _in = w._rt.enter();
    let (link, end) = shellglow_core::session::link();
    let s = w.ui.core.open_link_as(title, link, (80, 24), Protocol::Ssh);
    until("connected", || s.state() == State::Ready);
    s.feed(b"ana@web:~$ ");
    w.ui.show_session(&s);
    (s, end)
}
/// What the server is sent next.
fn arrives(end: &mut LinkEnd) -> String {
    let mut got = None;
    until("something is sent", || {
        while let (None, Ok(m)) = (&got, end.rx.try_recv()) {
            if let ToRemote::Data(d) = m {
                got = Some(String::from_utf8(d).unwrap());
            }
        }
        got.is_some()
    });
    got.unwrap()
}

/// The pane beside the terminal in front, showing a folder.
fn beside(w: &World, files: Arc<dyn FileSystem>, folder: &Folder) -> i32 {
    w.ui.api().set_page("terminal".into());
    let which = w.ui.which(2);
    let entry = |name: &str, kind| Entry {
        name: name.into(),
        kind,
        size: 1,
        modified: None,
        mode: None,
        owner: None,
    };
    {
        let mut st = w.ui.state.borrow_mut();
        let s = st.sides.get_mut(&which).unwrap();
        s.fs = Some(files);
        s.path = folder.path();
        s.files = vec![
            entry("my logs", EntryKind::Folder),
            entry("app.conf", EntryKind::File),
            entry("current", EntryKind::Link),
            entry("data", EntryKind::Folder),
        ];
        s.busy = false;
    }
    w.ui.show_side(which);
    which
}
fn choose(w: &World, which: i32, names: &[&str]) {
    for (n, name) in names.iter().enumerate() {
        let row = {
            let st = w.ui.state.borrow();
            let s = st.sides.get(&which).unwrap();
            s.shown.iter().position(|i| s.files.get(*i).is_some_and(|f| f.name == *name)).unwrap()
        };
        w.ui.file_pick(which, row as i32, n > 0, false);
    }
}
fn menu(w: &World, which: i32) -> Vec<String> {
    w.ui.file_menu(which);
    w.ui.api().get_menu().iter().map(|r| r.id.to_string()).collect()
}
/// The last message, what its button says, and what that is for.
fn message(w: &World) -> (i32, String, String, String) {
    let st = w.ui.state.borrow();
    let (n, text, _, action, what) = st.toasts.last().unwrap();
    (*n, text.clone(), action.clone(), what.clone())
}

#[test]
fn it_is_offered_for_one_folder_beside_its_terminal_just_under_open() {
    let (w, folder) = (world(), Folder::new());
    let (s, _end) = terminal(&w, "web");
    let files: Arc<dyn FileSystem> = Moded::new(w.ui.core.local_files(), true);
    let which = beside(&w, files.clone(), &folder);
    let offered = |names: &[&str]| {
        choose(&w, which, names);
        menu(&w, which).contains(&"cd-here".to_string())
    };
    choose(&w, which, &["my logs"]);
    let ids = menu(&w, which);
    assert_eq!(ids.iter().take(2).collect::<Vec<_>>(), ["open", "cd-here"]);
    let shown = w.ui.api().get_menu().row_data(1).unwrap();
    assert_eq!((shown.title.as_str(), shown.icon.as_str()), ("Change Directory Here", "terminal"));
    // Not while the terminal isn't connected; everything else is as it was, in the same order.
    s.set_state(State::Retrying(3));
    let rest: Vec<String> = ids.into_iter().filter(|i| i != "cd-here").collect();
    assert_eq!(menu(&w, which), rest);
    assert_eq!(rest, ["open", "download", "rename", "mode", "new-folder", "delete"]);
    s.set_state(State::Ready);
    // A link may lead to a folder. A file doesn't, and two are too many.
    assert!(offered(&["current"]) && offered(&["data"]));
    assert!(!offered(&["app.conf"]) && !offered(&["my logs", "data"]));
    // Nor is it for a terminal that only shows.
    s.read_only.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(!offered(&["data"]));
    s.read_only.store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(offered(&["data"]));
    // The Files page's lists are no terminal's.
    {
        let mut st = w.ui.state.borrow_mut();
        let listed = st.sides.get(&which).unwrap().files.clone();
        let page = st.sides.entry(1).or_default();
        (page.fs, page.files, page.path, page.busy) = (Some(files), listed, folder.path(), false);
    }
    w.ui.show_side(1);
    choose(&w, 1, &["data"]);
    let ids = menu(&w, 1);
    assert!(ids.contains(&"open".to_string()) && !ids.contains(&"cd-here".to_string()));
}

#[test]
fn what_a_message_offers_to_type_goes_to_its_own_terminal_alone_and_is_not_run() {
    let (w, folder) = (world(), Folder::new());
    let (db, mut db_end) = terminal(&w, "db");
    let (web, mut web_end) = terminal(&w, "web");
    let which = beside(&w, Moded::new(w.ui.core.local_files(), true), &folder);
    choose(&w, which, &["my logs"]);
    let to = w.ui.cd_to(which).unwrap();
    let looks = Outcome::Waits { why: Wait::Unsure { looks: true }, line: Some("cd '/my logs'".into()) };
    w.ui.cd_done(to, How::Run, looks);
    let (n, _, action, _) = message(&w);
    assert_eq!(action, "Type it");
    // By now another terminal is in front, and typing goes to every one of them.
    w.ui.pick_tab(0);
    w.ui.api().set_broadcast(true);
    assert_eq!(w.ui.active().as_ref(), Some(&db.id));
    until("at rest", || web.quiet_for() > QUIET);
    w.ui.toast_action(n);
    let typed = arrives(&mut web_end);
    assert!(typed.starts_with("cd ") && typed.contains("/my logs") && !typed.contains('\r'), "{typed:?}");
    assert!(db.send(b"first".to_vec()));
    assert_eq!(arrives(&mut db_end), "first");
    // The message is gone, and its button does nothing more.
    assert!(w.ui.state.borrow().toasts.iter().all(|t| t.0 != n));
    assert!(w.ui.state.borrow().cd_offers.is_empty());
}

#[test]
fn a_message_says_why_nothing_was_typed_and_offers_what_can_be_done_instead() {
    let (w, folder) = (world(), Folder::new());
    let (s, _end) = terminal(&w, "web");
    let which = beside(&w, Moded::new(w.ui.core.local_files(), true), &folder);
    choose(&w, which, &["my logs"]);
    let done = |how, outcome| w.ui.cd_done(w.ui.cd_to(which).unwrap(), how, outcome);
    let cant_tell = "Shellglow can't tell whether the terminal is waiting for a command.";
    for (why, said, action) in [
        (
            Wait::Typed,
            "Something typed in the terminal hasn't been sent. Press Enter or Ctrl+C there first.",
            "Copy command",
        ),
        (Wait::Busy, "A command is still running in the terminal.", "Copy command"),
        (Wait::FullScreen, "A full-screen program is open in this terminal.", "Copy command"),
        (Wait::Secret, "This terminal is asking for a password.", "Copy command"),
        (Wait::Unsure { looks: false }, cant_tell, "Copy command"),
        (Wait::Unsure { looks: true }, cant_tell, "Type it"),
    ] {
        done(How::Run, Outcome::Waits { why, line: Some("cd '/x'".into()) });
        let (_, text, button, what) = message(&w);
        assert_eq!((text.as_str(), button.as_str()), (said, action));
        assert_eq!(what, if action == "Type it" { "cd:" } else { "copy:cd '/x'" });
    }
    // Typing it was what was offered: it isn't offered again.
    done(How::Type, Outcome::Waits { why: Wait::Busy, line: Some("cd '/x'".into()) });
    assert_eq!(message(&w).2, "Copy command");
    // What can't be done at all is only said.
    let nothing = |why| Outcome::Waits { why, line: None };
    for (outcome, said) in [
        (nothing(Wait::ReadOnly), "This terminal is read only: nothing can be typed there."),
        (nothing(Wait::NotConnected), "This terminal isn't connected."),
        (Outcome::Refused(Refused::NotFolder), "my logs isn't a folder."),
        (
            Outcome::Refused(Refused::WindowsServer),
            "Shellglow can't change folders in the shells of Windows servers.",
        ),
        (
            Outcome::Refused(Refused::Characters),
            "The name my logs can't be typed safely into this shell. Change to it there yourself.",
        ),
        (Outcome::Refused(Refused::Elsewhere), "This terminal can't change to my logs."),
    ] {
        done(How::Run, outcome);
        let (_, text, button, _) = message(&w);
        assert_eq!((text.as_str(), button.as_str()), (said, ""));
    }
    // An AI program holds the terminal: said there, as when a key is typed.
    let last = message(&w).0;
    done(How::Run, nothing(Wait::Held));
    assert_eq!(message(&w).0, last);
    assert!(w.ui.state.borrow().views.get(&s.id).unwrap().kept.0);
}

#[test]
fn the_keyboard_goes_back_to_the_terminal_unless_another_is_in_front_by_then() {
    let (w, folder) = (world(), Folder::new());
    let (_db, _db_end) = terminal(&w, "db");
    let (_web, _web_end) = terminal(&w, "web");
    let which = beside(&w, Moded::new(w.ui.core.local_files(), true), &folder);
    choose(&w, which, &["data"]);
    let to = w.ui.cd_to(which).unwrap();
    let back = || w.ui.api().get_back_to_pane();
    let before = back();
    w.ui.cd_done(to.clone(), How::Run, Outcome::Done);
    assert_eq!(back(), before + 1);
    w.ui.pick_tab(0);
    w.ui.cd_done(to, How::Run, Outcome::Done);
    assert_eq!(back(), before + 1);
}

/// From the menu to the shell: one of this computer goes to the folder, and what comes next runs there.
#[test]
fn a_shell_of_this_computer_goes_to_the_folder_chosen_beside_it() {
    let (w, folder) = (world(), Folder::new());
    let shell = Program {
        label: "here".into(),
        path: if cfg!(windows) { "cmd.exe" } else { "sh" }.into(),
        folder: Some(folder.path()),
        ..Program::default()
    };
    let s = {
        let _in = w._rt.enter();
        w.ui.core.open_program(shell, (120, 24)).unwrap()
    };
    w.ui.show_session(&s);
    let which = beside(&w, w.ui.core.local_files(), &folder);
    choose(&w, which, &["my logs"]);
    // Asked again while the shell still starts.
    until("typed", || {
        let typed = s.with(|t| t.all_text().replace(['\r', '\n'], "").contains("my logs"));
        if !typed {
            w.ui.side_action(which, "cd-here");
            std::thread::sleep(QUIET);
        }
        typed
    });
    assert!(s.send(b"echo made > made.txt\r".to_vec()));
    until("run there", || folder.0.join("my logs").join("made.txt").exists());
    assert!(s.send(b"exit\r".to_vec()));
    until("ended", || matches!(s.state(), State::Ended(_)));
}
