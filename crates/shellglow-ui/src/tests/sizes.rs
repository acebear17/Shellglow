// SPDX-License-Identifier: GPL-3.0-only
//! The size a terminal is opened with: its pane's, before anything of the pane is drawn. A shell may read its
//! width only as a line begins, and wrap all of that line by it (FreeBSD's `sh` does).

use super::keyboard::with;
use super::{World, assist_on, labelled, press, wait_until, world};
use crate::ui::Ui;
use i_slint_backend_testing::ElementHandle;
use shellglow_core::engine::{ASSIST_LOCAL, Event};
use shellglow_core::live::{Held, HeldAs, Live, Notice, RESIZE_SETTLE, State};
use shellglow_core::model::{Host, Options, new_id};
use shellglow_core::secret::Secret;
use shellglow_core::servers::{
    self, EchoShell, ServerConfig, ServerGuard, ServerHandle, ServerKind, Shell, ShellIo, ShellRequest,
};
use shellglow_core::session::{Answer, Question, local::Program};
use shellglow_core::workspace::{Toward, Workspace};
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PASSWORD: &str = "correct horse";

/// Columns and rows.
type Size = (u16, u16);

/// An echo shell that keeps the size it was opened with, then every one it is told.
#[derive(Clone, Default)]
struct Sizes(Arc<Mutex<Vec<Size>>>);

impl Sizes {
    fn told(&self) -> Vec<Size> {
        self.0.lock().unwrap().clone()
    }
}

impl Shell for Sizes {
    fn open(&self, request: ShellRequest) -> shellglow_core::Result<ShellIo> {
        self.0.lock().unwrap().extend(request.terminal);
        let told = self.0.clone();
        let echo = EchoShell.open(request)?;
        let resize = Box::new(move |cols, rows| told.lock().unwrap().push((cols, rows)));
        Ok(ShellIo { resize, ..echo })
    }
}

/// An SSH server on this computer with this shell, and the host saved for it.
fn server(w: &World, shell: &Sizes) -> (ServerHandle, String) {
    let root = std::env::temp_dir().join("shellglow-ui-sizes").join(new_id());
    std::fs::create_dir_all(&root).unwrap();
    let mut cfg = ServerConfig::new(ServerKind::Ssh, root);
    cfg.user = Some("ana".into());
    cfg.password = Some(Secret::new(PASSWORD));
    cfg.shell = Some(Arc::new(shell.clone()));
    let server = w._rt.block_on(servers::start(cfg, ServerGuard::loopback_only())).unwrap();
    let port = Some(server.addr().port());
    let host = host(&w.ui, Options { port, username: Some("ana".into()), ..Options::default() });
    w.ui.refresh_hosts();
    (server, host)
}
/// A saved host. Without a port, nothing answers there.
fn host(ui: &Ui, options: Options) -> String {
    let options = Options { port: options.port.or(Some(1)), agent_auth: Some(false), ..options };
    let host = Host { label: "web".into(), address: "127.0.0.1".into(), options, ..Host::default() };
    ui.core.save_host(host).unwrap()
}

/// Whoever is asked about the server's key trusts it, and types the password when that is asked.
fn answer(ui: &Ui) {
    for q in ui.core.questions() {
        let answer = match q.question {
            Question::HostKey { .. } => Answer::Trust,
            _ => Answer::Text(vec![Secret::new("ana"), Secret::new(PASSWORD)]),
        };
        ui.core.answer(q.id, answer);
    }
}

fn size(s: &Live) -> Size {
    let size = s.with(|t| t.size());
    (size.cols as u16, size.rows as u16)
}
/// The rows of its pane a terminal has not, as they are kept for remarks.
fn kept(s: &Live) -> usize {
    s.with(|t| t.room() - t.size().rows)
}
/// Looking at the windows lays them out, as drawing them would.
fn draw(ui: &Ui) {
    assert!(!labelled(ui, "Terminals").is_empty());
    for w in ui.wins.borrow().values() {
        assert!(ElementHandle::find_by_accessible_label(w, "AI Assist").next().is_some());
    }
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
}
/// The terminals this opens.
fn opened(ui: &Ui, open: impl Fn()) -> Vec<Arc<Live>> {
    let before: BTreeSet<_> = ui.core.sessions().iter().map(|s| s.id.clone()).collect();
    open();
    ui.core.sessions().into_iter().filter(|s| !before.contains(&s.id)).collect()
}
fn open_a_program(ui: &Rc<Ui>) {
    let p = Program { label: "none".into(), path: "no-such-program".into(), ..Program::default() };
    ui.show_session(&ui.core.open_program(p, ui.new_size()).unwrap());
}
/// The size each has now, and the one it has once its tab is brought to the front and drawn.
fn sizes(ui: &Rc<Ui>, new: &[Arc<Live>]) -> (Vec<Size>, Vec<Size>) {
    let all = || new.iter().map(|s| size(s)).collect::<Vec<_>>();
    let opened = all();
    for s in new {
        let tabs = |ui: &Ui| ui.state.borrow().tabs.iter().position(|t| t.layout.panes().contains(&s.id));
        ui.pick_tab(tabs(ui).unwrap());
        draw(ui);
    }
    (opened, all())
}

#[test]
fn a_server_is_asked_for_a_terminal_as_big_as_the_pane_it_is_yet_to_be_drawn_in() {
    asked_for(false);
}
#[test]
fn a_server_is_asked_for_a_terminal_without_the_row_its_pane_will_keep_for_remarks() {
    asked_for(true);
}
fn asked_for(remarks: bool) {
    let w = world();
    let ui = &w.ui;
    let shell = Sizes::default();
    let (_server, web) = server(&w, &shell);
    let _in = w._rt.enter();
    if remarks {
        assist_on(ui, &web);
    }
    draw(ui);
    press(ui, "web");
    wait_until(|| {
        answer(ui);
        !shell.told().is_empty()
    });
    let s = ui.core.sessions().remove(0);
    let (_, drawn) = sizes(ui, std::slice::from_ref(&s));
    assert_ne!(drawn, [(100, 30)], "the pane has a size of its own");
    assert_eq!(kept(&s), usize::from(remarks));
    std::thread::sleep(RESIZE_SETTLE * 4);
    assert_eq!(shell.told(), drawn, "asked for as big as its pane, and told nothing after");
}

/// Every way to open one, in front of what is shown or behind it.
#[test]
fn a_terminal_has_the_size_of_its_pane_before_that_is_drawn() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    // Bigger letters, and no strip with the server's load.
    let big = host(ui, Options { font_size: Some(19), monitoring: Some(false), ..Options::default() });
    draw(ui);
    let remarks = std::cell::Cell::new(false);
    let check = |way: &str, open: &dyn Fn()| {
        let new = opened(ui, open);
        assert!(!new.is_empty(), "{way}: nothing was opened");
        let (first, drawn) = sizes(ui, &new);
        assert_eq!(first, drawn, "{way}");
        assert!(new.iter().all(|s| kept(s) == usize::from(remarks.get())), "{way}");
        drawn[0]
    };
    let every_way = || {
        let alone = check("a host", &|| ui.open_in_tab(&web));
        check("three hosts at once", &|| (0..3).for_each(|_| ui.open_in_tab(&web)));
        let bigger = check("a host with a text size of its own", &|| ui.open_in_tab(&big));
        let beside = check("a pane beside it", &|| ui.split(true));
        assert!(beside.0 < bigger.0 && bigger.0 < alone.0, "{beside:?} {bigger:?} {alone:?}");
        check("a pane under that", &|| ui.split(false));
        ui.open_in_tab(&web);
        check("four panes", &|| ui.split_grid());
        check("a program of this computer", &|| open_a_program(ui));
        check("a host an AI program opened", &|| {
            let s = ui.core.open_host(&web, (80, 24)).unwrap();
            let to = Held { program: Some("claude".into()), name: "Claude".into(), kind: HeldAs::Own };
            s.hand_to(to, false).unwrap();
            ui.event(Event::Opened(s.id.clone()));
        });
    };
    every_way();
    // Files beside the terminals, and bigger words in the window.
    ui.toggle_dock();
    ui.set_setting("ui.text_scale_percent", "125");
    ui.dress();
    draw(ui);
    every_way();
    // And a row kept free for remarks.
    [&web, &big, ASSIST_LOCAL].iter().for_each(|h| assist_on(ui, h));
    remarks.set(true);
    every_way();
}

/// From a window of its own, smaller and on a screen with other dots, what is opened comes in the main one.
#[test]
fn a_terminal_opened_from_another_window_has_the_size_of_its_pane_in_the_main_one() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    draw(ui);
    ui.open_in_tab(&web);
    ui.detach_tab(&ui.core.sessions()[0].id, None);
    let apart = *ui.wins.borrow().keys().next().unwrap();
    ui.wins.borrow()[&apart].window().set_size(slint::PhysicalSize::new(800, 600));
    let main = ui.app.window();
    let size = main.size();
    main.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    main.set_size(size);
    draw(ui);
    let ways: [(&str, &dyn Fn()); 2] =
        [("a host", &|| ui.open_in_tab(&web)), ("a program of this computer", &|| open_a_program(ui))];
    for (way, open) in ways {
        let new = opened(ui, || ui.within(apart, open));
        let (first, drawn) = sizes(ui, &new);
        assert_eq!(first, drawn, "{way}");
        let cell = ui.state.borrow().views[&new[0].id].renderer.cell();
        assert_eq!(cell, ui.within(0, || ui.renderer_of(&Options::default())).unwrap().cell(), "{way}");
    }
}

/// In tabs in front and behind, with one pane shown alone, and in a window of their own.
#[test]
fn a_workspace_s_terminals_have_the_size_of_their_panes_before_those_are_drawn() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    draw(ui);
    let three_panes = || {
        ui.open_in_tab(&web);
        ui.split(true);
        ui.split(false);
        assert!(ui.resize_pane(Toward::Left));
        ui.state.borrow().tabs.last().unwrap().id.clone()
    };
    three_panes();
    three_panes();
    ui.toggle_focus_mode();
    ui.detach_tab(&three_panes(), None);
    let apart = *ui.wins.borrow().keys().next().unwrap();
    ui.dock(&three_panes(), apart, 1);
    ui.open_in_tab(&web);
    ui.workspace_save("all");
    let saved = ui.core.store.all::<Workspace>().unwrap().into_iter().find(|w| w.name == "all").unwrap();
    ui.core.sessions().iter().for_each(|s| ui.close_pane_now(&s.id));
    assert!(ui.core.sessions().is_empty() && ui.wins.borrow().is_empty());

    ui.workspace_open(&saved.id);
    let new = ui.core.sessions();
    assert_eq!((saved.tabs.len(), new.len(), ui.wins.borrow().len()), (5, 13, 1));
    let (opened, drawn) = sizes(ui, &new);
    assert_eq!(opened, drawn);
    assert!(drawn.iter().collect::<BTreeSet<_>>().len() >= 5, "panes of many sizes: {drawn:?}");
}

/// The panes are made anew when a tab comes to the front. The one a key was pressed in is there until the key is done
/// with, among panes of another tab, and what it measures then is no terminal's size.
#[test]
fn terminals_keep_their_sizes_while_a_key_goes_through_the_tabs() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    draw(ui);
    ui.open_in_tab(&web);
    ui.open_in_tab(&web);
    ui.split(true);
    draw(ui);
    let all = || ui.core.sessions().iter().map(|s| size(s)).collect::<Vec<_>>();
    let shown = all();
    for tab in [0, 1, 0, 1] {
        with(ui, &[Key::Control], Key::Tab);
        draw(ui);
        assert_eq!(ui.state.borrow().tab, tab);
        assert_eq!(all(), shown, "with tab {tab} in front");
    }
}

/// The same when a tab is split.
#[test]
fn panes_split_with_a_key_have_the_size_they_are_drawn_in() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    draw(ui);
    ui.open_in_tab(&web);
    draw(ui);
    for (key, panes) in [("D", 2), ("E", 3)] {
        with(ui, &[Key::Control, Key::Shift], key);
        draw(ui);
        let all = ui.core.sessions();
        assert_eq!(all.len(), panes, "{key}");
        let (told, drawn) = sizes(ui, &all);
        assert_eq!(told, drawn, "{key}");
        assert_eq!(told[0].0, told[panes - 1].0, "side by side, with the same letters");
    }
}

/// Lost connections come back by themselves, also those of tabs behind, and the window may have changed since.
#[test]
fn a_terminal_that_connects_again_behind_has_the_size_its_pane_has_by_then() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    draw(ui);
    ui.open_in_tab(&web);
    ui.split(true);
    let behind = ui.core.sessions();
    ui.open_in_tab(&web);
    draw(ui);
    wait_until(|| behind.iter().all(|s| matches!(s.state(), State::Ended(_))));
    ui.app.window().set_size(slint::PhysicalSize::new(1000, 700));
    draw(ui);
    let before: Vec<_> = behind.iter().map(|s| size(s)).collect();
    ui.session_event(&behind[0].id, Notice::State(State::Connecting(String::new())));
    let (again, drawn) = sizes(ui, &behind);
    assert_ne!(before, drawn, "the window changed");
    assert_eq!(again, drawn);
}

/// The strip with a server's load is there while the pane with the keyboard has one, and takes its rows from every
/// pane of the tab.
#[test]
fn a_pane_has_the_rows_the_load_of_the_one_with_the_keyboard_leaves() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    let quiet = host(ui, Options { monitoring: Some(false), ..Options::default() });
    draw(ui);
    ui.open_in_tab(&quiet);
    ui.open_in_tab(&web);
    let second = ui.state.borrow().tabs.last().unwrap().id.clone();
    ui.pick_tab(0);
    draw(ui);
    let both = ui.core.sessions();
    let without = size(&both[0]);
    ui.tab_into(&second);
    draw(ui);
    let all = |of: &[Arc<Live>]| of.iter().map(|s| size(s)).collect::<Vec<_>>();
    let shown = all(&both);
    assert_eq!(shown[0], shown[1], "side by side, with the same letters");
    assert!(shown[0].1 < without.1, "{shown:?} {without:?}");
    let again = |way: &str| {
        for s in &both {
            ui.session_event(&s.id, Notice::State(State::Connecting(String::new())));
            assert_eq!(all(&both), shown, "{way}");
        }
    };
    again("in front");
    ui.go("settings");
    again("with a page over it");
    ui.open_in_tab(&web);
    draw(ui);
    again("behind another tab");

    ui.workspace_save("both");
    let saved = ui.core.store.all::<Workspace>().unwrap().remove(0);
    ui.core.sessions().iter().for_each(|s| ui.close_pane_now(&s.id));
    ui.workspace_open(&saved.id);
    let (opened, drawn) = sizes(ui, &ui.core.sessions());
    assert_eq!(opened, drawn, "in a workspace");
    assert_eq!(opened[..2], shown[..]);
}

/// Signing in takes a while, longer when the person is asked something: the window may change meanwhile.
#[test]
fn a_terminal_still_connecting_behind_has_the_size_its_pane_has_by_then() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    // It takes the call and says nothing.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let slow = host(ui, Options { port: Some(silent.local_addr().unwrap().port()), ..Options::default() });
    draw(ui);
    ui.open_in_tab(&slow);
    ui.split(false);
    let behind = ui.core.sessions();
    ui.open_in_tab(&slow);
    draw(ui);
    let before: Vec<_> = behind.iter().map(|s| size(s)).collect();
    ui.app.window().set_size(slint::PhysicalSize::new(1000, 700));
    draw(ui);
    assert!(behind.iter().all(|s| matches!(s.state(), State::Connecting(_))));
    let (waiting, drawn) = sizes(ui, &behind);
    assert_ne!(before, drawn, "the window changed");
    assert_eq!(waiting, drawn);
}

/// A divider can be dragged until one side has no room for a row.
#[test]
fn a_terminal_that_connects_again_where_it_has_no_room_keeps_its_size() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let web = host(ui, Options::default());
    draw(ui);
    ui.open_in_tab(&web);
    ui.split(false);
    draw(ui);
    let above = ui.core.sessions().remove(0);
    let before = size(&above);
    ui.drag_divider("", 0.0);
    draw(ui);
    ui.open_in_tab(&web);
    ui.session_event(&above.id, Notice::State(State::Connecting(String::new())));
    assert_eq!(size(&above), before);
}
