// SPDX-License-Identifier: GPL-3.0-only
//! Assist in the engine (ADR 0032): which app, which hosts, keys, the work each tab does off the window's thread,
//! and the record of every request.

use super::Core;
use crate::access::{Event as Audited, NewEntry};
use crate::assist::context::{self, Facts, Names};
use crate::assist::provider::{AssistProvider, CODEX, Call, GEMINI, Kind, Models, Providers, Reply, Status};
use crate::assist::screen::{self, Quiet};
use crate::assist::{
    Assist, Ghost, KeyOutcome, Level, Missing, Overlay, Pressed, Shown, Slot, Toggle, TurnOn, View, Why,
    both, completion, fits, remark,
};
use crate::live::Live;
use crate::terminal::input::{Key, Mods};
use crate::{Error, Result};
use shellglow_policy::Value;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError, Weak};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The hosts Assist is on for, by id (the local terminal is [`LOCAL`]).
const HOSTS: &str = "assist.hosts";
/// The local terminal, as a host.
pub const LOCAL: &str = "local";
/// Output must have stopped this long for a line to be a prompt, when the shell sends no marks.
const QUIET: Duration = Duration::from_millis(150);
/// How long typing must pause before an app is asked, at the least: what a key the screen doesn't show yet, or
/// Tab, always gets.
const PAUSE: Duration = Duration::from_millis(300);
/// The same for an app asked for both together, which keeps running between requests.
const SHORT_PAUSE: Duration = Duration::from_millis(150);
/// Nothing is asked for a line shorter than this.
const SHORTEST: usize = 2;

/// Operating systems that are network devices: their CLIs take `?` as help.
const DEVICES: [&str; 6] = ["cisco", "junos", "juniper", "arista", "mikrotik", "network"];

/// What the person chose: the app, its model and effort.
struct Choice {
    app: Arc<dyn AssistProvider>,
    model: String,
    effort: String,
    /// Told to answer without thinking first.
    quick: bool,
}

/// What a request is about, read from the screen once (ADR 0032 §7).
struct Asking {
    call: Call,
    before: String,
    /// What is typed after the prompt.
    input: String,
    col: usize,
    row: usize,
    host: String,
    generation: u64,
}

/// What keeps the app chosen from answering, as far as can be told without asking it anything.
async fn missing(c: &Choice) -> Option<Missing> {
    let status = c.app.detect().await;
    if !status.installed {
        return Some(Missing::NotFound);
    }
    if status.signed_in == Some(false) {
        return Some(Missing::SignedOut);
    }
    // An app that lists its models has no choice of its own; a name without a tag means its latest. An empty list
    // says nothing about a model typed by hand.
    if let Models::Listed(all) = c.app.models().await {
        let latest = format!("{}:latest", c.model);
        let has = all.is_empty() || all.iter().any(|m| *m == c.model || *m == latest);
        if c.model.is_empty() || !has {
            return Some(Missing::NoModel);
        }
    }
    None
}

/// How a round ended.
enum Round {
    Done,
    /// A key came while it waited or asked: start again.
    Woken,
    Closed,
}

impl Core {
    /// The AI apps Assist may use. None until set: tests and pictures never start a real app.
    pub fn set_assist_providers(&self, p: Providers) {
        *self.assist.providers.write().unwrap_or_else(PoisonError::into_inner) = p;
        self.assist_refresh();
    }
    /// The real apps, each run in an empty folder of the profile's.
    pub fn use_system_assist_apps(&self) {
        self.set_assist_providers(crate::assist::apps::system(&self.profile().join("assist")));
    }
    fn assist_app(&self, id: &str) -> Option<Arc<dyn AssistProvider>> {
        self.assist.providers.read().unwrap_or_else(PoisonError::into_inner).get(id)
    }

    /// The app chosen, if one is and the organisation allows it and its model.
    fn assist_choice(&self) -> std::result::Result<Choice, TurnOn> {
        let app = self.settings.text("ai_assist.provider");
        if app.is_empty() || app == "none" {
            return Err(TurnOn::NeedsSetup);
        }
        if !self.settings.list("ai_assist.allowed_providers").contains(&app) {
            return Err(TurnOn::Off);
        }
        let model = self.settings.text("ai_assist.model");
        let named = format!("{app}:{}", if model.is_empty() { "default" } else { &model });
        if !self.settings.list("ai_assist.allowed_models").iter().any(|p| fits(p, &named)) {
            return Err(TurnOn::Off);
        }
        let app = self.assist_app(&app).ok_or(TurnOn::NeedsSetup)?;
        let effort = self.settings.text("ai_assist.effort");
        Ok(Choice { app, model, effort, quick: self.settings.bool("ai_assist.answer_quickly") })
    }

    /// Read the settings again: whether Assist may act at all.
    pub(super) fn assist_refresh(&self) {
        let on = self.settings.bool("ai_assist.enabled")
            && !self.assist_stopped()
            && (self.settings.bool("ai_assist.autocomplete") || self.settings.bool("ai_assist.remarks"))
            && self.assist_choice().is_ok();
        self.assist.live.store(on, Ordering::Release);
        if !on {
            self.assist.clear_all();
        }
        for s in self.sessions() {
            self.assist_fit(&s);
            s.assist_changed();
        }
    }

    /// Keep a terminal's last row free while remarks are on for its host, or give it back (ADR 0032 §5). Nobody
    /// types in a view of a program's commands, so none shows there.
    pub(super) fn assist_fit(&self, live: &Live) {
        live.keep_row(|| {
            self.assist.live.load(Ordering::Acquire)
                && self.settings.bool("ai_assist.remarks")
                && self.assist_host_on(&host_of(live))
                && !live.is_view()
        });
    }

    /// One line in the record of AI use. False when it couldn't be written: a request it is about must not go.
    fn assist_record(&self, e: NewEntry) -> bool {
        self.gate().and_then(|g| g.audit().record(e)).is_ok()
    }
    /// The line that lets a request go. When it can't be written, nothing is asked (fail closed), and Settings ›
    /// Assist says why.
    fn assist_record_allowed(&self, e: NewEntry) -> Result<()> {
        if self.assist_record(e) {
            return Ok(());
        }
        let why = "the record of AI use can't be written, so nothing is asked".to_string();
        *self.assist.problem.lock().unwrap_or_else(PoisonError::into_inner) = Some(why.clone());
        Err(Error::Denied(why))
    }
    fn assist_call_id(&self) -> u64 {
        self.assist.calls.fetch_add(1, Ordering::Relaxed)
    }
    fn assist_control(&self, what: &str, detail: String) {
        let mut e = NewEntry::new(self.assist_call_id(), Audited::Control, "assist", what);
        e.detail = Some(detail);
        let _ = self.assist_record(e);
    }

    /// The organisation no longer allows the app or model chosen: Assist goes off, once, with a line in the record.
    /// True when it was just turned off, so the window can say so.
    pub fn assist_policy_check(&self) -> bool {
        let r = self.settings.get("ai_assist.enabled");
        if !r.as_bool() || !matches!(self.assist_choice(), Err(TurnOn::Off)) {
            return false;
        }
        if self.settings.set("ai_assist.enabled", Value::Bool(false)).is_err() {
            return false;
        }
        self.assist_control("policy", "the app or model chosen isn't allowed: AI Assist turned off".into());
        self.assist_stop_apps();
        self.assist_refresh();
        true
    }

    /// The robot button's state on a tab (or with no tab). A host Assist isn't on for is off there: pressing the
    /// button chooses it.
    pub fn assist_toggle(&self, session: Option<&str>) -> Toggle {
        let r = self.settings.get("ai_assist.enabled");
        if r.locked && !r.as_bool() {
            return Toggle::Unavailable(Why::Policy);
        }
        // The kill switch outranks the person's own switch until AI access is turned on again (ADR 0032 §1).
        if self.assist_stopped() {
            return Toggle::Unavailable(Why::Stopped);
        }
        if !r.as_bool() {
            return Toggle::Off;
        }
        if matches!(self.assist_choice(), Err(TurnOn::Off)) {
            return Toggle::Unavailable(Why::AppNotAllowed);
        }
        if let Some(live) = session.and_then(|id| self.session(id))
            && !self.assist_host_on(&host_of(&live))
        {
            return Toggle::Off;
        }
        Toggle::On
    }

    /// The robot button (or its shortcut) pressed on a tab. With hosts chosen one by one, on adds the tab's host to
    /// the list (turning Assist on if it was off) and off takes it out: the press is the person's explicit choice
    /// of that host, which is what `ai_assist.per_host_opt_in` asks for, also when policy requires it (ADR 0032
    /// §6). Without a list it turns Assist on or off. Where policy decides, nothing changes.
    ///
    /// Before it goes on, the app chosen is looked at: one that can't answer leaves everything as it was. That can
    /// take seconds, so never wait for it on the window's thread. Off is at once.
    pub async fn assist_press(&self, session: Option<&str>) -> Result<Pressed> {
        let listed = self.settings.bool("ai_assist.per_host_opt_in");
        let host = session.and_then(|id| self.session(id)).map(|live| host_of(&live)).filter(|_| listed);
        if self.assist_toggle(session) == Toggle::Off {
            match self.assist_choice() {
                Err(TurnOn::NeedsSetup) => return Ok(Pressed::NeedsSetup(Missing::NoApp)),
                Err(_) => return Ok(Pressed::Refused(Why::AppNotAllowed)),
                Ok(c) => {
                    if let Some(missing) = missing(&c).await {
                        return Ok(Pressed::NeedsSetup(missing));
                    }
                }
            }
            // Turned on some other way while the app was looked at: this press was to turn it on, not off.
            if self.assist_toggle(session) == Toggle::On {
                return Ok(Pressed::On);
            }
        }
        // Read again: policy or the kill switch may have come while the app was looked at.
        match self.assist_toggle(session) {
            Toggle::Unavailable(why) => Ok(Pressed::Refused(why)),
            Toggle::On => {
                match host {
                    Some(h) => self.set_assist_host(&h, false)?,
                    None => self.change_setting("ai_assist.enabled", Value::Bool(false))?,
                }
                Ok(Pressed::Off)
            }
            Toggle::Off => {
                match self.assist_choice() {
                    Err(TurnOn::NeedsSetup) => return Ok(Pressed::NeedsSetup(Missing::NoApp)),
                    Err(_) => return Ok(Pressed::Refused(Why::AppNotAllowed)),
                    Ok(_) => {}
                }
                if let Some(h) = host {
                    self.set_assist_host(&h, true)?;
                }
                if !self.settings.bool("ai_assist.enabled") {
                    self.change_setting("ai_assist.enabled", Value::Bool(true))?;
                }
                Ok(Pressed::On)
            }
        }
    }

    /// Turn Assist on or off (the robot button, its shortcut). With no app chosen it stays off and Settings ›
    /// Assist should open.
    pub fn assist_turn_on(&self, on: bool) -> Result<TurnOn> {
        if on && let Err(why) = self.assist_choice() {
            return Ok(why);
        }
        self.change_setting("ai_assist.enabled", Value::Bool(on))?;
        Ok(if on { TurnOn::On } else { TurnOn::Off })
    }

    /// The hosts Assist is on for.
    pub fn assist_hosts(&self) -> Vec<String> {
        self.store.setting::<Vec<String>>(HOSTS).ok().flatten().unwrap_or_default()
    }
    /// Turn Assist on or off for a host ([`LOCAL`] for the local terminal).
    pub fn set_assist_host(&self, host: &str, on: bool) -> Result<()> {
        let mut all = self.assist_hosts();
        let had = all.iter().any(|h| h == host);
        if had == on {
            return Ok(());
        }
        if on {
            all.push(host.into());
        } else {
            all.retain(|h| h != host);
        }
        self.store.set_setting(HOSTS, &all)?;
        // Off for the host: what its tabs show goes at once, and their requests in flight are given up.
        if !on {
            for s in self.sessions().iter().filter(|s| host_of(s) == host) {
                self.assist.clear(&s.id);
            }
        }
        self.assist_control(if on { "host_on" } else { "host_off" }, host.into());
        self.assist_refresh();
        Ok(())
    }
    /// Whether Assist works on this host.
    pub fn assist_host_on(&self, host: &str) -> bool {
        !self.settings.bool("ai_assist.per_host_opt_in") || self.assist_hosts().iter().any(|h| h == host)
    }

    /// A setting of Assist's changed.
    pub(crate) fn assist_setting_changed(&self, key: &str) {
        let value = self.settings.get(key).value;
        let shown = match &value {
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Str(s) => s.clone(),
            Value::List(l) => l.join(","),
        };
        if matches!(
            key,
            "ai_assist.enabled"
                | "ai_assist.provider"
                | "ai_assist.model"
                | "ai_assist.effort"
                | "ai_assist.answer_quickly"
                | "ai_assist.log_content"
                | "ai_assist.autocomplete"
                | "ai_assist.remarks"
        ) {
            self.assist_control(key.trim_start_matches("ai_assist."), shown);
        }
        if matches!(key, "ai_assist.enabled" | "ai_assist.provider" | "ai_assist.model" | "ai_assist.effort")
        {
            // A long-lived app ends, so the next request starts it with what was chosen.
            self.assist_stop_apps();
            *self.assist.problem.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        self.assist_refresh();
    }

    fn assist_stop_apps(&self) {
        for p in self.assist.providers.read().unwrap_or_else(PoisonError::into_inner).all() {
            p.stop();
        }
    }

    /// Whether the kill switch stopped AI use: Assist acts as off, whatever its own switch says, until AI access
    /// is turned on again.
    fn assist_stopped(&self) -> bool {
        self.gate.get().is_some_and(|g| g.killed())
    }

    /// The kill switch: every request stops, the apps end, and Assist stays off (ADR 0032 §1).
    pub(crate) fn assist_kill(&self) {
        self.assist.live.store(false, Ordering::Release);
        // Refused only where policy has it off already.
        let _ = self.stay_off("ai_assist.enabled");
        self.assist_stop_apps();
        self.assist_control("enabled", "false (kill switch)".into());
        self.assist_refresh();
    }

    /// Typing goes to several panes at once (broadcast): Assist keeps quiet meanwhile, since what it would
    /// type goes to one pane only (ADR 0032 §4).
    pub fn assist_broadcasting(&self, on: bool) {
        if self.assist.broadcasting.swap(on, Ordering::AcqRel) == on {
            return;
        }
        if on {
            self.assist.clear_all();
            for s in self.sessions() {
                s.assist_changed();
            }
        }
    }
    /// Whether Assist may act now: on, and typing goes to one pane.
    fn assist_acts(&self) -> bool {
        self.assist.live.load(Ordering::Acquire) && !self.assist.broadcasting.load(Ordering::Acquire)
    }
    /// Until Assist may no longer act: turned off, the kill switch, or typing going to several panes.
    async fn assist_halted(&self) {
        loop {
            let told = self.assist.halted.notified();
            tokio::pin!(told);
            // Listening before the check, so a change in between isn't missed.
            told.as_mut().enable();
            if !self.assist_acts() {
                return;
            }
            told.await;
        }
    }

    /// What went wrong with the last request, if anything.
    pub fn assist_problem(&self) -> Option<String> {
        self.assist.problem.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether an app is there and signed in. Never at start-up (ADR 0032 §7).
    pub async fn assist_detect(&self, app: &str) -> Status {
        match self.assist_app(app) {
            Some(p) => p.detect().await,
            None => Status::default(),
        }
    }
    pub async fn assist_models(&self, app: &str) -> Models {
        match self.assist_app(app) {
            Some(p) => p.models().await,
            None => Models::Free { presets: Vec::new() },
        }
    }
    pub async fn assist_efforts(&self, app: &str, model: &str) -> Vec<String> {
        match self.assist_app(app) {
            Some(p) => p.efforts(model).await,
            None => Vec::new(),
        }
    }
    /// One small request with the model chosen, to see that it answers (a model typed by hand). Sends no
    /// terminal text.
    pub async fn assist_try(&self) -> Result<()> {
        // Not while the organisation turned Assist off, nor after the kill switch.
        let r = self.settings.get("ai_assist.enabled");
        if r.locked && !r.as_bool() {
            return Err(Error::Denied("your organisation turned AI Assist off".into()));
        }
        if self.assist_stopped() {
            return Err(Error::Denied("the kill switch stopped AI use".into()));
        }
        let c = self.assist_choice().map_err(|_| Error::Invalid("choose an AI app first".into()))?;
        let call = Call {
            kind: Kind::Complete,
            model: c.model.clone(),
            effort: c.effort.clone(),
            quick: c.quick,
            text: Zeroizing::new("System: linux\nPrompt: $ \nTyped: ech\n".into()),
        };
        let id = self.assist_call_id();
        let mut e = NewEntry::new(id, Audited::Allowed, c.app.id(), Kind::Complete.tool());
        e.detail = Some(format!("test of {} {}", c.model, c.effort).trim().to_string());
        e.bytes = Some(call.text.len() as u64);
        self.assist_record_allowed(e)?;
        let r = c.app.ask(call).await;
        let mut e = NewEntry::new(
            id,
            if r.is_ok() { Audited::Finished } else { Audited::Failed },
            c.app.id(),
            Kind::Complete.tool(),
        );
        e.detail = Some("test".into());
        let _ = self.assist_record(e);
        match r? {
            Reply::Text(_) => Ok(()),
            Reply::UsedTool => Err(Error::Denied("the AI app tried to use a tool".into())),
        }
    }

    /// A key on a tab, before it goes to the terminal. Assist takes only its own keys, and only while what they
    /// act on shows; every other key passes untouched (ADR 0032 §4).
    pub fn assist_key(&self, id: &str, key: &Key, mods: Mods) -> KeyOutcome {
        let outcome = self.assist_shortcut(id, key, mods);
        if outcome == KeyOutcome::Pass {
            self.assist_typed(id, key, mods);
        }
        outcome
    }

    /// Only Assist's own keys, as [`Self::assist_key`] takes them, without counting any other key as typed: for a
    /// key the window drops rather than sends (a Command key on a Mac that nothing uses).
    pub fn assist_shortcut(&self, id: &str, key: &Key, mods: Mods) -> KeyOutcome {
        if !self.assist_acts() {
            return KeyOutcome::Pass;
        }
        let Some(live) = self.session(id) else { return KeyOutcome::Pass };
        let slot = self.assist.slot(id);
        let view = self.assist_view_of(&live, &slot);
        // Its keys are actions like any other (ADR 0033): as the Keyboard shortcuts page set them.
        let (keys, pressed) = (self.shortcuts(), crate::shortcuts::Chord::from_terminal(key, mods));
        let is = |action: &str| pressed.is_some() && keys.keys(action) == pressed;
        if let Some(g) = &view.ghost {
            let whole = is("assist.accept");
            let word = !whole && is("assist.accept_word");
            if whole || word {
                let text = if whole { g.text.clone() } else { screen::next_word(&g.text).to_string() };
                {
                    let mut st = Assist::state(&slot);
                    match (&mut st.ghost, word) {
                        (Some(shown), true) if text.len() < shown.text.len() => {
                            // The rest stays, once the screen shows the word.
                            shown.text = shown.text.get(text.len()..).unwrap_or_default().to_string();
                            shown.before.push_str(&text);
                            shown.col += crate::assist::width(&text);
                        }
                        _ => st.ghost = None,
                    }
                }
                let paste = live.with(|t| t.bracketed_paste());
                let bytes = if paste {
                    [b"\x1b[200~".as_slice(), text.as_bytes(), b"\x1b[201~".as_slice()].concat()
                } else {
                    text.into_bytes()
                };
                live.send(bytes);
                slot.touch();
                live.assist_changed();
                return KeyOutcome::Taken;
            }
        }
        if view.remark.is_some() && is("assist.dismiss") {
            Assist::state(&slot).remark = None;
            live.assist_changed();
            // Esc closes the remark and still reaches the terminal, so vi and other programs keep it. A key the
            // person chose for closing instead is Assist's alone.
            if !(*key == Key::Escape && mods == Mods::default()) {
                return KeyOutcome::Taken;
            }
        }
        KeyOutcome::Pass
    }

    /// A key that goes to the terminal without being one of Assist's: the suggestion goes, as after any typing.
    /// For a key that can't be Assist's (Control on a Mac, whose Assist keys are Command ones).
    pub fn assist_typed(&self, id: &str, key: &Key, mods: Mods) {
        if !self.assist_acts() {
            return;
        }
        let Some(live) = self.session(id) else { return };
        let slot = self.assist.slot(id);
        self.assist_noted_key(&live, &slot, key, mods);
    }

    /// A key that went to the terminal: the suggestion goes, and the tab's work starts again.
    fn assist_noted_key(&self, live: &Arc<Live>, slot: &Arc<Slot>, key: &Key, mods: Mods) {
        let device = self.assist_device(live, slot);
        let (area, mark) = live.with(|t| (t.input_area(), t.shell_mark().clone()));
        let quiet = live.quiet_for() >= QUIET;
        let changed = {
            let mut st = Assist::state(slot);
            let mut changed = st.ghost.take().is_some();
            match key {
                Key::Enter => {
                    let learned = st.learned.clone();
                    // A line typed with echo off is never remarked on, even when its command fails.
                    st.ran = screen::read(area.as_ref(), &mark, true, learned.as_deref(), device)
                        .ok()
                        .filter(|_| !st.echo_off)
                        .map(|l| l.input)
                        .filter(|i| !i.trim().is_empty());
                    st.learned = None;
                    st.echo_off = false;
                    st.probe = None;
                    st.failed = None;
                    changed |= st.remark.take().is_some();
                }
                Key::Tab => st.tab_at = Some(Instant::now()),
                Key::Text(_) if !mods.ctrl && !mods.alt => {
                    st.probe = area.as_ref().map(|a| (a.before.clone(), a.col));
                    if st.learned.is_none() && quiet {
                        st.learned = screen::learn(area.as_ref(), device);
                    }
                }
                _ => {}
            }
            changed
        };
        if changed {
            live.assist_changed();
        }
        slot.touch();
        self.assist_wake(live, slot);
    }

    /// A command ended on a tab: what was shown goes, and a failed one may get a remark.
    pub(crate) fn assist_command_done(&self, id: &str, code: Option<i32>) {
        if !self.assist_acts() {
            return;
        }
        let (Some(slot), Some(live)) = (self.assist.existing(id), self.session(id)) else { return };
        let remarks = self.settings.bool("ai_assist.remarks");
        {
            let mut st = Assist::state(&slot);
            let ran = st.ran.take();
            st.failed = match (ran, code) {
                (Some(r), Some(c)) if c != 0 && remarks => Some((r, c)),
                _ => None,
            };
            st.remark = None;
            st.ghost = None;
        }
        slot.touch();
        live.assist_changed();
        self.assist_wake(&live, &slot);
    }

    /// Close the remark (a click on it).
    pub fn assist_dismiss(&self, id: &str) {
        if let (Some(slot), Some(live)) = (self.assist.existing(id), self.session(id)) {
            let had = Assist::state(&slot).remark.take().is_some();
            if had {
                live.assist_changed();
            }
        }
    }

    /// What a tab shows of Assist now. Nothing at all unless something was asked for. The window doesn't use this: it
    /// places [`Self::assist_overlay`] on the terminal it draws its rows from.
    pub fn assist_view(&self, id: &str) -> View {
        match self.session(id) {
            Some(live) => {
                let overlay = self.assist_overlay(id);
                live.with(|t| overlay.place(t))
            }
            None => View::default(),
        }
    }

    /// What a tab would show of Assist, to be placed on the terminal (ADR 0032 §5). Read without holding the
    /// terminal.
    pub fn assist_overlay(&self, id: &str) -> Overlay {
        match (self.assist.existing(id), self.session(id)) {
            (Some(slot), Some(live)) if self.assist_acts() => self.assist_overlay_of(&live, &slot),
            _ => Overlay::default(),
        }
    }

    fn assist_view_of(&self, live: &Live, slot: &Slot) -> View {
        let overlay = self.assist_overlay_of(live, slot);
        live.with(|t| overlay.place(t))
    }

    fn assist_overlay_of(&self, live: &Live, slot: &Slot) -> Overlay {
        let (ghost, remark) = {
            let st = Assist::state(slot);
            if st.echo_off {
                return Overlay::default();
            }
            (st.ghost.clone(), st.remark.clone())
        };
        if ghost.is_none() && remark.is_none() {
            return Overlay::default();
        }
        // A host Assist was turned off for shows nothing of it, and its keys pass.
        if !self.assist_host_on(&host_of(live)) {
            return Overlay::default();
        }
        Overlay::new(ghost, remark)
    }

    /// Whether the tab's host is a network device. Looked up once for the tab (a store read, and for WSL a walk
    /// of the registry), never for each key.
    fn assist_device(&self, live: &Live, slot: &Slot) -> bool {
        *slot.device.get_or_init(|| {
            live.host
                .as_deref()
                .and_then(|h| self.host(h))
                .is_some_and(|h| DEVICES.contains(&h.os.to_lowercase().as_str()))
        })
    }

    /// Start the tab's work, if it isn't running, and wake it.
    fn assist_wake(&self, live: &Arc<Live>, slot: &Arc<Slot>) {
        slot.wake.notify_one();
        if !slot.working.swap(true, Ordering::AcqRel) {
            let me = self.me.clone();
            let (live, slot) = (live.clone(), slot.clone());
            self.runtime.spawn(async move { work(me, live, slot).await });
        }
    }

    /// Read the screen once for a request, or keep quiet (ADR 0032 §4).
    fn assist_read(
        &self,
        live: &Live,
        slot: &Slot,
        kind: Kind,
        choice: &Choice,
        wait: Duration,
    ) -> Option<Asking> {
        let host = host_of(live);
        // Turned off, by the person, policy or the kill switch, while this round waited.
        if !self.assist_acts() || !self.assist_host_on(&host) {
            return None;
        }
        let device = self.assist_device(live, slot);
        let generation = slot.generation.load(Ordering::Acquire);
        let lines = usize::try_from(self.settings.int("ai_assist.context_lines").clamp(0, 200)).unwrap_or(0);
        let (area, mark, scrolled, above) = live.with(|t| {
            let scrolled = t.offset() != 0 || t.has_selection();
            (t.input_area(), t.shell_mark().clone(), scrolled, t.lines_above(lines))
        });
        if scrolled {
            return None;
        }
        let quiet = live.quiet_for() >= QUIET;
        let mut st = Assist::state(slot);
        if st.echo_off {
            return None;
        }
        // A printable key the screen didn't show: echo is off, and stays off for this line.
        if let (Some((before, col)), Some(a)) = (st.probe.take(), area.as_ref())
            && a.before == before
            && a.col == col
            && quiet
        {
            st.echo_off = true;
            return None;
        }
        if st.tab_at.is_some_and(|t| t.elapsed() < wait) {
            return None;
        }
        if st.learned.is_none() && quiet {
            st.learned = screen::learn(area.as_ref(), device);
        }
        let line = match screen::read(area.as_ref(), &mark, quiet, st.learned.as_deref(), device) {
            Ok(l) => l,
            Err(Quiet::EchoOff) => {
                st.echo_off = true;
                return None;
            }
            Err(_) => return None,
        };
        let failed = if kind == Kind::Remark { st.failed.take() } else { None };
        drop(st);
        if failed.is_none() && line.input.trim().chars().count() < SHORTEST {
            return None;
        }
        let area = area?;
        let names = self.assist_names(live);
        let system = self.assist_system(live);
        let folder = live.folder();
        let facts = Facts {
            system: &system,
            folder: folder.as_deref(),
            above: &above,
            prompt: &line.prompt,
            input: &line.input,
            failed: failed.as_ref().map(|(c, code)| (c.as_str(), *code)),
        };
        let text = context::request(&facts, &names, self.secrets.as_ref());
        Some(Asking {
            call: Call {
                kind,
                model: choice.model.clone(),
                effort: choice.effort.clone(),
                quick: choice.quick,
                text,
            },
            before: area.before,
            input: line.input,
            col: area.col,
            row: area.row,
            host,
            generation,
        })
    }

    /// What identifies the host and the person, to be replaced before anything is sent.
    fn assist_names(&self, live: &Live) -> Names {
        let mut n = Names::default();
        if let Some(h) = live.host.as_deref().and_then(|h| self.host(h)) {
            n.hosts.push(h.label.clone());
            n.addresses.push(h.address.clone());
            n.hosts.extend(short_name(&h.address));
            let o = crate::hosts::effective(&h, &self.groups());
            if let Some(u) = o.username.filter(|u| !u.is_empty()) {
                n.homes.push(format!("/home/{u}"));
                n.homes.push(format!("/Users/{u}"));
                n.users.push(u);
            }
        }
        if let Some((user, _)) = crate::live::lock(&live.typed).as_ref() {
            n.users.push(user.clone());
        }
        for var in ["USER", "USERNAME", "LOGNAME"] {
            if let Ok(u) = std::env::var(var) {
                n.users.push(u);
            }
        }
        for var in ["COMPUTERNAME", "HOSTNAME", "USERDOMAIN"] {
            if let Ok(h) = std::env::var(var) {
                n.hosts.push(h);
            }
        }
        if let Some(home) = dirs::home_dir() {
            n.homes.push(home.to_string_lossy().into_owned());
        }
        n.homes.sort_by_key(|h| std::cmp::Reverse(h.len()));
        n
    }

    /// The system or shell, as already known (ADR 0029).
    fn assist_system(&self, live: &Live) -> String {
        match live.host.as_deref().and_then(|h| self.host(h)) {
            Some(h) if !h.os.is_empty() => h.os,
            Some(h) => h.protocol.id().to_string(),
            None => {
                let shell = live.shell.as_ref().map(|p| p.label.clone()).unwrap_or_default();
                format!("{} {shell}", std::env::consts::OS).trim().to_string()
            }
        }
    }

    /// Ask, wait, and show the answer if the screen is still what it was asked about.
    async fn assist_ask(&self, live: &Live, slot: &Slot, choice: &Choice, asking: Asking) -> Round {
        let app = choice.app.id();
        if !self.assist.may_ask(app, Instant::now()) {
            return Round::Done;
        }
        let kind = asking.call.kind;
        let id = self.assist_call_id();
        let log = self.settings.bool("ai_assist.log_content");
        let detail = format!("{} {}", choice.model, choice.effort).trim().to_string();
        let mut e = NewEntry::new(id, Audited::Allowed, app, kind.tool());
        e.host = Some(asking.host.clone());
        e.bytes = Some(asking.call.text.len() as u64);
        e.detail =
            Some(if log { format!("{detail}\n{}", asking.call.text.as_str()) } else { detail.clone() });
        if self.assist_record_allowed(e).is_err() {
            return Round::Done;
        }
        let end = |event, bytes: Option<u64>, extra: Option<&str>| {
            let mut e = NewEntry::new(id, event, app, kind.tool());
            e.host = Some(asking.host.clone());
            e.bytes = bytes;
            e.detail = Some(match extra.filter(|_| log) {
                Some(x) => format!("{detail}\n{x}"),
                None => detail.clone(),
            });
            e
        };
        // Turned off, or the kill switch, while the line above was written: the app isn't asked.
        if !self.assist_acts() {
            self.assist_record(end(Audited::Cancelled, None, None));
            return Round::Done;
        }
        // What ends the request comes first: an app is never started for a request already given up.
        let reply = tokio::select! {
            biased;
            () = self.assist_halted() => {
                self.assist_record(end(Audited::Cancelled, None, None));
                return Round::Done;
            }
            () = moved_on(slot, asking.generation) => {
                self.assist_record(end(Audited::Cancelled, None, None));
                return Round::Woken;
            }
            () = live.until_closed() => {
                self.assist_record(end(Audited::Cancelled, None, None));
                return Round::Closed;
            }
            r = choice.app.ask(asking.call) => r,
        };
        let text = match reply {
            Ok(Reply::Text(t)) => Zeroizing::new(t),
            Ok(Reply::UsedTool) => {
                let mut e = end(Audited::Failed, None, None);
                e.reason = Some("the AI app tried to use a tool".into());
                self.assist_record(e);
                return Round::Done;
            }
            Err(err) => {
                let mut e = end(Audited::Failed, None, None);
                e.reason = Some(err.to_string());
                self.assist_record(e);
                *self.assist.problem.lock().unwrap_or_else(PoisonError::into_inner) = Some(err.to_string());
                return Round::Done;
            }
        };
        *self.assist.problem.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // Stale: the screen moved on while the app thought (ADR 0032 §7).
        let now = live.with(|t| t.input_area());
        let fresh = slot.generation.load(Ordering::Acquire) == asking.generation
            && self.assist_acts()
            && self.assist_host_on(&asking.host)
            && now
                .as_ref()
                .is_some_and(|a| a.before == asking.before && a.col == asking.col && a.row == asking.row);
        if !fresh {
            self.assist_record(end(Audited::Cancelled, Some(text.len() as u64), None));
            return Round::Done;
        }
        // Kept only when the person asked for content, and cleaned as a request is: names, secrets and what the
        // redactor knows out (the record cleans every line again).
        let kept = log.then(|| context::clean(&text, &self.assist_names(live), self.secrets.as_ref()));
        self.assist_record(end(
            Audited::Finished,
            Some(text.len() as u64),
            kept.as_deref().map(String::as_str),
        ));
        let device = self.assist_device(live, slot);
        let mut st = Assist::state(slot);
        let (suggestion, note) = match kind {
            Kind::Complete => (Some(text.as_str()), None),
            Kind::Remark => (None, Some(text.as_str())),
            Kind::Both => {
                let (suggestion, note) = both(&text);
                (Some(suggestion), Some(note))
            }
        };
        // The remark first: a line with a mistake gets no suggestion, which would only mislead.
        if let Some(note) = note {
            let found = remark(note);
            if found.as_ref().is_some_and(|r| r.level == Level::Error) {
                st.ghost = st.ghost.take().filter(|g| g.before != asking.before);
            }
            st.remark = found.map(|r| Shown { remark: r, before: asking.before.clone() });
        }
        if let Some(suggestion) = suggestion {
            let s = completion(suggestion, &asking.input, device);
            // Nothing to add, an answer that isn't a completion, or a line the remark already says is wrong:
            // nothing shows, and nothing from before stays. (One that wouldn't fit before the row's end is
            // kept but never shown: see `Overlay::place`.)
            let wrong = st
                .remark
                .as_ref()
                .is_some_and(|r| r.before == asking.before && r.remark.level == Level::Error);
            st.ghost = (!s.is_empty() && !wrong).then_some(Ghost {
                text: s,
                before: asking.before,
                col: asking.col,
                row: asking.row,
            });
        }
        drop(st);
        live.assist_changed();
        Round::Done
    }

    /// The app chosen, started before it is needed: while the person types, and after an answer that used the
    /// last one up. It is sent nothing.
    async fn assist_warm(&self, live: &Live, choice: &Choice) {
        if !self.assist_acts()
            || !self.assist_host_on(&host_of(live))
            || live.with(|t| t.input_area()).is_none()
        {
            return;
        }
        tokio::select! {
            biased;
            () = self.assist_halted() => {}
            () = choice.app.warm(&choice.model, &choice.effort, choice.quick) => {}
        }
    }

    /// One round of a tab's work, the app getting ready meanwhile. `typed_over`: the last request was given up.
    async fn assist_round(&self, live: &Live, slot: &Slot, typed_over: bool) -> Round {
        let Ok(choice) = self.assist_choice() else { return Round::Done };
        if !self.assist_acts() {
            return Round::Done;
        }
        let asks = self.assist_asks(live, slot, &choice, typed_over);
        let (r, ()) = tokio::join!(asks, self.assist_warm(live, &choice));
        if matches!(r, Round::Done) {
            self.assist_warm(live, &choice).await;
        }
        r
    }

    /// Wait for typing to pause, then suggest, then remark: in one request where the app takes both.
    async fn assist_asks(&self, live: &Live, slot: &Slot, choice: &Choice, typed_over: bool) -> Round {
        let together = choice.app.together();
        let suggest = match choice.app.id() {
            CODEX | GEMINI => 2 * PAUSE,
            // Someone typing slowly would otherwise have a request sent and given up at almost every key.
            _ if together && !typed_over => SHORT_PAUSE,
            _ => PAUSE,
        };
        let failure = Assist::state(slot).failed.is_some();
        // A failed command's remark waits for the next prompt, which may take a moment to come.
        let note = if together && !failure { suggest } else { Duration::from_millis(700) };
        if together
            && !failure
            && self.settings.bool("ai_assist.autocomplete")
            && self.settings.bool("ai_assist.remarks")
        {
            match pause(live, slot, suggest).await {
                Round::Done => {}
                r => return r,
            }
            return match self.assist_read(live, slot, Kind::Both, choice, suggest) {
                Some(a) => self.assist_ask(live, slot, choice, a).await,
                None => Round::Done,
            };
        }
        // A failed command gets its remark first, once the next prompt shows.
        if !failure && self.settings.bool("ai_assist.autocomplete") {
            match pause(live, slot, suggest).await {
                Round::Done => {}
                r => return r,
            }
            if let Some(a) = self.assist_read(live, slot, Kind::Complete, choice, suggest) {
                match self.assist_ask(live, slot, choice, a).await {
                    Round::Done => {}
                    r => return r,
                }
            }
        }
        if self.settings.bool("ai_assist.remarks") {
            let left = if failure || !self.settings.bool("ai_assist.autocomplete") {
                note
            } else {
                note.saturating_sub(suggest)
            };
            match pause(live, slot, left).await {
                Round::Done => {}
                r => return r,
            }
            if let Some(a) = self.assist_read(live, slot, Kind::Remark, choice, note) {
                return self.assist_ask(live, slot, choice, a).await;
            }
        }
        Round::Done
    }
}

/// Until a key or a command's end makes the request in flight old. A wake left from earlier keys doesn't count.
async fn moved_on(slot: &Slot, since: u64) {
    while slot.generation.load(Ordering::Acquire) == since {
        slot.wake.notified().await;
    }
}

/// Wait until no key came for `wait` and output stopped: a key meanwhile starts the wait again.
async fn pause(live: &Live, slot: &Slot, wait: Duration) -> Round {
    loop {
        let g = slot.generation.load(Ordering::Acquire);
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = live.until_closed() => return Round::Closed,
        }
        // What echoes slowly isn't taken for echo turned off, and a completion list gets the time to show.
        if wait < PAUSE && g == slot.generation.load(Ordering::Acquire) && unsettled(live, slot) {
            tokio::select! {
                () = tokio::time::sleep(PAUSE - wait) => {}
                () = live.until_closed() => return Round::Closed,
            }
        }
        if g == slot.generation.load(Ordering::Acquire) && live.quiet_for() >= QUIET {
            return Round::Done;
        }
    }
}

/// Whether Tab was just pressed, or the last key typed isn't on the screen yet.
fn unsettled(live: &Live, slot: &Slot) -> bool {
    let (tab_at, probe) = {
        let st = Assist::state(slot);
        (st.tab_at, st.probe.clone())
    };
    tab_at.is_some_and(|t| t.elapsed() < PAUSE)
        || probe.is_some_and(|(before, col)| {
            live.with(|t| t.input_area()).is_some_and(|a| a.before == before && a.col == col)
        })
}

/// A tab's work: it sleeps until a key or a command's end wakes it, so an idle tab costs nothing.
async fn work(me: Weak<Core>, live: Arc<Live>, slot: Arc<Slot>) {
    let mut woken = false;
    let mut done = None;
    loop {
        if !woken {
            tokio::select! {
                () = slot.wake.notified() => {}
                () = live.until_closed() => break,
            }
        }
        let Some(core) = me.upgrade() else { break };
        let g = slot.generation.load(Ordering::Acquire);
        if done == Some(g) {
            woken = false;
            continue;
        }
        match core.assist_round(&live, &slot, woken).await {
            Round::Woken => woken = true,
            Round::Closed => break,
            Round::Done => {
                woken = false;
                done = Some(g);
            }
        }
    }
    slot.working.store(false, Ordering::Release);
}

/// The first label of a host name (`web` of `web.example.com`), also replaced before anything is sent. An IP
/// address has none: its first number would only blot out that number wherever it shows.
fn short_name(address: &str) -> Option<String> {
    if address.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    address.split_once('.').map(|(name, _)| name.to_string()).filter(|n| !n.is_empty())
}

/// The host a tab is on, as Assist names it.
fn host_of(live: &Live) -> String {
    live.host.clone().unwrap_or_else(|| LOCAL.to_string())
}

#[cfg(test)]
mod tests {
    use super::short_name;

    #[test]
    fn an_ip_address_gives_no_short_name() {
        assert_eq!(short_name("web.example.com").as_deref(), Some("web"));
        assert_eq!(short_name("10.0.0.5"), None);
        assert_eq!(short_name("::1"), None);
        assert_eq!(short_name("fe80::1"), None);
        assert_eq!(short_name("web"), None);
        assert_eq!(short_name(".x"), None);
    }
}
