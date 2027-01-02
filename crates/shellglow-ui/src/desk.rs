// SPDX-License-Identifier: GPL-3.0-only
//! A remote desktop (RDP or VNC) as a pane's content (ADR 0038): its picture, its pointer, its keys, its
//! clipboard and its toolbar. The connection is the engine's `Desktop`; this is only how the window shows it.

use crate::content::{ClipboardUse, Content, ContentAction, Ending, KeyPress, PointerAt, PointerKind};
use crate::ui::{Ui, with_ui};
use crate::{DeskData, PaneRow, PlainRow};
use shellglow_core::desktop::keys::{Key, Mods, Pressed};
use shellglow_core::desktop::{Clipboard, Combo, Desktop, Exposure, Frame, Pointer, Rect, Scaling};
use shellglow_core::engine::host_keys;
use shellglow_core::live::{Notice, State};
use shellglow_core::model::{Host, Id};
use shellglow_core::workspace::SavedPane;
use slint::{Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The kind remote desktops are registered as.
pub const KIND: &str = "desktop";
/// The shortest time between two pictures: about sixty a second.
const FRAME: Duration = Duration::from_millis(16);
/// How far the wheel turns for one notch, in the window's units.
const NOTCH: f32 = 40.0;
/// The zooms the menu offers, in percent.
const ZOOMS: [u16; 5] = [50, 75, 125, 150, 200];
/// The fixed sizes the menu offers for the remote screen.
const SIZES: [&str; 5] = ["1280x720", "1600x900", "1920x1080", "2560x1440", "3840x2160"];

/// Whether the person has agreed to a session nobody protects.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Agreed {
    /// Not asked yet, or it is protected and nobody needs to be.
    No,
    Asking,
    Yes,
}

/// The picture as the window has it: two copies taking turns, so the one being shown is never written to
/// and only what changed is copied.
#[derive(Default)]
struct Picture {
    /// The copy the window shows now.
    front: Option<SharedPixelBuffer<Rgb8Pixel>>,
    /// The copy it showed before: the next picture is made in it.
    back: Option<SharedPixelBuffer<Rgb8Pixel>>,
    /// What changed in the front copy since the back one was written.
    owed: Vec<Rect>,
    image: Image,
}

pub struct Desk {
    d: Arc<Desktop>,
    me: Weak<Desk>,
    picture: RefCell<Picture>,
    /// The remote pointer: 0 this computer's own, 1 none, 2 the picture, with its hot spot.
    pointer: RefCell<(i32, Image, i32, i32)>,
    /// The mouse buttons held on the remote computer.
    buttons: Cell<u8>,
    wheel: Cell<(f32, f32)>,
    scaling: Cell<Scaling>,
    focused: Cell<bool>,
    agreed: Cell<Agreed>,
    exposure_connection: Cell<u64>,
    last_paint: Cell<Instant>,
    queued: Cell<bool>,
    /// The clipboard text last offered to the remote computer, as a number that stands for it.
    offered: Cell<u64>,
}

/// Copies one part of the remote picture into the window's copy of it, three bytes for each four.
pub fn copy_rect(frame: &Frame, to: &mut [u8], r: Rect) {
    let width = usize::from(frame.width);
    let (x, w) = (usize::from(r.x), usize::from(r.width));
    for y in usize::from(r.y)..usize::from(r.y) + usize::from(r.height) {
        let at = y * width + x;
        let (Some(from), Some(to)) = (frame.rgba.get(at * 4..(at + w) * 4), to.get_mut(at * 3..(at + w) * 3))
        else {
            return;
        };
        for (d, s) in to.as_chunks_mut::<3>().0.iter_mut().zip(from.as_chunks::<4>().0) {
            let [r, g, b, _] = *s;
            *d = [r, g, b];
        }
    }
}

/// A number that stands for a text, to know it again without keeping it.
fn mark(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// "1:02:03", or "2:03" within the first hour.
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// A key as the keyboard marks it. On a Mac the toolkit calls Command Ctrl and Control Meta (`keys::terminal_mods`),
/// so there they change places: the remote computer gets Control as its Ctrl and Command as its Windows key.
pub fn as_marked(what: Pressed, mac: bool) -> Pressed {
    if !mac {
        return what;
    }
    match what {
        Pressed::Key(Key::Control) => Pressed::Key(Key::Meta),
        Pressed::Key(Key::ControlRight) => Pressed::Key(Key::MetaRight),
        Pressed::Key(Key::Meta) => Pressed::Key(Key::Control),
        Pressed::Key(Key::MetaRight) => Pressed::Key(Key::ControlRight),
        other => other,
    }
}

/// What the window reports for a key, as the remote desktop understands keys.
pub fn pressed(text: &str) -> Option<Pressed> {
    use slint::platform::Key as K;
    let c = text.chars().next()?;
    let named = [
        (K::Return, Key::Enter),
        (K::Tab, Key::Tab),
        (K::Backtab, Key::Tab),
        (K::Backspace, Key::Backspace),
        (K::Escape, Key::Escape),
        (K::Delete, Key::Delete),
        (K::Insert, Key::Insert),
        (K::Home, Key::Home),
        (K::End, Key::End),
        (K::PageUp, Key::PageUp),
        (K::PageDown, Key::PageDown),
        (K::LeftArrow, Key::Left),
        (K::UpArrow, Key::Up),
        (K::RightArrow, Key::Right),
        (K::DownArrow, Key::Down),
        (K::Shift, Key::Shift),
        (K::ShiftR, Key::ShiftRight),
        (K::Control, Key::Control),
        (K::ControlR, Key::ControlRight),
        (K::Alt, Key::Alt),
        (K::AltGr, Key::AltGr),
        (K::Meta, Key::Meta),
        (K::MetaR, Key::MetaRight),
        (K::CapsLock, Key::CapsLock),
        (K::ScrollLock, Key::ScrollLock),
        (K::Pause, Key::Pause),
        (K::SysReq, Key::PrintScreen),
        (K::Menu, Key::Menu),
    ];
    if let Some((_, k)) = named.iter().find(|(k, _)| char::from(*k) == c) {
        return Some(Pressed::Key(*k));
    }
    let n = u32::from(c);
    let (first, last) = (u32::from(char::from(K::F1)), u32::from(char::from(K::F24)));
    if (first..=last).contains(&n) {
        return u8::try_from(n - first + 1).ok().map(|f| Pressed::Key(Key::F(f)));
    }
    // Slint's other keys without text live in a private range: there is nothing to send for them.
    ((0x20..0xf700).contains(&n) || n >= 0xf900 || (1..=26).contains(&n)).then_some(Pressed::Char(c))
}

/// Where on a screen of this size a part (0 to 1) of it is.
fn place(part: f32, size: u16) -> u16 {
    (part.clamp(0.0, 1.0) * f32::from(size)).min(f32::from(size.max(1)) - 1.0) as u16
}

impl Desk {
    pub fn new(d: Arc<Desktop>) -> Rc<Self> {
        let scaling = d.plan().scaling;
        let long_ago = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now);
        Rc::new_cyclic(|me| Self {
            d,
            me: me.clone(),
            picture: RefCell::default(),
            pointer: RefCell::new((0, Image::default(), 0, 0)),
            buttons: Cell::new(0),
            wheel: Cell::new((0.0, 0.0)),
            scaling: Cell::new(scaling),
            focused: Cell::new(false),
            agreed: Cell::new(Agreed::No),
            exposure_connection: Cell::new(0),
            last_paint: Cell::new(long_ago),
            queued: Cell::new(false),
            offered: Cell::new(0),
        })
    }
    /// Whether the session is protected, or the person agreed to one that isn't: only then is anything of it
    /// shown or sent.
    fn open(&self) -> bool {
        match self.d.security() {
            Some(s) => {
                s.exposure.is_private()
                    || (self.exposure_connection.get() == self.d.connection_number()
                        && self.agreed.get() == Agreed::Yes)
            }
            None => false,
        }
    }

    /// Before an unprotected session shows anything or takes a key, the person decides. No ends it.
    fn ask_about_exposure(&self, ui: &Rc<Ui>) {
        let Some(security) = self.d.security() else { return };
        let connection = self.d.connection_number();
        if self.exposure_connection.replace(connection) != connection {
            self.agreed.set(Agreed::No);
        }
        if ui.is_locked() || security.exposure.is_private() || self.agreed.get() != Agreed::No {
            return;
        }
        self.agreed.set(Agreed::Asking);
        let note = match security.exposure {
            Exposure::PlainWithPassword => ui.say("vnc-plain-password", "", ""),
            _ => ui.say("vnc-plain", "", ""),
        };
        let (id, me) = (self.d.id.clone(), self.me.clone());
        ui.prompt(
            &ui.say("vnc-plain-title", &self.d.title(), ""),
            &note,
            None,
            &ui.say("continue", "", ""),
            true,
            Box::new(move |ui, yes, _| match me.upgrade() {
                Some(me)
                    if me.d.connection_number() != connection
                        || me.d.state() != State::Ready
                        || ui.is_locked() => {}
                Some(me) if yes => {
                    me.agreed.set(Agreed::Yes);
                    ui.paint(&id);
                }
                _ => ui.close_pane_now(&id),
            }),
        );
    }

    /// Paint soon: at once when quiet, at most once a frame while the remote screen keeps changing.
    fn paint_soon(&self, ui: &Rc<Ui>) {
        if self.queued.get() {
            return;
        }
        let since = self.last_paint.get().elapsed();
        if since >= FRAME {
            return ui.paint(&self.d.id);
        }
        self.queued.set(true);
        let id = self.d.id.clone();
        slint::Timer::single_shot(FRAME - since, move || with_ui(|ui| ui.paint(&id)));
    }

    /// Text the remote computer copied goes to this computer's clipboard, said out loud, never while locked.
    fn take_copied(&self, ui: &Ui) {
        let Some(text) = self.d.take_copied() else { return };
        if ui.is_locked() || !self.open() {
            return;
        }
        // What came from there is not offered back to it.
        self.offered.set(mark(&text));
        crate::outside::set_clipboard(&text);
        ui.toast(&ui.say("osc-copied", &self.d.title(), ""), 0);
    }

    /// Offer this computer's clipboard text to the remote one, when that is shared and the text is new.
    fn offer_clipboard(&self, ui: &Ui, even_if_same: bool) {
        if !self.d.clipboard().sends() || self.d.is_view_only() || !self.open() || ui.is_locked() {
            return;
        }
        let Some(text) = crate::outside::clipboard().map(Zeroizing::new) else { return };
        let now = mark(&text);
        if text.is_empty() || (now == self.offered.get() && !even_if_same) {
            return;
        }
        match self.d.copy_to_remote(text) {
            Ok(()) => self.offered.set(now),
            Err(e) => ui.toast_error(&e),
        }
    }

    /// How the session is protected: 0 not at all, 1 encrypted, 2 through a tunnel, and the words for it.
    fn security_words(&self, ui: &Ui) -> (i32, String) {
        let Some(s) = self.d.security() else { return (1, String::new()) };
        match s.exposure {
            Exposure::Encrypted => {
                let how = match s.nla {
                    Some(true) => format!("{} · NLA", s.protection),
                    _ => s.protection,
                };
                (1, ui.say("desk-encrypted", &how, ""))
            }
            Exposure::Tunnelled => (2, ui.say("desk-tunnelled", "", "")),
            Exposure::Plain | Exposure::PlainWithPassword => (0, ui.say("desk-plain", "", "")),
        }
    }

    /// Everything there is to say about the connection, for the person to read.
    fn info(&self, ui: &Ui) -> String {
        let mut lines = vec![ui.say("desk-info-kind", self.d.kind.label(), "")];
        let Some(s) = self.d.security() else {
            lines.push(ui.say("desk-info-not-connected", "", ""));
            return lines.join("\n");
        };
        lines.push(self.security_words(ui).1);
        match s.nla {
            Some(true) => lines.push(ui.say("desk-info-nla-yes", "", "")),
            Some(false) => lines.push(ui.say("desk-info-nla-no", "", "")),
            None => {}
        }
        if let Some(f) = &s.fingerprint {
            lines.push(ui.say("desk-info-cert", f, ""));
            lines.push(ui.say(
                if s.pinned { "desk-info-cert-pinned" } else { "desk-info-cert-trusted" },
                "",
                "",
            ));
        }
        let (w, h) = self.d.screen().size();
        lines.push(ui.say("desk-info-size", &format!("{w} × {h}"), ""));
        let name = self.d.remote_name();
        if !name.is_empty() {
            lines.push(ui.say("desk-info-name", &name, ""));
        }
        if let Some(t) = self.d.connected_for() {
            lines.push(ui.say("desk-info-since", &clock(t), ""));
        }
        lines.push(ui.say(&format!("desk-clip-{}", self.d.clipboard().id().replace('_', "-")), "", ""));
        lines.join("\n")
    }

    /// The host's own choice of something, kept with it so its next session starts that way. Not for a host
    /// that isn't saved, nor one the organisation manages.
    fn keep_choice(&self, ui: &Ui, key: &str, value: &str) -> bool {
        if shellglow_core::managed::is_managed(&self.d.host) {
            return false;
        }
        if ui.core.settings.get(key).locked {
            return false;
        }
        let Ok(Some(mut h)) = ui.core.store.get::<Host>(&self.d.host) else { return false };
        if h.extra.get(key).is_some_and(|v| v == value) {
            return true;
        }
        h.extra.insert(key.into(), value.into());
        ui.core.edit_host_undoable(h).is_ok()
    }

    /// A menu of this desktop's own: what each line does, its words, and whether it is the one in use.
    fn menu(&self, ui: &Ui, rows: Vec<(String, String, bool)>) {
        let rows = rows
            .into_iter()
            .map(|(id, title, on)| PlainRow {
                id: id.into(),
                title: title.into(),
                icon: if on { "check" } else { "" }.into(),
                ..PlainRow::default()
            })
            .collect();
        ui.menu_rows(&format!("content:{}", self.d.id), rows);
    }

    fn set_scaling(&self, ui: &Ui, s: Scaling) {
        if ui.core.settings.get(host_keys::SCALING).locked {
            return;
        }
        self.scaling.set(s);
        self.keep_choice(ui, host_keys::SCALING, &s.id());
        ui.touch_pane(&self.d.id);
    }
}

impl Content for Desk {
    fn id(&self) -> &str {
        &self.d.id
    }
    fn kind(&self) -> &'static str {
        KIND
    }
    fn title(&self, _ui: &Ui) -> String {
        self.d.title()
    }
    fn icon(&self) -> &'static str {
        "screen"
    }
    fn host(&self) -> Option<Id> {
        Some(self.d.host.clone())
    }
    fn state(&self) -> State {
        self.d.state()
    }
    fn can_retry(&self) -> bool {
        matches!(self.d.state(), State::Ended(_))
    }
    fn retry(&self, ui: &Rc<Ui>) {
        if let Err(e) = ui.core.reconnect_desktop(&self.d.id) {
            ui.toast_error(&e);
        }
    }

    fn fill(&self, ui: &Ui, row: &mut PaneRow) {
        let (secure, security) = self.security_words(ui);
        let (kind, cursor, hot_x, hot_y) = self.pointer.borrow().clone();
        let (w, h) = self.d.screen().size();
        let (scaling, zoom) = match self.scaling.get() {
            Scaling::Fit => (0, 100),
            Scaling::Original => (1, 100),
            Scaling::Stretch => (2, 100),
            Scaling::Zoom(z) => (3, i32::from(z)),
        };
        let ready = self.d.state() == State::Ready;
        let number = |c: Clipboard| i32::from(c.sends()) + 2 * i32::from(c.receives());
        row.desk = DeskData {
            picture: self.picture.borrow().image.clone(),
            pointer: if self.d.is_view_only() { 0 } else { kind },
            cursor,
            hot_x,
            hot_y,
            scaling,
            zoom,
            view_only: self.d.is_view_only(),
            captured: self.focused.get() && ready && !self.d.is_view_only() && self.open(),
            secure,
            security: security.into(),
            clipboard: number(self.d.clipboard()),
            clipboard_most: number(self.d.plan().clipboard_most),
            since: self.d.connected_for().map(clock).unwrap_or_default().into(),
            size: format!("{w} × {h}").into(),
        };
    }

    fn resized(&self, _ui: &Ui, width: f32, height: f32, scale: f32) {
        let dots = |v: f32| (v * scale).round().clamp(0.0, 65_535.0) as u16;
        self.d.resize(dots(width), dots(height), (scale * 100.0).round().clamp(100.0, 500.0) as u32);
    }
    fn fills_screen(&self) -> bool {
        true
    }

    fn paint(&self, _ui: &Ui) {
        self.queued.set(false);
        self.last_paint.set(Instant::now());
        if !self.open() {
            return;
        }
        let changes = self.d.take_changes();
        if let Some(p) = changes.pointer {
            *self.pointer.borrow_mut() = match p {
                Pointer::Shape(c)
                    if c.width > 0
                        && c.height > 0
                        && c.rgba.len() == usize::from(c.width) * usize::from(c.height) * 4 =>
                {
                    let b = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                        &c.rgba,
                        u32::from(c.width),
                        u32::from(c.height),
                    );
                    (2, Image::from_rgba8(b), i32::from(c.hot_x), i32::from(c.hot_y))
                }
                Pointer::Hidden => (1, Image::default(), 0, 0),
                Pointer::Default | Pointer::Shape(_) => (0, Image::default(), 0, 0),
            };
        }
        let frame = self.d.screen().lock();
        let (w, h) = (u32::from(frame.width), u32::from(frame.height));
        if w == 0 || h == 0 {
            return;
        }
        let mut pic = self.picture.borrow_mut();
        let fits = |b: &SharedPixelBuffer<Rgb8Pixel>| b.width() == w && b.height() == h;
        let anew = changes.resized || !pic.front.as_ref().is_some_and(fits);
        if !anew && changes.damage.is_empty() {
            return;
        }
        // The copy shown before this one takes what changed since it was written and what changed now. With
        // none of the right size, a whole new copy is made.
        let (mut target, parts) = match pic.back.take().filter(|b| !anew && fits(b)) {
            Some(b) => (b, pic.owed.iter().chain(&changes.damage).copied().collect::<Vec<_>>()),
            None => (
                SharedPixelBuffer::new(w, h),
                vec![Rect { x: 0, y: 0, width: frame.width, height: frame.height }],
            ),
        };
        let bytes = target.make_mut_bytes();
        for r in parts {
            if let Some(r) = r.within(frame.width, frame.height) {
                copy_rect(&frame, bytes, r);
            }
        }
        drop(frame);
        pic.owed = if anew { Vec::new() } else { changes.damage };
        pic.back = if anew { None } else { pic.front.take() };
        pic.image = Image::from_rgb8(target.clone());
        pic.front = Some(target);
    }

    fn notice(&self, ui: &Rc<Ui>, notice: Notice) {
        let id = &self.d.id;
        match notice {
            Notice::Output => {
                // What can't be seen isn't drawn: the changes wait in the engine, and no more is said of them
                // until they are taken.
                if ui.pane_shows(id) {
                    self.paint_soon(ui);
                }
            }
            Notice::State(s) => {
                if s == State::Ready && self.d.state() == State::Ready {
                    self.scaling.set(self.d.plan().scaling);
                    self.ask_about_exposure(ui);
                } else {
                    self.buttons.set(0);
                }
                ui.refresh_tabs();
                ui.touch_pane(id);
                ui.within(0, || ui.refresh_live());
                ui.show_question();
            }
            Notice::Clipboard => self.take_copied(ui),
            _ => {}
        }
    }

    fn focus(&self, ui: &Ui, has: bool) {
        self.focused.set(has);
        if has {
            self.offer_clipboard(ui, false);
        } else {
            // Nothing stays held down on the remote computer when the keyboard leaves it.
            self.d.release_keys();
            if self.buttons.replace(0) != 0 {
                let (w, h) = self.d.screen().size();
                self.d.pointer(w / 2, h / 2, 0);
            }
        }
    }
    fn captures_keys(&self) -> bool {
        self.focused.get() && !self.d.is_view_only() && self.d.state() == State::Ready
    }
    fn shortcut(&self, ui: &Rc<Ui>, action: &str) -> bool {
        match action {
            "desktop.release_input" => ui.release_content_keys(),
            "desktop.fullscreen" => ui.toggle_fullscreen(),
            "desktop.ctrl_alt_del" => self.d.combo(Combo::CtrlAltDel),
            _ => return false,
        }
        true
    }
    fn key(&self, ui: &Rc<Ui>, key: &KeyPress<'_>) -> bool {
        ui.typed_at.set(Some(Instant::now()));
        ui.core.secrets.touch();
        if ui.is_locked() || !self.open() {
            return true;
        }
        if key.text.chars().nth(1).is_some() {
            // Several characters at once: text put together elsewhere (an input method), typed as it is.
            if key.down {
                for c in key.text.chars() {
                    self.d.key(Pressed::Char(c), true, Mods::default());
                    self.d.key(Pressed::Char(c), false, Mods::default());
                }
            }
            return true;
        }
        let Some(what) = pressed(key.text) else { return false };
        let (ctrl, meta) = if crate::keys::MAC { (key.meta, key.ctrl) } else { (key.ctrl, key.meta) };
        let mods = Mods { ctrl, alt: key.alt, shift: key.shift, meta };
        self.d.key(as_marked(what, crate::keys::MAC), key.down, mods);
        true
    }
    fn pointer(&self, ui: &Rc<Ui>, at: &PointerAt) {
        ui.core.secrets.touch();
        if ui.is_locked() || !self.open() {
            return;
        }
        let bit = match at.button {
            0 => 1u8,
            1 => 2,
            2 => 4,
            _ => 0,
        };
        match at.kind {
            PointerKind::Down => self.buttons.set(self.buttons.get() | bit),
            PointerKind::Up => self.buttons.set(self.buttons.get() & !bit),
            PointerKind::Moved => {}
        }
        let (w, h) = self.d.screen().size();
        self.d.pointer(place(at.x, w), place(at.y, h), self.buttons.get());
    }
    fn wheel(&self, ui: &Rc<Ui>, dx: f32, dy: f32, x: f32, y: f32) {
        if ui.is_locked() || !self.open() {
            return;
        }
        // A wheel turns in notches; a touchpad in many small steps, gathered into notches here.
        let (mut ax, mut ay) = self.wheel.get();
        ax += dx;
        ay += dy;
        let (nx, ny) = ((ax / NOTCH).trunc(), (ay / NOTCH).trunc());
        self.wheel.set((ax - nx * NOTCH, ay - ny * NOTCH));
        if nx == 0.0 && ny == 0.0 {
            return;
        }
        let (w, h) = self.d.screen().size();
        let notches = |v: f32| v.clamp(-20.0, 20.0) as i16;
        self.d.wheel(place(x, w), place(y, h), notches(ny), notches(-nx));
    }

    fn clipboard(&self) -> ClipboardUse {
        ClipboardUse { copy: false, paste: self.d.clipboard().sends() && !self.d.is_view_only() }
    }
    fn paste(&self, ui: &Rc<Ui>, _text: String) {
        self.offer_clipboard(ui, true);
    }

    fn ends(&self, ui: &Ui) -> Option<Ending> {
        let asks = self.d.state() == State::Ready && ui.core.settings.bool("desktop.confirm_close");
        asks.then(|| Ending {
            title: ui.say("desk-close-title", &self.d.title(), ""),
            text: ui.say("desk-close-text", "", ""),
            which: self.d.connection_number(),
            connected: true,
        })
    }
    fn close(&self, ui: &Ui) {
        ui.core.close_desktop(&self.d.id);
        // The pictures the window held go with it.
        *self.picture.borrow_mut() = Picture::default();
        *self.pointer.borrow_mut() = (0, Image::default(), 0, 0);
    }
    fn locked(&self, ui: &Ui, locked: bool) {
        if locked {
            if self.agreed.get() == Agreed::Asking {
                self.agreed.set(Agreed::No);
                ui.core.disconnect_desktop(&self.d.id);
            }
            // Nothing of the remote screen stays in the window while it is covered.
            *self.picture.borrow_mut() = Picture::default();
            self.buttons.set(0);
        }
    }

    fn save(&self, ui: &Ui) -> Option<SavedPane> {
        // Only a saved host can be opened again. Nothing of the session itself is kept.
        ui.core.workspace_host(&self.d.host)?;
        Some(SavedPane {
            id: self.d.id.clone(),
            host: Some(self.d.host.clone()),
            kind: KIND.into(),
            ..SavedPane::default()
        })
    }
    fn duplicate(&self, ui: &Rc<Ui>) -> Option<Rc<dyn Content>> {
        match ui.core.open_desktop(&self.d.host, self.d.wanted()) {
            Ok(d) => Some(Desk::new(d)),
            Err(e) => {
                ui.toast_error(&e);
                None
            }
        }
    }

    fn actions(&self, ui: &Ui) -> Vec<ContentAction> {
        let mut all = vec![
            ("fullscreen", "screen"),
            ("fit", "screen"),
            ("original", "screen"),
            ("view-only", "lock"),
            ("info", "link"),
            ("reconnect", "refresh"),
            ("disconnect", "close"),
        ];
        if !self.d.is_view_only() {
            all.push(("ctrl-alt-del", "key"));
        }
        if self.clipboard().paste {
            all.push(("send-clipboard", "copy"));
        }
        all.into_iter()
            .map(|(id, icon)| ContentAction { id, title: ui.say(&format!("desk-do-{id}"), "", ""), icon })
            .collect()
    }

    fn act(&self, ui: &Rc<Ui>, what: &str) {
        let id = self.d.id.clone();
        match what {
            "info" => {
                let word = |w: &str| ui.say(w, "", "");
                ui.prompt(
                    &word("desk-info-title"),
                    &self.info(ui),
                    None,
                    &word("ok"),
                    false,
                    Box::new(|_, _, _| {}),
                );
            }
            "reconnect" => {
                ui.core.disconnect_desktop(&id);
                self.retry(ui);
            }
            "disconnect" => ui.core.disconnect_desktop(&id),
            "fullscreen" => ui.toggle_fullscreen(),
            "view-only" => {
                self.d.set_view_only(!self.d.is_view_only());
                ui.touch_pane(&id);
            }
            "settings" => {
                let host = self.d.host.clone();
                ui.in_main(|| ui.edit_host(&host));
            }
            "send-clipboard" => self.offer_clipboard(ui, true),
            "ctrl-alt-del" => self.d.combo(Combo::CtrlAltDel),
            "fit" | "original" | "stretch" => self.set_scaling(ui, Scaling::from_setting(what)),
            "keep-meta" => self.d.set_keep_meta(!self.d.keeps_meta()),
            "keys-menu" => {
                let mut rows: Vec<_> = Combo::ALL
                    .into_iter()
                    .map(|c| {
                        (
                            format!("combo:{}", c.id()),
                            ui.say(&format!("desk-combo-{}", c.id()), "", ""),
                            false,
                        )
                    })
                    .collect();
                // The Windows key: for this computer, or for the remote one.
                rows.push(("keep-meta".into(), ui.say("desk-keep-meta", "", ""), self.d.keeps_meta()));
                self.menu(ui, rows);
            }
            "clipboard-menu" => {
                let (most, now) = (self.d.plan().clipboard_most, self.d.clipboard());
                let rows = [Clipboard::Off, Clipboard::ToRemote, Clipboard::FromRemote, Clipboard::Both]
                    .into_iter()
                    .filter(|c| c.within(most) == *c)
                    .map(|c| {
                        let name = c.id().replace('_', "-");
                        (format!("clip:{}", c.id()), ui.say(&format!("desk-clip-{name}"), "", ""), c == now)
                    })
                    .collect();
                self.menu(ui, rows);
            }
            "view-menu" => {
                let now = self.scaling.get();
                let mut rows = vec![
                    ("fit".to_string(), ui.say("desk-do-fit", "", ""), now == Scaling::Fit),
                    ("original".to_string(), ui.say("desk-do-original", "", ""), now == Scaling::Original),
                    ("stretch".to_string(), ui.say("desk-do-stretch", "", ""), now == Scaling::Stretch),
                ];
                rows.extend(ZOOMS.map(|z| (format!("zoom:{z}"), format!("{z} %"), now == Scaling::Zoom(z))));
                // The remote screen's own size: with the pane, or fixed. A change connects again.
                let fixed = self.d.plan().resolution;
                rows.push(("size:window".into(), ui.say("desk-size-window", "", ""), fixed.is_none()));
                rows.extend(SIZES.map(|s| {
                    let on = shellglow_core::desktop::parse_resolution(s).flatten() == fixed;
                    (format!("size:{s}"), s.replace('x', " × "), on)
                }));
                self.menu(ui, rows);
            }
            other => {
                if let Some(c) = other.strip_prefix("combo:").and_then(Combo::from_id) {
                    self.d.combo(c);
                } else if let Some(z) = other.strip_prefix("zoom:").and_then(|z| z.parse::<u16>().ok()) {
                    self.set_scaling(ui, Scaling::Zoom(z.clamp(Scaling::MIN_ZOOM, Scaling::MAX_ZOOM)));
                } else if let Some(c) = other.strip_prefix("clip:") {
                    let now = self.d.set_clipboard(Clipboard::from_setting(c));
                    self.keep_choice(ui, host_keys::CLIPBOARD, now.id());
                    ui.touch_pane(&id);
                    if self.focused.get() {
                        self.offer_clipboard(ui, false);
                    }
                } else if let Some(size) = other.strip_prefix("size:") {
                    // The size is decided before connecting: the host keeps the choice, and the pane gets a
                    // new session of it in the same place.
                    if !self.keep_choice(ui, host_keys::RESOLUTION, size) {
                        return ui.toast(&ui.say("desk-size-unsaved", "", ""), 1);
                    }
                    ui.core.disconnect_desktop(&id);
                    if let Err(e) = ui.core.reconnect_desktop(&id) {
                        ui.toast_error(&e);
                    }
                }
            }
        }
    }
}

/// Opens a saved desktop again from a workspace.
fn restore(ui: &Rc<Ui>, saved: &SavedPane) -> Option<Rc<dyn Content>> {
    let host = saved.host.as_deref()?;
    ui.core.workspace_host(host)?;
    ui.core.open_desktop(host, ui.desk_size()).ok().map(|d| Desk::new(d) as Rc<dyn Content>)
}

impl Ui {
    /// Make remote desktops known as a kind of content.
    pub fn register_desktops(&self) {
        self.register_content(KIND, restore);
    }
    /// The size a new desktop's pane will have, about: the window without what is around the panes, in dots,
    /// and the scale in percent. The pane says its real size as soon as it is laid out.
    pub fn desk_size(&self) -> (u16, u16, u32) {
        use slint::ComponentHandle;
        let window = self.app.window();
        let (size, k) = (window.size(), window.scale_factor());
        let by = self.app.global::<crate::Theme>().get_scale() * k;
        let api = self.app.global::<crate::Api>();
        let rail = if api.get_rail_open() && size.width as f32 >= 900.0 * by { 182.0 } else { 54.0 };
        // The tab strip, the tools above the panes and the desktop's own toolbar.
        let above = 44.0 + 42.0 + 34.0;
        let side = |v: f32| v.round().clamp(200.0, 8192.0) as u16;
        (
            side(size.width as f32 - rail * by),
            side(size.height as f32 - above * by),
            (k * 100.0).round() as u32,
        )
    }
    /// Open a host's remote desktop in a tab, in Shellglow's own client.
    pub fn open_desktop(self: &Rc<Self>, host: &str) {
        match self.core.open_desktop(host, self.desk_size()) {
            Ok(d) => self.add_content_tab(Desk::new(d)),
            Err(e) => self.toast_error(&e),
        }
    }
}
