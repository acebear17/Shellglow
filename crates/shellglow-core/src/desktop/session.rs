// SPDX-License-Identifier: GPL-3.0-only
//! One remote desktop as the window knows it: its picture, its state, and what may be sent to it. The
//! connection behind it comes and goes (connecting again, another size); this stays.

use super::keys::{Mods, Pressed, Typist};
use super::{Changes, Combo, Input, Kind, MAX_CLIPBOARD, Remote, RemoteEvent, Screen, Security, fit_size};
use crate::live::{Notice, State, Tell, lock};
use crate::model::Id;
use crate::secret::Secret;
use crate::vnc::{Depth, Encoding};
use crate::{Error, Result};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use zeroize::Zeroizing;

/// Which way clipboard text may go. Off unless someone chose otherwise (ADR 0040 §12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clipboard {
    #[default]
    Off,
    /// Text copied here can be pasted there.
    ToRemote,
    /// Text copied there can be pasted here.
    FromRemote,
    Both,
}

impl Clipboard {
    /// As settings name it; anything unknown is off.
    pub fn from_setting(text: &str) -> Self {
        match text {
            "to_remote" => Self::ToRemote,
            "from_remote" => Self::FromRemote,
            "both" => Self::Both,
            _ => Self::Off,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ToRemote => "to_remote",
            Self::FromRemote => "from_remote",
            Self::Both => "both",
        }
    }
    pub fn sends(self) -> bool {
        matches!(self, Self::ToRemote | Self::Both)
    }
    pub fn receives(self) -> bool {
        matches!(self, Self::FromRemote | Self::Both)
    }
    fn of(sends: bool, receives: bool) -> Self {
        match (sends, receives) {
            (true, true) => Self::Both,
            (true, false) => Self::ToRemote,
            (false, true) => Self::FromRemote,
            (false, false) => Self::Off,
        }
    }
    /// This choice, with nothing that `most` doesn't allow.
    #[must_use]
    pub fn within(self, most: Self) -> Self {
        Self::of(self.sends() && most.sends(), self.receives() && most.receives())
    }
}

/// How the remote picture is shown in its pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scaling {
    /// As large as fits, keeping its shape. Never larger than it is unless the pane is.
    #[default]
    Fit,
    /// One remote pixel is one pixel here; scroll bars when it doesn't fit.
    Original,
    /// Fills the pane, changing its shape if it must.
    Stretch,
    /// Enlarged or reduced by this many percent.
    Zoom(u16),
}

impl Scaling {
    pub const MIN_ZOOM: u16 = 25;
    pub const MAX_ZOOM: u16 = 400;
    /// As settings name it: `fit`, `original`, `stretch` or a percentage.
    pub fn from_setting(text: &str) -> Self {
        match text.trim() {
            "original" | "100" => Self::Original,
            "stretch" => Self::Stretch,
            other => other
                .trim_end_matches('%')
                .parse::<u16>()
                .ok()
                .map_or(Self::Fit, |z| Self::Zoom(z.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM))),
        }
    }
    pub fn id(self) -> String {
        match self {
            Self::Fit => "fit".into(),
            Self::Original => "original".into(),
            Self::Stretch => "stretch".into(),
            Self::Zoom(z) => z.to_string(),
        }
    }
    /// The size the picture is shown at in a pane of this size.
    pub fn place(self, (width, height): (u16, u16), (pane_w, pane_h): (f32, f32)) -> (f32, f32) {
        let (w, h) = (f32::from(width.max(1)), f32::from(height.max(1)));
        match self {
            Self::Original => (w, h),
            Self::Stretch => (pane_w.max(1.0), pane_h.max(1.0)),
            Self::Zoom(z) => (w * f32::from(z) / 100.0, h * f32::from(z) / 100.0),
            Self::Fit => {
                let by = (pane_w / w).min(pane_h / h);
                let by = if by.is_finite() && by > 0.0 { by } else { 1.0 };
                ((w * by).max(1.0), (h * by).max(1.0))
            }
        }
    }
}

/// How much the remote computer is asked to draw: less is faster on a slow network (RDP).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Wallpaper, animations and smooth fonts.
    Best,
    /// Smooth fonts and themes; no wallpaper or animations.
    #[default]
    Balanced,
    /// As plain as it gets.
    Low,
}

impl Quality {
    pub fn from_setting(text: &str) -> Self {
        match text {
            "best" => Self::Best,
            "low" => Self::Low,
            _ => Self::Balanced,
        }
    }
}

/// Everything decided about a desktop before it connects: from settings, policy and its host. Nothing
/// secret is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: Kind,
    /// A fixed size for the remote screen; none follows the pane.
    pub resolution: Option<(u16, u16)>,
    pub scaling: Scaling,
    /// Which way clipboard text goes when the session starts.
    pub clipboard: Clipboard,
    /// The most that policy allows: the session can be changed up to this.
    pub clipboard_most: Clipboard,
    pub view_only: bool,
    /// Connect again when the connection is lost.
    pub reconnect: bool,
    /// The longest wait between tries, in seconds.
    pub max_delay: u64,
    pub timeout: Duration,
    /// Refuse a session that is not encrypted or tunnelled (VNC; RDP always is).
    pub require_encryption: bool,
    /// Refuse an RDP server that doesn't sign in before the session (NLA).
    pub require_nla: bool,
    /// Only certificates the system trusts: none accepted by the person.
    pub require_verified: bool,
    /// The Windows domain to sign in to (RDP).
    pub domain: Option<String>,
    /// Bits for each pixel asked of an RDP server: 16, 24 or 32.
    pub color_depth: u8,
    pub quality: Quality,
    pub vnc_depth: Depth,
    pub vnc_encoding: Encoding,
    /// The Windows key stays with this computer.
    pub keep_meta: bool,
}

impl Plan {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            resolution: None,
            scaling: Scaling::Fit,
            clipboard: Clipboard::Off,
            clipboard_most: Clipboard::Off,
            view_only: false,
            reconnect: true,
            max_delay: 30,
            timeout: Duration::from_secs(20),
            require_encryption: false,
            require_nla: false,
            require_verified: false,
            domain: None,
            color_depth: 32,
            quality: Quality::Balanced,
            vnc_depth: Depth::True,
            vnc_encoding: Encoding::Auto,
            keep_meta: false,
        }
    }
}

/// What the one running a desktop does after an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Stay,
    /// Connect again at once, at the size now wanted.
    Remake,
    /// The connection is over, with the reason when it was not asked for.
    Over(Option<String>),
    /// The server ended the session itself.
    Ended(String),
}

/// What a typed sign-in was given for: the address, the effective options, the domain, and whether saved
/// passwords were allowed. When any of it changes, the sign-in typed for the old one is forgotten.
pub(crate) type SignInContext = (String, crate::model::Options, Option<String>, bool);

/// A remote desktop in a tab or pane.
pub struct Desktop {
    pub id: Id,
    pub host: Id,
    pub kind: Kind,
    /// Read again from the host each time it connects, so a reconnect uses what is saved now.
    plan: Mutex<Plan>,
    /// The task connecting it, so a new connection never runs beside an old one.
    pub(crate) worker: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Counts connections that reached the server, so a choice made for one isn't reused for the next.
    connection: AtomicU64,
    pub(crate) sign_in_context: Mutex<Option<SignInContext>>,
    title: Mutex<String>,
    screen: Arc<Screen>,
    state: Mutex<State>,
    remote: Mutex<Option<Arc<dyn Remote>>>,
    typist: Mutex<Typist>,
    /// The mouse buttons that were down when the pointer last did something.
    buttons: AtomicU8,
    view_only: AtomicBool,
    clipboard: Mutex<Clipboard>,
    /// Text the remote computer copied, until the window takes it.
    copied: Mutex<Option<Zeroizing<String>>>,
    /// The pane's size in pixels, and its scale in percent.
    pane: Mutex<(u16, u16, u32)>,
    /// The window was told the picture changed and hasn't taken the changes yet.
    told: AtomicBool,
    /// When the session last became ready.
    since: Mutex<Option<Instant>>,
    /// The name and password typed for this desktop, so connecting again doesn't ask. Memory only.
    pub(crate) typed: Mutex<Option<(String, Secret)>>,
    /// Counts the times this was connected, so an old try knows to stop.
    pub(crate) runs: AtomicU64,
    closed: watch::Sender<bool>,
    tell: Tell,
}

impl Desktop {
    /// A desktop that isn't connected yet, with a black picture the size of its pane.
    pub fn new(
        id: &str,
        host: &str,
        title: &str,
        plan: Plan,
        pane: (u16, u16, u32),
        tell: Tell,
    ) -> Result<Arc<Self>> {
        let (width, height) = plan.resolution.unwrap_or_else(|| fit_size(pane.0, pane.1));
        Ok(Arc::new(Self {
            id: id.into(),
            host: host.into(),
            kind: plan.kind,
            title: Mutex::new(title.into()),
            screen: Arc::new(Screen::new(width, height, super::MAX_PIXELS)?),
            state: Mutex::new(State::Connecting(String::new())),
            remote: Mutex::new(None),
            typist: Mutex::new(Typist::new(plan.kind, plan.keep_meta)),
            buttons: AtomicU8::new(0),
            view_only: AtomicBool::new(plan.view_only),
            clipboard: Mutex::new(plan.clipboard),
            copied: Mutex::new(None),
            pane: Mutex::new(pane),
            told: AtomicBool::new(false),
            since: Mutex::new(None),
            typed: Mutex::new(None),
            runs: AtomicU64::new(0),
            closed: watch::channel(false).0,
            plan: Mutex::new(plan),
            worker: Mutex::new(None),
            connection: AtomicU64::new(0),
            sign_in_context: Mutex::new(None),
            tell,
        }))
    }

    pub fn plan(&self) -> Plan {
        lock(&self.plan).clone()
    }
    pub(crate) fn apply_plan(&self, plan: Plan) {
        self.set_keep_meta(plan.keep_meta);
        self.set_view_only(plan.view_only);
        let clipboard = plan.clipboard;
        *lock(&self.plan) = plan;
        self.set_clipboard(clipboard);
    }
    pub fn connection_number(&self) -> u64 {
        self.connection.load(Ordering::Acquire)
    }
    pub fn title(&self) -> String {
        lock(&self.title).clone()
    }
    pub fn set_title(&self, title: &str) {
        *lock(&self.title) = title.into();
    }
    /// The picture, shared with whichever connection draws it.
    pub fn screen(&self) -> &Arc<Screen> {
        &self.screen
    }
    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }
    pub fn set_state(&self, state: State) {
        let ready = state == State::Ready;
        {
            let mut s = lock(&self.state);
            if *s == state {
                return;
            }
            *s = state.clone();
        }
        let mut since = lock(&self.since);
        match (ready, since.is_some()) {
            (true, false) => *since = Some(Instant::now()),
            (false, true) => *since = None,
            _ => {}
        }
        drop(since);
        (self.tell)(&self.id, Notice::State(state));
    }
    /// How long the session has been connected, when it is.
    pub fn connected_for(&self) -> Option<Duration> {
        lock(&self.since).map(|s| s.elapsed())
    }
    /// How the running session is protected; none while there is no session.
    pub fn security(&self) -> Option<Security> {
        lock(&self.remote).as_ref().map(|r| r.security())
    }
    /// The remote computer's own name for its screen.
    pub fn remote_name(&self) -> String {
        lock(&self.remote).as_ref().map(|r| r.name()).unwrap_or_default()
    }
    /// Whether the remote screen follows the pane's size.
    pub fn follows_pane(&self) -> bool {
        lock(&self.plan).resolution.is_none()
    }

    /// What changed in the picture since this was last asked. The window is told again after it.
    pub fn take_changes(&self) -> Changes {
        self.told.store(false, Ordering::Release);
        self.screen.take()
    }

    fn remote(&self) -> Option<Arc<dyn Remote>> {
        if self.is_closed() || self.state() != State::Ready {
            return None;
        }
        lock(&self.remote).clone()
    }
    /// Passes on what the person does. Nothing is sent while only looking, or while not connected.
    fn touch(&self, input: Input) {
        if self.touches()
            && let Some(r) = self.remote()
        {
            // A session that can't take more drops what was done: it is far behind already.
            let _ = r.send(input);
        }
    }

    /// A key the window reported going down or coming up.
    pub fn key(&self, what: Pressed, down: bool, mods: Mods) {
        if !self.touches() {
            return;
        }
        let strokes = lock(&self.typist).press(what, down, mods);
        if !strokes.is_empty() {
            self.touch(Input::Strokes(strokes));
        }
    }
    /// Keys pressed together through the protocol, so this computer never acts on them.
    pub fn combo(&self, combo: Combo) {
        if !self.touches() {
            return;
        }
        let strokes = lock(&self.typist).combo(combo.keys());
        self.touch(Input::Strokes(strokes));
    }
    /// Let go of every key held on the remote computer: the keyboard is leaving it.
    pub fn release_keys(&self) {
        let strokes = lock(&self.typist).release_all();
        if !strokes.is_empty() && self.touches() {
            self.touch(Input::Strokes(strokes));
        }
    }
    pub fn holds_keys(&self) -> bool {
        lock(&self.typist).holds_any()
    }
    /// The pointer, in the remote screen's own pixels.
    pub fn pointer(&self, x: u16, y: u16, buttons: u8) {
        let (width, height) = self.screen.size();
        let (x, y) = (x.min(width.saturating_sub(1)), y.min(height.saturating_sub(1)));
        // A Shift that has typed isn't meant for a mere move of the pointer, which may only be knocked. It is for
        // a button that goes down, is down or comes up.
        let before = self.buttons.swap(buttons, Ordering::Relaxed);
        self.pass_shift_on(before != 0 || buttons != 0);
        self.touch(Input::Pointer { x, y, buttons });
    }
    pub fn wheel(&self, x: u16, y: u16, vertical: i16, horizontal: i16) {
        if vertical != 0 || horizontal != 0 {
            self.pass_shift_on(true);
            self.touch(Input::Wheel { x, y, vertical, horizontal });
        }
    }
    /// Shift held here and kept back from the remote computer is pressed there, for what the pointer does.
    fn pass_shift_on(&self, typed_too: bool) {
        if !self.touches() {
            return;
        }
        let strokes = lock(&self.typist).pass_shift_on(typed_too);
        if !strokes.is_empty() {
            self.touch(Input::Strokes(strokes));
        }
    }

    /// Whether what the person does reaches the remote computer.
    fn touches(&self) -> bool {
        !self.view_only.load(Ordering::Relaxed)
    }
    /// Only looking: nothing typed, clicked or copied is sent.
    pub fn is_view_only(&self) -> bool {
        !self.touches()
    }
    pub fn set_view_only(&self, on: bool) {
        if on {
            self.release_keys();
        }
        self.view_only.store(on, Ordering::Relaxed);
        if let Some(r) = lock(&self.remote).clone() {
            r.view_only(on);
        }
    }
    /// The Windows key stays with this computer, or goes to the remote one.
    pub fn set_keep_meta(&self, keep: bool) {
        lock(&self.typist).keep_meta = keep;
    }
    pub fn keeps_meta(&self) -> bool {
        lock(&self.typist).keep_meta
    }

    /// Which way clipboard text goes now.
    pub fn clipboard(&self) -> Clipboard {
        *lock(&self.clipboard)
    }
    /// Chooses which way clipboard text goes, within what the plan allows. Says what it became.
    pub fn set_clipboard(&self, wanted: Clipboard) -> Clipboard {
        let now = wanted.within(lock(&self.plan).clipboard_most);
        *lock(&self.clipboard) = now;
        if let Some(r) = lock(&self.remote).clone() {
            r.clipboard(now);
        }
        if !now.receives() {
            *lock(&self.copied) = None;
        }
        now
    }
    /// Offers text copied here to the remote computer.
    pub fn copy_to_remote(&self, text: Zeroizing<String>) -> Result<()> {
        if !self.clipboard().sends() || self.is_view_only() {
            return Err(Error::Denied("the clipboard isn't shared with this desktop".into()));
        }
        if text.len() > MAX_CLIPBOARD {
            return Err(Error::Invalid("that is too much text for the clipboard".into()));
        }
        self.touch(Input::Clipboard(text));
        Ok(())
    }
    /// Text the remote computer copied, once.
    pub fn take_copied(&self) -> Option<Zeroizing<String>> {
        lock(&self.copied).take()
    }

    /// The pane has this size now, in pixels, at this scale in percent.
    pub fn resize(&self, width: u16, height: u16, scale: u32) {
        let pane = (width, height, scale);
        if std::mem::replace(&mut *lock(&self.pane), pane) == pane || !self.follows_pane() {
            return;
        }
        // Changing the remote screen's size changes it for everyone looking at it.
        if !self.is_view_only()
            && let Some(r) = self.remote()
        {
            let _ = r.send(Input::Resize { width, height, scale });
        }
    }
    /// The size to ask a server for, and the scale.
    pub fn wanted(&self) -> (u16, u16, u32) {
        let (w, h, scale) = *lock(&self.pane);
        let (w, h) = lock(&self.plan).resolution.unwrap_or_else(|| fit_size(w, h));
        (w, h, scale.clamp(100, 500))
    }
    /// Asks for the whole picture again.
    pub fn refresh(&self) {
        if let Some(r) = self.remote() {
            let _ = r.send(Input::Refresh);
        }
    }

    /// The app is locked: nothing copied there is kept, and no key stays down there.
    pub fn locked(&self) {
        self.release_keys();
        *lock(&self.copied) = None;
        // What was typed to sign in goes too: connecting again after a lock asks.
        *lock(&self.typed) = None;
    }

    /// Ends it for good: the session says goodbye, and the picture is forgotten.
    pub fn close(&self) {
        if let Some(worker) = lock(&self.worker).take() {
            worker.abort();
        }
        if self.closed.send_replace(true) {
            return;
        }
        if let Some(r) = lock(&self.remote).take() {
            r.close();
        }
        *lock(&self.copied) = None;
        *lock(&self.typed) = None;
        self.screen.wipe();
    }
    pub fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }
    /// Done when the desktop is closed.
    pub async fn until_closed(&self) {
        let mut rx = self.closed.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }

    /// A session is running: input goes to it from now on.
    pub(crate) fn attach(&self, remote: Arc<dyn Remote>) {
        remote.view_only(self.is_view_only());
        remote.clipboard(self.clipboard());
        let keep = self.keeps_meta();
        *lock(&self.typist) = Typist::new(self.kind, keep);
        *lock(&self.remote) = Some(remote.clone());
        // Closed while it connected.
        if self.is_closed() {
            remote.close();
            *lock(&self.remote) = None;
            return;
        }
        self.connection.fetch_add(1, Ordering::AcqRel);
        self.set_state(State::Ready);
        // The pane may have changed size while this connected.
        let (width, height, scale) = *lock(&self.pane);
        if self.follows_pane() && !self.is_view_only() && fit_size(width, height) != self.screen.size() {
            let _ = remote.send(Input::Resize { width, height, scale });
        }
    }
    /// The session is gone.
    pub(crate) fn detach(&self) {
        if let Some(r) = lock(&self.remote).take() {
            r.close();
        }
        let keep = self.keeps_meta();
        *lock(&self.typist) = Typist::new(self.kind, keep);
    }
    /// Something the session said.
    pub(crate) fn heard(&self, event: RemoteEvent) -> Next {
        match event {
            RemoteEvent::Changed => {
                if !self.told.swap(true, Ordering::AcqRel) {
                    (self.tell)(&self.id, Notice::Output);
                }
            }
            RemoteEvent::Clipboard(text) => {
                if self.clipboard().receives() && text.len() <= MAX_CLIPBOARD {
                    *lock(&self.copied) = Some(Zeroizing::new(text));
                    (self.tell)(&self.id, Notice::Clipboard);
                }
            }
            RemoteEvent::Bell => (self.tell)(&self.id, Notice::Term(crate::terminal::TermEvent::Bell)),
            RemoteEvent::Remake { .. } => return Next::Remake,
            RemoteEvent::Closed(why) => return Next::Over(why),
            RemoteEvent::Ended(why) => return Next::Ended(why),
        }
        Next::Stay
    }
}
