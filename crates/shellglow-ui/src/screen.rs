// SPDX-License-Identifier: GPL-3.0-only
//! A remote screen in its own window.

use crate::ScreenWindow;
use crate::ui::Ui;
use shellglow_core::vnc::{VncEvent, VncSession};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Receiver;

/// The shortest time between two pictures: about sixty a second.
const FRAME: Duration = Duration::from_millis(16);

/// A remote screen's window. Pictures are made on the window's own thread, and only when it can be seen.
pub struct Screen {
    pub window: ScreenWindow,
    session: Arc<VncSession>,
    /// The screen changed while it couldn't be seen: it is drawn once it can.
    missed: Cell<bool>,
}

impl Screen {
    /// Draw the screen as it is now, unless no one can see it; then it is drawn when it can be again.
    pub fn paint(&self, locked: bool) {
        if locked || self.window.window().is_minimized() {
            self.missed.set(true);
        } else {
            self.missed.set(false);
            self.window.set_picture(picture(&self.session));
        }
    }
    /// After the app was locked or unlocked, or the window came back: draw what was missed.
    pub fn settle(&self, locked: bool) {
        if self.missed.get() {
            self.paint(locked);
        }
    }
}

/// Draw one screen by its number, from wherever the news came.
fn paint(number: u32) {
    crate::ui::with_ui(|ui| {
        let locked = ui.is_locked();
        if let Some(s) = ui.screens.borrow().get(&number) {
            s.paint(locked);
        }
    });
}

/// The remote screen as it is now.
fn picture(session: &VncSession) -> Image {
    let buffer = session.with_frame(|f| {
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&f.rgba, u32::from(f.width), u32::from(f.height))
    });
    Image::from_rgba8(buffer)
}

/// Nothing reaches a remote screen while the app is locked.
fn locked() -> bool {
    let mut locked = false;
    crate::ui::with_ui(|ui| {
        ui.core.secrets.touch();
        locked = ui.is_locked();
    });
    locked
}

/// X11 key codes for the keys a keyboard sends as control characters.
fn keysym(text: &str) -> Option<u32> {
    use slint::platform::Key as K;
    let c = text.chars().next()?;
    let table = [
        (K::Return, 0xff0d),
        (K::Tab, 0xff09),
        (K::Backspace, 0xff08),
        (K::Escape, 0xff1b),
        (K::Delete, 0xffff),
        (K::Insert, 0xff63),
        (K::Home, 0xff50),
        (K::End, 0xff57),
        (K::PageUp, 0xff55),
        (K::PageDown, 0xff56),
        (K::LeftArrow, 0xff51),
        (K::UpArrow, 0xff52),
        (K::RightArrow, 0xff53),
        (K::DownArrow, 0xff54),
        (K::Shift, 0xffe1),
        (K::Control, 0xffe3),
        (K::Alt, 0xffe9),
        (K::ShiftR, 0xffe2),
        (K::ControlR, 0xffe4),
        (K::AltGr, 0xfe03),
        (K::Meta, 0xffeb),
        (K::MetaR, 0xffec),
    ];
    if let Some((_, s)) = table.iter().find(|(k, _)| char::from(*k) == c) {
        return Some(*s);
    }
    let n = c as u32;
    match n {
        0x20..=0xff => Some(n),
        0xf704..=0xf70f => Some(0xffbe + n - 0xf704),
        0x100.. => Some(0x0100_0000 + n),
        _ => None,
    }
}

/// The most text a remote screen may put on the clipboard at once.
const MOST_COPIED: usize = 1 << 20;

pub fn show(ui: &Rc<Ui>, title: &str, session: VncSession, mut events: Receiver<VncEvent>) {
    let Ok(w) = ScreenWindow::new() else { return };
    let session = Arc::new(session);
    let number = {
        let mut st = ui.state.borrow_mut();
        st.next += 1;
        st.next.unsigned_abs()
    };
    w.set_locked(ui.is_locked());
    w.set_name(title.into());
    let buttons = Rc::new(Cell::new(0u8));
    {
        let s = session.clone();
        w.on_key(move |text, down| {
            if let Some(k) = keysym(&text).filter(|_| !locked()) {
                let _ = s.send_key(k, down);
            }
        });
    }
    {
        let s = session.clone();
        let b = buttons.clone();
        w.on_pointer(move |x, y, button, kind| {
            if locked() {
                return;
            }
            crate::ui::with_ui(|ui| {
                if let Some(s) = ui.screens.borrow().get(&number) {
                    s.settle(false);
                }
            });
            let bit = match button {
                0 => 1u8,
                1 => 2,
                2 => 4,
                _ => 0,
            };
            match kind {
                0 => b.set(b.get() | bit),
                1 => b.set(b.get() & !bit),
                _ => {}
            }
            let at = |v: f32| v.clamp(0.0, 65_535.0) as u16;
            let _ = s.send_pointer(at(x), at(y), b.get());
        });
    }
    {
        let s = session.clone();
        w.on_wheel(move |x, y, up| {
            if locked() {
                return;
            }
            let at = |v: f32| v.clamp(0.0, 65_535.0) as u16;
            let _ = s.send_pointer(at(x), at(y), if up { 8 } else { 16 });
            let _ = s.send_pointer(at(x), at(y), 0);
        });
    }
    {
        let s = session.clone();
        let me = w.as_weak();
        w.window().on_close_requested(move || {
            // Locked: the remote screen isn't ended unasked; it goes down instead.
            let mut locked = false;
            crate::ui::with_ui(|ui| locked = ui.is_locked());
            if locked {
                if let Some(w) = me.upgrade() {
                    w.window().set_minimized(true);
                }
                return slint::CloseRequestResponse::KeepWindowShown;
            }
            s.close();
            gone(number);
            slint::CloseRequestResponse::HideWindow
        });
    }
    w.on_show_main(|| crate::ui::with_ui(|ui| ui.show_main()));
    let weak = w.as_weak();
    let name = title.to_string();
    ui.core.runtime.spawn(async move {
        let mut last = Instant::now().checked_sub(FRAME).unwrap_or_else(Instant::now);
        while let Some(first) = events.recv().await {
            // Take what else is ready, so a busy screen is drawn once.
            let (mut draw, mut closed) = (false, false);
            let mut next = Some(first);
            while let Some(e) = next {
                match e {
                    VncEvent::Damage(_) | VncEvent::Resized { .. } => draw = true,
                    VncEvent::Closed(_) => closed = true,
                    VncEvent::Clipboard(t) => copy(t, &name),
                    _ => {}
                }
                next = events.try_recv().ok();
            }
            if draw {
                // At most about sixty pictures a second, made on the window's thread only when it can be seen.
                let wait = FRAME.saturating_sub(last.elapsed());
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
                last = Instant::now();
                let _ = slint::invoke_from_event_loop(move || paint(number));
            }
            if closed {
                let _ = weak.upgrade_in_event_loop(move |w| {
                    let _ = w.hide();
                    gone(number);
                });
                return;
            }
        }
    });
    if w.show().is_ok() {
        let screen = Screen { window: w, session, missed: Cell::new(true) };
        screen.paint(ui.is_locked());
        ui.screens.borrow_mut().insert(number, screen);
        // In the app's own look and size of text from the start.
        ui.dress();
    }
}

/// A remote screen copies to this computer's clipboard only as far as remote programs may (the same setting as
/// for terminals), never while locked, never more than a page of text at once, and always says so.
fn copy(text: String, name: &str) {
    if text.len() > MOST_COPIED {
        return;
    }
    let name = name.to_string();
    let _ = slint::invoke_from_event_loop(move || {
        crate::ui::with_ui(|ui| {
            if ui.core.settings.text("terminal.osc52_clipboard") == "off" || ui.is_locked() {
                return;
            }
            crate::outside::set_clipboard(&text);
            ui.toast(&ui.say("osc-copied", &name, ""), 0);
        });
    });
}

/// Let a window go, once its own callback has ended.
fn gone(number: u32) {
    slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
        crate::ui::with_ui(|ui| drop(ui.screens.borrow_mut().remove(&number)));
    });
}
