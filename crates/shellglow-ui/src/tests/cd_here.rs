// SPDX-License-Identifier: GPL-3.0-only
//! Change Directory Here: a folder beside a terminal, typed into that terminal and no other.

use super::{World, click_again_at, click_at, controls, labelled, press, world};
use crate::showcase::Shown;
use i_slint_backend_testing::ElementHandle;
use shellglow_core::assist::screen::QUIET;
use shellglow_core::fs::{Entry, EntryKind, FileSystem};
use shellglow_core::live::{Live, State};
use shellglow_core::model::Protocol;
use shellglow_core::session::cd::{How, Outcome, Refused, Wait};
use shellglow_core::session::{LinkEnd, ToRemote, local::Program};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, SharedString};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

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
/// Everything the server is sent, once it is sent something.
fn arrives(end: &mut LinkEnd) -> String {
    let mut got = String::new();
    until("something is sent", || {
        while let Ok(m) = end.rx.try_recv() {
            if let ToRemote::Data(d) = m {
                got.push_str(std::str::from_utf8(&d).unwrap());
            }
        }
        !got.is_empty()
    });
    got
}

/// The pane beside the terminal in front, showing a folder at `path` of these files.
fn beside(w: &World, files: Arc<dyn FileSystem>, path: &str) -> i32 {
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
        s.path = path.into();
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
/// The files of a server, for which every path is a folder.
fn server() -> Arc<dyn FileSystem> {
    Arc::new(Shown::default())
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
/// Whether the menu of what is called this has it.
fn offered(w: &World, which: i32, names: &[&str]) -> bool {
    choose(w, which, names);
    menu(w, which).contains(&"cd-here".to_string())
}
/// The last message, what its button says, and what that is for.
fn message(w: &World) -> (i32, String, String, String) {
    let st = w.ui.state.borrow();
    let (n, text, _, action, what) = st.toasts.last().unwrap();
    (*n, text.clone(), action.clone(), what.clone())
}
fn waits(why: Wait) -> Outcome {
    Outcome::Waits { why, line: Some("cd '/x'".into()) }
}
/// How often the keyboard was given back to the pane in front.
fn given_back(w: &World) -> i32 {
    w.ui.api().get_back_to_pane()
}
/// Whether this terminal, the one in front, has the keyboard a moment from now. As in the app, what changed is noticed
/// first, then what is due is made (looking for something does that, as drawing would), and then time goes by.
fn has_keyboard(w: &World, s: &Live) -> bool {
    i_slint_backend_testing::mock_elapsed_time(Duration::ZERO);
    assert_eq!(labelled(&w.ui, &format!("Terminal {}", s.title())).len(), 1);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
    w.ui.state.borrow().typing_in.as_ref() == Some(&s.id)
}
/// Where something is in the window: its left and top, right and bottom.
fn at(e: &ElementHandle) -> [f32; 4] {
    let (at, size) = (e.absolute_position(), e.size());
    [at.x, at.y, at.x + size.width, at.y + size.height]
}
/// The same of the first that is called this.
fn area(w: &World, label: &str) -> [f32; 4] {
    at(&labelled(&w.ui, label)[0])
}
/// The middle of what two areas have in common.
fn middle(a: [f32; 4], b: [f32; 4]) -> (f32, f32) {
    let (left, top, right, bottom) = (a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3]));
    assert!(left < right && top < bottom, "{a:?} and {b:?} have nothing in common");
    ((left + right) / 2.0, (top + bottom) / 2.0)
}

#[test]
fn it_is_offered_for_one_folder_beside_its_terminal_just_under_open() {
    let w = world();
    let (s, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["my logs"]);
    let ids = menu(&w, which);
    assert_eq!(ids.iter().take(2).collect::<Vec<_>>(), ["open", "cd-here"]);
    let shown = w.ui.api().get_menu().row_data(1).unwrap();
    assert_eq!((shown.title.as_str(), shown.icon.as_str()), ("Change Directory Here", "terminal"));
    // Not while the terminal isn't connected; everything else is as it was, in the same order.
    s.set_state(State::Retrying(3));
    let rest: Vec<String> = ids.into_iter().filter(|i| i != "cd-here").collect();
    assert_eq!(menu(&w, which), rest);
    assert_eq!(rest, ["open", "download", "rename", "new-folder", "delete"]);
    s.set_state(State::Ready);
    // A link may lead to a folder. A file doesn't, and two are too many.
    assert!(offered(&w, which, &["current"]) && offered(&w, which, &["data"]));
    assert!(!offered(&w, which, &["app.conf"]) && !offered(&w, which, &["my logs", "data"]));
    // Nor is it for a terminal that only shows, or for a Windows server.
    s.read_only.store(true, Ordering::Relaxed);
    assert!(!offered(&w, which, &["data"]));
    s.read_only.store(false, Ordering::Relaxed);
    let at = |path: &str| w.ui.state.borrow_mut().sides.get_mut(&which).unwrap().path = path.into();
    at("/C:/Users/ana");
    assert!(!offered(&w, which, &["data"]));
    at("/srv");
    assert!(offered(&w, which, &["data"]));
    // The Files page's lists are no terminal's.
    {
        let mut st = w.ui.state.borrow_mut();
        let listed = st.sides.get(&which).unwrap().files.clone();
        let page = st.sides.entry(1).or_default();
        (page.fs, page.files, page.path, page.busy) = (Some(server()), listed, "/srv".into(), false);
    }
    w.ui.show_side(1);
    choose(&w, 1, &["data"]);
    let ids = menu(&w, 1);
    assert!(ids.contains(&"open".to_string()) && !ids.contains(&"cd-here".to_string()));
}

#[test]
fn what_a_message_offers_to_type_goes_to_its_own_terminal_alone_and_is_not_run() {
    let w = world();
    let (db, mut db_end) = terminal(&w, "db");
    let (web, mut web_end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["my logs"]);
    w.ui.cd_done(w.ui.cd_to(which).unwrap(), waits(Wait::Unsure { looks: true }));
    let (n, _, action, _) = message(&w);
    assert_eq!(action, "Type it");
    // By now both are in one tab, the other has the keyboard, what is typed goes to both, and another page is open.
    w.ui.pick_tab(0);
    let tab = w.ui.api().get_tabs().iter().find(|t| !t.active).unwrap().id.to_string();
    w.ui.tab_into(&tab);
    w.ui.pick_pane(&db.id);
    w.ui.toggle_broadcast();
    assert_eq!((w.ui.active(), w.ui.typed_into(&db.id).len()), (Some(db.id.clone()), 2));
    until("at rest", || web.quiet_for() > QUIET);
    w.ui.api().set_page("files".into());
    w.ui.toast_action(n);
    assert_eq!(arrives(&mut web_end), "cd '/srv/my logs'");
    // It comes to the front: the person looks at the line there, and their Enter goes to it.
    assert_eq!((w.ui.active(), w.ui.api().get_page().as_str()), (Some(web.id.clone()), "terminal"));
    // Nothing else was sent, to neither: what they type comes next.
    for (s, end) in [(&web, &mut web_end), (&db, &mut db_end)] {
        assert!(s.send(b"first".to_vec()));
        assert_eq!(arrives(end), "first");
    }
    // The message is gone, and its button does nothing more.
    assert!(w.ui.state.borrow().toasts.iter().all(|t| t.0 != n));
    assert!(w.ui.state.borrow().cd_offers.is_empty());
}

/// Messages are in every window.
#[test]
fn what_is_typed_from_another_window_brings_the_terminal_s_own_forward() {
    let w = world();
    let (db, _db_end) = terminal(&w, "db");
    let (web, mut web_end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    let to = w.ui.cd_to(which).unwrap();
    until("at rest", || web.quiet_for() > QUIET);
    let tab = w.ui.state.borrow().tabs.first().unwrap().id.clone();
    w.ui.detach_tab(&tab, None);
    let other = w.ui.win_of(&db.id);
    assert_eq!((other != 0, w.ui.win_of(&web.id)), (true, 0));
    // As one that was left in the tray, or put away.
    let main = w.ui.app.window();
    main.show().unwrap();
    main.set_minimized(true);
    main.hide().unwrap();
    let before = given_back(&w);
    w.ui.within(other, || w.ui.cd_send(to, How::Type));
    assert!(main.is_visible() && !main.is_minimized());
    assert_eq!(given_back(&w), before + 1, "their Enter is for the line");
    assert_eq!(arrives(&mut web_end), "cd '/srv/data'");
}

#[test]
fn an_offer_ends_with_its_message_and_does_nothing_while_the_window_is_locked() {
    let w = world();
    let (_web, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    let offer = || {
        w.ui.cd_done(w.ui.cd_to(which).unwrap(), waits(Wait::Unsure { looks: true }));
        assert_eq!(w.ui.state.borrow().cd_offers.len(), 1);
        message(&w).0
    };
    w.ui.close_toast(offer());
    assert!(w.ui.state.borrow().cd_offers.is_empty());
    offer();
    // Newer messages push it out.
    for _ in 0..4 {
        w.ui.toast("Copied", 0);
    }
    assert!(w.ui.state.borrow().cd_offers.is_empty());
    let (n, before) = (offer(), given_back(&w));
    w.ui.api().set_locked(true);
    w.ui.toast_action(n);
    assert!(w.ui.state.borrow().cd_offers.is_empty());
    assert_eq!(given_back(&w), before, "it got as far as the terminal");
}

#[test]
fn a_message_says_why_nothing_was_typed_and_offers_what_can_be_done_instead() {
    let w = world();
    let (s, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["my logs"]);
    let said = |outcome| {
        w.ui.cd_done(w.ui.cd_to(which).unwrap(), outcome);
        let (_, text, button, what) = message(&w);
        (text, button, what)
    };
    let cant_tell = "Shellglow can't tell whether the terminal is waiting for a command.";
    for (why, text, button, what) in [
        (
            Wait::Typed,
            "Something may already be typed in the terminal. Press Enter or Ctrl+C there first.",
            "Copy command",
            "copy:cd '/x'",
        ),
        (
            Wait::Busy,
            "Something is still running in the terminal. Try again once it has ended.",
            "Copy command",
            "copy:cd '/x'",
        ),
        (Wait::FullScreen, "A full-screen program is open in this terminal.", "Copy command", "copy:cd '/x'"),
        (Wait::Secret, "This terminal is asking for a password.", "Copy command", "copy:cd '/x'"),
        (Wait::Unsure { looks: false }, cant_tell, "Copy command", "copy:cd '/x'"),
        (Wait::Unsure { looks: true }, cant_tell, "Type it", "cd:"),
    ] {
        assert_eq!(said(waits(why)), (text.into(), button.into(), what.into()));
        // Without a line for any shell there is nothing to copy.
        let (button, what) = if what == "cd:" { (button, what) } else { ("", "") };
        let no_line = Outcome::Waits { why, line: None };
        assert_eq!(said(no_line), (text.into(), button.into(), what.into()));
    }
    said(waits(Wait::Busy));
    w.ui.toast_action(message(&w).0);
    assert_eq!((crate::outside::COPIED.take(), message(&w).1), ("cd '/x'".into(), "Copied".into()));
    // What can't be done at all is only said.
    let unwritable =
        "The path /srv/my logs can't be typed safely into this shell. Change to it there yourself.";
    for (why, text) in [
        (Refused::ReadOnly, "This terminal is read only: nothing can be typed there."),
        (Refused::NotConnected, "This terminal isn't connected."),
        (Refused::NotFolder, "my logs isn't a folder."),
        (Refused::Characters, unwritable),
        // No path of a server leads to the network of this computer.
        (Refused::Elsewhere, unwritable),
    ] {
        assert_eq!(said(Outcome::Refused(why)), (text.into(), String::new(), String::new()));
    }
    // Such a name is no more than a name in what is said of it.
    beside(&w, server(), "/srv/a\nThe folder\u{2028}was changed.\u{1}");
    choose(&w, which, &["my logs"]);
    let written = r"The path /srv/a\nThe folder\u{2028}was changed.\u{1}/my logs can't be typed safely into this shell.";
    assert!(said(Outcome::Refused(Refused::Characters)).0.starts_with(written));
    beside(&w, w.ui.core.local_files(), "//server/share");
    choose(&w, which, &["my logs"]);
    let network = "Shellglow can't change to network folders without a drive letter.";
    assert_eq!(said(Outcome::Refused(Refused::Elsewhere)).0, network);
    // An AI program holds the terminal: said there, as when a key is typed.
    let last = message(&w).0;
    said(Outcome::Refused(Refused::Held));
    assert_eq!(message(&w).0, last);
    assert!(w.ui.state.borrow().views.get(&s.id).unwrap().kept.0);
}

/// Messages come up over the foot of the pane.
#[test]
fn a_click_on_a_message_beside_its_buttons_is_not_for_what_lies_under_it() {
    let w = world();
    let (_s, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    w.ui.toggle_dock();
    let follows = || w.ui.core.settings.bool("sftp.follow_terminal");
    let (switch, before) = (area(&w, "Follow terminal folder"), follows());
    w.ui.cd_done(w.ui.cd_to(which).unwrap(), waits(Wait::Busy));
    let (n, text, button, _) = message(&w);
    // Where it is over the switch, left of its buttons.
    let over = area(&w, &text);
    let (x, y) = middle(switch, [over[0], over[1], area(&w, &button)[0], over[3]]);
    click_at(&w.ui, x, y);
    assert_eq!((follows(), message(&w).0), (before, n));
    // Once it is gone the switch is there again.
    w.ui.close_toast(n);
    click_at(&w.ui, x, y);
    assert_eq!(follows(), !before);
}

/// The message goes with the first one.
#[test]
fn the_second_click_of_a_double_one_on_a_message_is_not_for_what_was_under_it() {
    let w = world();
    let (_s, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    w.ui.toggle_dock();
    let follows = || w.ui.core.settings.bool("sftp.follow_terminal");
    let (switch, before) = (area(&w, "Follow terminal folder"), follows());
    for button in ["Type it", "Dismiss"] {
        w.ui.cd_done(w.ui.cd_to(which).unwrap(), waits(Wait::Unsure { looks: true }));
        let there = area(&w, button);
        let (_, y) = middle(switch, there);
        // The mouse may move a little between the two, off the button.
        let (x, beside) = (there[0] + 1.0, there[0] - 2.0);
        click_at(&w.ui, x, y);
        assert!(w.ui.state.borrow().toasts.is_empty(), "{button}");
        click_again_at(&w.ui, beside, y);
        assert_eq!(follows(), before, "{button}");
        // One further away is at once, and so is the next one there.
        click_again_at(&w.ui, there[0] - 20.0, y);
        assert_eq!(follows(), !before, "{button}");
        click_at(&w.ui, beside, y);
        assert_eq!(follows(), before, "{button}");
    }
    // Nor does it do what another message that moved there offers. But several are closed one right after the other.
    let two = || {
        for _ in 0..2 {
            w.ui.cd_done(w.ui.cd_to(which).unwrap(), waits(Wait::Unsure { looks: true }));
        }
    };
    let on = |button: &str| {
        let [upper, lower] = controls(&w.ui, button).try_into().ok().unwrap();
        (at(&upper), at(&lower))
    };
    let left = || w.ui.state.borrow().toasts.len();
    for (button, stay) in [("Dismiss", 0), ("Type it", 1)] {
        two();
        let (x, y) = middle(switch, on(button).1);
        click_at(&w.ui, x, y);
        click_again_at(&w.ui, x, y);
        assert_eq!(left(), stay, "{button}");
    }
    // A screen reader uses that one at once, and so does a click where the other wasn't.
    press(&w.ui, "Type it");
    assert_eq!(left(), 0);
    two();
    let (upper, lower) = on("Type it");
    let ((x, y), (then_x, then_y)) = (middle(upper, upper), middle(lower, lower));
    click_at(&w.ui, x, y);
    click_again_at(&w.ui, then_x, then_y);
    assert_eq!(left(), 0);
    // It is the last click that counts, however many were closed.
    two();
    let (x, y) = middle(switch, on("Dismiss").1);
    let passes = |ms| i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(ms));
    click_at(&w.ui, x, y);
    passes(300);
    click_again_at(&w.ui, x, y);
    passes(200);
    click_again_at(&w.ui, x, y);
    assert_eq!((left(), follows()), (0, before));
}

#[test]
fn the_keyboard_goes_back_to_the_terminal_when_it_is_asked_for_and_not_once_it_is_done() {
    let w = world();
    let (db, _db_end) = terminal(&w, "db");
    let (web, _web_end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    let to = w.ui.cd_to(which).unwrap();
    // The find bar keeps it until then, and the window takes it once the menu closes.
    w.ui.api().set_find_open(true);
    w.ui.file_menu(which);
    assert!(!has_keyboard(&w, &web));
    labelled(&w.ui, "Change Directory Here").remove(0).invoke_accessible_default_action();
    assert!(has_keyboard(&w, &web));
    // It is over once something covers the terminal: what comes after that keeps the keyboard.
    w.ui.cd_send(to.clone(), How::Run);
    for open in [true, false] {
        i_slint_backend_testing::mock_elapsed_time(Duration::ZERO);
        w.ui.api().set_palette_open(open);
    }
    assert!(!has_keyboard(&w, &web));
    // Earlier commands that were offered for the line as it was are gone, and don't hold it back.
    let offered = |list: &[&str]| w.ui.api().set_suggestions(crate::ui::strings(list.iter().copied()));
    offered(&["ls -l"]);
    w.ui.cd_send(to.clone(), How::Run);
    assert!(has_keyboard(&w, &web));
    assert_eq!(w.ui.api().get_suggestions().row_count(), 0);
    let before = given_back(&w);
    w.ui.cd_done(to.clone(), Outcome::Done);
    assert_eq!(given_back(&w), before, "the person may be typing somewhere else by now");
    // Another terminal in front keeps it, unless there is something to look at.
    w.ui.pick_tab(0);
    w.ui.cd_send(to.clone(), How::Run);
    assert_eq!((given_back(&w), w.ui.active()), (before, Some(db.id.clone())));
    w.ui.cd_send(to, How::Type);
    assert_eq!((given_back(&w), w.ui.active()), (before + 1, Some(web.id.clone())));
}

#[test]
fn the_find_bar_gives_the_keyboard_back_once_it_is_closed() {
    let w = world();
    let (web, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    w.ui.toggle_dock();
    let find = "Find in this terminal";
    // Also when it was asked for while the bar was open, and when a field beside the terminal has it by then.
    for (open, field) in [(false, find), (true, find), (true, "Filter")] {
        w.ui.api().set_find_open(open);
        assert_eq!(has_keyboard(&w, &web), !open);
        w.ui.cd_send(w.ui.cd_to(which).unwrap(), How::Run);
        assert!(has_keyboard(&w, &web));
        w.ui.api().set_find_open(true);
        assert_eq!(has_keyboard(&w, &web), open);
        let (x, y) = middle(area(&w, field), area(&w, field));
        click_at(&w.ui, x, y);
        assert!(!has_keyboard(&w, &web));
        w.ui.find_close();
        assert!(has_keyboard(&w, &web), "{open} {field}");
    }
    // And each time after that, also when nobody went back to the bar before it was closed, and after the terminal was
    // asked for while it was closed.
    w.ui.api().set_find_open(true);
    assert!(!has_keyboard(&w, &web));
    w.ui.cd_send(w.ui.cd_to(which).unwrap(), How::Run);
    assert!(has_keyboard(&w, &web));
    for open in [false, true, false, true, false] {
        if open {
            w.ui.api().set_find_open(true);
        } else {
            w.ui.find_close();
        }
        assert_eq!(has_keyboard(&w, &web), !open);
        if !open {
            w.ui.cd_send(w.ui.cd_to(which).unwrap(), How::Run);
            assert!(has_keyboard(&w, &web));
        }
    }
}

/// The bar stays open while the terminal has the keyboard. What is typed for it would go to the shell.
#[test]
fn the_find_bar_has_the_keyboard_each_time_it_is_asked_for() {
    let w = world();
    let (web, mut end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    let send = |event| w.ui.app.window().dispatch_event(event);
    let ways: [(&str, &dyn Fn()); 4] = [
        ("its keys", &|| assert!(w.ui.run_action("terminal.find"))),
        ("its button", &|| press(&w.ui, "Find")),
        ("the terminal's menu", &|| {
            let others = labelled(&w.ui, "Find").len();
            let (x, y) = middle(area(&w, "Terminal web"), area(&w, "Terminal web"));
            let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Right);
            send(WindowEvent::PointerPressed { position, button });
            send(WindowEvent::PointerReleased { position, button });
            assert!(w.ui.api().get_menu_open() && !has_keyboard(&w, &web));
            labelled(&w.ui, "Find").remove(others).invoke_accessible_default_action();
            assert!(!w.ui.api().get_menu_open());
        }),
        ("the palette", &|| {
            w.ui.api().set_palette_open(true);
            assert!(!has_keyboard(&w, &web));
            w.ui.palette_search("find");
            let line = w.ui.api().get_palette().iter().position(|p| p.id == "do:find").unwrap();
            w.ui.palette_run(line as i32);
        }),
    ];
    let types = |key: &str| send(WindowEvent::KeyPressed { text: key.into() });
    for (n, (name, ask)) in ways.into_iter().enumerate() {
        // The bar is closed the first time, and open after that. The last time it is asked for right away.
        for at_once in [false, false, true] {
            w.ui.cd_send(w.ui.cd_to(which).unwrap(), How::Run);
            i_slint_backend_testing::mock_elapsed_time(Duration::ZERO);
            assert!(at_once || has_keyboard(&w, &web), "{name}");
            ask();
            assert!(!has_keyboard(&w, &web), "{name}");
            types(&n.to_string());
            assert_eq!(w.ui.api().get_find_text(), n.to_string().as_str(), "{name}");
        }
        w.ui.find_close();
    }
    assert!(has_keyboard(&w, &web));
    types("l");
    assert_eq!(arrives(&mut end), "l");
}

/// Messages can be used beside one.
#[test]
fn a_dialog_keeps_the_keyboard_whatever_a_message_types_in_the_terminal() {
    let w = world();
    let (web, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    let conflict = |open| crate::EditConflictData { open, ..Default::default() };
    let keys = |open| if open { w.ui.shortcut_record("app.palette") } else { w.ui.shortcut_cancel() };
    let dialogs: [(&str, &dyn Fn(bool)); 4] = [
        ("a file that changed", &|open| w.ui.api().set_edit_conflict(conflict(open))),
        ("a script's form", &|open| w.ui.api().set_script_form_open(open)),
        ("Proton Pass", &|open| w.ui.api().set_pass_install_open(open)),
        ("a shortcut's keys", &keys),
    ];
    assert!(has_keyboard(&w, &web));
    for (name, show) in dialogs {
        show(true);
        assert!(!has_keyboard(&w, &web), "{name}");
        w.ui.cd_send(w.ui.cd_to(which).unwrap(), How::Type);
        assert!(!has_keyboard(&w, &web), "{name}");
        show(false);
        assert!(has_keyboard(&w, &web), "{name}");
    }
    // One that was left open on a page of its own is out of sight.
    w.ui.go("forwards");
    w.ui.api().set_forward_open(true);
    assert!(labelled(&w.ui, "Terminal web").is_empty());
    w.ui.pick_tab(0);
    assert!(has_keyboard(&w, &web));
}

/// The first one closes the menu, and the second falls on the file that lay under it.
#[test]
fn the_second_click_of_a_double_one_in_the_menu_leaves_the_keyboard_in_the_terminal() {
    let w = world();
    let (web, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    w.ui.toggle_dock();
    let line = || {
        w.ui.file_menu(which);
        area(&w, "Change Directory Here")
    };
    // Opened where the line lies over another file.
    let (file, there) = (area(&w, "app.conf"), line());
    w.ui.pointer.set((file[0] - there[0], file[1] - there[1]));
    let (x, y) = middle(file, line());
    click_at(&w.ui, x, y);
    click_again_at(&w.ui, x, y);
    assert!(has_keyboard(&w, &web));
    assert!(w.ui.cd_to(which).is_some(), "the folder is still the chosen one");
    // One beside it is for the file.
    click_again_at(&w.ui, x + 20.0, y);
    assert!(!has_keyboard(&w, &web));
    assert!(w.ui.cd_to(which).is_none());
    // Nor does it press the button of an older message, which that of the line has just moved there.
    choose(&w, which, &["data"]);
    let said = || w.ui.cd_done(w.ui.cd_to(which).unwrap(), waits(Wait::Unsure { looks: true }));
    (0..3).for_each(|_| said());
    let button = at(&controls(&w.ui, "Type it")[0]);
    w.ui.close_toast(message(&w).0);
    let ((left, top), there) = (w.ui.pointer.get(), line());
    w.ui.pointer.set((left + button[0] - there[0], top + button[1] - there[1]));
    let (x, y) = middle(button, line());
    click_at(&w.ui, x, y);
    said();
    click_again_at(&w.ui, x, y);
    assert_eq!(w.ui.state.borrow().toasts.len(), 3);
}

/// It would send what is begun there, or answer a question.
#[test]
fn an_enter_that_chose_the_line_and_is_still_held_is_not_for_the_terminal() {
    let w = world();
    let (web, mut end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    w.ui.file_menu(which);
    assert!(!has_keyboard(&w, &web));
    let press = |key: SharedString| w.ui.app.window().dispatch_event(WindowEvent::KeyPressed { text: key });
    let still =
        |key: SharedString| w.ui.app.window().dispatch_event(WindowEvent::KeyPressRepeated { text: key });
    for key in [Key::DownArrow, Key::DownArrow, Key::Return] {
        press(key.into());
    }
    assert!(has_keyboard(&w, &web));
    still(Key::Return.into());
    // It goes on while Shift is pressed.
    press(Key::Shift.into());
    still(Key::Return.into());
    w.ui.app.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    // One that is pressed there is, however long it is held.
    press("l".into());
    still("l".into());
    assert_eq!(arrives(&mut end), "ll");
}

/// It goes back there when a line is typed, as with any key, by which time the person may be typing in a field.
#[test]
fn a_terminal_that_goes_back_to_its_newest_output_leaves_the_keyboard_where_it_is() {
    let w = world();
    let (web, _end) = terminal(&w, "web");
    let which = beside(&w, server(), "/srv");
    choose(&w, which, &["data"]);
    w.ui.toggle_dock();
    web.feed(&b"more\r\n".repeat(60));
    assert!(has_keyboard(&w, &web));
    let looks_back = || {
        web.with(|t| t.scroll(3));
        w.ui.paint(&web.id);
    };
    looks_back();
    let field = area(&w, "Filter");
    let (x, y) = middle(field, field);
    click_at(&w.ui, x, y);
    assert!(!has_keyboard(&w, &web));
    assert_eq!(w.ui.api().get_back_pane(), web.id.as_str());
    web.with(|t| t.scroll_to_bottom());
    // Which is shown at once, whether or not the shell answers the line.
    w.ui.cd_done(w.ui.cd_to(which).unwrap(), Outcome::Done);
    assert_eq!(w.ui.api().get_back_pane(), "");
    assert!(!has_keyboard(&w, &web), "it was taken from the field");
    // The button for going back there is there for typing on.
    looks_back();
    labelled(&w.ui, "Back to now").remove(0).invoke_accessible_default_action();
    w.ui.paint(&web.id);
    assert_eq!((has_keyboard(&w, &web), web.with(|t| t.offset())), (true, 0));
}

/// A folder of its own for a test, with a folder in it, gone with it.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-cd-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(dir.join("my logs")).unwrap();
        Self(dir)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// From the menu to the shell: one of this computer goes to the folder, and what comes next runs there.
#[test]
fn a_shell_of_this_computer_goes_to_the_folder_chosen_beside_it() {
    let (w, folder) = (world(), Folder::new());
    let path = folder.0.to_string_lossy().replace('\\', "/");
    let shell = Program {
        label: "here".into(),
        path: if cfg!(windows) { "cmd.exe" } else { "sh" }.into(),
        folder: Some(path.clone()),
        ..Program::default()
    };
    let s = {
        let _in = w._rt.enter();
        w.ui.core.open_program(shell, (120, 24)).unwrap()
    };
    w.ui.show_session(&s);
    let which = beside(&w, w.ui.core.local_files(), &path);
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
