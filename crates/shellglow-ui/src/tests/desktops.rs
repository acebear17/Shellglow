// SPDX-License-Identifier: GPL-3.0-only
//! Remote desktops in tabs and panes (ADR 0038), and the content interface they are the first user of
//! (docs/dev/workspace-content.md). The protocols themselves are tested in the core; here a small VNC server
//! that speaks just enough stands in for a remote computer.

use super::{
    CLOSE_TAB, World, ask_before_closing, goes_on, has_keyboard, labelled, question, tab_of, three_tabs,
    world,
};
use crate::Api;
use crate::content::{Closing, Content, KeyPress};
use crate::desk::{KIND, clock, copy_rect, pressed};
use shellglow_core::desktop::keys::{Key, Pressed};
use shellglow_core::desktop::{Frame, Rect};
use shellglow_core::live::{Live, Notice, State};
use shellglow_core::model::{Host, Protocol};
use shellglow_core::workspace::Workspace;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, SharedString};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

/// The size of the made-up remote screen.
const SIZE: (u16, u16) = (16, 8);

/// A VNC server with no encryption and no password, showing a red screen. It answers every whole-screen
/// request and nothing else. Returns its port.
fn vnc_server() -> u16 {
    vnc_server_telling(channel().0)
}
/// The same server, telling of each key that arrives: whether it goes down, and its keysym.
fn vnc_server_telling(keys: Sender<(bool, u32)>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let keys = keys.clone();
            std::thread::spawn(move || {
                let _ = serve(stream, &keys);
            });
        }
    });
    port
}
fn serve(mut s: TcpStream, keys: &Sender<(bool, u32)>) -> std::io::Result<()> {
    let take = |s: &mut TcpStream, n: usize| -> std::io::Result<Vec<u8>> {
        let mut b = vec![0; n];
        s.read_exact(&mut b)?;
        Ok(b)
    };
    s.write_all(b"RFB 003.008\n")?;
    take(&mut s, 12)?;
    // One kind of security: none.
    s.write_all(&[1, 1])?;
    take(&mut s, 1)?;
    s.write_all(&[0, 0, 0, 0])?;
    take(&mut s, 1)?;
    let mut init = Vec::new();
    init.extend_from_slice(&SIZE.0.to_be_bytes());
    init.extend_from_slice(&SIZE.1.to_be_bytes());
    // 32 bits a pixel, red first in memory.
    init.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]);
    init.extend_from_slice(&4u32.to_be_bytes());
    init.extend_from_slice(b"test");
    s.write_all(&init)?;
    loop {
        match take(&mut s, 1)?.first().copied() {
            Some(0) => drop(take(&mut s, 19)?),
            Some(2) => {
                let head = take(&mut s, 3)?;
                let n = u16::from_be_bytes([head[1], head[2]]);
                take(&mut s, usize::from(n) * 4)?;
            }
            Some(3) => {
                let m = take(&mut s, 9)?;
                if m[0] == 0 {
                    let mut u = vec![0, 0, 0, 1, 0, 0, 0, 0];
                    u.extend_from_slice(&SIZE.0.to_be_bytes());
                    u.extend_from_slice(&SIZE.1.to_be_bytes());
                    u.extend_from_slice(&0i32.to_be_bytes());
                    for _ in 0..usize::from(SIZE.0) * usize::from(SIZE.1) {
                        u.extend_from_slice(&[255, 0, 0, 0]);
                    }
                    s.write_all(&u)?;
                }
            }
            Some(4) => {
                let m = take(&mut s, 7)?;
                let _ = keys.send((m[0] != 0, u32::from_be_bytes([m[3], m[4], m[5], m[6]])));
            }
            Some(5) => drop(take(&mut s, 5)?),
            Some(6) => {
                let head = take(&mut s, 7)?;
                let n = u32::from_be_bytes([head[3], head[4], head[5], head[6]]);
                take(&mut s, n as usize)?;
            }
            _ => return Ok(()),
        }
    }
}

/// A saved host for a remote desktop at a port of this computer.
fn desktop_host(w: &World, label: &str, protocol: Protocol, port: u16) -> String {
    let mut h = Host { label: label.into(), address: "127.0.0.1".into(), protocol, ..Default::default() };
    h.options.port = Some(port);
    // These tests are about the window, not about waiting to connect again.
    h.options.reconnect = Some(false);
    w.ui.core.save_host(h).unwrap()
}
/// A port nothing listens on.
fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}
/// Open a host's desktop in a tab and say which pane it got.
fn open(w: &World, host: &str) -> String {
    let _in = w._rt.enter();
    let before: Vec<String> = w.ui.core.desktops().iter().map(|d| d.id.clone()).collect();
    w.ui.connect_host(host);
    let new = w.ui.core.desktops().into_iter().find(|d| !before.contains(&d.id));
    new.expect("a desktop was opened").id.clone()
}
/// Wait until a desktop is in a state, then tell the window, as the engine's events would.
fn until(w: &World, id: &str, wanted: impl Fn(&State) -> bool) {
    let d = w.ui.core.desktop(id).unwrap();
    for _ in 0..1000 {
        if wanted(&d.state()) {
            w.ui.session_event(id, Notice::State(d.state()));
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the desktop stayed {:?}", d.state());
}
/// A desktop of the made-up server, connected, with the question about its missing encryption answered.
fn connected(w: &World, agree: bool) -> String {
    connected_to(w, vnc_server(), agree)
}
fn connected_to(w: &World, port: u16, agree: bool) -> String {
    let host = desktop_host(w, "lab", Protocol::Vnc, port);
    let id = open(w, &host);
    until(w, &id, |s| *s == State::Ready);
    assert!(w.ui.api().get_prompt_open(), "an unencrypted screen is asked about first");
    w.ui.prompt_done(agree);
    id
}
fn row(w: &World, id: &str) -> crate::PaneRow {
    w.ui.api().get_panes().iter().find(|p| p.id == id).expect("the pane is laid out")
}
/// Wait for the picture to come, telling the window as the engine would.
fn picture(w: &World, id: &str) -> slint::Image {
    for _ in 0..1000 {
        w.ui.paint(id);
        let p = row(w, id).desk.picture;
        if p.size().width > 0 {
            return p;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no picture came");
}

#[test]
fn a_desktop_opens_in_a_tab_and_splits_and_closes_like_a_terminal() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    let id = open(&w, &host);
    let a = w.ui.api();
    assert_eq!(a.get_page(), "terminal");
    let tabs: Vec<_> = a.get_tabs().iter().collect();
    assert_eq!(tabs.len(), 1);
    assert_eq!((tabs[0].title.as_str(), tabs[0].icon.as_str()), ("win", "screen"));
    assert_eq!(row(&w, &id).kind, KIND);
    // The bar above shows the tools of what is in front.
    assert_eq!(a.get_pane_kind(), KIND);

    // Terminals in tabs beside it, and one carried into its tab: a mixed layout.
    three_tabs(&w);
    assert_eq!(a.get_tabs().row_count(), 4);
    assert_eq!(a.get_pane_kind(), "", "a terminal is in front now");
    let at = w.ui.tab_index(&id).unwrap();
    w.ui.pick_tab(at);
    let one = a.get_tabs().row_data(1).unwrap().id.to_string();
    w.ui.tab_into(&one);
    let kinds: Vec<String> = a.get_panes().iter().map(|p| p.kind.to_string()).collect();
    assert_eq!(kinds.iter().filter(|k| *k == KIND).count(), 1);
    assert_eq!(kinds.len(), 2, "a desktop and a terminal share a tab");

    // Split: another session of the same host beside it.
    w.ui.pick_pane(&id);
    {
        let _in = w._rt.enter();
        w.ui.split(true);
    }
    assert_eq!(w.ui.core.desktops().len(), 2);
    assert_eq!(a.get_panes().row_count(), 3);
    let second = w.ui.active().unwrap();
    assert_ne!(second, id);
    assert_eq!(row(&w, &second).kind, KIND);

    // Sizes change with a mix of kinds too, and the pane in front stays in front.
    let size = |w: &World| (row(w, &second).w, row(w, &second).h);
    let before = size(&w);
    assert!(w.ui.run_action("panes.bigger"));
    let after = size(&w);
    assert!(after.0 > before.0 || after.1 > before.1, "{before:?} to {after:?}");
    assert_eq!(w.ui.active().as_deref(), Some(second.as_str()));

    // Closing a pane ends its session and nothing else.
    w.ui.close_pane(&second);
    assert_eq!(w.ui.core.desktops().len(), 1);
    assert!(w.ui.content(&second).is_none());
    assert_eq!(a.get_panes().row_count(), 2);
    // Closing the tab ends the rest.
    let tab = a.get_tabs().iter().find(|t| t.active).unwrap().id.to_string();
    w.ui.close_tab(&tab);
    w.ui.prompt_done(true);
    assert!(w.ui.core.desktops().is_empty());
    assert!(w.ui.contents_open().is_empty());
}

#[test]
fn a_desktop_that_can_t_connect_says_so_and_leaves_the_others_alone() {
    let w = world();
    let good = connected(&w, true);
    let host = desktop_host(&w, "gone", Protocol::Vnc, closed_port());
    let bad = open(&w, &host);
    until(&w, &bad, |s| matches!(s, State::Ended(_)));
    let r = row(&w, &bad);
    assert_eq!(r.state, 3);
    assert!(r.can_retry && !r.state_text.is_empty());
    assert_eq!(w.ui.core.desktop(&good).unwrap().state(), State::Ready);
}

#[test]
fn typing_is_never_broadcast_to_a_desktop() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    let id = open(&w, &host);
    three_tabs(&w);
    let a = w.ui.api();
    // Every terminal into the desktop's tab.
    w.ui.pick_tab(w.ui.tab_index(&id).unwrap());
    for _ in 0..3 {
        let other = a.get_tabs().iter().find(|t| !t.active).unwrap().id.to_string();
        w.ui.tab_into(&other);
    }
    assert_eq!(a.get_panes().row_count(), 4);
    let terminal = a.get_panes().iter().find(|p| p.kind.is_empty()).unwrap().id.to_string();
    w.ui.pick_pane(&terminal);
    w.ui.toggle_broadcast();
    // Even asked for by its id, a desktop is never among those typed into.
    w.ui.toggle_pane(&id);
    let into = w.ui.typed_into(&terminal);
    assert_eq!(into.len(), 3, "the three terminals: {into:?}");
    assert!(!into.contains(&id));
    assert!(!row(&w, &id).chosen);
}

#[test]
fn a_workspace_keeps_a_desktop_s_host_and_opens_it_again() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    let id = open(&w, &host);
    w.ui.workspace_save("desks");
    let saved = w.ui.core.store.all::<Workspace>().unwrap().into_iter().find(|x| x.name == "desks").unwrap();
    let pane = &saved.tabs[0].panes[0];
    assert_eq!((pane.kind.as_str(), pane.host.as_deref()), (KIND, Some(host.as_str())));
    assert!(pane.data.is_empty() && pane.shell.is_none() && pane.folder.is_none());
    // Only where to connect: nothing of the session, and nothing secret.
    let text = serde_json::to_string(&saved).unwrap();
    assert!(!text.contains("password") && !text.contains("secret"), "{text}");

    let tab = w.ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    w.ui.close_tab(&tab);
    assert!(w.ui.core.desktops().is_empty());
    {
        let _in = w._rt.enter();
        w.ui.workspace_open(&saved.id);
    }
    let again = w.ui.core.desktops();
    assert_eq!(again.len(), 1);
    assert_ne!(again[0].id, id, "a new session, not the old one");
    assert_eq!(row(&w, &again[0].id).kind, KIND);
    assert_eq!(w.ui.api().get_tabs().row_data(0).unwrap().title, "win");

    // A desktop whose host is gone is left out, and the rest of the workspace still opens.
    let tab = w.ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    w.ui.close_tab(&tab);
    w.ui.core.remove_hosts(std::slice::from_ref(&host)).unwrap();
    {
        let _in = w._rt.enter();
        w.ui.workspace_open(&saved.id);
    }
    assert!(w.ui.core.desktops().is_empty());
    assert_eq!(w.ui.api().get_tabs().row_count(), 0);
}

#[test]
fn an_unencrypted_screen_shows_nothing_until_the_person_agrees() {
    let w = world();
    let host = desktop_host(&w, "lab", Protocol::Vnc, vnc_server());
    let id = open(&w, &host);
    until(&w, &id, |s| *s == State::Ready);
    let a = w.ui.api();
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "lab isn't encrypted");
    // Whatever the server already sent stays out of the window, and no key reaches it.
    let d = w.ui.core.desktop(&id).unwrap();
    for _ in 0..500 {
        if d.screen().changed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    w.ui.paint(&id);
    assert_eq!(row(&w, &id).desk.picture.size().width, 0);
    let c = w.ui.content(&id).unwrap();
    let key =
        KeyPress { text: "a", down: true, repeat: false, ctrl: false, alt: false, shift: false, meta: false };
    assert!(c.key(&w.ui, &key));
    assert!(!d.holds_keys(), "nothing was typed there");

    w.ui.prompt_done(true);
    let p = picture(&w, &id);
    assert_eq!((p.size().width, p.size().height), (u32::from(SIZE.0), u32::from(SIZE.1)));
    // It is never called anything but what it is.
    let desk = row(&w, &id).desk;
    assert_eq!((desk.secure, desk.security.as_str()), (0, "Not encrypted"));
}

#[test]
fn refusing_an_unencrypted_screen_ends_it() {
    let w = world();
    let id = connected(&w, false);
    assert!(w.ui.core.desktop(&id).is_none());
    assert!(w.ui.content(&id).is_none());
    assert_eq!(w.ui.api().get_tabs().row_count(), 0);
}

#[test]
fn locking_takes_the_picture_out_of_the_window() {
    let w = world();
    let id = connected(&w, true);
    picture(&w, &id);
    w.ui.cover(true);
    assert_eq!(
        row(&w, &id).desk.picture.size().width,
        0,
        "nothing of the remote screen stays behind the cover"
    );
    // Nothing is drawn, typed or clicked behind the cover.
    w.ui.core.desktop(&id).unwrap().refresh();
    w.ui.paint(&id);
    assert_eq!(row(&w, &id).desk.picture.size().width, 0);
    assert!(!w.ui.pane_shows(&id));
    w.ui.cover(false);
    let d = w.ui.core.desktop(&id).unwrap();
    d.refresh();
    assert_eq!(picture(&w, &id).size().width, u32::from(SIZE.0));
}

#[test]
fn a_connected_desktop_keeps_the_keys_except_its_own_shortcuts() {
    let w = world();
    let id = connected(&w, true);
    let a = w.ui.api();
    let c = w.ui.content(&id).unwrap();
    assert!(!c.captures_keys(), "not before it has the keyboard");
    a.invoke_focus_changed(id.as_str().into(), true);
    assert!(c.captures_keys());
    assert!(row(&w, &id).desk.captured, "and the toolbar says so");
    // The palette's keys are typed there, not acted on here.
    assert!(!w.ui.shortcut("k", true, false, false, false));
    assert!(!a.get_palette_open());
    // Its own: giving the keyboard back.
    let before = a.get_desk_release();
    let home: slint::SharedString = slint::platform::Key::Home.into();
    assert!(w.ui.shortcut(&home, true, true, false, false));
    assert_eq!(a.get_desk_release(), before + 1);
    // Given back, the app's shortcuts work again.
    a.invoke_focus_changed(id.as_str().into(), false);
    assert!(!c.captures_keys() && !row(&w, &id).desk.captured);
    assert!(w.ui.shortcut("k", true, false, false, false));
    assert!(a.get_palette_open());
    a.set_palette_open(false);

    // Only looking: nothing is kept from the app, and nothing is sent.
    c.act(&w.ui, "view-only");
    a.invoke_focus_changed(id.as_str().into(), true);
    assert!(!c.captures_keys());
    assert!(row(&w, &id).desk.view_only);
    let key =
        KeyPress { text: "a", down: true, repeat: false, ctrl: false, alt: false, shift: false, meta: false };
    c.key(&w.ui, &key);
    assert!(!w.ui.core.desktop(&id).unwrap().holds_keys());
}

#[test]
fn typing_with_shift_reaches_a_vnc_server_as_the_keys_pressed() {
    let w = world();
    let (tell, keys) = channel();
    let id = connected_to(&w, vnc_server_telling(tell), true);
    let c = w.ui.content(&id).unwrap();
    let key = |text: &str, down, shift| {
        c.key(&w.ui, &KeyPress { text, down, repeat: false, ctrl: false, alt: false, shift, meta: false });
    };
    let came = |n: usize| -> Vec<(bool, u32)> {
        (0..n).map(|_| keys.recv_timeout(Duration::from_secs(10)).expect("a key in time")).collect()
    };
    let shift: slint::SharedString = slint::platform::Key::Shift.into();
    key(&shift, true, true);
    key("+", true, true);
    key("+", false, true);
    key(&shift, false, false);
    assert_eq!(came(4), [(true, 0xffe1), (true, 0x2b), (false, 0x2b), (false, 0xffe1)]);

    // Only looking: the next key to arrive is the one pressed after it was turned off again.
    c.act(&w.ui, "view-only");
    key(&shift, true, true);
    key("A", true, true);
    key(&shift, false, false);
    c.act(&w.ui, "view-only");
    key("b", true, false);
    assert_eq!(came(2), [(true, 0x62), (false, 0x62)]);
}

/// Over RDP, whether two Shift keys were let go together is read from this: Windows reports only the last of them.
#[test]
fn the_window_says_whether_the_other_shift_is_held_when_one_comes_up() {
    let w = world();
    let id = connected(&w, true);
    picture(&w, &id);
    let said: Rc<RefCell<Vec<(SharedString, bool, bool)>>> = Rc::default();
    let note = said.clone();
    w.ui.api().on_content_key(move |_, text, down, _, _, _, shift, _| {
        note.borrow_mut().push((text, down, shift));
        true
    });
    let win = w.ui.app.window();
    let size = win.size().to_logical(win.scale_factor());
    let (position, button) =
        (LogicalPosition::new(size.width / 2., size.height / 2.), PointerEventButton::Left);
    win.dispatch_event(WindowEvent::PointerPressed { position, button });
    win.dispatch_event(WindowEvent::PointerReleased { position, button });
    let (left, right): (SharedString, SharedString) =
        (slint::platform::Key::Shift.into(), slint::platform::Key::ShiftR.into());
    for (one, other) in [(&left, &right), (&right, &left)] {
        for (first, last) in [(one, other), (other, one)] {
            for text in [one, other] {
                win.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            }
            for text in [first, last] {
                win.dispatch_event(WindowEvent::KeyReleased { text: text.clone() });
            }
            let expected =
                [(one, true, true), (other, true, true), (first, false, true), (last, false, false)];
            assert_eq!(said.take(), expected.map(|(text, down, shift)| (text.clone(), down, shift)));
        }
    }
}

/// A connected desktop and a connected terminal in one tab: gives the tab, the desktop and the terminal.
fn beside_a_terminal(w: &World) -> (String, String, Arc<Live>) {
    let id = connected(w, true);
    let tab = w.ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    let one = super::connected(w, "one");
    w.ui.pick_tab(w.ui.tab_index(&tab).unwrap());
    w.ui.tab_into(&tab_of(&w.ui, &one));
    assert_eq!(w.ui.api().get_panes().row_count(), 2);
    (tab, id, one)
}
/// The desktop is still there and connected.
fn desktop_goes_on(w: &World, id: &str) -> bool {
    w.ui.content(id).is_some() && w.ui.core.desktop(id).is_some_and(|d| d.state() == State::Ready)
}
const DISCONNECT: &str = "Disconnect from lab? The remote desktop session ends. What is open on the remote computer \
                          stays as the server decides.";

/// Yes is about the desktop the question names, and about nothing that connected since.
#[test]
fn a_terminal_that_connects_while_a_desktop_is_asked_about_has_its_own_question() {
    let w = world();
    let ui = &w.ui;
    let (tab, id, one) = beside_a_terminal(&w);
    one.set_state(State::Retrying(5));
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    one.set_state(State::Ready);
    ui.prompt_done(true);
    assert!(goes_on(ui, &one), "nobody was asked about this terminal");
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.prompt_done(false);
    assert_eq!(question(ui), None);
    assert!(goes_on(ui, &one) && desktop_goes_on(&w, &id));
    // Nothing connects meanwhile: it closes after that one question.
    one.set_state(State::Retrying(5));
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.core.desktop(&id).is_none() && ui.core.session(&one.id).is_none());
}

#[test]
fn a_desktop_that_connects_while_a_terminal_is_asked_about_has_its_own_question() {
    let w = world();
    let ui = &w.ui;
    let (tab, id, one) = beside_a_terminal(&w);
    let d = ui.core.desktop(&id).unwrap();
    d.set_state(State::Retrying(5));
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    d.set_state(State::Ready);
    ui.prompt_done(true);
    assert!(desktop_goes_on(&w, &id), "nobody was asked about this desktop");
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    ui.prompt_done(false);
    assert!(goes_on(ui, &one) && desktop_goes_on(&w, &id));
    // Both are connected from the start: something is, in that tab, and one question says so.
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.core.desktop(&id).is_none() && ui.core.session(&one.id).is_none());
}

/// The server decides what stays open on it when a connection ends: the next one isn't the one asked about.
#[test]
fn a_desktop_that_connects_again_while_it_is_asked_about_is_asked_about_again() {
    let w = world();
    let ui = &w.ui;
    let id = connected(&w, true);
    let tab = ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    ui.content(&id).unwrap().act(ui, "disconnect");
    until(&w, &id, |s| matches!(s, State::Ended(_)));
    {
        let _in = w._rt.enter();
        ui.reconnect(&id);
    }
    until(&w, &id, |s| *s == State::Ready);
    ui.prompt_done(true);
    assert!(desktop_goes_on(&w, &id), "nobody was asked about this connection");
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    ui.prompt_done(false);
    assert!(desktop_goes_on(&w, &id));
    // What waited behind it: the new connection isn't encrypted either.
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    // The connection it was asked about: one question, and it closes.
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.core.desktops().is_empty());
}

/// Whether to ask is decided when it closes, not when that was asked for.
#[test]
fn a_question_turned_on_while_another_is_open_is_asked() {
    let w = world();
    let ui = &w.ui;
    let (tab, id, one) = beside_a_terminal(&w);
    ask_before_closing(ui, false);
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(DISCONNECT));
    ask_before_closing(ui, true);
    ui.prompt_done(true);
    assert!(goes_on(ui, &one), "nobody was asked about this terminal");
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.prompt_done(false);
    assert!(goes_on(ui, &one) && desktop_goes_on(&w, &id));
}

/// One of them can't be named for all.
#[test]
fn two_connected_desktops_in_a_tab_are_asked_about_together() {
    let w = world();
    let ui = &w.ui;
    let one = connected(&w, true);
    let tab = ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    let two = connected(&w, true);
    ui.pick_tab(ui.tab_index(&tab).unwrap());
    ui.tab_into(&two);
    assert_eq!(ui.api().get_panes().row_count(), 2);
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB), "the question names only one of them");
    ui.prompt_done(false);
    assert!(desktop_goes_on(&w, &one) && desktop_goes_on(&w, &two));
    ui.close_tab(&tab);
    ui.prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.core.desktops().is_empty());
}

#[test]
fn closing_a_connected_desktop_asks_first_unless_told_not_to() {
    let w = world();
    let id = connected(&w, true);
    let c = w.ui.content(&id).unwrap();
    assert!(matches!(c.closing(&w.ui), Closing::Ask { .. }));
    let tab = w.ui.api().get_tabs().row_data(0).unwrap().id.to_string();
    w.ui.close_tab(&tab);
    let a = w.ui.api();
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "Disconnect from lab?");
    w.ui.prompt_done(false);
    assert_eq!(w.ui.core.desktops().len(), 1, "No keeps it");

    w.ui.core.settings.set("desktop.confirm_close", shellglow_policy::Value::Bool(false)).unwrap();
    assert_eq!(c.closing(&w.ui), Closing::Free);
    w.ui.close_tab(&tab);
    assert!(!a.get_prompt_open());
    assert!(w.ui.core.desktops().is_empty());
}

#[test]
fn disconnecting_keeps_the_pane_and_connecting_again_uses_it() {
    let w = world();
    let id = connected(&w, true);
    let c = w.ui.content(&id).unwrap();
    c.act(&w.ui, "disconnect");
    until(&w, &id, |s| matches!(s, State::Ended(_)));
    let r = row(&w, &id);
    assert!(r.can_retry, "the pane stays, with a way back");
    assert_eq!(w.ui.api().get_tabs().row_count(), 1);
    {
        let _in = w._rt.enter();
        w.ui.reconnect(&id);
    }
    until(&w, &id, |s| *s == State::Ready);
    assert_eq!(w.ui.core.desktops().len(), 1);
}

#[test]
fn full_screen_shows_one_desktop_and_ends_when_a_terminal_comes_forward() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    let id = open(&w, &host);
    {
        let _in = w._rt.enter();
        w.ui.split(true);
    }
    let a = w.ui.api();
    assert_eq!(a.get_panes().row_count(), 2);
    let c = w.ui.content(&w.ui.active().unwrap()).unwrap();
    c.act(&w.ui, "fullscreen");
    assert!(a.get_fullscreen());
    assert_eq!(a.get_panes().row_count(), 1, "only the one in front");
    c.act(&w.ui, "fullscreen");
    assert!(!a.get_fullscreen());
    assert_eq!(a.get_panes().row_count(), 2);

    // A terminal has no way out of full screen in a toolbar: it never enters, and coming forward ends it.
    c.act(&w.ui, "fullscreen");
    three_tabs(&w);
    assert!(!a.get_fullscreen());
    w.ui.toggle_fullscreen();
    assert!(!a.get_fullscreen());
    assert!(w.ui.content(&id).is_some());
}

/// What fills the screen says nothing about the size a terminal behind it will have.
#[test]
fn a_terminal_that_connects_again_behind_full_screen_keeps_its_size() {
    let w = world();
    three_tabs(&w);
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    w.ui.pick_tab(0);
    assert!(!labelled(&w.ui, "Terminals").is_empty(), "drawn once");
    let term = w.ui.core.sessions().remove(0);
    let size = || term.with(|t| (t.size().cols, t.size().rows));
    let before = size();
    open(&w, &host);
    w.ui.content(&w.ui.active().unwrap()).unwrap().act(&w.ui, "fullscreen");
    assert!(w.ui.api().get_fullscreen());
    w.ui.session_event(&term.id, Notice::State(State::Connecting(String::new())));
    assert_eq!(size(), before);
}

#[test]
fn another_pane_brought_forward_in_full_screen_takes_its_place() {
    let w = world();
    let id = open(&w, &desktop_host(&w, "win", Protocol::Rdp, closed_port()));
    {
        let _in = w._rt.enter();
        w.ui.split(true);
    }
    w.ui.content(&w.ui.active().unwrap()).unwrap().act(&w.ui, "fullscreen");
    w.ui.show_pane(&id);
    let a = w.ui.api();
    let shown: Vec<String> = a.get_panes().iter().map(|p| p.id.to_string()).collect();
    assert_eq!((shown, a.get_fullscreen()), (vec![id], true));
}

/// It has no more of a way out of full screen than a terminal.
#[test]
fn a_document_brought_forward_ends_full_screen() {
    let w = world();
    let id = open(&w, &desktop_host(&w, "win", Protocol::Rdp, closed_port()));
    let a = w.ui.api();
    let tab = a.get_tabs().row_data(0).unwrap().id;
    w.ui.new_document();
    let document = w.ui.active().unwrap();
    w.ui.tab_into(&tab);
    assert_eq!(w.ui.active(), Some(id), "beside it now, and in front");
    w.ui.toggle_fullscreen();
    assert!(a.get_fullscreen());
    w.ui.show_pane(&document);
    assert_eq!((a.get_panes().row_count(), a.get_fullscreen()), (2, false));
    w.ui.toggle_fullscreen();
    assert!(!a.get_fullscreen());
}

/// As a terminal has, whichever dialog it was.
#[test]
fn a_desktop_has_the_keyboard_again_once_a_dialog_is_closed() {
    let w = world();
    let id = connected(&w, true);
    let lab = "Remote desktop lab";
    assert!(has_keyboard(&w.ui, &id, lab));
    for show in [Api::set_palette_open, Api::set_share_open] {
        show(&w.ui.api(), true);
        assert!(!has_keyboard(&w.ui, &id, lab));
        show(&w.ui.api(), false);
        assert!(has_keyboard(&w.ui, &id, lab));
    }
    // One that was left open on a page of its own is out of sight.
    w.ui.go("forwards");
    w.ui.api().set_forward_open(true);
    assert!(labelled(&w.ui, lab).is_empty());
    w.ui.pick_tab(0);
    assert!(has_keyboard(&w.ui, &id, lab));
}

#[test]
fn the_palette_offers_a_desktop_s_own_actions_only_while_it_is_in_front() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    open(&w, &host);
    let a = w.ui.api();
    let found = |text: &str| {
        w.ui.palette_search("");
        w.ui.palette_search(text);
        a.get_palette().iter().map(|r| r.title.to_string()).collect::<Vec<_>>()
    };
    assert!(found("actual size").contains(&"Remote desktop: actual size".to_string()));
    three_tabs(&w);
    assert!(!found("actual size").contains(&"Remote desktop: actual size".to_string()));
}

#[test]
fn a_scaling_chosen_in_the_toolbar_is_kept_with_the_host() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    let id = open(&w, &host);
    let c = w.ui.content(&id).unwrap();
    assert_eq!(row(&w, &id).desk.scaling, 0);
    c.act(&w.ui, "original");
    assert_eq!(row(&w, &id).desk.scaling, 1);
    c.act(&w.ui, "zoom:150");
    assert_eq!((row(&w, &id).desk.scaling, row(&w, &id).desk.zoom), (3, 150));
    let kept = w.ui.core.host(&host).unwrap();
    assert_eq!(kept.extra.get("desktop.scaling").map(String::as_str), Some("150"));
    // The menus are made of what can be chosen, with the one in use marked.
    c.act(&w.ui, "view-menu");
    let a = w.ui.api();
    assert!(a.get_menu_open());
    let marked: Vec<String> =
        a.get_menu().iter().filter(|r| r.icon == "check").map(|r| r.id.to_string()).collect();
    assert_eq!(marked, ["zoom:150", "size:window"]);
    a.set_menu_open(false);
    // Where policy turned the clipboard off, its menu offers only that.
    c.act(&w.ui, "clipboard-menu");
    let offered = a.get_menu().row_count();
    assert_eq!(offered, 4, "everything, when nothing forbids it");
}

/// Save the host editor and wait for the host to be as expected. No event loop runs here, so what follows a
/// save in the window (the editor closing) is done by hand.
fn save(w: &World, host: &str, done: impl Fn(&Host) -> bool) -> Host {
    w.ui.save_form();
    for _ in 0..300 {
        let h = w.ui.core.host(host).unwrap();
        if done(&h) {
            w.ui.state.borrow_mut().saving = false;
            return h;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the host wasn't saved: {}", w.ui.api().get_form_problem());
}

#[test]
fn the_host_editor_keeps_a_desktop_s_own_choices() {
    let w = world();
    let host = desktop_host(&w, "win", Protocol::Rdp, closed_port());
    w.ui.edit_host(&host);
    let a = w.ui.api();
    let mut f = a.get_form();
    assert_eq!((f.desk_client, f.desk_colors, f.desk_quality), (0, 0, 0));
    f.desk_client = 2;
    f.desk_size = "1920 × 1080".into();
    f.desk_colors = 3;
    f.desk_quality = 3;
    f.desk_monitors = true;
    f.extra_a = "CORP".into();
    a.set_form(f);
    let h = save(&w, &host, |h| h.extra.contains_key("desktop.client"));
    let own = |k: &str| h.extra.get(k).map(String::as_str);
    assert_eq!(own("desktop.client"), Some("system"));
    assert_eq!(own("desktop.resolution"), Some("1920x1080"));
    assert_eq!(own("desktop.rdp_color_depth"), Some("16"));
    assert_eq!(own("desktop.rdp_quality"), Some("low"));
    assert_eq!(own("rdp.domain"), Some("CORP"));
    assert_eq!(own("rdp.all_monitors"), Some("true"));
    // Shown again as it was kept, and given back to Settings when cleared.
    w.ui.edit_host(&host);
    let mut f = a.get_form();
    assert_eq!(
        (f.desk_client, f.desk_size.as_str(), f.desk_colors, f.desk_monitors),
        (2, "1920x1080", 3, true)
    );
    f.desk_client = 0;
    f.desk_size = "".into();
    f.desk_colors = 0;
    a.set_form(f);
    let h = save(&w, &host, |h| !h.extra.contains_key("desktop.client"));
    assert!(!h.extra.contains_key("desktop.client") && !h.extra.contains_key("desktop.resolution"));
    assert!(!h.extra.contains_key("desktop.rdp_color_depth"));
    // A size that isn't one is refused, with words.
    w.ui.edit_host(&host);
    let mut f = a.get_form();
    f.desk_size = "big".into();
    a.set_form(f);
    w.ui.save_form();
    assert!(!a.get_form_problem().is_empty());
}

#[test]
fn keys_are_named_for_the_remote_computer() {
    use slint::platform::Key as K;
    let of = |k: K| pressed(&slint::SharedString::from(k));
    assert_eq!(of(K::Return), Some(Pressed::Key(Key::Enter)));
    assert_eq!(of(K::F1), Some(Pressed::Key(Key::F(1))));
    assert_eq!(of(K::F12), Some(Pressed::Key(Key::F(12))));
    assert_eq!(of(K::ControlR), Some(Pressed::Key(Key::ControlRight)));
    assert_eq!(of(K::Meta), Some(Pressed::Key(Key::Meta)));
    // The keys that decide which character another one types.
    assert_eq!(of(K::Shift), Some(Pressed::Key(Key::Shift)));
    assert_eq!(of(K::ShiftR), Some(Pressed::Key(Key::ShiftRight)));
    assert_eq!(of(K::AltGr), Some(Pressed::Key(Key::AltGr)));
    assert_eq!(of(K::CapsLock), Some(Pressed::Key(Key::CapsLock)));
    assert_eq!(pressed("a"), Some(Pressed::Char('a')));
    assert_eq!(pressed("ç"), Some(Pressed::Char('ç')));
    assert_eq!(pressed("€"), Some(Pressed::Char('€')));
    // Ctrl+C arrives as its control character.
    assert_eq!(pressed("\u{3}"), Some(Pressed::Char('\u{3}')));
    assert_eq!(pressed(""), None);
}

#[test]
fn a_mac_sends_control_as_ctrl_and_command_as_the_windows_key() {
    use crate::desk::as_marked;
    // The toolkit's Ctrl is Command on a Mac, and its Meta is Control.
    assert_eq!(as_marked(Pressed::Key(Key::Control), true), Pressed::Key(Key::Meta));
    assert_eq!(as_marked(Pressed::Key(Key::MetaRight), true), Pressed::Key(Key::ControlRight));
    assert_eq!(as_marked(Pressed::Char('c'), true), Pressed::Char('c'));
    // Elsewhere the keys are what they say.
    assert_eq!(as_marked(Pressed::Key(Key::Control), false), Pressed::Key(Key::Control));
}

#[test]
fn only_what_changed_is_copied_and_durations_read_as_a_clock() {
    let mut frame = Frame::blank(4, 3, 100).unwrap();
    for (i, p) in frame.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p.copy_from_slice(&[i as u8, 100, 200, 255]);
    }
    let mut to = vec![0u8; 4 * 3 * 3];
    copy_rect(&frame, &mut to, Rect { x: 1, y: 1, width: 2, height: 1 });
    let pixel = |x: usize, y: usize| &to[(y * 4 + x) * 3..(y * 4 + x) * 3 + 3];
    assert_eq!(pixel(1, 1), [5, 100, 200]);
    assert_eq!(pixel(2, 1), [6, 100, 200]);
    for (x, y) in [(0, 1), (3, 1), (1, 0), (1, 2)] {
        assert_eq!(pixel(x, y), [0, 0, 0], "untouched at {x},{y}");
    }
    // A part that reaches past the picture copies nothing rather than something wrong.
    let mut small = vec![0u8; 3];
    copy_rect(&frame, &mut small, Rect { x: 0, y: 0, width: 4, height: 3 });
    assert_eq!(small, [0, 0, 0]);

    assert_eq!(clock(Duration::from_secs(5)), "0:05");
    assert_eq!(clock(Duration::from_secs(125)), "2:05");
    assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
}

#[test]
fn a_kind_nobody_registered_is_left_out_of_a_workspace_that_names_it() {
    // Another build's workspace, or a kind of content that was taken out: the rest still opens.
    let w = world();
    let saved = shellglow_core::workspace::SavedPane {
        id: "p1".into(),
        kind: "something-else".into(),
        ..Default::default()
    };
    assert!(w.ui.restore_content(&saved).is_none());
    let _: Option<Rc<dyn Content>> = w.ui.content("p1");
    assert!(w.ui.contents_open().is_empty());
}

/// What the window pays for one picture: the bytes that changed, not the size of the remote screen. Run
/// with `--release -- --nocapture` for the numbers in ADR 0038 §3.
#[test]
fn the_window_copies_what_changed_not_the_whole_screen() {
    use std::time::Instant;
    for (name, width, height) in [("1080p", 1920u16, 1080u16), ("1440p", 2560, 1440), ("4K", 3840, 2160)] {
        let frame = Frame::blank(width, height, usize::MAX).unwrap();
        let mut to = vec![0u8; usize::from(width) * usize::from(height) * 3];
        let time = |r: Rect, to: &mut [u8]| {
            let mut all: Vec<_> = (0..15)
                .map(|_| {
                    let s = Instant::now();
                    copy_rect(&frame, to, r);
                    s.elapsed()
                })
                .collect();
            all.sort();
            all[all.len() / 2]
        };
        let whole = time(Rect { x: 0, y: 0, width, height }, &mut to);
        let small = time(Rect { x: width / 2, y: height / 2, width: 64, height: 64 }, &mut to);
        println!("BUDGET window copy {name}: whole picture {whole:?}, 64x64 change {small:?}");
        assert!(small * 50 < whole, "{name}: {small:?} against {whole:?}");
        // The picture was black and opaque: so is the copy, in three bytes for each four.
        assert!(to.iter().all(|b| *b == 0));
    }
}

#[test]
fn closing_shellglow_names_a_connected_desktop_unless_its_question_is_off() {
    let w = world();
    let _id = connected(&w, true);
    assert_eq!(w.ui.activity(), crate::quit::Activity { desktops: 1, ..Default::default() });
    assert!(!w.ui.may_quit());
    let a = w.ui.api();
    assert_eq!(a.get_prompt_title(), "Close Shellglow?");
    assert!(a.get_prompt_note().contains("1 connected remote desktop"), "{}", a.get_prompt_note());
    w.ui.prompt_done(false);
    // The person's own choice for desktops holds for closing Shellglow as well.
    w.ui.core.settings.set("desktop.confirm_close", shellglow_policy::Value::Bool(false)).unwrap();
    assert!(w.ui.closing_loses_nothing());
}

#[test]
fn locking_while_the_encryption_question_is_open_recovers() {
    let w = world();
    let host = desktop_host(&w, "lab", Protocol::Vnc, vnc_server());
    let id = open(&w, &host);
    until(&w, &id, |s| *s == State::Ready);
    assert!(w.ui.api().get_prompt_open());
    // Nobody can answer behind the cover: the connection stops, and the pane stays.
    w.ui.cover(true);
    until(&w, &id, |s| matches!(s, State::Ended(_)));
    assert!(w.ui.content(&id).is_some());
    w.ui.cover(false);
    w.ui.core.reconnect_desktop(&id).unwrap();
    until(&w, &id, |s| *s == State::Ready);
    assert!(w.ui.api().get_prompt_open(), "the new connection is asked about again");
    w.ui.prompt_done(true);
    assert_eq!(picture(&w, &id).size().width, u32::from(SIZE.0));
}

#[test]
fn a_desktop_host_s_menu_offers_no_files() {
    let w = world();
    for protocol in [Protocol::Vnc, Protocol::Rdp] {
        let host = desktop_host(&w, "lab", protocol, closed_port());
        w.ui.host_menu(&host);
        let menu = w.ui.api().get_menu();
        assert!(menu.row_count() > 0);
        assert!(menu.iter().all(|r| r.id != "files-here"), "{protocol:?}");
    }
}
