// SPDX-License-Identifier: GPL-3.0-only
//! Remote desktops in the engine (ADR 0038, ADR 0040): what policy and a host decide about one, signing in,
//! accepting a server's certificate, and connecting again when a connection is lost.

use super::{CONNECT_TIMEOUT, Core, Event, RECONNECT_TIMEOUT};
use crate::desktop::rdp::{self, Judge, RdpOptions, Shown};
use crate::desktop::{
    Clipboard, Desktop, Kind, Next, Plan, Quality, Remote, RemoteEvent, Scaling, connect_vnc,
};
use crate::fs::BoxFuture;
use crate::live::{Notice, State, lock};
use crate::model::{Host, Id, Options, new_id};
use crate::secret::Secret;
use crate::session::refused::Refused;
use crate::session::{Answer, Known, KnownHosts, Question, backoff, ended};
use crate::transfer::net as tnet;
use crate::vnc::{Depth, Encoding, VncOptions};
use crate::{Error, Result, hosts};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Set on a VNC host once its server has offered encryption: doing without it later would mean someone
/// took it away.
const VNC_ENCRYPTED: &str = "vnc_encrypted";
/// What an RDP certificate a person accepted is kept as, among the known servers.
const RDP_CERTIFICATE: &str = "rdp-tls";
/// The most times a name or password is asked for before giving up.
const MAX_ASKS: u32 = 3;
/// A session that asks to be made again sooner than this after it started is not followed for ever.
const QUICK: Duration = Duration::from_secs(10);
const MAX_QUICK_REMAKES: u32 = 3;

/// Settings a host may choose for itself, kept in its `extra`. Each has a setting of the same meaning that
/// applies when the host says nothing, and that wins when policy fixes it.
pub mod host_keys {
    /// `embedded` or `system`.
    pub const CLIENT: &str = "desktop.client";
    pub const RESOLUTION: &str = "desktop.resolution";
    pub const SCALING: &str = "desktop.scaling";
    pub const CLIPBOARD: &str = "desktop.clipboard";
    pub const RDP_COLOR_DEPTH: &str = "desktop.rdp_color_depth";
    pub const RDP_QUALITY: &str = "desktop.rdp_quality";
    pub const VNC_COLOR_DEPTH: &str = "desktop.vnc_color_depth";
    pub const VNC_ENCODING: &str = "desktop.vnc_encoding";
    /// The Windows domain to sign in to. Only a host has one.
    pub const DOMAIN: &str = "rdp.domain";
    /// `true`: the system's RDP program uses every monitor. Only a host says so.
    pub const ALL_MONITORS: &str = "rdp.all_monitors";
}

/// Which program shows a remote desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    /// Shellglow's own, in a tab.
    Embedded,
    /// The system's program, in its own window.
    System,
}

type Connected = (Arc<dyn Remote>, mpsc::Receiver<RemoteEvent>);

impl Core {
    pub fn desktops(&self) -> Vec<Arc<Desktop>> {
        lock(&self.desktops).clone()
    }
    pub fn desktop(&self, id: &str) -> Option<Arc<Desktop>> {
        lock(&self.desktops).iter().find(|d| d.id == id).cloned()
    }

    /// A setting a host may choose for itself: its own value unless policy fixed the setting.
    fn host_choice(&self, h: &Host, key: &str) -> String {
        let r = self.settings.get(key);
        match h.extra.get(key).filter(|v| !v.is_empty()) {
            Some(own) if !r.locked => own.clone(),
            _ => self.settings.text(key),
        }
    }

    /// Which program a host's desktop opens in: what it or the settings choose, when policy allows that, and
    /// otherwise the other one, when policy allows that.
    pub fn desktop_client(&self, h: &Host) -> Result<Client> {
        let kind = Kind::of(h.protocol)
            .ok_or_else(|| Error::Unsupported(format!("{} is not a remote desktop", h.protocol.id())))?;
        self.allowed(h.protocol)?;
        let embedded = self.settings.bool(match kind {
            Kind::Rdp => "desktop.allow_embedded_rdp",
            Kind::Vnc => "desktop.allow_embedded_vnc",
        });
        let system = self.settings.bool("desktop.allow_external_clients");
        let wanted = self.host_choice(h, host_keys::CLIENT);
        match (wanted.as_str(), embedded, system) {
            ("system", _, true) | (_, false, true) => Ok(Client::System),
            (_, true, _) => Ok(Client::Embedded),
            _ => Err(Error::Denied(format!(
                "your organisation turned off every way to open {} sessions",
                kind.label()
            ))),
        }
    }

    /// The most clipboard sharing a desktop may have: what policy fixed, or everything it allows.
    fn clipboard_most(&self) -> Clipboard {
        if !self.settings.bool("desktop.allow_clipboard") {
            return Clipboard::Off;
        }
        let r = self.settings.get("desktop.clipboard");
        if r.locked {
            Clipboard::from_setting(&self.settings.text("desktop.clipboard"))
        } else {
            Clipboard::Both
        }
    }

    /// Everything decided about a host's desktop before it connects.
    pub fn desktop_plan(&self, h: &Host, o: &Options) -> Result<Plan> {
        let kind = Kind::of(h.protocol)
            .ok_or_else(|| Error::Unsupported(format!("{} is not a remote desktop", h.protocol.id())))?;
        let s = &self.settings;
        let choice = |key: &str| self.host_choice(h, key);
        let most = self.clipboard_most();
        let mut plan = Plan::new(kind);
        plan.resolution = crate::desktop::parse_resolution(&choice(host_keys::RESOLUTION)).unwrap_or(None);
        plan.scaling = Scaling::from_setting(&choice(host_keys::SCALING));
        plan.clipboard_most = most;
        plan.clipboard = Clipboard::from_setting(&choice(host_keys::CLIPBOARD)).within(most);
        plan.view_only = o.read_only.unwrap_or(false);
        plan.reconnect = self.decided(o.reconnect, "desktop.auto_reconnect");
        plan.max_delay = u64::try_from(s.int("ssh.reconnect_max_delay_secs")).unwrap_or(30);
        plan.timeout =
            Duration::from_secs(u64::try_from(s.int("desktop.connect_timeout_seconds")).unwrap_or(20));
        plan.require_encryption = s.bool("desktop.require_encryption");
        plan.require_nla = s.bool("desktop.rdp_require_nla");
        plan.require_verified = s.bool("desktop.require_certificate_verification");
        plan.domain = h.extra.get(host_keys::DOMAIN).filter(|d| !d.trim().is_empty()).cloned();
        plan.color_depth = choice(host_keys::RDP_COLOR_DEPTH).parse().unwrap_or(32);
        plan.quality = Quality::from_setting(&choice(host_keys::RDP_QUALITY));
        plan.vnc_depth = Depth::from_setting(&choice(host_keys::VNC_COLOR_DEPTH));
        plan.vnc_encoding = Encoding::from_setting(&choice(host_keys::VNC_ENCODING));
        plan.keep_meta = s.bool("desktop.keep_windows_key_local");
        Ok(plan)
    }

    /// Opens a host's remote desktop in Shellglow's own client. `pane` is the size it will be shown at, in
    /// pixels, and the scale in percent.
    pub fn open_desktop(&self, host: &str, pane: (u16, u16, u32)) -> Result<Arc<Desktop>> {
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        if self.desktop_client(&h)? != Client::Embedded {
            return Err(Error::Denied("this desktop opens in the system's program".into()));
        }
        let o = hosts::effective(&h, &self.groups());
        let plan = self.desktop_plan(&h, &o)?;
        let title = if h.label.is_empty() { h.address.clone() } else { h.label.clone() };
        let (me, host_id, protocol) = (self.me.clone(), h.id.clone(), h.protocol);
        let tell: crate::live::Tell = Arc::new(move |id, n| {
            if let Some(c) = me.upgrade() {
                // A session is evidence of whether its host answers (ADR 0028).
                if let Notice::State(s) = &n {
                    c.session_seen(&host_id, s);
                    if *s == State::Ready
                        && let Some(h) = c.workspace_host(&host_id)
                        && h.protocol == protocol
                    {
                        let at = c.now();
                        if !crate::managed::is_managed(&host_id) {
                            let _ = c.store.edit::<Host>(&host_id, "", |h| h.last_used = at);
                            c.tell(Event::Saved);
                        }
                        c.add_visit(crate::workspace::Visit {
                            id: h.id,
                            title: if h.label.is_empty() { h.address } else { h.label },
                            at,
                            desktop: Some(h.protocol),
                            ..Default::default()
                        });
                    }
                }
                c.tell(Event::Session(id.into(), n));
            }
        });
        let d = Desktop::new(&new_id(), &h.id, &title, plan, pane, tell)?;
        lock(&self.desktops).push(d.clone());
        self.run_desktop(d.clone())?;
        Ok(d)
    }

    /// Ends a desktop and forgets it.
    pub fn close_desktop(&self, id: &str) {
        if let Some(d) = self.desktop(id) {
            d.close();
        }
        lock(&self.desktops).retain(|d| d.id != id);
        lock(&self.waiting).retain(|(p, _)| p.session != id);
    }

    /// Ends a desktop's session and keeps its pane, which can connect again. It isn't connected again by
    /// itself: the person ended it.
    pub fn disconnect_desktop(&self, id: &str) {
        let Some(d) = self.desktop(id) else { return };
        // Whatever was connecting, connected or waiting to try again stops at its next step.
        d.runs.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if let Some(worker) = lock(&d.worker).as_ref() {
            worker.abort();
        }
        d.detach();
        lock(&self.waiting).retain(|(p, _)| p.session != id);
        d.set_state(State::Ended(String::new()));
    }

    /// Connect again, in the same pane.
    pub fn reconnect_desktop(&self, id: &str) -> Result<()> {
        let d = self.desktop(id).ok_or_else(|| Error::NotFound("that desktop".into()))?;
        // Asked twice in a row: one is enough.
        if !matches!(d.state(), State::Ended(_) | State::Retrying(_)) {
            return Ok(());
        }
        self.run_desktop(d)
    }

    /// The app locked: no key stays down on a remote computer, and nothing copied there is kept.
    pub(crate) fn desktops_locked(&self) {
        for d in self.desktops() {
            d.locked();
        }
    }

    fn run_desktop(&self, d: Arc<Desktop>) -> Result<()> {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        let core = self.arc()?;
        d.set_state(State::Connecting(String::new()));
        let turn = d.runs.fetch_add(1, AcqRel) + 1;
        let stale = move |d: &Desktop| d.is_closed() || d.runs.load(Acquire) != turn;
        let owner = d.clone();
        let mut slot = lock(&owner.worker);
        let previous = slot.take();
        *slot = Some(self.runtime.spawn(async move {
            if let Some(previous) = previous {
                previous.abort();
                let _ = previous.await;
            }
            let (mut attempt, mut worked, mut quick) = (0u32, false, 0u32);
            loop {
                if stale(&d) {
                    return;
                }
                d.set_state(State::Connecting(String::new()));
                let started = Instant::now();
                let connected = tokio::select! {
                    r = core.connect_desktop(&d, worked) => r,
                    // The pane was closed meanwhile.
                    () = d.until_closed() => return,
                };
                if stale(&d) {
                    return;
                }
                let why = match connected {
                    Ok((remote, mut events)) => {
                        if core.host(&d.host).is_none_or(|h| Kind::of(h.protocol) != Some(d.kind)) {
                            remote.close();
                            d.set_state(State::Ended(Error::NotFound("that host".into()).to_string()));
                            return;
                        }
                        worked = true;
                        d.attach(remote);
                        let next = loop {
                            let event = tokio::select! {
                                e = events.recv() => e,
                                () = d.until_closed() => return,
                            };
                            if stale(&d) {
                                return;
                            }
                            match event.map_or(Next::Over(Some(ended::LOST.into())), |e| d.heard(e)) {
                                Next::Stay => {}
                                // A server that keeps asking is shown at the size it has instead.
                                Next::Remake if quick >= MAX_QUICK_REMAKES => {}
                                next => break next,
                            }
                        };
                        d.detach();
                        match next {
                            Next::Remake => {
                                quick = if started.elapsed() < QUICK { quick + 1 } else { 0 };
                                continue;
                            }
                            // The server ended it itself: connecting again would only undo that.
                            Next::Ended(why) => {
                                d.set_state(State::Ended(why));
                                return;
                            }
                            Next::Over(None) | Next::Stay => {
                                d.set_state(State::Ended(String::new()));
                                return;
                            }
                            Next::Over(Some(why)) => why,
                        }
                    }
                    // A connection that worked before and can't be made now may come back.
                    Err(Error::Connect(why)) if worked => why,
                    Err(e) => {
                        d.set_state(State::Ended(e.to_string()));
                        return;
                    }
                };
                if stale(&d) {
                    return;
                }
                if !d.plan().reconnect {
                    d.set_state(State::Ended(why));
                    return;
                }
                if started.elapsed() > Duration::from_secs(60) {
                    attempt = 0;
                }
                let wait = backoff(attempt, d.plan().max_delay);
                attempt += 1;
                d.set_state(State::Retrying(wait));
                for _ in 0..wait * 10 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    // Closed, or connected again by hand.
                    if stale(&d) {
                        return;
                    }
                }
            }
        }));
        Ok(())
    }

    async fn connect_desktop(&self, d: &Desktop, again: bool) -> Result<Connected> {
        let h = self.host(&d.host).ok_or_else(|| Error::NotFound("that host".into()))?;
        // Policy may have changed since the pane was opened.
        if self.desktop_client(&h)? != Client::Embedded {
            return Err(Error::Denied("your organisation turned this off".into()));
        }
        let o = hosts::effective(&h, &self.groups());
        let plan = self.desktop_plan(&h, &o)?;
        if plan.kind != d.kind {
            return Err(Error::Invalid("the desktop protocol changed; reopen the host".into()));
        }
        let context = (
            h.address.clone(),
            o.clone(),
            plan.domain.clone(),
            self.settings.bool("desktop.allow_saved_passwords"),
        );
        {
            let mut previous = lock(&d.sign_in_context);
            if previous.as_ref() != Some(&context) {
                *lock(&d.typed) = None;
                *previous = Some(context);
            }
        }
        d.set_title(if h.label.is_empty() { &h.address } else { &h.label });
        d.apply_plan(plan);
        match d.kind {
            Kind::Vnc => self.connect_vnc_desktop(d, &h, &o, again).await,
            Kind::Rdp => self.connect_rdp_desktop(d, &h, &o, again).await,
        }
    }

    /// A stream to a desktop's server: not waiting for ever on a silent one, a jump host or a proxy, except
    /// while the person is being asked something.
    async fn reach_desktop(
        &self,
        d: &Desktop,
        h: &Host,
        o: &Options,
        again: bool,
    ) -> Result<tnet::BoxStream> {
        let port = o.port.unwrap_or(h.protocol.default_port());
        let limit = if again { RECONNECT_TIMEOUT } else { CONNECT_TIMEOUT };
        let stream = self.in_time(self.reach(h, o, port), &d.id, &h.address, limit).await?;
        Ok(Box::new(stream))
    }

    /// A host's saved password, unless policy says a desktop never uses one (ADR 0040 §8).
    async fn saved_password(&self, o: &Options) -> Result<Option<Secret>> {
        if !self.settings.bool("desktop.allow_saved_passwords") {
            return Ok(None);
        }
        self.secret_opt(o.password.as_ref()).await
    }

    async fn connect_vnc_desktop(
        &self,
        d: &Desktop,
        h: &Host,
        o: &Options,
        again: bool,
    ) -> Result<Connected> {
        let plan = d.plan();
        let tunnelled = o.jump.as_ref().is_some_and(|j| !j.is_empty());
        let user = o.username.clone().unwrap_or_default();
        let typed = lock(&d.typed).as_ref().map(|(_, p)| p.clone());
        let mut password = match typed {
            Some(p) => Some(p),
            None => self.saved_password(o).await?,
        };
        let mut asked = 0;
        loop {
            let stream = self.reach_desktop(d, h, o, again).await?;
            let mut v = VncOptions::new(&h.address);
            v.username.clone_from(&o.username);
            v.password.clone_from(&password);
            v.view_only = d.is_view_only();
            v.tls = tnet::Tls::new(None).ok();
            // An SSH tunnel is the protection then; the VNC inside it may be plain.
            let once_encrypted = h.extra.get(VNC_ENCRYPTED).is_some_and(|x| x == "true");
            v.require_encryption = once_encrypted || (plan.require_encryption && !tunnelled);
            v.timeout = plan.timeout;
            v.depth = plan.vnc_depth;
            v.encoding = plan.vnc_encoding;
            v.screen = Some(d.screen().clone());
            match connect_vnc(stream, v, tunnelled).await {
                Ok((remote, events)) => {
                    let exposure = remote.security().exposure;
                    if plan.require_encryption && !exposure.is_private() {
                        remote.close();
                        return Err(Error::Denied(format!(
                            "{} doesn't encrypt its sessions, and encryption is required",
                            h.address
                        )));
                    }
                    if exposure == crate::desktop::Exposure::Encrypted && !once_encrypted {
                        self.note_vnc_encrypted(&h.id, &self.basis(h))?;
                    }
                    if asked > 0
                        && let Some(p) = password
                    {
                        *lock(&d.typed) = Some((user, p));
                    }
                    return Ok((remote, events));
                }
                Err(Error::Auth(_)) if asked < MAX_ASKS => {
                    let q =
                        Question::Password { user: user.clone(), host: h.address.clone(), retry: asked > 0 };
                    asked += 1;
                    password = match self.prompter(&d.id).ask(q).await {
                        Answer::Text(v) => Some(v.into_iter().next().ok_or(Error::Cancelled)?),
                        _ => return Err(Error::Cancelled),
                    };
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn connect_rdp_desktop(
        &self,
        d: &Desktop,
        h: &Host,
        o: &Options,
        again: bool,
    ) -> Result<Connected> {
        let plan = d.plan();
        let port = o.port.unwrap_or(h.protocol.default_port());
        let may_save = self.settings.bool("desktop.allow_saved_passwords");
        let typed = lock(&d.typed).clone();
        let (mut user, mut password) = match typed {
            Some((user, password)) => (user, Some(password)),
            None => (o.username.clone().unwrap_or_default(), self.saved_password(o).await?),
        };
        let mut asked = 0;
        let mut save = false;
        loop {
            // RDP signs in with a name and a password: what is missing is asked for before connecting.
            let secret = match password.clone() {
                Some(p) if !user.trim().is_empty() => p,
                _ => {
                    if asked >= MAX_ASKS {
                        return Err(Refused::password(&user, &h.address).into());
                    }
                    let q = Question::SignIn {
                        host: h.address.clone(),
                        port,
                        user: user.clone(),
                        retry: asked > 0,
                    };
                    asked += 1;
                    let Answer::Text(v) = self.prompter(&d.id).ask(q).await else {
                        return Err(Error::Cancelled);
                    };
                    let mut v = v.into_iter();
                    user = v.next().map(|s| s.expose().trim().to_string()).unwrap_or_default();
                    let typed = v.next().ok_or(Error::Cancelled)?;
                    save = may_save && v.next().is_some_and(|s| s.expose() == "save");
                    if user.is_empty() {
                        return Err(Error::Cancelled);
                    }
                    typed
                }
            };
            // `DOMAIN\name` names the domain itself.
            let (domain, name) = match user.split_once('\\') {
                Some((domain, name)) if !domain.is_empty() && !name.is_empty() => {
                    (Some(domain.to_string()), name.to_string())
                }
                _ => (plan.domain.clone(), user.clone()),
            };
            let stream = self.reach_desktop(d, h, o, again).await?;
            let (width, height, scale) = d.wanted();
            let mut r = RdpOptions::new(&h.address, &name, secret.clone());
            r.port = port;
            r.domain = domain;
            (r.width, r.height, r.scale) = (width, height, scale);
            r.color_depth = plan.color_depth;
            r.quality = plan.quality;
            r.require_nla = plan.require_nla;
            r.clipboard = plan.clipboard_most;
            r.timeout = plan.timeout;
            r.screen = Some(d.screen().clone());
            let judge = Pins { core: self, session: d.id.clone(), only_trusted: plan.require_verified };
            match rdp::connect(stream, r, &judge).await {
                Ok(connected) => {
                    if asked > 0 {
                        *lock(&d.typed) = Some((user.clone(), secret.clone()));
                    }
                    if save && let Ok(core) = self.arc() {
                        let (host, title) = (h.id.clone(), d.title());
                        // What it connected with: the host may be edited before this is kept.
                        let from = self.basis(h);
                        self.runtime.spawn(async move {
                            match core.keep_desktop_sign_in(&host, &from, user, secret).await {
                                Ok(()) => core.tell(Event::Toast(super::Toast::Done(title))),
                                Err(e) => {
                                    core.tell(Event::Toast(super::Toast::Error(crate::words::plain(&e))))
                                }
                            }
                        });
                    }
                    return Ok(connected);
                }
                // Refused: asked again, never tried again with what was refused.
                Err(Error::Auth(_)) if asked < MAX_ASKS => {
                    password = None;
                    *lock(&d.typed) = None;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Keep the name and password typed for a saved host's desktop, as the person asked, while the host still
    /// reaches the server and signs in the way it did when it connected (`from`).
    async fn keep_desktop_sign_in(
        &self,
        host: &str,
        from: &hosts::Basis,
        user: String,
        password: Secret,
    ) -> Result<()> {
        let now = self.store.get::<Host>(host)?.ok_or_else(|| Error::NotFound("that host".into()))?;
        if !from.same_sign_in(&self.basis(&now)) {
            return Err(super::changed_while_connecting());
        }
        let r = self.keep_secret("password", password).await?;
        let kept = self.keep_found(host, from, true, |h| {
            h.options.username = Some(user);
            h.options.password = Some(r);
        })?;
        if !kept {
            return Err(super::changed_while_connecting());
        }
        Ok(())
    }

    /// A VNC server was found to encrypt its sessions: from then on its host asks for that every time. Noted on the
    /// host as it is saved now, and only while it still reaches the server that was found to (`from`): a host
    /// edited meanwhile to reach another server isn't told so. Nothing for a host that isn't saved.
    pub(crate) fn note_vnc_encrypted(&self, host: &str, from: &hosts::Basis) -> Result<()> {
        match self.keep_found(host, from, false, |h| {
            h.extra.insert(VNC_ENCRYPTED.into(), "true".into());
        }) {
            Ok(_) | Err(Error::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// Decides about RDP certificates the system doesn't trust: the ones a person accepted before pass, a new
/// one is asked about, and one that changed is asked about again, saying so (ADR 0040 §3).
struct Pins<'a> {
    core: &'a Core,
    session: Id,
    only_trusted: bool,
}

impl Judge for Pins<'_> {
    fn certificate<'a>(&'a self, shown: &'a Shown) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if self.only_trusted {
                return Err(Error::HostKey(format!(
                    "{}: its certificate isn't trusted by this computer ({}), and only trusted ones are accepted",
                    shown.host, shown.reason
                )));
            }
            let store = &self.core.store;
            let previous = match store.check(&shown.host, shown.port, RDP_CERTIFICATE, &shown.fingerprint) {
                Known::Yes => return Ok(()),
                Known::New => None,
                Known::Changed(_) => Some(
                    store
                        .known_key(&shown.host, shown.port, RDP_CERTIFICATE)
                        .unwrap_or_else(|| "unknown".into()),
                ),
                Known::Unreadable => {
                    return Err(Error::Store("the list of known servers can't be read".into()));
                }
            };
            let q = Question::HostKey {
                host: format!("{}:{}", shown.host, shown.port),
                algorithm: "RDP certificate, SHA-256".into(),
                fingerprint: shown.fingerprint.clone(),
                previous,
            };
            match self.core.prompter(&self.session).ask(q).await {
                Answer::Trust => store.remember(&shown.host, shown.port, RDP_CERTIFICATE, &shown.fingerprint),
                Answer::Once => Ok(()),
                _ => Err(Error::Cancelled),
            }
        })
    }
}

/// A remote computer that isn't there: what pictures of the window show as a remote desktop.
struct Pretend;

impl Remote for Pretend {
    fn send(&self, _input: crate::desktop::Input) -> Result<()> {
        Ok(())
    }
    fn security(&self) -> crate::desktop::Security {
        crate::desktop::Security {
            kind: Kind::Rdp,
            exposure: crate::desktop::Exposure::Encrypted,
            protection: "TLS 1.3".into(),
            nla: Some(true),
            fingerprint: None,
            pinned: false,
        }
    }
    fn name(&self) -> String {
        String::new()
    }
    fn resizes(&self) -> bool {
        false
    }
    fn close(&self) {}
}

impl Core {
    /// A made-up remote desktop for a saved host, showing what `paint` draws: only for pictures of the window.
    /// Nothing connects anywhere.
    pub fn desktop_example(
        &self,
        host: &str,
        (width, height): (u16, u16),
        paint: impl FnOnce(&mut crate::desktop::Frame),
    ) -> Result<Arc<Desktop>> {
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let kind = Kind::of(h.protocol).ok_or_else(|| Error::NotFound("that desktop".into()))?;
        let mut plan = Plan::new(kind);
        plan.resolution = Some((width, height));
        plan.scaling = Scaling::Fit;
        let me = self.me.clone();
        let tell: crate::live::Tell = Arc::new(move |id, n| {
            if let Some(c) = me.upgrade() {
                c.tell(Event::Session(id.into(), n));
            }
        });
        let title = if h.label.is_empty() { h.address.clone() } else { h.label.clone() };
        let d = Desktop::new(&new_id(), &h.id, &title, plan, (width, height, 100), tell)?;
        {
            let mut frame = d.screen().lock();
            paint(&mut frame);
        }
        d.screen().damage(crate::desktop::Rect { x: 0, y: 0, width, height });
        lock(&self.desktops).push(d.clone());
        d.attach(Arc::new(Pretend));
        Ok(d)
    }
}
