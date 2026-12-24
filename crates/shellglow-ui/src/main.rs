// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Not `forbid`: the code Slint's compiler writes marks its own items `allow(unsafe_code)`, which `forbid` turns
// into errors (E0453). `deny` refuses any unsafe code written here, and CI refuses any `allow(unsafe_code)`
// outside shellglow-osbind (ADR 0021 R9).
#![deny(unsafe_code)]

/// What Slint's compiler makes from the `.slint` files. Its style isn't ours to check.
mod generated {
    #![allow(clippy::all, clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
    slint::include_modules!();
}
use generated::*;

mod assist;
mod autonomy;
mod content;
mod demo;
mod desk;
mod doc;
mod docfs;
mod dots;
mod showcase;
/// Files of hosts made under the program's earlier name.
const LEGACY_FILE: &str = shellglow_core::legacy::FILE_MARK;
mod forms;
mod hands;
mod help;
mod highlight;
mod hubs;
mod keys;
mod logins;
mod macros;
mod nav;
mod notice;
mod outside;
mod pages;
mod quit;
mod runs;
mod scripts;
mod sides;
mod term;
#[cfg(test)]
mod tests;
mod tray;
mod ui;
mod updates;
mod vault;

use shellglow_core::access::SystemClock;
use shellglow_core::cli::{Action, Cli, HELP};
use shellglow_core::engine::{Core, Event, Parts, default_profile};
use shellglow_core::instance::{self, Only, Start};
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::store::Store;
use shellglow_core::words;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use ui::{Ui, with_ui};

/// Events on their way from the engine's threads to the window's.
#[derive(Default)]
struct Post {
    queue: Mutex<VecDeque<Event>>,
    posted: AtomicBool,
}
impl Post {
    fn send(self: &Arc<Self>, e: Event) {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner).push_back(e);
        self.wake();
    }
    fn wake(self: &Arc<Self>) {
        if !self.posted.swap(true, Ordering::AcqRel) {
            let me = self.clone();
            let sent = slint::invoke_from_event_loop(move || {
                me.posted.store(false, Ordering::Release);
                let all = std::mem::take(&mut *me.queue.lock().unwrap_or_else(PoisonError::into_inner));
                for e in all {
                    with_ui(|ui| ui.event(e));
                }
            });
            if sent.is_err() {
                // The window isn't running yet; what waits is read when it is.
                self.posted.store(false, Ordering::Release);
            }
        }
    }
}

fn main() {
    let started = Instant::now();
    // A copy of Shellglow kept beside a downloaded installer: runs it once the window has closed, then opens
    // Shellglow again (see `update::finish_update`).
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().is_some_and(|a| a == "--finish-update") {
            let (Some(file), Some(then)) = (args.next(), args.next()) else {
                std::process::exit(2);
            };
            // What follows is what the closed copy was started with; the reopened one gets it.
            let rest: Vec<std::ffi::OsString> = args.collect();
            let done = shellglow_core::update::finish_update(
                std::path::Path::new(&file),
                std::path::Path::new(&then),
                &rest,
            );
            std::process::exit(i32::from(done.is_err()));
        }
    }
    // Until the settings are read, what is printed is in the system's language.
    words::use_system_language();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match Cli::parse(args.clone()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}\n\n{}", words::error(&e), words::say(HELP));
            std::process::exit(2);
        }
    };
    match &cli.action {
        Action::Help => return println!("{}", words::say(HELP)),
        Action::Version => return println!("Shellglow {}", env!("CARGO_PKG_VERSION")),
        _ => {}
    }
    // One for each account (ADR 0057), before anything of the profile is touched. Held until the very end, when
    // nothing of this one is at work in the profile any more.
    let only = match only_one(&cli, &args) {
        Ok(only) => only,
        Err(code) => std::process::exit(code),
    };
    if let Err(e) = run(&cli, started, only.as_ref()) {
        let why = e.downcast_ref().map_or_else(|| e.to_string(), words::error);
        eprintln!("{}", words::fill("Shellglow could not start: {}", &[&why]));
        std::process::exit(1);
    }
}

/// Whether this is a build the CI performance job compiles, which measures several at once. Decided as it is
/// compiled, so nothing turns the rule off in a Shellglow that is shipped.
const MEASURED: bool = option_env!("SHELLGLOW_MEASURED_BUILD").is_some();

/// Become the one Shellglow of this account, or leave what was asked for with it and say how to end: `Err` holds
/// the exit code. A picture or a measurement shows no window to anyone, so those run beside it.
fn only_one(cli: &Cli, args: &[String]) -> Result<Option<Only>, i32> {
    if cli.screenshot.is_some() || cli.startup_probe || MEASURED {
        return Ok(None);
    }
    // Where the account's folder can't be found no lock can be made: it runs, as a person must reach their servers.
    let Ok(place) = instance::Place::of_account() else { return Ok(None) };
    let why = match instance::start(&place, cli, args, instance::PATIENCE) {
        Ok(Start::Only(only)) => return Ok(Some(only)),
        Ok(Start::Unguarded) => return Ok(None),
        Ok(Start::HandedOver) => return Err(0),
        Ok(Start::Refused(why)) => why.say(),
        Err(e) => words::error(&e),
    };
    eprintln!("{why}");
    // Started from a menu there is nowhere to read that.
    notice::last(&why);
    Err(1)
}

type Fail = Box<dyn std::error::Error>;

/// The software renderer, always (ADR 0021 R4). Only a build made to measure Skia (the `skia-eval` feature, off
/// by default and never shipped) takes `SLINT_BACKEND=winit-skia`.
fn renderer() -> &'static str {
    if cfg!(feature = "skia-eval") && std::env::var("SLINT_BACKEND").is_ok_and(|b| b == "winit-skia") {
        "skia"
    } else {
        "software"
    }
}

fn run(cli: &Cli, started: Instant, only: Option<&Only>) -> Result<(), Fail> {
    let picture = cli.screenshot.is_some() || cli.startup_probe;
    // A picture is taken without getting in anyone's way: no focus, behind other windows.
    let selector = slint::BackendSelector::new();
    #[cfg(all(unix, not(target_os = "macos")))]
    let selector = match x11_first() {
        Some(events) => selector.with_winit_event_loop_builder(events),
        None => selector,
    };
    selector
        .backend_name("winit".into())
        .renderer_name(renderer().into())
        .with_winit_window_attributes_hook(move |attrs| {
            if picture {
                let attrs = attrs.with_active(false);
                if cfg!(windows) {
                    return attrs
                        .with_window_level(slint::winit_030::winit::window::WindowLevel::AlwaysOnBottom);
                }
                return attrs;
            }
            frameless(attrs)
        })
        .select()?;
    // On Linux the desktop matches the windows to shellglow.desktop (its icon and name) by this; in a Flatpak, to
    // the app id's (ADR 0017, item 12).
    let _ = slint::set_xdg_app_id(shellglow_osbind::host::app_id().as_deref().unwrap_or("shellglow"));
    // Where the computer's `flatpak` is, asked now and away from the window, which shows it (ADR 0017, item 11).
    if shellglow_osbind::host::sandboxed() {
        let _ = std::thread::Builder::new().name("flatpak".into()).spawn(pages::find_flatpak);
    }

    sides::read_offset();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("shellglow").build()?;
    let profile = cli.profile.clone().unwrap_or_else(default_profile);
    // A panic from now on leaves a local report in the profile (ADR 0004 #6); pictures use no profile.
    if cli.screenshot.is_none() {
        shellglow_core::crash::install(&profile);
    }
    let post = Arc::new(Post::default());
    let p2 = post.clone();
    let tell: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(move |e| p2.send(e));
    let parts = if cli.screenshot.is_some() {
        // Pictures use made-up data, never the person's own.
        Parts {
            store: Store::memory()?,
            policy: showcase::policy(&std::env::var("SHELLGLOW_DEMO_PAGE").unwrap_or_default()),
            keychain: Arc::new(MemoryKeychain::new()),
            vault: shellglow_core::secrets::VaultPlace::pretend(
                std::env::temp_dir().join("shellglow-picture").join(shellglow_core::model::new_id()),
            ),
            runner: Arc::new(shellglow_core::secrets::NoRunner),
            dialer: Arc::new(shellglow_core::session::net::Tcp::default()),
            clock: Arc::new(SystemClock::new()),
            profile: std::env::temp_dir().join("shellglow-picture"),
            claims: None,
            tell,
            runtime: rt.handle().clone(),
            web: None,
            passbolt: None,
            keepassxc: None,
            knock: None,
        }
    } else {
        Parts::system(&profile, tell, rt.handle().clone())?
    };
    let guard = rt.enter();
    let core = Core::new(parts)?;
    let app = App::new()?;
    let ui = Ui::start(core.clone(), app.clone_strong());
    ui.dress();
    wire(app.global::<Api>(), 0);
    wire_highlight(app.global::<Highlight>());
    wire_keys(&app);
    ui.refresh_hosts();
    // Whether saved hosts answer: started now, never waited for (ADR 0028); nothing while locked.
    ui.core.check_hosts();
    ui.refresh_workspaces();
    ui.check_restore();
    if cli.screenshot.is_none() && shellglow_core::crash::closed_unexpectedly(&profile) {
        ui.toast_with(&ui.say("crashed", "", ""), 1, &ui.say("open-folder", "", ""), "crashes:");
    }
    if cli.dpi.is_some_and(|d| d > 96) {
        let scale = f32::from(cli.dpi.unwrap_or(96)) / 96.0;
        ui.dpi.set(scale);
        ui.dress();
    }

    // Transfers tell the window about themselves.
    let mut transfers = core.transfers.subscribe();
    rt.spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match transfers.recv().await {
                Ok(e) => {
                    let _ = slint::invoke_from_event_loop(move || with_ui(|ui| ui.transfer_event(&e)));
                }
                // Too many at once: the list is read again.
                Err(RecvError::Lagged(_)) => {
                    let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.refresh_jobs()));
                }
                Err(RecvError::Closed) => return,
            }
        }
    });
    // External editing sessions tell the window about themselves.
    let mut edit_events = core.edit_manager.subscribe();
    rt.spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match edit_events.recv().await {
                Ok(e) => {
                    let _ = slint::invoke_from_event_loop(move || with_ui(|ui| ui.edit_event(&e)));
                }
                Err(RecvError::Lagged(_)) => {
                    let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.refresh_edits()));
                }
                Err(RecvError::Closed) => return,
            }
        }
    });
    ui.refresh_edits();
    // Once somebody listens to what it puts back. A picture keeps none: its folder is shared by every picture taken.
    if cli.screenshot.is_none() {
        core.keep_transfers_soon();
    }
    let blink = slint::Timer::default();
    blink.start(slint::TimerMode::Repeated, Duration::from_millis(530), || {
        with_ui(|ui| {
            ui.beat();
            ui.refresh_approvals();
            // A client that leaves says nothing to the log.
            if ui.api().get_page() == "servers" {
                ui.refresh_peers();
            }
            // Covers the windows when the time is up.
            ui.is_locked();
            ui.pin_ran_out();
            ui.retry_waiting();
        });
    });
    let slow = slint::Timer::default();
    slow.start(slint::TimerMode::Repeated, Duration::from_secs(20), || {
        with_ui(|ui| {
            ui.core.tick();
            ui.remember_open();
            // The minutes a program has left, on the terminals it holds. Nothing is done while it holds none.
            ui.refresh_held();
            // And on the AI access page, while it is the page shown.
            if ui.api().get_page() == "ai" {
                ui.refresh_now();
            }
        });
    });

    let _examples = if cli.screenshot.is_some() {
        ui.demo();
        demo::examples(&ui)?
    } else {
        None
    };
    watch_window(app.window(), 0);
    // The main window is the program: the others don't go on without it.
    app.window().on_close_requested(|| {
        let mut said = slint::CloseRequestResponse::KeepWindowShown;
        with_ui(|ui| {
            said = ui.close_main();
            // The help goes with the window it is about.
            if said == slint::CloseRequestResponse::HideWindow {
                ui.help_close();
            }
        });
        said
    });
    // The operating system tells its colours once there is a window. Whether it asks for less motion is asked
    // then too, not before the first frame: on Linux that starts a program. A picture is the same everywhere.
    let asks = cli.screenshot.is_none();
    let first = slint::Timer::default();
    first.start(slint::TimerMode::SingleShot, Duration::from_millis(60), move || {
        with_ui(|ui| {
            ui.dress();
            if asks {
                ui.looks_ready.set(true);
                ui.ask_system_looks();
            }
        });
    });
    app.show()?;
    post.wake();
    if cli.startup_probe {
        let t = slint::Timer::default();
        let app2 = app.as_weak();
        t.start(slint::TimerMode::SingleShot, Duration::ZERO, move || {
            // The first frame is on screen once the loop turns: draw it and say how long it took.
            if let Some(a) = app2.upgrade() {
                let _ = a.window().take_snapshot();
            }
            println!("BUDGET cold start: {:?}", started.elapsed());
            let _ = slint::quit_event_loop();
        });
        slint::run_event_loop()?;
        // Its file is let go of here: no thread of it is left when the process ends.
        core.transfers.close();
        return Ok(());
    }
    if let Some(file) = cli.screenshot.clone() {
        let frames = Rc::new(std::cell::Cell::new(0));
        let t = Rc::new(slint::Timer::default());
        let app2 = app.as_weak();
        let t2 = t.clone();
        t.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
            let Some(a) = app2.upgrade() else { return };
            frames.set(frames.get() + 1);
            a.window().request_redraw();
            if frames.get() >= 120 {
                t2.stop();
                if let Err(e) = save_picture(&a, &file) {
                    eprintln!("{}", words::fill("could not save the picture: {}", &[&e.to_string()]));
                }
                let _ = slint::quit_event_loop();
            }
        });
        slint::run_event_loop()?;
        // Its file is let go of here: no thread of it is left when the process ends.
        core.transfers.close();
        return Ok(());
    }
    // A vault that is there is checked first.
    ui.start_vault(Action::Open);
    // What was asked for waits for the window, since a terminal is opened as big as its pane there; then, like what
    // another start asks for, until the person is in.
    let (ui2, action) = (ui.clone(), cli.action.clone());
    let _ = slint::spawn_local(async move {
        use slint::winit_030::WinitWindowAccessor;
        let _ = ui2.app.window().winit_window().await;
        ui2.handed(instance::Handed { action, hidden: true, updated: false });
    });
    // Other starts leave what they were asked for here from now on (ADR 0057).
    let listening = only.and_then(|only| {
        let tell = Arc::new(|handed| {
            let _ = slint::invoke_from_event_loop(move || with_ui(|ui| ui.handed(handed)));
        });
        // Without it another start says that this one doesn't answer; it still never runs beside it.
        only.listen(core.profile(), tell).ok()
    });
    // What a crash left open in the firewall closes now (ADR 0024).
    ui.clean_firewall();
    // Assist's AI apps: only on a real run, never for pictures or tests. Nothing is started until it is used.
    core.use_system_assist_apps();
    // What shows AI access reads the gate: built now, beside the window, whether AI access is on or not.
    ui.warm_gate();
    start_ai(&ui);
    ui.brand_start();
    // Core forgets the last run's key for assistants on the web itself, the first time its gate is made.
    notice::register(core.profile());
    #[cfg(windows)]
    listen_to_setup();
    // In the tray, unless a picture is being taken.
    *ui.tray.borrow_mut() = tray::start(&ui);
    let c2 = core.clone();
    rt.spawn(async move {
        c2.clean_logs();
        c2.sweep_secrets().await;
        c2.auto_start_forwards().await;
    });
    if cli.hidden {
        ui.focused_win.set(None);
        app.window().set_minimized(true);
    }
    let (ui2, c2, handle) = (ui.clone(), core.clone(), rt.handle().clone());
    let listening = OnlyWhenRun(listening);
    ENDING.with(|e| {
        *e.borrow_mut() = Some(Box::new(move || {
            let (ui, core) = (ui2, c2);
            // Nothing is taken on any more: a start from now on waits for this one to end, then opens.
            listening.end();
            // A highlighting rule typed in the last moment.
            ui.highlight_keep();
            ui.remember_open();
            // The servers' ports close with Shellglow: one question, and only if one is open (ADR 0024). Not
            // answered in time, it is left to the next start. The servers stop first, so nothing listens when the
            // rule that keeps Public networks out goes. From here on no start gets a way in any more, and
            // everything closes, also what a start still under way had opened.
            handle.block_on(async {
                // Scripts stop first, while the connections they use are still there to be told.
                ui.scripts.shared.close().await;
                let _ = tokio::time::timeout(Duration::from_secs(120), core.servers.shut_down()).await;
                // While the connections are still there, so every transfer ends where it can go on from.
                core.transfers.stop().await;
                let _ = tokio::time::timeout(Duration::from_secs(2), core.shut_down()).await;
            });
            core.transfers.close();
            // No window is left to say it in, and nothing tries again after this.
            if core.transfers.unsaved().is_some() {
                notice::last(&ui.say("transfers-lost", "", ""));
            }
            if core.stops_unsaved() {
                notice::last(&ui.say("stops-lost", "", ""));
            }
            Ui::end();
        }));
    });
    #[cfg(target_os = "macos")]
    let _ = slint::invoke_from_event_loop(listen_to_the_mac);
    // A window kept in the tray is hidden, and the program goes on: only Quit ends it.
    let ran = slint::run_event_loop_until_quit();
    end_now();
    ran?;
    drop(guard);
    rt.shutdown_timeout(Duration::from_millis(300));
    Ok(())
}

thread_local! {
    /// What has to be done before Shellglow ends, once: after the event loop, or where macOS ends the program
    /// without going back to it (ADR 0067).
    static ENDING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

/// Do what has to be done before Shellglow ends, unless it was done already.
fn end_now() {
    let ending = ENDING.with(|e| e.borrow_mut().take());
    if let Some(ending) = ending {
        ending();
    }
}

/// Something the last steps end, and only they: thrown away unused, as when the process ends without them, it is
/// left as it is, so nothing looks ended that wasn't.
struct OnlyWhenRun<T>(Option<T>);

impl<T> OnlyWhenRun<T> {
    fn end(mut self) {
        drop(self.0.take());
    }
}

impl<T> Drop for OnlyWhenRun<T> {
    fn drop(&mut self) {
        if let Some(kept) = self.0.take() {
            std::mem::forget(kept);
        }
    }
}

/// The Dock's Quit, logging out, restarting, shutting down and other programs' quit requests go through Shellglow,
/// as Quit in the app menu does; a click on the Dock icon, or opening Shellglow again, brings its window back
/// (ADR 0067). Where it can't, those go around Shellglow as before; the macOS check in CI, run every week, for
/// every release and for a change to the bindings, makes sure they don't.
#[cfg(target_os = "macos")]
fn listen_to_the_mac() {
    let may_quit = || {
        let mut now = true;
        with_ui(|ui| now = ui.ends_unasked());
        if now {
            // macOS ends the process as soon as this returns, without going back to the event loop. A step that
            // panics doesn't keep it: what came before is done, and nothing could do it again.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(end_now));
        } else {
            // Nothing ends: it is asked as Quit in the app menu asks, and logging out stops.
            let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.app_menu("quit")));
        }
        now
    };
    // The main window, when it is in the menu bar or minimised; windows on screen are left as they are.
    let reopen = || {
        let _ = slint::invoke_from_event_loop(|| {
            with_ui(|ui| {
                let window = ui.app.window();
                if !window.is_visible() || window.is_minimized() {
                    ui.tray_do("show");
                }
            });
        });
    };
    // Said where a terminal shows it. The macOS check in CI fails when this happens: Shellglow then ends without its
    // last steps, and leaves its socket behind.
    if let Err(e) = shellglow_osbind::on_app_requests(may_quit, reopen) {
        eprintln!("{e}");
    }
}

/// An installer that has to replace Shellglow closes it when nothing would be lost, and Windows opens it again with
/// the same profile and size (ADR 0034). Where Windows refuses either, the installer asks the person to close it.
#[cfg(windows)]
fn listen_to_setup() {
    let kept = shellglow_core::cli::kept_options(std::env::args_os().skip(1));
    let _ = shellglow_osbind::reopen_after_setup(&kept);
    let may_close = || {
        let (tell, told) = std::sync::mpsc::channel();
        let asked = slint::invoke_from_event_loop(move || {
            with_ui(|ui| {
                let _ = tell.send(ui.setup_may_close());
            });
        });
        // Windows waits five seconds for an answer. A window too busy to give one is not closed.
        asked.is_ok() && told.recv_timeout(Duration::from_secs(3)).unwrap_or(false)
    };
    let _ = shellglow_osbind::on_setup(may_close, || {
        let _ = slint::quit_event_loop();
    });
}

/// Where the pointer is (for menus) and whether the window has the keyboard (for the cursor).
fn watch_window(window: &slint::Window, win: u32) {
    use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
    use slint::winit_030::{EventResult, WinitWindowAccessor};
    window.on_winit_window_event(move |w, e| {
        match e {
            WindowEvent::CursorMoved { position, .. } => {
                let k = w.scale_factor();
                let (x, y) = (position.x as f32 / k, position.y as f32 / k);
                let corner = w.with_winit_window(|n| n.inner_position().ok()).flatten();
                with_ui(|ui| {
                    ui.pointer.set((x, y));
                    if let Some(c) = corner {
                        ui.screen.set((c.x + position.x as i32, c.y + position.y as i32));
                    }
                    if !ui.held.get() {
                        ui.end_lost_drag(win);
                    }
                });
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let down = *state == ElementState::Pressed;
                with_ui(|ui| {
                    ui.held.set(down);
                    if down {
                        ui.core.secrets.touch();
                        // The mouse has the pointer again.
                        ui.finger.set(None);
                    }
                });
                if !down {
                    // After the window has seen it.
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ui(|ui| {
                            if ui.carry.borrow().as_ref().is_some_and(|c| c.win == win) {
                                ui.land();
                            }
                        });
                    });
                }
            }
            // A finger or a pen: no mouse moves come with it, so where it is is kept here.
            WindowEvent::Touch(t) => {
                let k = w.scale_factor();
                let corner = w.with_winit_window(|n| n.inner_position().ok()).flatten();
                let at = corner.map(|c| (c.x + t.location.x as i32, c.y + t.location.y as i32));
                let (id, phase) = (t.id, t.phase);
                let near = (t.location.x as f32 / k, t.location.y as f32 / k);
                with_ui(|ui| {
                    ui.pointer.set(near);
                    if let Some(at) = at {
                        ui.screen.set(at);
                    }
                    ui.core.secrets.touch();
                    ui.touched(win, id, phase, at);
                });
            }
            WindowEvent::KeyboardInput { .. } | WindowEvent::MouseWheel { .. } => {
                with_ui(|ui| ui.core.secrets.touch());
            }
            WindowEvent::HoveredFile(_) => with_ui(|ui| ui.within(win, || ui.drag_over())),
            WindowEvent::HoveredFileCancelled => with_ui(|ui| ui.within(win, || ui.drag_left())),
            WindowEvent::DroppedFile(p) => {
                let p = p.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    with_ui(|ui| {
                        if !ui.is_locked() {
                            ui.within(win, || ui.dropped(p));
                        }
                    })
                });
            }
            WindowEvent::Resized(_) => {
                let full = w.is_maximized();
                let down = w.is_minimized();
                let _ = slint::invoke_from_event_loop(move || {
                    with_ui(|ui| {
                        ui.within(win, || {
                            ui.api().set_maximized(full);
                            ui.api().set_minimised(down);
                        })
                    });
                });
            }
            WindowEvent::Moved(_) => {
                let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.carried()));
            }
            // Letters are drawn for one screen's sharpness; another screen may have its own.
            WindowEvent::ScaleFactorChanged { .. } => {
                let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.redress_panes()));
            }
            WindowEvent::Focused(on) => {
                let on = *on;
                let _ = slint::invoke_from_event_loop(move || {
                    with_ui(|ui| {
                        if on {
                            ui.ask_system_looks();
                            ui.focused_win.set(Some(win));
                        } else {
                            ui.end_lost_drag(win);
                            if ui.focused_win.get() == Some(win) {
                                ui.focused_win.set(None);
                            }
                        }
                        ui.within(win, || {
                            if let Some(id) = ui.active() {
                                ui.paint(&id);
                            }
                        });
                    });
                });
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

/// Windows draws its shadow around a window without its own title bar only when asked. The taskbar's icon is
/// given here too, since Slint gives the window only its small one.
#[cfg(windows)]
fn frameless(
    a: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
    a.with_undecorated_shadow(true).with_taskbar_icon(taskbar_icon())
}

/// The logo as the window's big icon, which the taskbar and Alt+Tab show. The window's `icon` only gives the
/// small one (the title bar's), and without a big one Windows falls back to a blank program icon.
#[cfg(windows)]
fn taskbar_icon() -> Option<slint::winit_030::winit::window::Icon> {
    thread_local! {
        static ICON: std::cell::OnceCell<Option<slint::winit_030::winit::window::Icon>> =
            const { std::cell::OnceCell::new() };
    }
    ICON.with(|icon| {
        icon.get_or_init(|| {
            let picture =
                slint::Image::load_from_svg_data(include_bytes!("../ui/icons/logo.svg")).ok()?.to_rgba8()?;
            let (width, height) = (picture.width(), picture.height());
            slint::winit_030::winit::window::Icon::from_rgba(picture.as_bytes().to_vec(), width, height).ok()
        })
        .clone()
    })
}
#[cfg(not(windows))]
fn frameless(
    a: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    a
}

/// On a Linux desktop that offers both, X11 (through XWayland under Wayland) comes first: Wayland doesn't yet
/// let a window know where it is, take the front, or take dropped files, so tabs couldn't be torn off and put
/// back, nor files dropped (ADR 0017). SHELLGLOW_WAYLAND=1 keeps Wayland.
#[cfg(all(unix, not(target_os = "macos")))]
fn x11_first() -> Option<slint::winit_030::EventLoopBuilder> {
    use slint::winit_030::winit::platform::x11::EventLoopBuilderExtX11;
    let both = std::env::var_os("DISPLAY").is_some() && std::env::var_os("WAYLAND_DISPLAY").is_some();
    if !both || std::env::var_os("SHELLGLOW_WAYLAND").is_some_and(|v| v == "1") {
        return None;
    }
    let mut events =
        slint::winit_030::winit::event_loop::EventLoop::<slint::winit_030::SlintEvent>::with_user_event();
    events.with_x11();
    Some(events)
}

/// Whether the system asks for dark windows: what the toolkit heard from the system (on Linux, the desktop
/// portal), else what the window says, else dark.
pub fn system_is_dark(app: &App) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    match app.get_system_look() {
        1 => false,
        2 => true,
        _ => {
            let theme = app.window().with_winit_window(|w| w.theme()).flatten();
            theme != Some(slint::winit_030::winit::window::Theme::Light)
        }
    }
}
pub fn raise(w: &slint::Window) {
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::window::UserAttentionType;
    w.set_minimized(false);
    w.with_winit_window(|w| {
        w.focus_window();
        // Where a program may not take the front itself (Wayland), it asks the desktop to point at it.
        if !w.has_focus() {
            w.request_user_attention(Some(UserAttentionType::Informational));
        }
    });
}
/// The system carries the window with the pointer, as when its title bar is dragged.
pub fn carry_window(n: &slint::winit_030::winit::window::Window) {
    // On Windows a move that never began (the button was up before the system looked) would stop every later one.
    #[cfg(windows)]
    {
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(h)) = n.window_handle().map(|h| h.as_raw()) {
            shellglow_osbind::window_move_ended(h.hwnd.get());
        }
    }
    let _ = n.drag_window();
}
/// A window for one tab, with the same callbacks as the main one.
pub fn new_window(ui: &Ui, win: u32) -> Option<TabWindow> {
    let w = TabWindow::new().ok()?;
    w.global::<Api>().set_jobs(slint::ModelRc::from(ui.job_rows.clone()));
    w.global::<Api>().set_edits(slint::ModelRc::from(ui.edit_rows.clone()));
    w.global::<Api>().set_jobs_done(ui.jobs_done());
    wire(w.global::<Api>(), win);
    wire_keys(&w);
    // Documents in this window's tabs are drawn by its own editor parts.
    ui.documents.window_opened(win, hubs::of_tabs(&w));
    w.window().on_close_requested(move || {
        let mut go = true;
        with_ui(|ui| go = ui.ask_close_window(win));
        if go {
            slint::CloseRequestResponse::HideWindow
        } else {
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
    watch_window(w.window(), win);
    Some(w)
}

fn save_picture(app: &App, file: &std::path::Path) -> Result<(), Fail> {
    // A demo can picture a tab in its own window.
    let mut other = None;
    with_ui(|ui| other = ui.wins.borrow().values().next().map(|w| w.window().take_snapshot()));
    let shot = match other {
        Some(s) => s?,
        None => app.window().take_snapshot()?,
    };
    if let Some(p) = file.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    let out = std::io::BufWriter::new(std::fs::File::create(file)?);
    let mut e = png::Encoder::new(out, shot.width(), shot.height());
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()?.write_image_data(shot.as_bytes())?;
    Ok(())
}

/// Let AI programs reach the gate, when the person turned that on.
pub fn start_ai(ui: &Ui) {
    if !ui.core.settings.bool("ai_access.enabled") || ui.ai_door.replace(true) {
        return;
    }
    let core = ui.core.clone();
    ui.spawn(
        async move {
            let gate = core.gate()?;
            let end = shellglow_mcp::Endpoint::start(gate, core.profile())
                .await
                .map_err(|e| shellglow_core::Error::Denied(e.to_string()))?;
            // The AI access page follows what happens behind the door while it is open. Once: the door, once
            // open, stays for as long as the program runs.
            core.watch_ai(|| {
                let _ = slint::invoke_from_event_loop(|| with_ui(|ui| ui.ai_live()));
            })?;
            Ok::<_, shellglow_core::Error>(end)
        },
        |ui, end| match end {
            // Kept until the program ends: the gate itself decides who gets in.
            Ok(end) => *ui.ai_endpoint.borrow_mut() = Some(end),
            Err(_) => {
                ui.ai_door.set(false);
                ui.toast(&ui.say("ai-other", "", ""), 1);
            }
        },
    );
}

/// What the command line asked for.
pub fn start_action(ui: &Rc<Ui>, a: &Action) {
    let find = |label: &str| {
        let want = label.to_lowercase();
        ui.core.hosts().into_iter().find(|h| h.label.to_lowercase() == want).map(|h| h.id)
    };
    match a {
        Action::OpenHost(l) => match find(l) {
            Some(id) => ui.connect_host(&id),
            None => ui.toast_error(&shellglow_core::Error::NotFound(l.clone())),
        },
        Action::Connect(q) => {
            let id = ui.core.loose_host((**q).clone());
            ui.connect_host(&id);
        }
        Action::Exec(c) | Action::NewTab(c) => run_local(ui, c),
        Action::RunScript(p) => {
            let opened = shellglow_core::session::local::script(p)
                .and_then(|s| ui.core.open_program(s, ui.new_size()));
            match opened {
                Ok(l) => ui.show_session(&l),
                Err(e) => ui.toast_error(&e),
            }
        }
        Action::OpenFolder(p) => match ui.core.open_shell("", Some(&p.to_string_lossy()), ui.new_size()) {
            Ok(l) => ui.show_session(&l),
            Err(e) => ui.toast_error(&e),
        },
        // Looked at first, like any other import.
        Action::Import(p) => {
            ui.import_open();
            ui.import_pick("shellglow");
            match ui.core.open_import(p) {
                Ok(x) => ui.import_opened(x),
                Err(e) => ui.toast_error(&e),
            }
        }
        Action::Export(p) => {
            let strip = shellglow_core::export::Strip { secrets: true, usernames: false };
            if let Err(e) = ui.core.export(p, strip) {
                ui.toast_error(&e);
            }
        }
        // Two files of this computer side by side, in a tab.
        Action::CompareFiles(x, y) => {
            let here = |p: &std::path::Path| {
                crate::doc::FileRef::here(&std::path::absolute(p).unwrap_or_else(|_| p.into()))
            };
            ui.compare_files(here(x), here(y));
        }
        Action::CompareFolders(x, y) => {
            let (x, y) = (x.to_string_lossy(), y.to_string_lossy());
            ui.go("tools");
            let api = ui.api();
            // The place of the folder comparison among the tools of ToolsPage.
            api.set_tool_at(12);
            ui.state.borrow_mut().compare = [None, None];
            api.set_compare_left(0);
            api.set_compare_right(0);
            api.set_compare_a(x.as_ref().into());
            api.set_compare_b(y.as_ref().into());
            ui.tool_run("folders", &x, &y);
        }
        Action::RunMacro(name) => {
            let all = ui.core.store.all::<shellglow_core::model::Macro>().unwrap_or_default();
            if let Some(m) = all.into_iter().find(|m| m.label == *name) {
                ui.local_shell();
                let id = m.id;
                slint::Timer::single_shot(Duration::from_secs(1), move || with_ui(|ui| ui.macro_play(&id)));
            }
        }
        // In a tab here, unless the person has files open in the programs of their system.
        Action::Edit(p) if ui.core.settings.bool("editor.open_files") => {
            let file = crate::doc::FileRef::here(&std::path::absolute(p).unwrap_or_else(|_| p.clone()));
            ui.open_document(file, crate::doc::Open::Edit);
        }
        Action::Edit(p) | Action::View(p) => {
            ui.open_file(p);
        }
        _ => {}
    }
}
fn run_local(ui: &Rc<Ui>, command: &str) {
    let mut p = match ui.core.shells().into_iter().next() {
        Some(p) => p,
        None => return,
    };
    p.label = command.chars().take(40).collect();
    match ui.core.open_program(p, ui.new_size()) {
        Ok(l) => {
            ui.show_session(&l);
            let line = format!("{command}\r");
            slint::Timer::single_shot(Duration::from_millis(900), move || {
                l.send(line.into_bytes());
            });
        }
        Err(e) => ui.toast_error(&e),
    }
}

/// A dialog's first and last stops ask for the keyboard to be moved on, round the dialog: done once the
/// focus they took has settled.
fn wire_keys<C>(c: &C)
where
    C: slint::ComponentHandle + 'static,
    for<'a> Keys<'a>: slint::Global<'a, C>,
{
    let weak = c.as_weak();
    // How many moves in a row came from the one before, rather than a key: with nothing to stop at in a
    // dialog, going round once is enough.
    let (moving, chained) = (Rc::new(std::cell::Cell::new(false)), Rc::new(std::cell::Cell::new(0u8)));
    c.global::<Keys>().on_tab(move |back| {
        chained.set(if moving.get() { chained.get().saturating_add(1) } else { 0 });
        if chained.get() > 2 {
            return;
        }
        let (weak, moving) = (weak.clone(), moving.clone());
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(c) = weak.upgrade() {
                moving.set(true);
                tab(c.window(), back);
                moving.set(false);
            }
        });
    });
}

/// Press Tab (Shift+Tab when `back`).
fn tab(w: &slint::Window, back: bool) {
    use slint::platform::{Key, WindowEvent};
    let key: slint::SharedString = if back { Key::Backtab.into() } else { Key::Tab.into() };
    w.dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
    w.dispatch_event(WindowEvent::KeyReleased { text: key });
}

/// The callbacks of Settings' Highlighting page, which only the main window has.
fn wire_highlight(a: Highlight<'_>) {
    macro_rules! on {
        ($($m:ident => |$ui:ident $(, $x:ident)*| $body:expr;)*) => {$(
            a.$m(move |$($x),*| { with_ui(|$ui| if !$ui.is_locked() { $ui.within(0, || { $body; }) }); });
        )*};
    }
    on! {
        on_turn => |ui, on| ui.highlight_turn(on);
        on_pick_default => |ui, i| ui.highlight_default(i);
        on_pick => |ui, i| ui.highlight_pick(i);
        on_add => |ui| ui.highlight_new();
        on_duplicate => |ui| ui.highlight_duplicate();
        on_rename => |ui| ui.highlight_rename();
        on_remove => |ui| ui.highlight_remove();
        on_restore => |ui| ui.highlight_restore();
        on_import_file => |ui| ui.highlight_import();
        on_export_file => |ui| ui.highlight_export();
        on_rule_pick => |ui, i| ui.highlight_rule_pick(i);
        on_rule_add => |ui| ui.highlight_rule_add();
        on_rule_remove => |ui, i| ui.highlight_rule_remove(i);
        on_rule_move => |ui, i, by| ui.highlight_rule_move(i, by);
        on_rule_turn => |ui, i, on| ui.highlight_rule_turn(i, on);
        on_form_changed => |ui| ui.highlight_form();
        on_sample_changed => |ui| ui.highlight_sample();
        on_sample_back => |ui| ui.highlight_sample_back();
        on_room => |ui, w| ui.highlight_room(w);
        on_import_how => |ui, i, how| ui.highlight_import_how(i, how);
        on_import_done => |ui, yes| ui.highlight_import_done(yes);
    }
}

/// Every callback of the window, each a message to the adapter.
fn wire(a: Api<'_>, win: u32) {
    a.set_app_menu_shown(keys::APP_MENU);
    macro_rules! on {
        ($($m:ident => |$ui:ident $(, $x:ident)*| $body:expr;)*) => {$(
            // While locked, only what it takes to come back in works.
            a.$m(move |$($x),*| { with_ui(|$ui| if !$ui.is_locked() { $ui.within(win, || { $body; }) }); });
        )*};
    }
    macro_rules! always {
        ($($m:ident => |$ui:ident $(, $x:ident)*| $body:expr;)*) => {$(
            a.$m(move |$($x),*| { with_ui(|$ui| $ui.within(win, || { $body; })); });
        )*};
    }
    always! {
        on_unlock => |ui, p| ui.unlock(&p);
        on_lock_use_password => |ui| ui.use_password();
        on_lock_use_recovery => |ui| ui.use_recovery();
        on_lock_skip_clicked => |ui| ui.lock_skip();
        on_lock_account_clicked => |ui| ui.unlock_with_account();
        on_lock_quit_clicked => |ui| ui.lock_quit();
        on_system_look => |ui| ui.dress();
        on_window_do => |ui, what| ui.window_do(&what);
        on_move_window => |ui| ui.move_window();
        on_pane_resized => |ui, id, laid, w, h| ui.pane_measured(&id, laid, w, h);
        on_toast_close => |ui, id| ui.close_toast(id);
        on_ai_kill => |ui| ui.ai_kill();
        // A terminal an AI program holds: pausing the program, taking the terminal over and stopping the program
        // only take something from it, so they are never dropped, not even when the lock comes down on the very
        // press. What gives a program something (letting it go on, sharing) is refused there while locked.
        on_ai_do => |ui, session, what| ui.ai_do(&session, &what);
        // The same from the AI access page: taking a terminal over and ending a raised profile always work;
        // letting a program go on and bringing a tab forward are refused there while locked.
        on_ai_now_do => |ui, what, id| ui.ai_now_do(&what, &id);
        // A menu's line, the same way: the three above from a strip's menu; anything else only when not locked.
        on_menu_pick => |ui, id| if ui.menu_takes_from_ai(&id) || !ui.is_locked() { ui.menu_pick(&id) };
        // Help is only words: it opens on the lock screen too, at the page about it.
        on_help_open => |ui| ui.help_open();
        // macOS's app menu: quitting from it asks as the tray does, locked or not.
        on_app_menu => |ui, what| ui.app_menu(&what);
        // Which terminal has the keyboard is known while locked too, so keys go the right way after.
        on_focus_changed => |ui, id, on| {
            ui.typing_in(&id, on);
            if let Some(c) = ui.content(&id) { c.focus(ui, on); }
            if !ui.is_locked() { ui.paint(&id) }
        };
        // Keys and the pointer for a pane that isn't a terminal: what it is decides what they mean, and
        // nothing reaches it while locked (it says so itself).
        on_content_pointer => |ui, id, kind, button, x, y| {
            use crate::content::{PointerAt, PointerKind};
            let kind = match kind { 0 => PointerKind::Down, 1 => PointerKind::Up, _ => PointerKind::Moved };
            if let Some(c) = ui.content(&id) { c.pointer(ui, &PointerAt { kind, button, x, y }); }
        };
        on_content_wheel => |ui, id, dx, dy, x, y| if let Some(c) = ui.content(&id) { c.wheel(ui, dx, dy, x, y) };
        on_content_action => |ui, id, what| if !ui.is_locked() && let Some(c) = ui.content(&id) { c.act(ui, &what) };
    }
    on! {
        on_go => |ui, p| ui.open_page(&p);
        on_search_hosts => |ui, _t| ui.search_hosts_soon();
        on_sort_hosts => |ui, _i| ui.show_hosts();
        on_set_hide_offline => |ui, on| ui.set_hide_offline(on);
        on_set_hide_grouped => |ui, on| ui.set_hide_grouped(on);
        on_move_host => |ui, h, g| ui.move_host(&h, &g);
        on_open_group => |ui, g| { ui.state.borrow_mut().group = (!g.is_empty()).then(|| g.to_string()); ui.show_hosts() };
        on_toggle_tag => |ui, t| {
            {
                let mut s = ui.state.borrow_mut();
                let t = t.to_string();
                match s.tags.iter().position(|x| *x == t) { Some(i) => { s.tags.remove(i); } None => s.tags.push(t) }
            }
            ui.show_hosts()
        };
        on_connect_host => |ui, id| ui.connect_host(&id);
        on_connect_group => |ui, id| {
            let (hosts, groups) = (ui.core.hosts(), ui.core.groups());
            for h in shellglow_core::hosts::hosts_in(&id, &hosts, &groups).into_iter().take(16) { ui.connect_host(&h.id); }
        };
        on_host_menu => |ui, id| ui.host_menu(&id);
        on_host_files => |ui, id| ui.open_files(&id);
        on_edit_host => |ui, id| ui.edit_host(&id);
        on_edit_group => |ui, id| ui.edit_group(&id);
        on_copy_host => |ui, id| if let Err(e) = ui.core.duplicate_host(&id) { ui.toast_error(&e) };
        on_remove_host => |ui, id| ui.remove_host(&id);
        on_remove_group => |ui, id| {
            match ui.core.remove_group(&id) { Ok(()) => { ui.close_sheet(); ui.state.borrow_mut().group = None; ui.refresh_hosts() } Err(e) => ui.toast_error(&e) }
        };
        on_favorite => |ui, id| ui.favorite(&id);
        on_copy_link => |ui, id| ui.copy_link(&id);
        on_quick_connect => |ui, t| ui.quick_connect(&t);
        on_import_open => |ui| ui.import_open();
        on_import_pick => |ui, id| ui.import_pick(&id);
        on_import_read => |ui, here| ui.import_read(here);
        on_import_choose_columns => |ui| ui.import_choose_columns();
        on_import_column => |ui, at, meaning| ui.import_column(at, meaning);
        on_import_set_heading => |ui, on| ui.import_set_heading(on);
        on_import_columns_done => |ui| ui.import_columns_done();
        on_import_apply => |ui| ui.import_apply();
        on_import_close => |ui| ui.import_close();
        on_import_template => |ui| ui.import_sheet();
        on_export_file => |ui| ui.export_file();
        on_new_host => |ui, p| ui.new_host(p);
        on_new_group => |ui| ui.new_group();
        on_save_form => |ui| ui.save_form();
        on_form_group_picked => |ui, i| ui.form_group_picked(i);
        on_form_find_logins => |ui, words| ui.form_find_logins(&words);
        on_form_use_login => |ui, i| ui.form_use_login(i);
        on_pick_tab => |ui, id| { if let Some(i) = ui.tab_index(&id) { ui.pick_tab(i) } };
        on_close_tab => |ui, id| ui.close_tab(&id);
        on_place_tab => |ui, id, to| ui.place_tab(&id, to);
        on_pane_drag => |ui, id, x, y, kind| ui.pane_drag(&id, x, y, kind);
        on_tab_into => |ui, id| ui.tab_into(&id);
        on_peek_tab => |ui, at| ui.peek_tab(at);
        on_tab_make_room => |ui, id| ui.tab_make_room(&id);
        on_paste_edited => |ui| ui.paste_look();
        on_paste_done => |ui, yes| ui.paste_done(yes);
        on_toggle_dock => |ui| ui.toggle_dock();
        on_set_follow => |ui, on| ui.set_follow(on);
        on_clear_history => |ui| if let Err(e) = ui.core.clear_history() { ui.toast_error(&e) };
        on_detach_tab => |_ui, id, x, y| {
            // Once the tab's own callback has ended: the tab goes away.
            slint::Timer::single_shot(Duration::ZERO, move || with_ui(|ui| ui.detach_tab(&id, Some((x, y)))));
        };
        on_tab_menu => |ui, id| ui.tab_menu(&id);
        on_local_shell => |ui| ui.local_shell();
        on_pick_setting => |ui, k, i| ui.pick_setting(&k, i);
        on_tick_setting => |ui, k, i, on| ui.tick_setting(&k, i, on);
        on_audit_show => |ui, i, on| ui.audit_show(i, on);
        on_step_setting => |ui, k, by| ui.step_setting(&k, by);
        on_reset_setting => |ui, k| ui.reset_setting(&k);
        on_open_settings => |ui, name| ui.open_settings(&name);
        on_new_tab => |ui| ui.new_tab();
        on_split => |ui, c| ui.split(c);
        on_split_grid => |ui| ui.split_grid();
        on_close_pane => |ui, id| ui.close_pane(&id);
        on_pick_pane => |ui, id| ui.pick_pane(&id);
        on_toggle_pane => |ui, id| ui.toggle_pane(&id);
        on_drag_divider => |ui, p, at| ui.drag_divider(&p, at);
        on_nudge_divider => |ui, p, way| ui.nudge_divider(&p, way);
        on_even_panes => |ui| { ui.even_panes(); };
        on_toggle_focus_mode => |ui| ui.toggle_focus_mode();
        on_toggle_broadcast => |ui| ui.toggle_broadcast();
        on_toggle_record => |ui| ui.toggle_record();
        on_toggle_macro => |ui| ui.toggle_macro();
        on_toggle_assist => |ui| ui.toggle_assist();
        on_reconnect => |ui, id| ui.reconnect(&id);
        on_mouse => |ui, id, kind, button, x, y, c, al, s| ui.mouse(&id, kind, button, x, y, c, al, s);
        on_wheel => |ui, id, dy, x, y, c, s| ui.wheel(&id, dy, x, y, c, s);
        on_scroll_to => |ui, id, p| ui.scroll_to(&id, p);
        on_term_action => |ui, w| ui.term_action(&w);
        on_find => |ui, t| ui.find(&t);
        on_find_step => |ui, b| ui.find_step(b);
        on_find_close => |ui| ui.find_close();
        on_take_suggestion => |ui, t| ui.take_suggestion(&t);
        on_file_open => |ui, l, i| ui.file_open(ui.which(l), i);
        on_file_pick => |ui, l, i, c, s| ui.file_pick(ui.which(l), i, c, s);
        on_file_cursor => |ui, l, i, c, s| ui.file_cursor(ui.which(l), i, c, s);
        on_point => |ui, x, y| ui.pointer.set((x, y));
        on_file_up => |ui, l| ui.file_up(ui.which(l));
        on_file_go => |ui, l, p| ui.file_go(ui.which(l), &p);
        on_file_refresh => |ui, l| ui.file_refresh(ui.which(l));
        on_file_copy => |ui, l| ui.file_copy(ui.which(l));
        on_file_remove => |ui, l| ui.file_remove(ui.which(l));
        on_file_edit => |ui, l| ui.file_show(ui.which(l), crate::doc::Open::Edit);
        on_compare_sides => |ui, a, b| ui.compare_sides(&a, &b);
        on_file_filter => |ui, l, t| ui.file_filter(ui.which(l), &t);
        on_file_hidden => |ui, l| ui.file_hidden(ui.which(l));
        on_file_sort => |ui, l, i| ui.file_sort(ui.which(l), i);
        on_file_place => |ui, l, i| ui.file_place(ui.which(l), i);
        on_job => |ui, id, w| ui.job(id, &w);
        on_jobs_all => |ui, w| ui.jobs_all(&w);
        on_transfer_history_show => |ui, open| ui.history_show(open);
        on_transfer_history_find => |ui, t| ui.history_find(&t);
        on_transfer_history_clear => |ui| ui.history_clear();
        on_edit_action => |ui, id, w| ui.edit_action(&id, &w);
        on_edit_resolve => |ui, id, how| ui.edit_resolve(&id, &how);
        on_forward_edit => |ui, id| ui.forward_edit(&id);
        on_forward_save => |ui| ui.forward_save();
        on_forward_toggle => |ui, id| ui.forward_toggle(&id);
        on_forward_copy => |ui, id| ui.forward_copy(&id);
        on_forward_remove => |ui, id| ui.forward_remove(&id);
        on_snippet_search_changed => |ui, _t| ui.refresh_snippets();
        on_script_search_changed => |ui, _t| ui.refresh_scripts();
        on_script_do => |ui, what, id| ui.script_do(&what, &id);
        on_script_form_set => |ui, at, text, on, index| ui.script_form_set(at, &text, on, index);
        on_script_form_pick => |ui, at, option, on| ui.script_form_pick(at, option, on);
        on_script_form_browse => |ui, at| ui.script_form_browse(at);
        on_script_form_answer => |ui, how| ui.script_form_answer(how);
        on_dismiss_editor => |ui, snippet| ui.dismiss_editor(snippet);
        on_snippet_edit => |ui, id| ui.snippet_edit(&id);
        on_snippet_save => |ui| ui.snippet_save();
        on_snippet_run => |ui, id| ui.snippet_run(&id);
        on_snippet_here => |ui, id| ui.snippet_here(&id);
        on_snippet_remove => |ui, id| ui.snippet_remove(&id);
        on_target_toggle => |ui, id| ui.target_toggle(&id);
        on_target_search_changed => |ui, _t| ui.refresh_targets();
        on_targets_toggle_shown => |ui| ui.targets_toggle_shown();
        on_targets_clear => |ui| ui.targets_clear();
        on_run_confirm => |ui| ui.run_confirm();
        on_run_pick => |ui, i| ui.run_pick(i);
        on_run_filter => |ui, on| ui.run_filter(on);
        on_run_stop => |ui| ui.run_stop();
        on_run_stop_host => |ui| ui.run_stop_host();
        on_run_retry => |ui, one| ui.run_retry(one);
        on_run_copy => |ui| ui.run_copy();
        on_run_tick => |ui| ui.run_tick();
        on_macro_play => |ui, id| ui.macro_play(&id);
        on_macro_remove => |ui, id| ui.macro_remove(&id);
        on_macro_edit => |ui, id| ui.macro_edit(&id);
        on_macro_save => |ui| ui.macro_save();
        on_macro_dismiss => |ui| ui.macro_dismiss();
        on_macro_step_add => |ui| ui.macro_step_add();
        on_macro_step_remove => |ui, at| ui.macro_step_remove(at);
        on_macro_step_move => |ui, at, by| ui.macro_step_move(at, by);
        on_key_make => |ui, n, k, p| ui.key_make(&n, k, &p);
        on_key_import => |ui| ui.key_import();
        on_key_copy => |ui, id| ui.key_copy(&id);
        on_key_send => |ui, id, _i| ui.key_send(&id);
        on_key_remove => |ui, id| ui.key_remove(&id);
        on_identity_save => |ui, l, u, p| ui.identity_save(&l, &u, &p);
        on_identity_remove => |ui, id| ui.remove_plain("identity", &id);
        on_known_remove => |ui, id| ui.remove_plain("known", &id);
        on_log_open => |ui, id| ui.log_open(&id);
        on_log_mark => |ui, id| ui.log_mark(&id);
        on_log_find => |ui, t| ui.log_find(&t);
        on_log_remove => |ui, id| ui.log_remove(&id);
        on_tool_run => |ui, t, x, y| ui.tool_run(&t, &x, &y);
        on_tool_stop => |ui| ui.tool_stop();
        on_compare_place => |ui, n, p| ui.compare_place(n, p);
        on_compare_pick => |ui, n, folders| ui.compare_pick(n, folders);
        on_compare_choose => |ui| ui.compare_choose();
        on_tool_folder_pick => |ui| ui.tool_folder_pick();
        on_setting_folder_pick => |ui, key| ui.setting_folder_pick(&key);
        on_form_folder_pick => |ui| ui.form_folder_pick();
        on_server_copy_key => |ui, id| ui.server_copy_key(&id);
        on_server_toggle => |ui, id| ui.server_toggle(&id);
        on_server_enable => |ui, id, on| ui.server_enable(&id, on);
        on_server_share => |ui, on| ui.server_network(on);
        on_server_folder => |ui| ui.server_folder();
        on_reserve => |ui, mac, ip| ui.reserve(&mac, &ip);
        on_unreserve => |ui, mac| ui.unreserve(&mac);
        on_speed_test => |ui, target| ui.speed_test(&target);
        on_passbolt_connect => |ui, address, key, phrase| ui.passbolt_connect(&address, &key, &phrase);
        on_bitwarden_connect => |ui, at, address, id, secret, password| ui.bitwarden_connect(at, &address, &id, &secret, &password);
        on_manager_cancel => |ui| ui.manager_cancel();
        on_manager_take_back => |ui| ui.manager_take_back();
        on_questions_again => |ui| ui.show_question();
        on_setting_action => |ui, k| ui.setting_action(&k);
        on_pass_install_do => |ui, what| ui.pass_install_do(&what);
        on_passbolt_key_pick => |ui| ui.passbolt_key();
        on_open_web => |ui, url| if let Err(e) = crate::outside::open_link(&url) { ui.toast_error(&e) };
        on_update_show => |ui| ui.update_show();
        on_update_check => |ui| ui.update_check();
        on_update_download => |ui, install| ui.update_download(install);
        on_update_skip => |ui| ui.update_skip();
        on_update_later => |ui| ui.update_later();
        on_update_cancel => |ui| { ui.core.cancel_update(); ui.refresh_update(); };
        on_update_install_now => |ui| ui.update_install_now();
        on_update_hold => |ui| ui.update_hold();
        on_update_close => |ui| ui.update_close();
        on_update_folder => |ui| ui.update_folder();
        on_ai_toggle => |ui, on| ui.ai_toggle(on);
        on_ai_connect => |ui, id, on| ui.ai_connect(&id, on);
        on_ai_copy => |ui| ui.ai_copy();
        on_grant_add => |ui, s, m, p| ui.grant_add(s, m, p);
        on_grant_add_capped => |ui, s, m, p, cap| ui.grant_add_capped(s, m, p, cap);
        on_approve_always => |ui, id| ui.approve_always(id);
        on_standing_remove => |ui, id| ui.standing_remove(&id);
        on_web_toggle => |ui, on| ui.web_toggle(on);
        on_web_tunnel => |ui| ui.web_tunnel();
        on_web_copy => |ui| ui.web_copy();
        on_server_firewall_tidy => |ui| ui.firewall_tidy();
        on_grant_remove => |ui, id| ui.grant_remove(&id);
        on_approve => |ui, id, yes| ui.approve(id, yes);
        on_workspace_open => |ui, id| ui.workspace_open(&id);
        on_workspace_remove => |ui, id| {
            match ui.core.store.remove::<shellglow_core::workspace::Workspace>(&[id.to_string()], "Removed a workspace") {
                Ok(change) => ui.toast_undo(&ui.say("removed", "", ""), change),
                Err(e) => ui.toast_error(&e),
            }
            ui.refresh_workspaces()
        };
        on_restore_last => |ui| { if ui.api().get_can_restore() { ui.workspace_open("previous"); } };
        on_pick_setting_group => |ui, i| { ui.api().set_setting_group(i); ui.refresh_settings_anew() };
        on_set_setting => |ui, k, v| ui.set_setting(&k, &v);
        on_palette_search => |ui, t| ui.palette_search(&t);
        on_palette_run => |ui, i| ui.palette_run(i);
        on_answer => |ui, id, how| ui.answer(id, how);
        on_ask_field => |ui, i, t| ui.ask_field(i.max(0) as usize, &t);
        on_ask_use_login => |ui, id, i| ui.ask_use_login(id, i);
        on_toast_action => |ui, id| ui.toast_action(id);
        on_prompt_done => |ui, yes| ui.prompt_done(yes);
        on_prompt_copy => |ui| ui.prompt_copy();
        on_prompt_chose_other => |ui| ui.prompt_other();
        on_share_pick => |ui, i| ui.share_pick(i);
        on_share_done => |ui, yes| ui.share_done(yes);
        on_ai_pick_profile => |ui, id| ui.ai_pick_profile(&id);
        on_ai_pick_handling => |ui, id| ui.ai_pick_handling(&id);
        on_ai_full_done => |ui, yes| ui.ai_full_done(yes);
        on_raise_ask => |ui| ui.raise_ask(None);
        on_raise_pick => |ui, what, i| ui.raise_pick(&what, i);
        on_raise_done => |ui, yes| ui.raise_done(yes);
        on_approve_at => |ui, id, place, remember| ui.approve_at(id, &place, remember);
        on_shortcut_search => |ui, _t| ui.show_shortcuts();
        on_shortcut_record => |ui, id| ui.shortcut_record(&id);
        on_shortcut_save => |ui, replace| ui.shortcut_save(replace);
        on_shortcut_cancel => |ui| ui.shortcut_cancel();
        on_shortcut_reset => |ui, id| ui.shortcut_reset(&id);
        on_shortcut_unbind => |ui, id| ui.shortcut_unbind(&id);
        on_shortcut_reset_all => |ui| ui.shortcut_reset_all();
    }
    a.on_shortcut_hear(move |text, c, al, s, m| {
        let mut used = false;
        with_ui(|ui| used = !ui.is_locked() && ui.within(win, || ui.shortcut_hear(&text, c, al, s, m)));
        used
    });
    a.on_s3_plain(|t| shellglow_core::transfer::s3::is_plain(&t));
    a.on_webdav_plain(|t| shellglow_core::transfer::webdav::is_plain(&t));
    a.on_azure_plain(|t| shellglow_core::transfer::azure::is_plain(&t));
    a.on_mask_of(|t| shellglow_core::tools::subnet::mask_of(&t).unwrap_or_default().into());
    a.on_key(move |id, text, c, al, s, me| {
        let mods = keys::terminal_mods(keys::MAC, c, me);
        let mut used = false;
        with_ui(|ui| {
            used = ui.is_locked() || ui.within(win, || ui.key(&id, &text, mods.ctrl, al, s, mods.command));
        });
        used
    });
    a.on_content_key(move |id, text, down, repeat, ctrl, alt, shift, meta| {
        let mut used = false;
        with_ui(|ui| {
            let key = crate::content::KeyPress { text: &text, down, repeat, ctrl, alt, shift, meta };
            used = ui.within(win, || ui.content(&id).is_some_and(|c| c.key(ui, &key)));
        });
        used
    });
    a.on_shortcut(move |text, c, al, s, m| {
        let mut used = false;
        with_ui(|ui| used = ui.within(win, || ui.shortcut(&text, c, al, s, m)));
        used
    });
}
