// SPDX-License-Identifier: GPL-3.0-only
//! Change Directory Here (ADR 0068): a folder beside a terminal, typed into that terminal and no other.

use super::{World, world};
use shellglow_core::fs::{BoxFuture, Capabilities, Entry, EntryKind, FileSystem, VersionToken};
use shellglow_core::live::{Held, HeldAs, State};
use shellglow_core::model::Protocol;
use shellglow_core::session::cd::{Outcome, Refused, Unwritable, Wait};
use shellglow_core::session::{LinkEnd, ToRemote};
use shellglow_core::{Error, Result};
use slint::Model;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A server's files that are only names: these folders and files, and nothing else.
struct Server {
    folders: Vec<&'static str>,
    files: Vec<&'static str>,
}
fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry { name: name.into(), kind, size: 1, modified: None, mode: None, owner: None }
}
fn nothing<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    Box::pin(async { Err(Error::Unsupported("not here".into())) })
}
impl FileSystem for Server {
    fn label(&self) -> String {
        "web".into()
    }
    fn home(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok("/".to_string()) })
    }
    fn list<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<Entry>>> {
        nothing()
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Entry>> {
        Box::pin(async move {
            let name = path.rsplit('/').next().unwrap_or_default();
            if self.folders.contains(&path) {
                Ok(entry(name, EntryKind::Folder))
            } else if self.files.contains(&path) {
                Ok(entry(name, EntryKind::File))
            } else {
                Err(Error::NotFound(path.to_string()))
            }
        })
    }
    fn read<'a>(&'a self, _: &'a str, _: u64, _: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        nothing()
    }
    fn write<'a>(&'a self, _: &'a str, _: u64, _: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn finish<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn mkdir<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn rename<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn remove<'a>(&'a self, _: &'a str, _: bool) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn chmod<'a>(&'a self, _: &'a str, _: u32) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, Result<()>> {
        nothing()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    fn version<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<VersionToken>> {
        nothing()
    }
}

/// An SSH terminal whose server end the test holds, at a prompt its shell marks (OSC 133).
fn terminal(w: &World, title: &str) -> (String, LinkEnd) {
    let _in = w._rt.enter();
    let (link, end) = shellglow_core::session::link();
    let s = w.ui.core.open_link_as(title, link, (80, 24), Protocol::Ssh);
    let from = Instant::now();
    while s.state() != State::Ready {
        assert!(from.elapsed() < Duration::from_secs(10), "never connected");
        std::thread::sleep(Duration::from_millis(2));
    }
    s.feed(b"\x1b]133;A\x07ana@web:~$ \x1b]133;B\x07");
    w.ui.show_session(&s);
    (s.id.clone(), end)
}

/// The pane beside the terminal in front, showing `/srv` of the server.
fn beside(w: &World) -> i32 {
    w.ui.api().set_page("terminal".into());
    let which = w.ui.which(2);
    assert!(which > 3, "a pane beside the terminal");
    {
        let mut st = w.ui.state.borrow_mut();
        let s = st.sides.get_mut(&which).unwrap();
        s.fs = Some(Arc::new(Server {
            folders: vec!["/srv", "/srv/data", "/srv/my logs", "/srv/current"],
            files: vec!["/srv/app.conf"],
        }));
        s.path = "/srv".into();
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
/// The row a name is shown at on a side.
fn row(w: &World, which: i32, name: &str) -> i32 {
    let st = w.ui.state.borrow();
    let s = st.sides.get(&which).unwrap();
    s.shown.iter().position(|i| s.files.get(*i).is_some_and(|f| f.name == name)).unwrap() as i32
}
fn choose(w: &World, which: i32, names: &[&str]) {
    for (n, name) in names.iter().enumerate() {
        w.ui.file_pick(which, row(w, which, name), n > 0, false);
    }
}
fn menu(w: &World, which: i32) -> Vec<String> {
    w.ui.file_menu(which);
    w.ui.api().get_menu().iter().map(|r| r.id.to_string()).collect()
}
/// What the server is sent within a while.
fn arrived(end: &mut LinkEnd, wait: Duration) -> String {
    let from = Instant::now();
    let mut all = Vec::new();
    loop {
        while let Ok(m) = end.rx.try_recv() {
            if let ToRemote::Data(d) = m {
                all.extend(d);
            }
        }
        if from.elapsed() >= wait {
            return String::from_utf8_lossy(&all).into_owned();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// What the server is sent, once something is.
fn first(end: &mut LinkEnd) -> String {
    let from = Instant::now();
    loop {
        let got = arrived(end, Duration::from_millis(20));
        if !got.is_empty() || from.elapsed() > Duration::from_secs(10) {
            return got;
        }
    }
}

#[test]
fn it_is_offered_for_one_folder_beside_its_terminal_just_under_open() {
    let w = world();
    let (id, _end) = terminal(&w, "web");
    let which = beside(&w);
    choose(&w, which, &["my logs"]);
    let ids = menu(&w, which);
    assert_eq!(ids.first().map(String::as_str), Some("open"));
    assert_eq!(ids.get(1).map(String::as_str), Some("cd-here"), "{ids:?}");
    let shown = w.ui.api().get_menu().row_data(1).unwrap();
    assert_eq!(shown.title, "Change Directory Here");
    assert_eq!(shown.icon, "terminal");
    // Everything else as it is without it, in the same order.
    let rest: Vec<String> = ids.iter().filter(|i| *i != "cd-here").cloned().collect();
    w.ui.core.session(&id).unwrap().set_state(State::Retrying(3));
    assert_eq!(rest, menu(&w, which));
    assert!(rest.contains(&"download".to_string()) && rest.last().map(String::as_str) == Some("delete"));
    w.ui.core.session(&id).unwrap().set_state(State::Ready);
    // A link may lead to a folder: offered, and looked at once chosen.
    choose(&w, which, &["current"]);
    assert!(menu(&w, which).contains(&"cd-here".to_string()));
    // Not for a file, nor for more than one folder.
    choose(&w, which, &["app.conf"]);
    assert!(!menu(&w, which).contains(&"cd-here".to_string()));
    choose(&w, which, &["my logs", "data"]);
    let two = menu(&w, which);
    assert!(!two.contains(&"cd-here".to_string()) && two.first().map(String::as_str) == Some("open"));
    // Not while the terminal isn't connected.
    choose(&w, which, &["data"]);
    w.ui.core.session(&id).unwrap().set_state(State::Retrying(3));
    assert!(!menu(&w, which).contains(&"cd-here".to_string()));
    w.ui.core.session(&id).unwrap().set_state(State::Ready);
    assert!(menu(&w, which).contains(&"cd-here".to_string()));
    // Nor for one that only shows.
    let s = w.ui.core.session(&id).unwrap();
    s.read_only.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(!menu(&w, which).contains(&"cd-here".to_string()));
    s.read_only.store(false, std::sync::atomic::Ordering::Relaxed);
    // The Files page's lists are nobody's terminal's.
    {
        let mut st = w.ui.state.borrow_mut();
        let pane = st.sides.get(&which).unwrap();
        let (fs, files) = (pane.fs.clone(), pane.files.clone());
        let page = st.sides.entry(1).or_default();
        (page.fs, page.files, page.path, page.busy) = (fs, files, "/srv".into(), false);
    }
    w.ui.show_side(1);
    choose(&w, 1, &["data"]);
    assert!(!menu(&w, 1).contains(&"cd-here".to_string()));
}

#[test]
fn it_types_into_its_own_terminal_alone_even_while_typing_goes_to_every_pane() {
    let w = world();
    let (_other, mut other_end) = terminal(&w, "db");
    let (_id, mut end) = terminal(&w, "web");
    let which = beside(&w);
    w.ui.api().set_broadcast(true);
    choose(&w, which, &["my logs"]);
    w.ui.side_action(which, "cd-here");
    assert_eq!(first(&mut end), "cd '/srv/my logs'\r");
    assert_eq!(arrived(&mut other_end, Duration::from_millis(300)), "", "never to another terminal");
}

#[test]
fn nothing_is_typed_over_what_the_person_typed_nor_into_a_terminal_an_ai_program_holds() {
    let w = world();
    let (id, mut end) = terminal(&w, "web");
    let which = beside(&w);
    let s = w.ui.core.session(&id).unwrap();
    choose(&w, which, &["data"]);
    // Half a command of the person's.
    assert!(s.send(b"rm -r".to_vec()));
    s.feed(b"rm -r");
    assert_eq!(first(&mut end), "rm -r");
    w.ui.side_action(which, "cd-here");
    assert_eq!(arrived(&mut end, Duration::from_millis(400)), "", "the line stays theirs");
    // Sent; at a new prompt it goes.
    assert!(s.send(b"\r".to_vec()));
    s.feed(b"\r\n\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07ana@web:~$ \x1b]133;B\x07");
    let _ = first(&mut end);
    // A command runs.
    assert!(s.send(b"sleep 9\r".to_vec()));
    s.feed(b"sleep 9\r\n\x1b]133;C\x07");
    let _ = first(&mut end);
    w.ui.side_action(which, "cd-here");
    assert_eq!(arrived(&mut end, Duration::from_millis(400)), "", "nothing into a running command");
    s.feed(b"\x1b]133;D;0\x07\x1b]133;A\x07ana@web:~$ \x1b]133;B\x07");
    // An AI program holds it.
    let ai = Held { program: Some("claude".into()), name: "Claude".into(), kind: HeldAs::Shared };
    assert!(s.hand_to(ai, false).is_ok());
    w.ui.side_action(which, "cd-here");
    assert_eq!(arrived(&mut end, Duration::from_millis(400)), "", "not the person's to type into now");
    assert!(s.take_back().is_some());
    w.ui.side_action(which, "cd-here");
    assert_eq!(first(&mut end), "cd '/srv/data'\r");
}

#[test]
fn what_it_says_when_nothing_was_typed_and_what_it_offers_instead() {
    let w = world();
    let (id, mut end) = terminal(&w, "web");
    let which = beside(&w);
    choose(&w, which, &["my logs"]);
    let toasts =
        |w: &World| w.ui.state.borrow().toasts.iter().map(|t| (t.1.clone(), t.3.clone())).collect::<Vec<_>>();
    let line = Some("cd '/srv/my logs'".to_string());
    let offer = |w: &World| w.ui.cd_offer(which).unwrap();
    // A program runs: the line to copy, nothing typed.
    w.ui.cd_done(offer(&w), Outcome::Waits { why: Wait::Busy, line: line.clone() });
    assert_eq!(
        toasts(&w).last().cloned(),
        Some(("A command is still running in the terminal.".into(), "Copy command".into()))
    );
    // Nothing shows that it waits, though it looks like a prompt: typed for the person to look at, without Enter.
    w.ui.cd_done(offer(&w), Outcome::Waits { why: Wait::Unsure { looks: true }, line: line.clone() });
    assert_eq!(toasts(&w).last().map(|t| t.1.as_str()), Some("Type it"));
    let n = w.ui.state.borrow().toasts.last().unwrap().0;
    w.ui.core.session(&id).unwrap().feed(b"\x1b]133;D;0\x07\x1b]133;A\x07ana@web:~$ ");
    w.ui.toast_action(n);
    assert_eq!(first(&mut end), "cd '/srv/my logs'", "no Enter");
    // What can't be done at all says so, and offers nothing.
    for (refused, said) in [
        (Refused::NotFolder, "my logs isn't a folder."),
        (
            Refused::Unwritable(Unwritable::WindowsServer),
            "Shellglow can't change folders in the shells of Windows servers.",
        ),
        (
            Refused::Unwritable(Unwritable::Characters),
            "The name my logs can't be typed safely into this shell. Change to it there yourself.",
        ),
    ] {
        w.ui.cd_done(offer(&w), Outcome::Refused(refused));
        assert_eq!(toasts(&w).last().cloned(), Some((said.to_string(), String::new())));
    }
    // Done: the keyboard goes back to that terminal.
    let before = w.ui.api().get_back_to_pane();
    w.ui.cd_done(offer(&w), Outcome::Done);
    assert_eq!(w.ui.api().get_back_to_pane(), before + 1);
}
