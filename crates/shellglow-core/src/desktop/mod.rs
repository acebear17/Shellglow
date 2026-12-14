// SPDX-License-Identifier: GPL-3.0-only
//! Remote desktops: one interface over RDP and VNC (ADR 0038).
//!
//! A protocol is an adapter that draws into a [`Screen`] and takes [`Input`] through [`Remote`]. Everything
//! above it (the session's lifecycle in [`Desktop`], tabs, panes, saved workspaces) knows no protocol.

pub mod keys;
pub mod rdp;
mod session;
#[cfg(test)]
mod tests;
mod vnc;

pub(crate) use session::Next;
pub use session::{Clipboard, Desktop, Plan, Quality, Scaling};
pub(crate) use vnc::connect as connect_vnc;

use crate::{Error, Result};
use std::sync::{Mutex, MutexGuard, PoisonError};
use zeroize::Zeroizing;

/// The largest side of a remote screen, as RDP's display control allows.
pub const MAX_SIDE: u16 = 8192;
/// The most pixels a remote screen may have: 8K. A server asking for more is refused.
pub const MAX_PIXELS: usize = 7680 * 4320;
/// The most text taken from or sent to a remote clipboard at once.
pub const MAX_CLIPBOARD: usize = 1024 * 1024;
/// The most separate rectangles kept as damage before they become one.
const MAX_DAMAGE: usize = 32;

/// Which protocol a remote desktop speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rdp,
    Vnc,
}

impl Kind {
    pub fn of(p: crate::model::Protocol) -> Option<Self> {
        match p {
            crate::model::Protocol::Rdp => Some(Self::Rdp),
            crate::model::Protocol::Vnc => Some(Self::Vnc),
            _ => None,
        }
    }
    pub fn protocol(self) -> crate::model::Protocol {
        match self {
            Self::Rdp => crate::model::Protocol::Rdp,
            Self::Vnc => crate::model::Protocol::Vnc,
        }
    }
    /// The name people know it by.
    pub fn label(self) -> &'static str {
        match self {
            Self::Rdp => "RDP",
            Self::Vnc => "VNC",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    fn right(self) -> u32 {
        u32::from(self.x) + u32::from(self.width)
    }
    fn bottom(self) -> u32 {
        u32::from(self.y) + u32::from(self.height)
    }
    fn holds(self, o: Rect) -> bool {
        self.x <= o.x && self.y <= o.y && self.right() >= o.right() && self.bottom() >= o.bottom()
    }
    /// The smallest rectangle around both.
    pub fn around(self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        let right = self.right().max(o.right());
        let bottom = self.bottom().max(o.bottom());
        Rect {
            x,
            y,
            width: u16::try_from(right - u32::from(x)).unwrap_or(u16::MAX),
            height: u16::try_from(bottom - u32::from(y)).unwrap_or(u16::MAX),
        }
    }
    /// The part of it that is inside a screen of this size.
    pub fn within(self, width: u16, height: u16) -> Option<Rect> {
        if self.x >= width || self.y >= height || self.width == 0 || self.height == 0 {
            return None;
        }
        Some(Rect { width: self.width.min(width - self.x), height: self.height.min(height - self.y), ..self })
    }
}

/// A picture of the remote screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u16,
    pub height: u16,
    /// Red, green, blue, alpha for each pixel, row by row.
    pub rgba: Vec<u8>,
}

impl Frame {
    /// How many pixels a screen of this size has, refused when that is too many.
    fn pixels(width: u16, height: u16, max_pixels: usize) -> Result<usize> {
        let pixels = usize::from(width) * usize::from(height);
        if pixels > max_pixels {
            return Err(Error::Protocol(format!("the screen is too large ({width} x {height})")));
        }
        Ok(pixels)
    }
    /// A black screen of this size.
    pub fn blank(width: u16, height: u16, max_pixels: usize) -> Result<Self> {
        let pixels = Self::pixels(width, height, max_pixels)?;
        let mut rgba = vec![0; pixels * 4];
        for p in rgba.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        Ok(Self { width, height, rgba })
    }
    /// Make it a black screen of the new size, keeping its memory when the size hasn't changed: a server may
    /// say the size again and again, and each time a new screen would be up to `max_pixels` large. A size that
    /// is refused changes nothing.
    pub fn resize(&mut self, width: u16, height: u16, max_pixels: usize) -> Result<()> {
        if (self.width, self.height) != (width, height) {
            Self::pixels(width, height, max_pixels)?;
            // What was shown doesn't stay in memory that is given back.
            zeroize::Zeroize::zeroize(&mut self.rgba);
            *self = Self::blank(width, height, max_pixels)?;
            return Ok(());
        }
        for p in self.rgba.as_chunks_mut::<4>().0 {
            *p = [0, 0, 0, 255];
        }
        Ok(())
    }
    /// One row of a rectangle, to draw into; none when it isn't inside the frame.
    pub fn row_mut(&mut self, x: u16, y: usize, width: u16) -> Option<&mut [u8]> {
        if usize::from(x) + usize::from(width) > usize::from(self.width) {
            return None;
        }
        let start = (y * usize::from(self.width) + usize::from(x)) * 4;
        self.rgba.get_mut(start..start + usize::from(width) * 4)
    }
}

/// The remote pointer's shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub hot_x: u16,
    pub hot_y: u16,
    pub width: u16,
    pub height: u16,
    pub rgba: Vec<u8>,
}

/// What the remote pointer looks like now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    /// The system's own arrow.
    #[default]
    Default,
    /// Nothing: the remote program draws its own, or wants none.
    Hidden,
    Shape(Cursor),
}

/// What changed on a screen since it was last asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The screen has a new size: all of it changed.
    pub resized: bool,
    /// The parts that changed, when the size didn't.
    pub damage: Vec<Rect>,
    /// The pointer's new shape, if it changed.
    pub pointer: Option<Pointer>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        !self.resized && self.damage.is_empty() && self.pointer.is_none()
    }
}

/// The remote picture and what changed in it. The protocol's task draws; the window takes the changes.
pub struct Screen {
    frame: Mutex<Frame>,
    changes: Mutex<Changes>,
    max_pixels: usize,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Screen {
    pub fn new(width: u16, height: u16, max_pixels: usize) -> Result<Self> {
        Ok(Self {
            frame: Mutex::new(Frame::blank(width, height, max_pixels)?),
            changes: Mutex::new(Changes { resized: true, ..Changes::default() }),
            max_pixels,
        })
    }
    /// The picture. Keep it short: drawing and the protocol wait meanwhile.
    pub fn lock(&self) -> MutexGuard<'_, Frame> {
        locked(&self.frame)
    }
    pub fn size(&self) -> (u16, u16) {
        let f = self.lock();
        (f.width, f.height)
    }
    pub fn max_pixels(&self) -> usize {
        self.max_pixels
    }
    /// A black screen of a new size.
    pub fn resize(&self, width: u16, height: u16) -> Result<()> {
        self.lock().resize(width, height, self.max_pixels)?;
        let mut c = locked(&self.changes);
        c.resized = true;
        c.damage.clear();
        Ok(())
    }
    /// This part was drawn over.
    pub fn damage(&self, r: Rect) {
        let (width, height) = self.size();
        let Some(r) = r.within(width, height) else { return };
        let mut c = locked(&self.changes);
        if c.resized || c.damage.iter().any(|d| d.holds(r)) {
            return;
        }
        c.damage.retain(|d| !r.holds(*d));
        c.damage.push(r);
        if c.damage.len() > MAX_DAMAGE {
            let all = c.damage.iter().copied().reduce(Rect::around);
            c.damage.clear();
            c.damage.extend(all);
        }
    }
    pub fn set_pointer(&self, p: Pointer) {
        locked(&self.changes).pointer = Some(p);
    }
    /// What changed since this was last called.
    pub fn take(&self) -> Changes {
        std::mem::take(&mut *locked(&self.changes))
    }
    /// Whether anything waits to be taken.
    pub fn changed(&self) -> bool {
        !locked(&self.changes).is_empty()
    }
    /// Forget the picture: its memory is zeroed, and what remains is black.
    pub fn wipe(&self) {
        let mut f = self.lock();
        zeroize::Zeroize::zeroize(&mut f.rgba);
        let pixels = usize::from(f.width) * usize::from(f.height);
        f.rgba.resize(pixels * 4, 0);
        for p in f.rgba.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        drop(f);
        let mut c = locked(&self.changes);
        c.resized = true;
        c.damage.clear();
    }
}

/// What someone between this computer and the server could see of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Encrypted, with the server's certificate checked or accepted by the person.
    Encrypted,
    /// Through an SSH jump host: encrypted as far as that host, in the open from there to the server.
    Tunnelled,
    /// Everything in the open: the screen, keys typed and the clipboard.
    Plain,
    /// In the open, and the password's challenge and answer too, from which it can be worked out.
    PlainWithPassword,
}

impl Exposure {
    /// Whether nothing crosses the network between here and the server (or the jump host) in the open.
    pub fn is_private(self) -> bool {
        matches!(self, Self::Encrypted | Self::Tunnelled)
    }
}

/// How a session is protected, for the person to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
    pub kind: Kind,
    pub exposure: Exposure,
    /// The protection in use, as its protocol names it ("TLS 1.3", "VeNCrypt X509"). Empty when there is none.
    pub protection: String,
    /// Whether the sign-in happened before the session started (RDP's NLA). None where that doesn't apply.
    pub nla: Option<bool>,
    /// The SHA-256 fingerprint of the server's certificate, when it showed one.
    pub fingerprint: Option<String>,
    /// The certificate was accepted by the person (pinned), not by an authority the system trusts.
    pub pinned: bool,
}

/// Keys pressed together, sent through the protocol so this computer never acts on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combo {
    CtrlAltDel,
    /// The Windows (or Super) key alone: the Start menu.
    Start,
    AltTab,
    AltF4,
    CtrlEsc,
    CtrlShiftEsc,
    PrintScreen,
}

impl Combo {
    pub const ALL: [Self; 7] = [
        Self::CtrlAltDel,
        Self::Start,
        Self::AltTab,
        Self::AltF4,
        Self::CtrlEsc,
        Self::CtrlShiftEsc,
        Self::PrintScreen,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::CtrlAltDel => "ctrl-alt-del",
            Self::Start => "start",
            Self::AltTab => "alt-tab",
            Self::AltF4 => "alt-f4",
            Self::CtrlEsc => "ctrl-esc",
            Self::CtrlShiftEsc => "ctrl-shift-esc",
            Self::PrintScreen => "print-screen",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
    /// The keys, in the order they go down; they come up in reverse.
    pub fn keys(self) -> &'static [keys::Key] {
        use keys::Key as K;
        match self {
            Self::CtrlAltDel => &[K::Control, K::Alt, K::Delete],
            Self::Start => &[K::Meta],
            Self::AltTab => &[K::Alt, K::Tab],
            Self::AltF4 => &[K::Alt, K::F(4)],
            Self::CtrlEsc => &[K::Control, K::Escape],
            Self::CtrlShiftEsc => &[K::Control, K::Shift, K::Escape],
            Self::PrintScreen => &[K::PrintScreen],
        }
    }
}

/// What the person does to a remote desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// Keys, as [`keys::Typist`] made them from what the window reported.
    Strokes(Vec<keys::Stroke>),
    /// The pointer is here, with these buttons held: bit 0 the left one, bit 1 the middle, bit 2 the right.
    Pointer { x: u16, y: u16, buttons: u8 },
    /// The wheel turned at this place, in notches: up and right are positive.
    Wheel { x: u16, y: u16, vertical: i16, horizontal: i16 },
    /// Text for the remote clipboard.
    Clipboard(Zeroizing<String>),
    /// The pane has a new size: ask the remote screen to follow, where it can. `scale` is in percent.
    Resize { width: u16, height: u16, scale: u32 },
    /// Send the whole picture again.
    Refresh,
}

/// What a protocol's session tells the one above it. The picture itself is in the [`Screen`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteEvent {
    /// The screen changed: [`Screen::take`] says where.
    Changed,
    /// Text the remote computer put on its clipboard.
    Clipboard(String),
    Bell,
    /// The session can't change its size while running: it must be made again at this size.
    Remake {
        width: u16,
        height: u16,
    },
    /// The session is over, with the reason when it was not asked for: the connection went away.
    Closed(Option<String>),
    /// The server ended the session itself, saying this: signed out, or taken over by someone else.
    Ended(String),
}

/// A running session of some protocol. Dropping it closes the connection.
pub trait Remote: Send + Sync {
    /// Passes input on. Never waits: when the session can't take more, the input is refused.
    fn send(&self, input: Input) -> Result<()>;
    fn security(&self) -> Security;
    /// The remote computer's name for its screen, when it gave one.
    fn name(&self) -> String;
    /// Whether the remote screen can follow the pane's size without connecting again.
    fn resizes(&self) -> bool;
    /// Only look from now on, or touch too. The one above already holds input back; this tells a protocol
    /// that has a way to say it.
    fn view_only(&self, _on: bool) {}
    /// Which way clipboard text may go from now on, for a protocol that asks before it sends any.
    fn clipboard(&self, _mode: Clipboard) {}
    /// Ends the session, saying goodbye where the protocol has a way to.
    fn close(&self);
}

/// A resolution as settings write it: `window` (follow the pane) or `WIDTHxHEIGHT`.
pub fn parse_resolution(text: &str) -> Option<Option<(u16, u16)>> {
    let t = text.trim().to_ascii_lowercase();
    if t.is_empty() || t == "window" {
        return Some(None);
    }
    let (w, h) = t.split_once(['x', '×', '*'])?;
    let (w, h) = (w.trim().parse::<u16>().ok()?, h.trim().parse::<u16>().ok()?);
    ((200..=MAX_SIDE).contains(&w) && (200..=MAX_SIDE).contains(&h)).then_some(Some((w, h)))
}

/// A size a remote screen can have: even, within the limits every server accepts.
pub fn fit_size(width: u16, height: u16) -> (u16, u16) {
    let side = |v: u16| (v.clamp(200, MAX_SIDE)) & !1;
    (side(width), side(height))
}
