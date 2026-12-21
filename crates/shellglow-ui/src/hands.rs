// SPDX-License-Identifier: GPL-3.0-only
//! Terminals an AI program holds, and views of what one runs (ADR 0021 R15): what their tab and their strip say,
//! and what a person does about them. The core decides who types where. Nothing here types anything, and
//! nothing a person types into such a terminal is kept, sent later or passed on.

use crate::autonomy::RaiseOffer;
use crate::ui::{Ui, with_ui};
use crate::{AiBarData, PlainRow, ShareData};
use shellglow_core::access::{Autonomy, Preview, Source, Tool, Why};
use shellglow_core::engine::AiTerminal;
use shellglow_core::live::{Held, HeldAs, Live};
use shellglow_core::model::Id;
use std::rc::Rc;
use std::time::Duration;

/// How long the words stay that say a terminal isn't the person's to type into.
pub const KEPT_SHOWN: Duration = Duration::from_secs(4);
/// How the action of a toast starts that lets a program go on; the program's id follows (none: one without a key).
pub const RESUME: &str = "ai-resume:";

/// What a tab says about the terminal of its own that an AI program holds.
pub struct HeldMark {
    pub holder: String,
    pub view: bool,
    /// 0 not said, 1 working, 2 waiting for the person, 3 paused, 4 idle.
    pub state: i32,
    /// All of it in words.
    pub text: String,
}

impl Ui {
    /// The name people see for the program that holds a terminal.
    pub(crate) fn holder_name(&self, held: &Held) -> String {
        if held.name.is_empty() { self.say("ask-notice-someone", "", "") } else { held.name.clone() }
    }
    /// Who a terminal listens to, as one word: to tell whether it changed hands since something about it was
    /// offered.
    pub(crate) fn ai_whose(&self, session: &str) -> String {
        match self.core.session(session).and_then(|s| s.held()) {
            None => "person".into(),
            Some(held) => format!("held:{}", held.program.unwrap_or_default()),
        }
    }
    /// A raised profile is shown as lasting until `until`: what shows it is read anew the moment it is over,
    /// not only with the next slow tick. One wait for each end, however often it is shown.
    pub(crate) fn watch_raise_end(&self, until: i64) {
        if !self.raise_ends.borrow_mut().insert(until) {
            return;
        }
        let left = u64::try_from(until.saturating_sub(self.core.now())).unwrap_or(0);
        let wait = Duration::from_secs(left.saturating_add(1));
        slint::Timer::single_shot(wait, move || with_ui(|ui| ui.raise_ended(until)));
    }
    fn raise_ended(&self, until: i64) {
        self.raise_ends.borrow_mut().remove(&until);
        self.core.tick();
        self.refresh_held();
        if self.api().get_page() == "ai" {
            self.refresh_now();
        }
    }
    /// The name people see for a program, by its id.
    pub(crate) fn held_program_name(&self, program: Option<&str>) -> String {
        self.program_name_among(&self.core.programs(), program)
    }
    /// The same, among programs that were read already: for a list that names many.
    pub(crate) fn program_name_among(
        &self,
        programs: &[shellglow_core::access::Program],
        program: Option<&str>,
    ) -> String {
        program
            .and_then(|id| programs.iter().find(|p| p.id == id))
            .map(|p| p.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.say("ask-notice-someone", "", ""))
    }
    /// Whether an AI program types into this terminal, or it only shows what one runs.
    pub fn is_held(&self, id: &str) -> bool {
        self.core.session(id).is_some_and(|s| s.held().is_some())
    }
    /// How the program that holds a terminal is doing: 1 working, 2 waiting for the person, 3 paused, 4 idle.
    /// What needs the person comes first.
    fn doing(&self, t: Option<&AiTerminal>) -> (i32, String) {
        let (state, words) = match t {
            Some(t) if t.waiting => (2, "ai-waiting"),
            Some(AiTerminal { paused: Some(p), .. }) => (
                3,
                match p.why {
                    Why::Person => "ai-paused-you",
                    Why::Window => "ai-paused-window",
                    Why::Requests => "ai-paused-requests",
                    Why::Failures => "ai-paused-failures",
                },
            ),
            Some(t) if t.busy => (1, "ai-working"),
            _ => (4, "ai-idle"),
        };
        (state, self.say(words, "", ""))
    }
    /// What a tab says when one of its terminals is held: the one in front speaks for it, else the first that is.
    /// Who holds it is always said. That the program is working or idle is said only while marks for what passes
    /// are on; that it waits for the person, or is paused, always.
    pub fn held_mark(&self, panes: &[Id], active: &str) -> Option<HeldMark> {
        let s = std::iter::once(active)
            .chain(panes.iter().map(String::as_str))
            .filter_map(|p| self.core.session(p))
            .find(|s| s.held().is_some())?;
        let held = s.held()?;
        let view = held.kind == HeldAs::View;
        let holder = self.holder_name(&held);
        let (state, words) = self.doing(self.core.ai_terminal(&s.id).as_ref());
        let passing = matches!(state, 1 | 4);
        let said = !passing || self.core.settings.bool("ai_terminals.activity_marks");
        let text = match (view, said) {
            (false, true) => self.say("ai-held-tab", &holder, &words),
            (false, false) => self.say("ai-held-tab-plain", &holder, ""),
            (true, true) => self.say("ai-view-tab", &holder, &words),
            (true, false) => self.say("ai-view-tab-plain", &holder, ""),
        };
        Some(HeldMark { holder, view, state: if said { state } else { 0 }, text })
    }
    /// A tab's name with the program that holds its terminal, unless the name says so already.
    pub fn held_title(title: &str, holder: &str) -> String {
        let says = title == holder || title.ends_with(&format!(" \u{b7} {holder}"));
        if says { title.to_string() } else { format!("{title} \u{b7} {holder}") }
    }
    /// What the strip of a terminal says. Nothing is asked about a terminal of the person's own. This is
    /// asked for every frame drawn, so what the core and the saved hosts say is read only when something the
    /// strip says may have changed ([`Ui::hands_changed`], [`Ui::refresh_held`]), or when another holds it.
    pub fn ai_bar(&self, s: &Live, kept: bool) -> AiBarData {
        let Some(held) = s.held() else { return AiBarData::default() };
        if let Some((by, bar)) = self.ai_bars.borrow().get(&s.id)
            && *by == held
        {
            return AiBarData { kept, ..bar.clone() };
        }
        let bar = self.ai_bar_now(s, &held);
        self.ai_bars.borrow_mut().insert(s.id.clone(), (held, bar.clone()));
        AiBarData { kept, ..bar }
    }
    /// The strip as the core says it is right now.
    fn ai_bar_now(&self, s: &Live, held: &Held) -> AiBarData {
        let view = held.kind == HeldAs::View;
        let program = self.holder_name(held);
        let t = self.core.ai_terminal(&s.id);
        let (state, state_text) = self.doing(t.as_ref());
        let (profile, profile_text) = self.profile_words(t.as_ref().and_then(|t| t.effective.level));
        let kept_text =
            if view { self.say("ai-typed-view", "", "") } else { self.say("ai-typed-held", &program, "") };
        AiBarData {
            on: true,
            view,
            profile,
            profile_text: profile_text.into(),
            state,
            state_text: state_text.into(),
            detail: t.as_ref().map(|t| self.ai_left(t)).unwrap_or_default().into(),
            paused: {
                let paused = t.as_ref().and_then(|t| t.paused);
                // From here on its button lets the program go on, where it paused it a moment ago.
                self.resume_on_screen(held.program.as_deref(), paused.map(|p| p.at));
                paused.is_some()
            },
            kept: false,
            kept_text: kept_text.into(),
            stop_name: self.stop_words(&s.id, &program).into(),
            program: program.into(),
            more: self.raise_offer(&s.id) != RaiseOffer::Nothing,
        }
    }
    /// A profile by its number (0 none chosen) and in the words Settings has for it.
    pub(crate) fn profile_words(&self, level: Option<Autonomy>) -> (i32, String) {
        match level {
            Some(Autonomy::Assisted) => (1, self.setting_word("Assisted")),
            Some(Autonomy::Semi) => (2, self.setting_word("Semi-autonomous")),
            Some(Autonomy::Full) => (3, self.setting_word("Fully autonomous")),
            None => (0, String::new()),
        }
    }
    /// The time a raised profile and the time of working alone still have, and the changes used of those
    /// allowed. In whole minutes: it is read again every so often, not counted down.
    fn ai_left(&self, t: &AiTerminal) -> String {
        let minutes = |seconds: i64| (seconds.max(0).saturating_add(59) / 60).to_string();
        let mut parts = Vec::new();
        if matches!(t.effective.source, Source::Raised(_))
            && let Some(until) = t.effective.until
        {
            self.watch_raise_end(until);
            parts.push(self.say("ai-raised-left", &minutes(until.saturating_sub(self.core.now())), ""));
        }
        if t.reading.open {
            if let Some(left) = t.reading.left.filter(|l| *l > 0) {
                let left = i64::try_from(left).unwrap_or(i64::MAX);
                parts.push(self.say("ai-window-left", &minutes(left), ""));
            }
            if let Some(most) = t.limits.per_window {
                parts.push(self.say("ai-changes", &t.reading.used.to_string(), &most.to_string()));
            }
        }
        parts.join("  \u{b7}  ")
    }

    // ---- keeping up ----

    /// Who a terminal listens to changed: its tab and its strip say so.
    pub fn hands_changed(&self, id: &str) {
        self.ai_bars.borrow_mut().remove(id);
        self.refresh_tabs();
        self.touch_pane(id);
    }
    /// How the programs that hold terminals are doing may have changed (a call began or ended, a question came
    /// or went, one was paused, a minute passed). Nothing is done while no terminal is held.
    pub fn refresh_held(&self) {
        // Each strip is worked out anew, and none is kept for a terminal that is closed or the person's again.
        self.ai_bars.borrow_mut().clear();
        let held: Vec<Id> =
            self.core.sessions().iter().filter(|s| s.held().is_some()).map(|s| s.id.clone()).collect();
        if held.is_empty() {
            return;
        }
        self.refresh_tabs();
        for id in held {
            self.touch_pane(&id);
        }
    }

    // ---- typing where a program types ----

    /// Someone typed into a terminal an AI program holds, or into a view: say whose it is for a moment, beside a
    /// way to take it over. What was typed is gone.
    pub fn show_kept(&self, id: &str) {
        let (ticket, fresh) = {
            let mut st = self.state.borrow_mut();
            let Some(v) = st.views.get_mut(id) else { return };
            v.kept.1 = v.kept.1.wrapping_add(1);
            (v.kept.1, !std::mem::replace(&mut v.kept.0, true))
        };
        if fresh {
            self.touch_pane(id);
        }
        let id = id.to_string();
        slint::Timer::single_shot(KEPT_SHOWN, move || with_ui(|ui| ui.hide_kept(&id, ticket)));
    }
    /// A snippet was to be typed into such a terminal from another page: the terminal comes into view and says
    /// whose it is.
    pub fn kept_from(&self, id: &str) {
        self.api().set_page("terminal".into());
        self.show_kept(id);
    }
    /// The words go by themselves, unless something was typed again meanwhile.
    fn hide_kept(&self, id: &str, ticket: u64) {
        let gone = {
            let mut st = self.state.borrow_mut();
            match st.views.get_mut(id) {
                Some(v) if v.kept == (true, ticket) => {
                    v.kept.0 = false;
                    true
                }
                _ => false,
            }
        };
        if gone {
            self.touch_pane(id);
        }
    }

    // ---- what the person does ----

    /// Whether what a menu's line does only takes something from an AI program: that is never dropped.
    pub fn takes_from_ai(what: &str) -> bool {
        matches!(what, "pause" | "take-over" | "stop" | "end-raise")
    }
    /// Whether the menu that is open is a held terminal's, and this line of it only takes from the program.
    pub fn menu_takes_from_ai(&self, what: &str) -> bool {
        Self::takes_from_ai(what)
            && self.state.borrow().menu_for.get(&self.win.get()).is_some_and(|t| t.starts_with("ai:"))
    }
    /// What a person does about a terminal an AI program holds, or about sharing one of their own. Pausing,
    /// taking over, stopping and ending a raised profile only take something from the program: they work while
    /// a question is open and while the window is locked. Letting it go on, sharing, and raising its profile
    /// wait until the person is back.
    pub fn ai_do(self: &Rc<Self>, session: &str, what: &str) {
        if !Self::takes_from_ai(what) && self.is_locked() {
            return;
        }
        let Some(s) = self.core.session(session) else { return };
        let held = s.held();
        let name = held.as_ref().map(|h| self.holder_name(h)).unwrap_or_default();
        let program = held.as_ref().and_then(|h| h.program.clone());
        match (what, held) {
            ("menu", Some(held)) => return self.ai_menu(session, &held),
            ("share", None) => return self.share_ask(session),
            ("take-over", Some(held)) if held.kind != HeldAs::View => match self.core.ai_take_over(session) {
                Ok(()) => self.toast(&self.say("ai-taken-over", "", ""), 0),
                Err(e) => self.toast_error(&e),
            },
            ("pause", Some(_)) => match self.core.ai_pause(program.as_deref()) {
                Ok(_) => self.toast(&self.say("ai-paused-done", &name, ""), 0),
                Err(e) => self.toast_error(&e),
            },
            ("resume", Some(_)) => return self.ai_resume(program.as_deref()),
            // The strip's own button, which paused the program until a moment ago.
            ("resume-press", Some(_)) => return self.ai_resume_pressed(program.as_deref(), &name, true),
            ("raise", Some(_)) => {
                let Some(host) = s.host.clone() else { return };
                return self.raise_ask(Some((program, host)));
            }
            ("end-raise", Some(_)) => {
                let RaiseOffer::End(id) = self.raise_offer(session) else { return };
                self.ai_end_raised(&id);
            }
            ("stop", Some(_)) => match self.core.ai_stop(session) {
                Ok(calls) => {
                    // A terminal on this computer has no host to stop it on: it is stopped wherever it is.
                    let hosted = self.core.session(session).is_some_and(|s| s.host.is_some());
                    let id = if hosted { "ai-stopped-done" } else { "ai-stopped-everywhere" };
                    let text = self.say(id, &name, &calls.to_string());
                    let resume = format!("{RESUME}{}", program.unwrap_or_default());
                    self.toast_with(&text, 1, &self.say("ai-resume", "", ""), &resume);
                }
                Err(e) => self.toast_error(&e),
            },
            _ => return,
        }
        self.hands_changed(session);
        self.refresh_held();
    }
    /// Let a paused program go on. Never while the window is locked.
    pub fn ai_resume(&self, program: Option<&str>) {
        if self.is_locked() {
            return;
        }
        match self.core.ai_resume(program) {
            Ok(true) => self.toast(&self.say("ai-resumed-done", &self.held_program_name(program), ""), 0),
            Ok(false) => {}
            Err(e) => self.toast_error(&e),
        }
        self.refresh_held();
    }
    /// A paused program's way to go on is on screen, for the pause of this time; or, with none, it isn't
    /// paused any more. Kept from the first time it is seen for that pause.
    pub(crate) fn resume_on_screen(&self, program: Option<&str>, paused_at: Option<i64>) {
        let key = program.map(str::to_string);
        let mut shown = self.resume_shown.borrow_mut();
        match paused_at {
            Some(at) if shown.get(&key).is_none_or(|(was, _)| *was != at) => {
                shown.insert(key, (at, std::time::Instant::now()));
            }
            Some(_) => {}
            None => {
                shown.remove(&key);
            }
        }
    }
    /// A button that lets a paused program go on was pressed. Where it only just came on screen (the program
    /// was paused a moment ago, or the list it is in just changed places), the press may have been meant for
    /// what was there before, to pause or stop: letting a program go on is never done by such a press. Said,
    /// so a press that was meant is made again.
    pub fn ai_resume_pressed(&self, program: Option<&str>, name: &str, calm: bool) {
        if self.is_locked() {
            return;
        }
        let key = program.map(str::to_string);
        let settled = self
            .resume_shown
            .borrow()
            .get(&key)
            .is_none_or(|(_, at)| at.elapsed() > crate::pages::APPROVAL_SETTLE);
        if calm && settled {
            return self.ai_resume(program);
        }
        self.toast(&self.say("ai-resume-again", name, ""), 0);
    }
    /// For tests: as if every way to let a program go on had been on screen for a while.
    #[cfg(test)]
    pub(crate) fn resume_calm(&self) {
        let long_ago = std::time::Instant::now().checked_sub(crate::pages::APPROVAL_SETTLE * 2);
        for (_, at) in self.resume_shown.borrow_mut().values_mut() {
            *at = long_ago.unwrap_or(*at);
        }
        self.now_shape_at.set(None);
    }
    /// The strip's controls in one menu, for a pane too narrow to show them side by side, with what the strip
    /// has no button for: raising the program's profile for a while, or ending a raised one.
    fn ai_menu(&self, session: &str, held: &Held) {
        let name = self.holder_name(held);
        let paused = self.core.ai_terminal(session).is_some_and(|t| t.paused.is_some());
        let row = |id: &str, title: String, icon: &str, danger: bool| PlainRow {
            id: id.into(),
            title: title.into(),
            detail: "".into(),
            on: danger,
            icon: icon.into(),
        };
        let mut rows = vec![if paused {
            row("resume", self.say("ai-resume-named", &name, ""), "play", false)
        } else {
            row("pause", self.say("ai-pause-named", &name, ""), "pause", false)
        }];
        if held.kind != HeldAs::View {
            rows.push(row("take-over", self.say("ai-take-over-this", "", ""), "terminal", false));
        }
        match self.raise_offer(session) {
            RaiseOffer::Raise => rows.push(row("raise", self.say("ai-raise-named", &name, ""), "up", false)),
            RaiseOffer::End(_) => {
                rows.push(row("end-raise", self.say("ai-end-raised-named", &name, ""), "close", false));
            }
            RaiseOffer::Nothing => {}
        }
        rows.push(row("stop", self.stop_words(session, &name), "stop", true));
        self.menu_rows(&format!("ai:{session}"), rows);
    }
    /// The commands the palette offers for the terminal in front: for one a program holds, what its strip offers;
    /// for one of the person's own, sharing it. (id, title)
    pub fn ai_commands(&self) -> Vec<(String, String)> {
        let Some(s) = self.active().and_then(|id| self.core.session(&id)) else { return Vec::new() };
        let Some(held) = s.held() else {
            let on = self.core.settings.bool("ai_access.enabled");
            return if on { vec![("share".into(), self.say("share-ai", "", ""))] } else { Vec::new() };
        };
        let name = self.holder_name(&held);
        let paused = self.core.ai_terminal(&s.id).is_some_and(|t| t.paused.is_some());
        let mut all = vec![if paused {
            ("resume".to_string(), self.say("ai-resume-named", &name, ""))
        } else {
            ("pause".to_string(), self.say("ai-pause-named", &name, ""))
        }];
        if held.kind != HeldAs::View {
            all.push(("take-over".into(), self.say("ai-take-over-this", "", "")));
        }
        match self.raise_offer(&s.id) {
            RaiseOffer::Raise => all.push(("raise".into(), self.say("ai-raise-named", &name, ""))),
            RaiseOffer::End(_) => all.push(("end-raise".into(), self.say("ai-end-raised-named", &name, ""))),
            RaiseOffer::Nothing => {}
        }
        all.push(("stop".into(), self.stop_words(&s.id, &name)));
        all
    }
    /// What Stop does for this terminal's program: on its host, or everywhere for a terminal without one.
    pub(crate) fn stop_words(&self, session: &str, name: &str) -> String {
        let hosted = self.core.session(session).is_some_and(|s| s.host.is_some());
        self.say(if hosted { "ai-stop-named" } else { "ai-stop-everywhere" }, name, "")
    }

    // ---- sharing ----

    /// Ask before a terminal of the person's own is shared with an AI program: who gets it, what it will see and
    /// do there, and how to get the terminal back.
    pub fn share_ask(&self, session: &str) {
        let offered: Vec<(String, String)> =
            self.core.programs().into_iter().map(|p| (p.id, p.name)).collect();
        self.state.borrow_mut().sharing.insert(self.win.get(), offered);
        self.share_show(session, 0);
        self.api().set_share_open(true);
    }
    /// Another program was chosen in the question.
    pub fn share_pick(&self, at: i32) {
        let session = self.api().get_share().session;
        self.share_show(&session, usize::try_from(at).unwrap_or(0));
    }
    fn share_show(&self, session: &str, at: usize) {
        let offered = self.state.borrow().sharing.get(&self.win.get()).cloned().unwrap_or_default();
        let at = if at < offered.len() { at } else { 0 };
        let s = self.core.session(session);
        let host = s.as_ref().and_then(|s| s.host.clone());
        let mut d = ShareData {
            session: session.into(),
            // This terminal, not the tab it shares with others.
            terminal: self.terminal_words(session).into(),
            // A host by its name or address; one that isn't saved any more is said to be so.
            host: host
                .as_deref()
                .map_or_else(|| self.say("share-shell", "", ""), |h| self.host_words(h))
                .into(),
            programs: crate::ui::strings(offered.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>()),
            index: i32::try_from(at).unwrap_or(0),
            ..ShareData::default()
        };
        match offered.get(at) {
            None => d.problem = self.say("share-none", "", "").into(),
            Some((id, name)) => {
                d.program = name.as_str().into();
                if let Some(why) = self.core.ai_share_problem(session, Some(id)) {
                    d.problem = self.share_problem(&why).into();
                }
                if let Ok(p) = self.core.ai_preview(host.as_deref(), Some(id)) {
                    let (_, profile) = self.profile_words(p.effective.level);
                    d.profile =
                        if profile.is_empty() { self.say("share-as-before", "", "") } else { profile }.into();
                    d.sees = self.say(Self::share_words(&p, Tool::ReadTerminal, "share-sees"), "", "").into();
                    d.does = self.say(Self::share_words(&p, Tool::SendInput, "share-does"), "", "").into();
                }
            }
        }
        self.api().set_share(d);
    }
    /// Which words say how a tool stands for the program: used alone, asked about, or not its to use.
    fn share_words(p: &Preview, tool: Tool, alone: &'static str) -> &'static str {
        if p.alone.contains(&tool) {
            return alone;
        }
        // Reading is never asked about: a program may read, or it may not.
        match (alone == "share-sees", p.asks_once.contains(&tool), p.asks.contains(&tool)) {
            (true, ..) => "share-sees-no",
            (false, true, _) => "share-does-once",
            (false, _, true) => "share-does-ask",
            (false, ..) => "share-does-no",
        }
    }
    /// Why a terminal can't be shared, in the person's language where the core's words for it are known.
    fn share_problem(&self, why: &str) -> String {
        if let Some(name) = why.strip_suffix(" has it already") {
            // A program without a key of its own has no name to go by.
            let someone = self.say("ask-notice-someone", "", "");
            return self.say("share-no-held", if name.trim().is_empty() { &someone } else { name }, "");
        }
        let id = match why {
            "that session is gone" => "share-no-gone",
            // The person's own switch, or their organisation's: each is said as whose it is.
            "sharing terminals with AI programs is turned off" => {
                let managed = self.core.gate_ready().is_some_and(|g| g.permissions().sharing_forbidden());
                if managed { "share-no-managed" } else { "share-no-off" }
            }
            "its host isn't saved any more" => "share-no-host",
            "your rules don't let this program type on this host" => "share-no-rules",
            "it only shows, nothing can be typed there" => "share-no-read-only",
            "it isn't connected" => "share-no-connection",
            "it is asking for a password" => "share-no-secret",
            "a full-screen program is open in it" => "share-no-full",
            "something typed on its line hasn't been sent; press Enter or Ctrl+C there first" => {
                "share-no-unsent"
            }
            "typing goes to several terminals at once right now" => "share-no-broadcast",
            // Whatever else the core says (AI access is off, the program is paused) is said as it says it.
            _ => return self.explain(&shellglow_core::Error::Denied(why.into())),
        };
        self.say(id, "", "")
    }
    /// The question about sharing was answered.
    pub fn share_done(&self, yes: bool) {
        let a = self.api();
        let asked = a.get_share();
        let open = a.get_share_open();
        a.set_share_open(false);
        // Only a question that was open, and had nothing against it, is answered: once.
        let offered = self.state.borrow_mut().sharing.remove(&self.win.get()).unwrap_or_default();
        if !yes || !open || !asked.problem.is_empty() || self.is_locked() {
            return;
        }
        let chosen = offered.get(usize::try_from(asked.index).unwrap_or(0)).cloned();
        let Some((id, name)) = chosen else { return };
        match self.core.ai_share(&asked.session, Some(&id)) {
            Ok(()) => self.toast(&self.say("share-done", &name, ""), 0),
            Err(e) => self.toast_error(&e),
        }
        self.hands_changed(&asked.session);
    }
}
