// SPDX-License-Identifier: GPL-3.0-only
//! The tray on Linux (ADR 0014), with the real program on a screen and a session bus of its own. The test is the
//! desktop: it has the tray, closes the window, takes the tray away and chooses from the menu.
#![cfg(target_os = "linux")]
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, MapState, Window,
};
use x11rb::rust_connection::RustConnection;
use zbus::blocking::{Connection, Proxy, connection::Builder};
use zbus::zvariant::{OwnedValue, Value};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// A program that ends with the test.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A folder that goes with the test.
struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Start a program and read the one line it says once it is ready. None when it isn't installed or can't
/// start (WSL keeps the folder of X11's sockets read-only).
fn ready(program: &str, args: &[&str]) -> Option<(Running, String)> {
    let mut child =
        Command::new(program).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
    let line = line.trim().to_string();
    let child = Running(child);
    (!line.is_empty()).then_some((child, line))
}

/// The desktop's list of tray icons.
struct Watcher(Sender<String>);
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String) {
        let _ = self.0.send(service);
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

/// Put a tray on the desktop; it is gone once the connection is dropped.
fn tray(bus: &str) -> (Connection, Receiver<String>) {
    let (tell, told) = channel();
    let there = Builder::address(bus)
        .unwrap()
        .serve_at("/StatusNotifierWatcher", Watcher(tell))
        .unwrap()
        .name(WATCHER)
        .unwrap()
        .build()
        .unwrap();
    (there, told)
}

/// The icon the program puts in the tray. Said at once when the program ended instead.
fn icon_of(app: &mut Child, icons: &Receiver<String>, most: u64) -> String {
    let mut icon = None;
    until("an icon in the tray", most, || {
        icon = icons.try_recv().ok();
        let ended = app.try_wait().unwrap();
        assert!(icon.is_some() || ended.is_none(), "the program ended: {ended:?}");
        icon.is_some()
    });
    icon.unwrap()
}

fn until(what: &str, most: u64, mut so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !so() {
        assert!(start.elapsed() < Duration::from_secs(most), "not within {most} s: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The screen, as a window manager sees it.
struct Screen(RustConnection, Window);
impl Screen {
    fn atom(&self, name: &str) -> u32 {
        self.0.intern_atom(false, name.as_bytes()).unwrap().reply().unwrap().atom
    }
    /// Shellglow's window, while it is shown.
    fn shown(&self) -> Option<Window> {
        let all = self.0.query_tree(self.1).ok()?.reply().ok()?.children;
        all.into_iter().find(|w| {
            let seen = self.0.get_window_attributes(*w).ok().and_then(|a| a.reply().ok());
            let class = self.0.get_property(false, *w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64);
            let class = class.ok().and_then(|c| c.reply().ok()).map(|c| c.value).unwrap_or_default();
            seen.is_some_and(|a| a.map_state == MapState::VIEWABLE)
                && String::from_utf8_lossy(&class).contains("shellglow")
        })
    }
    /// What a title bar's X does.
    fn close(&self, w: Window) {
        let data = [self.atom("WM_DELETE_WINDOW"), 0, 0, 0, 0];
        let ask = ClientMessageEvent::new(32, w, self.atom("WM_PROTOCOLS"), data);
        self.0.send_event(false, w, EventMask::NO_EVENT, ask).unwrap().check().unwrap();
        self.0.flush().unwrap();
    }
}

type Line = (i32, std::collections::HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// The menu's lines: each one's number and words (empty for a line between groups).
fn menu(desk: &Connection, icon: &str) -> Vec<(i32, String)> {
    let menu = Proxy::new(desk, icon, "/MenuBar", "com.canonical.dbusmenu").unwrap();
    let (_, root): (u32, Line) = menu.call("GetLayout", &(0i32, -1i32, Vec::<String>::new())).unwrap();
    let line = |v: OwnedValue| {
        let (id, says, _): Line = v.try_into().unwrap();
        let words = says.get("label").map(|l| String::try_from(l.try_clone().unwrap()).unwrap());
        (id, words.unwrap_or_default())
    };
    root.2.into_iter().map(line).collect()
}

fn choose(desk: &Connection, icon: &str, words: &str) {
    let lines = menu(desk, icon);
    let id = lines.iter().find(|(_, w)| w == words).unwrap_or_else(|| panic!("no {words} in {lines:?}")).0;
    let menu = Proxy::new(desk, icon, "/MenuBar", "com.canonical.dbusmenu").unwrap();
    let _: () = menu.call("Event", &(id, "clicked", Value::from(0i32), 0u32)).unwrap();
}

#[test]
fn a_window_goes_to_the_tray_and_is_never_lost_in_it() {
    // A screen of its own, so nothing shows on the person's; `-displayfd` says which one it got.
    let parts = ready("Xvfb", &["-displayfd", "1", "-screen", "0", "1400x900x24", "-nolisten", "tcp"])
        .zip(ready("dbus-daemon", &["--session", "--nofork", "--print-address=1"]));
    let Some(((_x, number), (_bus, bus))) = parts else {
        assert!(std::env::var_os("CI").is_none(), "Xvfb and dbus-daemon must start (scripts/ci-linux.sh)");
        println!("skipped: needs Xvfb and dbus-daemon");
        return;
    };
    let display = format!(":{number}");
    let profile =
        Folder(std::env::temp_dir().join(format!("shellglow-tray-{}", shellglow_core::model::new_id())));
    std::fs::create_dir_all(&profile.0).unwrap();
    shellglow_core::store::Store::open(&profile.0.join("shellglow.db"))
        .unwrap()
        .set_setting("ui.close_to_tray", &"tray")
        .unwrap();

    let (desk, icons) = tray(&bus);
    let mut app = Running(
        Command::new(env!("CARGO_BIN_EXE_shellglow"))
            .arg("--profile")
            .arg(&profile.0)
            .env("DISPLAY", &display)
            .env_remove("WAYLAND_DISPLAY")
            .env("DBUS_SESSION_BUS_ADDRESS", &bus)
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .spawn()
            .unwrap(),
    );
    let icon = icon_of(&mut app.0, &icons, 60);
    let (x, n) = RustConnection::connect(Some(&display)).unwrap();
    let root = x.setup().roots[n].root;
    let screen = Screen(x, root);
    until("the window is shown", 60, || screen.shown().is_some());

    let says: Vec<String> = menu(&desk, &icon).into_iter().map(|(_, w)| w).collect();
    let all = [
        "Show Shellglow",
        "New terminal",
        "Go to or run…",
        "",
        "Lock",
        "Stop AI access",
        "",
        "Quit Shellglow",
    ];
    assert_eq!(says, all);

    // Closed, it goes to the tray and the program stays; a click on the icon brings it back.
    screen.close(screen.shown().unwrap());
    until("the window is in the tray", 10, || screen.shown().is_none());
    assert!(app.0.try_wait().unwrap().is_none(), "still running");
    let item = Proxy::new(&desk, icon.as_str(), "/StatusNotifierItem", "org.kde.StatusNotifierItem").unwrap();
    let _: () = item.call("Activate", &(0i32, 0i32)).unwrap();
    until("the icon brings the window back", 10, || screen.shown().is_some());

    // The tray ends while the window is in it: the window comes back by itself.
    screen.close(screen.shown().unwrap());
    until("the window is in the tray again", 10, || screen.shown().is_none());
    drop(item);
    drop(desk);
    until("the window comes back without a tray", 30, || screen.shown().is_some());

    // A tray that comes later gets the icon too, and Quit ends the program.
    let (desk, icons) = tray(&bus);
    let icon = icon_of(&mut app.0, &icons, 20);
    choose(&desk, &icon, "Quit Shellglow");
    until("Quit ends it", 30, || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());

    // Without a tray, closing the window ends it, whatever was chosen.
    drop(desk);
    let mut app = Running(
        Command::new(env!("CARGO_BIN_EXE_shellglow"))
            .arg("--profile")
            .arg(&profile.0)
            .env("DISPLAY", &display)
            .env_remove("WAYLAND_DISPLAY")
            .env("DBUS_SESSION_BUS_ADDRESS", &bus)
            .spawn()
            .unwrap(),
    );
    until("the window is shown", 60, || screen.shown().is_some());
    std::thread::sleep(Duration::from_secs(1));
    screen.close(screen.shown().unwrap());
    until("closing ends it", 30, || app.0.try_wait().unwrap().is_some());
}
