// SPDX-License-Identifier: GPL-3.0-only
//! How much AI programs do on their own, where they work and how far they go alone (ADR 0021 R12 to R15), as
//! Settings › AI access and the AI access page show it: the profiles and the ways of working as cards, the
//! limits, raising a profile for a while, what is going on right now, and what the record says a person did.
//! The core decides all of it. Nothing here works out what a rule comes to: the core is asked, and its answer
//! is put in words.

use crate::sides::date;
use crate::ui::{Ui, model, strings};
use crate::{AiCard, AiNowRow, PlainRow, RaiseData, SettingRow};
use shellglow_core::Error;
use shellglow_core::access::{
    AuditEntry, Autonomy, Gate, Handling, Limits, Mode, Outline, PermissionSet, Preview, Scope, Source, Tier,
    Tool, Why,
};
use shellglow_core::live::HeldAs;
use shellglow_core::model::Id;
use slint::Model;
use std::rc::Rc;

pub(crate) const AUTONOMY: &str = "ai_access.autonomy";
const HANDLING: &str = "ai_terminals.handling";
/// The page of Settings all of this is on, which is also what the settings' list calls their group.
pub const PAGE: &str = "AI access";
/// The two parts of that page that open and close, by the key of their line.
pub const MORE_TERMINALS: &str = "ai:more-terminals";
pub const MORE_LIMITS: &str = "ai:more-limits";
/// How the key of a remembered answer's line starts; its place among them follows.
const FORGET: &str = "ai:forget:";
/// How the action of a toast starts that ends a raised profile; the raised profile's id follows.
pub const LOWER: &str = "ai-lower:";
/// How many places with rules of their own the question before a profile says one by one.
const NARROW_SHOWN: usize = 6;
/// Between the program and the host in the id of a line that stops a program without a tab.
const STOP_AT: char = '\u{1f}';
/// How long a profile can be raised for, in minutes, as far as the organisation allows each.
const LENGTHS: [u32; 4] = [5, 15, 30, 60];

/// The parts of Settings › AI access, in the order they are shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    General,
    Autonomy,
    Where,
    Terminals,
    Limits,
    Permissions,
    Notifications,
}

/// The part a setting of the page belongs to. One this doesn't know goes with the permissions.
fn part(key: &str) -> Part {
    match key {
        "ai_access.enabled" | "ai_access.max_session_minutes" | "ai_access.web_allowed" | "ai_web.port" => {
            Part::General
        }
        AUTONOMY => Part::Autonomy,
        HANDLING => Part::Where,
        "ai_access.share_terminals" => Part::Terminals,
        "ai_access.window_minutes"
        | "ai_access.max_changes_per_window"
        | "ai_access.max_changes_per_minute"
        | "ai_access.max_failures"
        | "ai_access.max_hosts"
        | "ai_access.elevation_minutes" => Part::Limits,
        k if k.starts_with("ai_terminals.") => Part::Terminals,
        k if k.starts_with("notices.") => Part::Notifications,
        _ => Part::Permissions,
    }
}

/// What is being chosen in the question about raising a profile: the programs, hosts, profiles and lengths it
/// offers, and the place of each one chosen.
#[derive(Default)]
pub struct Raising {
    programs: Vec<(Option<String>, String)>,
    hosts: Vec<(Id, String)>,
    levels: Vec<Autonomy>,
    minutes: Vec<u32>,
    program: usize,
    host: usize,
    level: usize,
    minute: usize,
    /// Asked from a terminal: the program and the host are the terminal's.
    fixed: bool,
}

/// What the menu of a held terminal's strip offers about the profile of the program that holds it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RaiseOffer {
    Nothing,
    Raise,
    /// A raised profile counts there: it can be ended (its id).
    End(Id),
}

/// A place in a list, as the window counts it.
fn at(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(0)
}

/// A list shown again: changed in place while it is as long as it was, so the keyboard stays on what was
/// pressed. None: it was; otherwise the list to show.
fn put<T: Clone + PartialEq + 'static>(now: &slint::ModelRc<T>, rows: Vec<T>) -> Option<slint::ModelRc<T>> {
    if now.row_count() != rows.len() || rows.is_empty() {
        return Some(model(rows));
    }
    for (i, row) in rows.into_iter().enumerate() {
        if now.row_data(i).as_ref() != Some(&row) {
            now.set_row_data(i, row);
        }
    }
    None
}

fn line(title: String, detail: String, icon: &str) -> PlainRow {
    PlainRow { id: "".into(), title: title.into(), detail: detail.into(), on: false, icon: icon.into() }
}

impl Ui {
    /// A saved host by the name people see. One that isn't saved any more is said to be so, never shown by the
    /// id it had.
    pub(crate) fn host_words(&self, id: &str) -> String {
        match self.core.host(id) {
            Some(h) if !h.label.is_empty() => h.label,
            Some(h) => h.address,
            None => self.say("ai-host-gone", "", ""),
        }
    }
    /// A profile in the words Settings has for it; without one, that none is chosen.
    fn level_words(&self, level: Option<Autonomy>) -> String {
        let (_, words) = self.profile_words(level);
        if words.is_empty() { self.say("share-as-before", "", "") } else { words }
    }
    /// Whole minutes left of so many seconds, never less than one while any are.
    fn minutes_left(seconds: i64) -> String {
        (seconds.max(0).saturating_add(59) / 60).to_string()
    }

    // ---- Settings › AI access ----

    /// The page's lines, part by part: the ordinary settings as every page shows them, the profiles and the
    /// ways of working as cards, and what is rarely changed behind a line that opens. A part with nothing in
    /// it isn't shown.
    pub(crate) fn ai_setting_rows(&self) -> Vec<SettingRow> {
        let all: Vec<&'static shellglow_policy::Setting> = self.visible_settings(Some(PAGE)).collect();
        if self.gate_ready().is_none() {
            // The settings as they are, for the moment it takes: the page is drawn again with the gate. The
            // two that are chosen from cards come with it: what a card says and asks first needs the rules.
            let plain = |s: &&&'static shellglow_policy::Setting| s.key != AUTONOMY && s.key != HANDLING;
            return all.iter().filter(plain).map(|s| self.setting_row(s)).collect();
        }
        let of = |p: Part| -> Vec<SettingRow> {
            all.iter().filter(|s| part(&s.key) == p).map(|s| self.setting_row(s)).collect()
        };
        let named = |key: &str| all.iter().find(|s| s.key == key).map(|s| self.setting_word(&s.title));
        let rules = self.core.gate().ok().map(|g| g.permissions());
        // What the rules come to for every program on every host, said also while AI access is off.
        let outline = self.core.ai_outline(None).ok();
        let preview = outline.as_ref().map(|o| &o.preview);
        let (terminals, limits) = {
            let st = self.state.borrow();
            (st.ai_more.contains(MORE_TERMINALS), st.ai_more.contains(MORE_LIMITS))
        };
        let mut rows = Vec::new();
        let mut add = |word: &str, note: String, body: Vec<SettingRow>| {
            if body.is_empty() {
                return;
            }
            rows.push(SettingRow {
                key: format!("ai:part:{word}").into(),
                kind: 8,
                title: self.say(word, "", "").into(),
                note: note.into(),
                ..SettingRow::default()
            });
            rows.extend(body);
        };
        add("ai-part-general", String::new(), of(Part::General));
        if let Some(title) = named(AUTONOMY) {
            add("ai-part-autonomy", title, vec![self.profile_row(rules.as_ref(), preview)]);
        }
        if named(HANDLING).is_some() {
            let mut body = vec![self.handling_row(rules.as_ref())];
            body.extend(self.terminal_rows(of(Part::Terminals), terminals));
            add("ai-part-where", self.say("ai-where-question", "", ""), body);
        }
        let limited = self.limit_rows(of(Part::Limits), preview, rules.as_ref(), limits);
        add("ai-part-limits", String::new(), limited);
        let mut permissions = of(Part::Permissions);
        if let Some(o) = outline.as_ref().filter(|_| !permissions.is_empty()) {
            permissions.insert(0, self.summary_row(o));
        }
        add("ai-part-permissions", String::new(), permissions);
        add("ai-part-notifications", String::new(), of(Part::Notifications));
        rows
    }

    /// What the organisation recommends for a setting shown as cards, as its ordinary line would say it.
    fn advised(&self, key: &str) -> Option<String> {
        let s = shellglow_policy::Schema::embedded().setting(key)?;
        Some(self.setting_row(s).advice.to_string()).filter(|a| !a.is_empty())
    }
    /// The three profiles as cards. One above what the organisation allows can't be chosen, and says so; one
    /// the organisation fixed leaves the others unavailable the same way. While no profile was ever chosen,
    /// none is the current one. The current one is the one that counts: where the person's own choice is above
    /// what the organisation allows, that is the highest one allowed.
    pub(crate) fn profile_cards(&self, rules: Option<&PermissionSet>) -> Vec<AiCard> {
        let fixed = self.core.settings.get(AUTONOMY).locked;
        let chosen = match rules {
            Some(p) => p.autonomy,
            None => Autonomy::from_id(&self.core.settings.text(AUTONOMY)),
        };
        let cap = rules.and_then(PermissionSet::max_autonomy);
        let counts = chosen.map(|c| cap.map_or(c, |most| c.min(most)));
        let managed = self.say("managed", "", "");
        Autonomy::ALL
            .into_iter()
            .map(|level| {
                let (tone, name) = self.profile_words(Some(level));
                let above = cap.is_some_and(|most| level > most);
                let held = fixed && counts != Some(level);
                let why = match (above, held) {
                    (true, _) => self.say("ai-capped", &managed, &self.level_words(cap)),
                    (false, true) => managed.clone(),
                    _ => String::new(),
                };
                let (note, icon) = match level {
                    Autonomy::Assisted => ("ai-profile-assisted", "eye"),
                    Autonomy::Semi => ("ai-profile-semi", "ai"),
                    Autonomy::Full => ("ai-profile-full", "robot"),
                };
                AiCard {
                    id: level.id().into(),
                    title: name.into(),
                    note: self.say(note, "", "").into(),
                    icon: icon.into(),
                    tone,
                    current: counts == Some(level),
                    off: above || held,
                    why: why.into(),
                    tag: "".into(),
                }
            })
            .collect()
    }
    /// The line the profiles' cards are on, with what is to be said under them: that no profile was chosen
    /// yet, and what holds the one that counts lower than the one chosen.
    fn profile_row(&self, rules: Option<&PermissionSet>, preview: Option<&Preview>) -> SettingRow {
        let cards = self.profile_cards(rules);
        let a = self.api();
        if let Some(list) = put(&a.get_ai_profiles(), cards) {
            a.set_ai_profiles(list);
        }
        let chosen = rules.and_then(|p| p.autonomy);
        let mut notes = Vec::new();
        if rules.is_some() && chosen.is_none() {
            notes.push(self.say("ai-as-before", "", ""));
        }
        let counts = preview.map(|p| (&p.effective.source, p.effective.level));
        // Only the rules that hold a program under what counts everywhere: one at or above it changes nothing.
        let lower = rules.map_or(0, |p| {
            let everywhere = p.autonomy.map(|c| p.max_autonomy().map_or(c, |most| c.min(most)));
            let under = |g: &&shellglow_core::access::Grant| {
                g.autonomy.is_some_and(|a| everywhere.is_none_or(|e| a < e))
            };
            p.grants.iter().filter(under).count()
        });
        match counts {
            Some((Source::Rule(_), Some(level))) if Some(level) != chosen => {
                notes.push(self.say("ai-held-by-rule", &self.level_words(Some(level)), ""));
            }
            // With a profile chosen, the cards above what is allowed say it themselves. The highest profile
            // is no limit, so there is nothing to say about it.
            Some((Source::Organisation, Some(level))) if chosen.is_none() && level < Autonomy::Full => {
                notes.push(self.say(
                    "ai-capped",
                    &self.say("managed", "", ""),
                    &self.level_words(Some(level)),
                ));
            }
            _ if lower > 0 => notes.push(self.say("ai-rules-lower", &lower.to_string(), "")),
            _ => {}
        }
        notes.extend(self.advised(AUTONOMY));
        SettingRow { key: AUTONOMY.into(), kind: 9, note: notes.join("\n").into(), ..SettingRow::default() }
    }

    /// The ways AI programs work as cards. One the organisation left out can't be chosen; the one in use is
    /// the one the core uses, which is the most visible one allowed when the person's own choice isn't.
    fn handling_cards(&self, rules: Option<&PermissionSet>) -> (Vec<AiCard>, Handling, Option<Handling>) {
        let fixed = self.core.settings.get(HANDLING).locked;
        let chosen = Handling::from_id(&self.core.settings.text(HANDLING)).unwrap_or_default();
        let current = match rules {
            Some(p) => p.handling(),
            None => Some(chosen),
        };
        let managed = self.say("managed", "", "");
        let cards = Handling::ALL
            .into_iter()
            .map(|h| {
                let off = rules.is_some_and(|p| !p.place_allowed(h)) || (fixed && current != Some(h));
                let (note, icon) = match h {
                    Handling::Background => ("ai-place-background", "server"),
                    Handling::Dedicated => ("ai-place-dedicated", "terminal"),
                    Handling::Ask => ("ai-place-ask", "help"),
                };
                let tag =
                    if h == Handling::Dedicated { self.say("ai-recommended", "", "") } else { String::new() };
                AiCard {
                    id: h.id().into(),
                    title: self.handling_words(h).into(),
                    note: self.say(note, "", "").into(),
                    icon: icon.into(),
                    tone: 0,
                    current: current == Some(h),
                    off,
                    why: if off { managed.clone() } else { String::new() }.into(),
                    tag: tag.into(),
                }
            })
            .collect();
        (cards, chosen, current)
    }
    /// A way of working in the words Settings has for it.
    fn handling_words(&self, h: Handling) -> String {
        self.setting_word(match h {
            Handling::Background => "Background",
            Handling::Dedicated => "Dedicated terminal",
            Handling::Ask => "Ask me",
        })
    }
    fn handling_row(&self, rules: Option<&PermissionSet>) -> SettingRow {
        let (cards, chosen, current) = self.handling_cards(rules);
        let a = self.api();
        if let Some(list) = put(&a.get_ai_handlings(), cards) {
            a.set_ai_handlings(list);
        }
        let note = match current {
            None => self.say("ai-place-none", &self.say("managed", "", ""), ""),
            Some(used) if used != chosen => {
                self.say("ai-place-instead", &self.handling_words(chosen), &self.handling_words(used))
            }
            _ => String::new(),
        };
        let notes: Vec<String> =
            Some(note).filter(|n| !n.is_empty()).into_iter().chain(self.advised(HANDLING)).collect();
        SettingRow { key: HANDLING.into(), kind: 9, note: notes.join("\n").into(), ..SettingRow::default() }
    }
    /// What is rarely changed about AI terminals, behind a line that opens: how they open and stay, sharing a
    /// terminal of one's own, and the answers kept to "where should this work", each of which can be forgotten.
    fn terminal_rows(&self, body: Vec<SettingRow>, open: bool) -> Vec<SettingRow> {
        let mut rows = vec![SettingRow {
            key: MORE_TERMINALS.into(),
            kind: 10,
            title: self.say("ai-more-terminals", "", "").into(),
            note: self.say("ai-more-terminals-note", "", "").into(),
            on: open,
            action: self.say(if open { "ai-hide" } else { "ai-show" }, "", "").into(),
            ..SettingRow::default()
        }];
        if !open {
            self.state.borrow_mut().ai_forgettable.clear();
            return rows;
        }
        rows.extend(body.into_iter().map(|r| SettingRow { inset: true, ..r }));
        let places = self.core.ai_places();
        rows.push(SettingRow {
            key: "ai:places".into(),
            kind: 11,
            inset: true,
            title: self.say("ai-places-title", "", "").into(),
            note: self
                .say(if places.is_empty() { "ai-places-none" } else { "ai-places-note" }, "", "")
                .into(),
            ..SettingRow::default()
        });
        for (n, kept) in places.iter().enumerate() {
            let who = self.held_program_name(kept.program.as_deref());
            let place = if kept.place == Handling::Background { "ai-kept-background" } else { "ai-kept-tab" };
            rows.push(SettingRow {
                key: format!("{FORGET}{n}").into(),
                kind: 5,
                inset: true,
                title: self.say("ai-on-host", &who, &self.host_words(&kept.host)).into(),
                note: self.say(place, "", "").into(),
                action: self.say("ai-forget", "", "").into(),
                ..SettingRow::default()
            });
        }
        self.state.borrow_mut().ai_forgettable = places.into_iter().map(|r| (r.program, r.host)).collect();
        rows
    }
    /// The limits on what a program does on its own, in one line, with the settings behind it. A limit that
    /// doesn't count yet says so on its own line.
    fn limit_rows(
        &self,
        body: Vec<SettingRow>,
        preview: Option<&Preview>,
        rules: Option<&PermissionSet>,
        open: bool,
    ) -> Vec<SettingRow> {
        if body.is_empty() {
            return body;
        }
        let limits = preview.map(|p| p.limits).unwrap_or_default();
        let words = self.limits_words(&limits);
        let mut rows = vec![SettingRow {
            key: MORE_LIMITS.into(),
            kind: 10,
            title: self.say("ai-limits-title", "", "").into(),
            note: if words.is_empty() { self.say("ai-limits-none", "", "") } else { words }.into(),
            on: open,
            action: self.say(if open { "ai-hide" } else { "ai-change" }, "", "").into(),
            ..SettingRow::default()
        }];
        if !open {
            return rows;
        }
        let raising = rules.is_none_or(|p| p.elevation_minutes().is_some());
        rows.extend(body.into_iter().map(|mut r| {
            r.inset = true;
            let counts = match r.key.as_str() {
                "ai_access.window_minutes" => limits.window.is_some(),
                "ai_access.max_changes_per_window" => limits.per_window.is_some(),
                "ai_access.max_changes_per_minute" => limits.per_minute.is_some(),
                "ai_access.max_failures" => limits.failures.is_some(),
                "ai_access.max_hosts" => limits.hosts.is_some(),
                _ => true,
            };
            if !counts && preview.is_some() {
                let idle = self.say("ai-limit-idle", "", "");
                r.advice = if r.advice.is_empty() { idle } else { format!("{idle}\n{}", r.advice) }.into();
            }
            if r.key == "ai_access.elevation_minutes" && !raising {
                r.locked = true;
                r.from = self.say("ai-raise-not-allowed", "", "").into();
            }
            r
        }));
        rows
    }
    /// The limits in a line: "50 changes in 15 minutes, 20 a minute, pause after 3 failures, 1 host at a time".
    /// Empty when none counts.
    pub(crate) fn limits_words(&self, limits: &Limits) -> String {
        let said = |id: &str, n: u64| self.say(id, &n.to_string(), "");
        let minutes = limits.window.map(|w| (w.as_secs().saturating_add(59) / 60).max(1));
        let mut parts = Vec::new();
        match (limits.per_window, minutes) {
            (Some(changes), Some(minutes)) => parts.push(self.say(
                "ai-limit-in",
                &said("ai-limit-changes", u64::from(changes)),
                &said("ai-minutes", minutes),
            )),
            (Some(changes), None) => parts.push(said("ai-limit-changes", u64::from(changes))),
            (None, Some(minutes)) => parts.push(said("ai-limit-alone", minutes)),
            (None, None) => {}
        }
        if let Some(n) = limits.per_minute {
            parts.push(said("ai-limit-minute", u64::from(n)));
        }
        if let Some(n) = limits.failures {
            parts.push(said("ai-limit-failures", u64::from(n)));
        }
        if let Some(n) = limits.hosts {
            parts.push(said("ai-limit-hosts", u64::from(n)));
        }
        parts.join(", ")
    }
    /// What every AI program may do on every host as the rules stand, in a few lines, over the settings that
    /// limit it. The core's own answer, in words.
    fn summary_row(&self, o: &Outline) -> SettingRow {
        let mut said = self.outline_notes(o);
        said.extend(
            self.preview_lines(&o.preview).iter().map(|(head, what, _)| self.say("ai-line", head, what)),
        );
        said.push(self.say("ai-summary-more", "", ""));
        SettingRow {
            key: "ai:summary".into(),
            kind: 11,
            title: self.say("ai-summary-title", "", "").into(),
            note: said.join("\n").into(),
            ..SettingRow::default()
        }
    }
    /// What stands between the lines of an outline and a call right now, each in a sentence: that AI access is
    /// off or stopped, and that the organisation names the hosts or the programs the lines count for.
    fn outline_notes(&self, o: &Outline) -> Vec<String> {
        let mut notes = Vec::new();
        if let Some(why) = o.closed {
            // The core's words for it are the middle of a sentence: here they start one.
            let why = shellglow_core::words::say(why);
            let mut rest = why.chars();
            let why: String = rest.next().map(|c| c.to_uppercase().chain(rest).collect()).unwrap_or_default();
            notes.push(self.say(if o.lifts { "ai-when-on" } else { "ai-closed" }, &why, ""));
        }
        // By the name of the setting that says which: it is the person's own, or their organisation's.
        if o.hosts_named {
            notes.push(self.say("ai-only-hosts", &self.setting_word("Hosts AI may reach"), ""));
        }
        if o.programs_named {
            notes.push(self.say("ai-only-programs", &self.setting_word("AI programs allowed"), ""));
        }
        notes
    }
    /// What a preview comes to: a line for each way a tool can stand that has any (its heading, the tools, a
    /// mark for it).
    fn preview_lines(&self, p: &Preview) -> Vec<(String, String, &'static str)> {
        [
            ("ai-may-alone", &p.alone, "play"),
            ("ai-may-once", &p.asks_once, "check"),
            ("ai-may-ask", &p.asks, "help"),
            ("ai-may-refused", &p.refused, "close"),
        ]
        .into_iter()
        .filter(|(_, tools, _)| !tools.is_empty())
        .map(|(head, tools, icon)| (self.say(head, "", ""), self.tools_words(tools), icon))
        .collect()
    }
    /// Some tools in words: a whole kind of them by what it does, a part of a kind by the tools' own names, as
    /// the record of what was asked names them.
    fn tools_words(&self, tools: &[Tool]) -> String {
        let mut parts = Vec::new();
        for tier in Tier::ALL {
            let kind: Vec<Tool> = Tool::ALL.into_iter().filter(|t| t.tier() == tier).collect();
            let here: Vec<Tool> = kind.iter().copied().filter(|t| tools.contains(t)).collect();
            if here.is_empty() {
                continue;
            }
            parts.push(if here.len() == kind.len() {
                let words = match tier {
                    Tier::Read => "ai-tier-read",
                    Tier::Act => "ai-tier-act",
                    Tier::Transfer => "ai-tier-transfer",
                };
                self.say(words, "", "")
            } else {
                here.iter().map(|t| t.id()).collect::<Vec<_>>().join(", ")
            });
        }
        parts.join("; ")
    }

    /// A profile's card was pressed. Fully autonomous is asked about first, with what it would let through. So
    /// is the first profile ever chosen: from then on a profile and its limits count, and there is no way back
    /// to having none.
    pub fn ai_pick_profile(&self, id: &str) {
        let Some(level) = Autonomy::from_id(id) else { return };
        // Chosen with the rules there to say what it means: until they are, the page has no cards to press.
        let Some(gate) = self.gate_ready() else { return };
        let rules = gate.permissions();
        let card = self.profile_cards(Some(&rules)).into_iter().find(|c| c.id == id);
        // The one already chosen is not written again, also while a lower one counts in its place.
        if card.is_none_or(|c| c.off) || rules.autonomy == Some(level) {
            return;
        }
        let first = rules.autonomy.is_none();
        if level != Autonomy::Full && !first {
            return self.store_setting(AUTONOMY, id);
        }
        match self.core.ai_outline(Some(level)) {
            Ok(o) => {
                let p = &o.preview;
                // First what stands between these lines and a call right now, where anything does.
                let mut lines: Vec<PlainRow> =
                    self.outline_notes(&o).into_iter().map(|n| line(n, String::new(), "warn")).collect();
                lines.extend(
                    self.preview_lines(p).into_iter().map(|(head, what, icon)| line(head, what, icon)),
                );
                // The lines above are for every program on every host. A rule for one host, group or program
                // counts in their place where it applies, and can allow more there: each is said.
                lines.extend(self.narrow_lines(level, &rules));
                let limits = self.limits_words(&p.limits);
                let limits = if limits.is_empty() { self.say("ai-limits-none", "", "") } else { limits };
                lines.push(line(self.say("ai-may-limits", "", ""), limits, "pause"));
                let note = match level {
                    Autonomy::Assisted => "ai-profile-assisted",
                    Autonomy::Semi => "ai-profile-semi",
                    Autonomy::Full => "ai-profile-full",
                };
                self.state.borrow_mut().ai_asking = Some(level);
                let a = self.api();
                a.set_ai_full_lines(model(lines));
                a.set_ai_full_name(self.level_words(Some(level)).into());
                a.set_ai_full_note(self.say(note, "", "").into());
                a.set_ai_full_top(level == Autonomy::Full);
                a.set_ai_full_first(first);
                a.set_ai_full_open(true);
            }
            Err(e) => self.toast_error(&e),
        }
    }
    /// Where a rule of the person's own for one host, one group or one program counts in place of the lines
    /// for every program on every host: what the core says the profile comes to there, a line for each such
    /// place. Rules that share nothing are left out, they allow no more. At most [`NARROW_SHOWN`] lines; how
    /// many more places there are is said after them.
    fn narrow_lines(&self, level: Autonomy, rules: &PermissionSet) -> Vec<PlainRow> {
        let now = self.core.now();
        let mut places: Vec<(Scope, Option<String>)> = Vec::new();
        for g in &rules.grants {
            let narrow = g.scope != Scope::All || !g.programs.is_empty();
            if !narrow || g.mode == Mode::Off || g.expires_at.is_some_and(|t| t <= now) {
                continue;
            }
            let whose: Vec<Option<String>> = match g.programs.as_slice() {
                [] => vec![None],
                some => some.iter().cloned().map(Some).collect(),
            };
            for who in whose {
                let place = (g.scope.clone(), who);
                if !places.contains(&place) {
                    places.push(place);
                }
            }
        }
        let programs = self.core.programs();
        let groups = self.core.groups();
        let mut lines = Vec::new();
        let mut more = 0usize;
        for (scope, who) in places {
            // A rule for a program that isn't connected any more, or for a host or group that is gone, reaches
            // nothing.
            if who.as_deref().is_some_and(|id| !programs.iter().any(|p| p.id == id)) {
                continue;
            }
            let there = match &scope {
                Scope::All => true,
                Scope::Host(id) => self.core.host(id).is_some(),
                Scope::Group(id) => groups.iter().any(|g| g.id == *id),
            };
            if !there {
                continue;
            }
            // Past the lines that are shown, a place is only counted: nothing is asked about it.
            if lines.len() >= NARROW_SHOWN {
                more += 1;
                continue;
            }
            let Ok(Some(p)) = self.core.ai_preview_at(level, &scope, who.as_deref()) else { continue };
            let name = match who.as_deref() {
                Some(id) => self.held_program_name(Some(id)),
                None => self.say("every-program", "", ""),
            };
            let title = match &scope {
                Scope::All => name,
                Scope::Host(host) => self.say("ai-on-host", &name, &self.host_words(host)),
                Scope::Group(group) => {
                    self.say("ai-in-group", &name, &shellglow_core::hosts::path(Some(group), &groups))
                }
            };
            let said: Vec<String> = self
                .preview_lines(&p)
                .iter()
                .map(|(head, what, _)| self.say("ai-line", head, what))
                .collect();
            lines.push(line(title, said.join("\n"), "server"));
        }
        if more > 0 {
            let count = self.say("ai-may-narrow-count", &more.to_string(), "");
            lines.push(line(self.say("ai-may-narrow", "", ""), count, "server"));
        }
        lines
    }
    /// The question before a profile is chosen was answered. Only a yes writes the setting, only the profile
    /// that was asked about, and only while the organisation still allows it.
    pub fn ai_full_done(&self, yes: bool) {
        let a = self.api();
        let asked = a.get_ai_full_open();
        a.set_ai_full_open(false);
        let level = self.state.borrow_mut().ai_asking.take();
        let Some(level) = level.filter(|_| yes && asked && !self.is_locked()) else { return };
        let rules = self.core.gate().ok().map(|g| g.permissions());
        if self.profile_cards(rules.as_ref()).iter().any(|c| c.id == level.id() && !c.off) {
            self.store_setting(AUTONOMY, level.id());
        }
    }
    /// A card of where AI programs work was pressed.
    pub fn ai_pick_handling(&self, id: &str) {
        let rules = self.core.gate().ok().map(|g| g.permissions());
        let (cards, ..) = self.handling_cards(rules.as_ref());
        if cards.into_iter().find(|c| c.id == id).is_none_or(|c| c.off || c.current) {
            return;
        }
        self.store_setting(HANDLING, id);
    }
    /// A setting is about to be shown by its name: the part of the page that holds it is opened.
    pub(crate) fn ai_reveal(&self, key: &str) {
        let more = match part(key) {
            Part::Terminals => MORE_TERMINALS,
            Part::Limits => MORE_LIMITS,
            _ => return,
        };
        self.state.borrow_mut().ai_more.insert(more);
    }
    /// A button of the page that is no setting's: a part opened or closed, or a remembered answer forgotten.
    /// False when the key is none of these.
    pub(crate) fn ai_setting_action(&self, key: &str) -> bool {
        if let Some(part) = [MORE_TERMINALS, MORE_LIMITS].into_iter().find(|p| *p == key) {
            {
                let mut st = self.state.borrow_mut();
                if !st.ai_more.remove(part) {
                    st.ai_more.insert(part);
                }
            }
            self.refresh_settings();
            return true;
        }
        let Some(n) = key.strip_prefix(FORGET).and_then(|n| n.parse::<usize>().ok()) else { return false };
        let kept = self.state.borrow().ai_forgettable.get(n).cloned();
        if let Some((program, host)) = kept {
            match self.core.ai_forget_place(program.as_deref(), &host) {
                Ok(()) => self.toast(&self.say("ai-forgotten", "", ""), 0),
                Err(e) => self.toast_error(&e),
            }
        }
        self.refresh_settings();
        true
    }

    // ---- raising a profile for a while ----

    /// What the strip's menu offers about the profile of the program that holds this terminal: raising it, when
    /// there is something higher the organisation allows and AI use isn't stopped; ending a raised one; or
    /// neither. Only for a terminal on a saved host, which is where a profile can be raised.
    pub(crate) fn raise_offer(&self, session: &str) -> RaiseOffer {
        let Some(t) = self.core.ai_terminal(session) else { return RaiseOffer::Nothing };
        let host = self.core.session(session).and_then(|s| s.host.clone());
        if host.and_then(|h| self.core.host(&h)).is_none() {
            return RaiseOffer::Nothing;
        }
        if let Source::Raised(id) = &t.effective.source {
            return RaiseOffer::End(id.clone());
        }
        let Ok(gate) = self.core.gate() else { return RaiseOffer::Nothing };
        let rules = gate.permissions();
        // Where no profile was chosen there is none to raise.
        if rules.autonomy.is_none()
            || rules.elevation_minutes().is_none()
            || gate.closed_for(t.held.program.as_deref()).is_some()
        {
            return RaiseOffer::Nothing;
        }
        let top = rules.max_autonomy().unwrap_or(Autonomy::Full);
        match t.effective.level {
            Some(level) if level < top => RaiseOffer::Raise,
            _ => RaiseOffer::Nothing,
        }
    }
    /// Whether raising a profile is offered on the AI access page: 0 not at all (the organisation doesn't allow
    /// it), 1 yes, 2 not right now, with why.
    fn raise_state(&self, gate: &Gate) -> (i32, String) {
        let rules = gate.permissions();
        if rules.elevation_minutes().is_none() {
            return (0, String::new());
        }
        if rules.autonomy.is_none() {
            return (2, self.say("ai-raise-no-profile", "", ""));
        }
        if let Some(why) = gate.closed() {
            return (2, self.explain(&Error::Denied(why.into())));
        }
        if self.core.programs().is_empty() {
            return (2, self.say("ai-raise-no-program", "", ""));
        }
        if self.core.hosts().is_empty() {
            return (2, self.say("ai-raise-no-host", "", ""));
        }
        (1, String::new())
    }
    /// Ask before a profile is raised for a while: for which program on which host (both given when asked from
    /// a terminal), to which profile, for how long, and what that changes. Never while the window is locked,
    /// while AI use is off or stopped, or where the organisation doesn't allow it.
    pub fn raise_ask(&self, about: Option<(Option<String>, Id)>) {
        if self.is_locked() {
            return;
        }
        let gate = match self.core.gate() {
            Ok(gate) => gate,
            Err(e) => return self.toast_error(&e),
        };
        let Some(most) = gate.permissions().elevation_minutes() else {
            return self.toast(&self.say("ai-raise-not-allowed", "", ""), 1);
        };
        if let Some(why) = gate.closed() {
            return self.toast(&self.explain(&Error::Denied(why.into())), 1);
        }
        let fixed = about.is_some();
        let (programs, hosts) = match about {
            Some((program, host)) => {
                let name = self.held_program_name(program.as_deref());
                let label = self.host_words(&host);
                (vec![(program, name)], vec![(host, label)])
            }
            None => {
                let programs = self.core.programs().into_iter().map(|p| (Some(p.id), p.name)).collect();
                let mut hosts: Vec<(Id, String)> =
                    self.core.hosts().into_iter().map(|h| (h.id.clone(), self.host_words(&h.id))).collect();
                hosts.sort_by_cached_key(|h| h.1.to_lowercase());
                (programs, hosts)
            }
        };
        if programs.is_empty() {
            return self.toast(&self.say("share-none", "", ""), 1);
        }
        if hosts.is_empty() {
            return self.toast(&self.say("ai-raise-no-host", "", ""), 1);
        }
        // The longest one allowed is always offered, also when it is none of the usual lengths.
        let mut minutes: Vec<u32> = LENGTHS.into_iter().filter(|m| *m < most).collect();
        minutes.push(most);
        // A quarter of an hour unless told otherwise, or the longest shorter one.
        let minute = minutes.iter().rposition(|m| *m <= 15).unwrap_or(0);
        self.state.borrow_mut().raising.insert(
            self.win.get(),
            Raising { programs, hosts, minutes, minute, fixed, ..Raising::default() },
        );
        self.raise_show();
        self.api().set_raise_open(true);
    }
    /// Another program, host, profile or length was chosen in the question, by its place.
    pub fn raise_pick(&self, what: &str, i: i32) {
        let i = usize::try_from(i).unwrap_or(0);
        {
            let mut st = self.state.borrow_mut();
            let Some(r) = st.raising.get_mut(&self.win.get()) else { return };
            match what {
                // Another program or host has a profile of its own to start from.
                "program" if i < r.programs.len() => (r.program, r.level) = (i, 0),
                "host" if i < r.hosts.len() => (r.host, r.level) = (i, 0),
                "level" if i < r.levels.len() => r.level = i,
                "minutes" if i < r.minutes.len() => r.minute = i,
                _ => return,
            }
        }
        self.raise_show();
    }
    /// Show the question as it stands: the core says what counts for that program on that host now, and what
    /// would count with the profile raised.
    fn raise_show(&self) {
        let win = self.win.get();
        let Some(mut r) = self.state.borrow_mut().raising.remove(&win) else { return };
        let mut d = RaiseData {
            fixed: r.fixed,
            programs: strings(r.programs.iter().map(|p| p.1.clone())),
            hosts: strings(r.hosts.iter().map(|h| h.1.clone())),
            program_at: at(r.program),
            host_at: at(r.host),
            minutes: strings(r.minutes.iter().map(|m| self.say("ai-minutes", &m.to_string(), ""))),
            minute: at(r.minute),
            ..RaiseData::default()
        };
        let chosen = r.programs.get(r.program).cloned().zip(r.hosts.get(r.host).cloned());
        if let Some(((program, name), (host, label))) = chosen {
            d.program = name.into();
            d.host = label.into();
            if let Err(e) = self.raise_fill(&mut r, &mut d, program.as_deref(), &host) {
                d.problem = self.explain(&e).into();
            }
        }
        self.api().set_raise(d);
        self.state.borrow_mut().raising.insert(win, r);
    }
    fn raise_fill(
        &self,
        r: &mut Raising,
        d: &mut RaiseData,
        program: Option<&str>,
        host: &str,
    ) -> shellglow_core::Result<()> {
        let gate = self.core.gate()?;
        let rules = gate.permissions();
        let now = self.core.ai_preview(Some(host), program)?;
        // While no profile was ever chosen and no rule gives one here, there is none to start from. The core
        // then names the most the organisation allows, which is no profile anyone chose.
        let unchosen = rules.autonomy.is_none() && !matches!(now.effective.source, Source::Rule(_));
        let from = now.effective.level.filter(|_| !unchosen);
        // Said only when there is one: the line under it says when there is none.
        d.now = from.map(|level| self.level_words(Some(level))).unwrap_or_default().into();
        let top = rules.max_autonomy().unwrap_or(Autonomy::Full);
        r.levels = match from {
            Some(level) => Autonomy::ALL.into_iter().filter(|a| *a > level && *a <= top).collect(),
            None => Vec::new(),
        };
        r.level = r.level.min(r.levels.len().saturating_sub(1));
        d.levels = strings(r.levels.iter().map(|l| self.level_words(Some(*l))));
        d.level = at(r.level);
        if let Some(why) = gate.closed_for(program) {
            return Err(Error::Denied(why.into()));
        }
        let Some(level) = r.levels.get(r.level).copied() else {
            d.problem = match from {
                None => self.say("ai-raise-unchosen", "", ""),
                Some(level) => self.say("ai-raise-top", &d.program, &self.level_words(Some(level))),
            }
            .into();
            return Ok(());
        };
        let minutes = r.minutes.get(r.minute).copied().unwrap_or(5);
        let then = self.core.ai_preview_raised(level, host, program, minutes)?;
        d.lines = model(self.raise_lines(&now, &then));
        d.ends = self.say("ai-raise-ends", &minutes.to_string(), "").into();
        Ok(())
    }
    /// What raising changes, line by line: what newly goes ahead without asking or is asked about only once,
    /// then what stays asked about or refused, and the limits, which stay as they are.
    fn raise_lines(&self, now: &Preview, then: &Preview) -> Vec<PlainRow> {
        let fresh = |to: &[Tool], from: &[Tool]| -> Vec<Tool> {
            to.iter().copied().filter(|t| !from.contains(t)).collect()
        };
        let mut rows = Vec::new();
        let alone = fresh(&then.alone, &now.alone);
        if !alone.is_empty() {
            rows.push(line(self.say("ai-new-alone", "", ""), self.tools_words(&alone), "play"));
        }
        let once = fresh(&then.asks_once, &now.asks_once);
        if !once.is_empty() {
            rows.push(line(self.say("ai-new-once", "", ""), self.tools_words(&once), "check"));
        }
        if rows.is_empty() {
            rows.push(line(self.say("ai-new-nothing", "", ""), String::new(), "check"));
        }
        if !then.asks.is_empty() {
            rows.push(line(self.say("ai-still-asks", "", ""), self.tools_words(&then.asks), "help"));
        }
        if !then.refused.is_empty() {
            rows.push(line(self.say("ai-may-refused", "", ""), self.tools_words(&then.refused), "close"));
        }
        let limits = self.limits_words(&then.limits);
        if !limits.is_empty() {
            rows.push(line(self.say("ai-may-limits", "", ""), limits, "pause"));
        }
        rows
    }
    /// The question about raising a profile was answered. Only a yes raises it, and never from behind the lock.
    pub fn raise_done(&self, yes: bool) {
        let a = self.api();
        let asked = a.get_raise_open();
        a.set_raise_open(false);
        let r = self.state.borrow_mut().raising.remove(&self.win.get());
        if !yes || !asked || self.is_locked() {
            return;
        }
        let Some(r) = r else { return };
        let chosen = r.programs.get(r.program).zip(r.hosts.get(r.host));
        let length = r.levels.get(r.level).zip(r.minutes.get(r.minute));
        let (Some(((program, name), (host, label))), Some((level, minutes))) = (chosen, length) else {
            return;
        };
        match self.core.ai_raise(program.as_deref(), host, *level, *minutes) {
            Ok(raised) => {
                let who = self.say("ai-on-host", name, label);
                let text = self.say("ai-raised-done", &who, &self.level_words(Some(*level)));
                let end = format!("{LOWER}{}", raised.id);
                self.toast_with(&text, 0, &self.say("ai-end-now", "", ""), &end);
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_held();
        self.refresh_now();
    }
    /// End a raised profile before its time. It only takes from the program, so it works from behind the lock
    /// too (where the core has ended them all already).
    pub fn ai_end_raised(&self, id: &str) {
        match self.core.ai_lower(id) {
            Ok(true) => self.toast(&self.say("ai-lowered", "", ""), 0),
            Ok(false) => {}
            Err(e) => self.toast_error(&e),
        }
        self.refresh_held();
        self.refresh_now();
    }

    // ---- the gate, for what only shows something ----

    /// The gate, once it is built. Building it reads the whole record, and a page is never kept waiting for
    /// that on the window's thread: it is built beside it, and what shows AI access is drawn again then.
    pub(crate) fn gate_ready(&self) -> Option<std::sync::Arc<shellglow_core::access::Gate>> {
        let ready = self.core.gate_ready();
        if ready.is_none() {
            self.warm_gate();
        }
        ready
    }
    /// Build the gate beside the window's thread, once, and draw again what shows AI access when it is there.
    pub fn warm_gate(&self) {
        if self.core.gate_ready().is_some() || self.ai_warming.replace(true) {
            return;
        }
        let core = self.core.clone();
        self.spawn(async move { core.gate().map(|_| ()) }, |ui, built| {
            ui.ai_warming.set(false);
            match built {
                Ok(()) => {
                    if ui.api().get_page() == "settings" {
                        ui.refresh_settings();
                    }
                    ui.refresh_now();
                }
                // Said where the person is looking at AI access; whatever they do there next says it again.
                Err(e) if matches!(ui.api().get_page().as_str(), "settings" | "ai") => ui.toast_error(&e),
                Err(e) => {
                    shellglow_core::crash::note(&format!("the gate for AI programs couldn't be built: {e}"));
                }
            }
        });
    }

    // ---- the AI access page: what is going on right now ----

    /// What AI programs are doing right now: the calls under way, the programs that are paused, how far each
    /// has gone on its own, the profiles that are raised, and the terminals programs hold. Read from the core
    /// as it is at this moment; nothing is kept here.
    pub fn refresh_now(&self) {
        let a = self.api();
        let Some(gate) = self.gate_ready() else { return };
        let (state, why) = self.raise_state(&gate);
        a.set_ai_raise_state(state);
        a.set_ai_raise_why(why.into());
        let rows = self.now_rows(&gate);
        // Which line is where: when that changes, a button may come under a press meant for another.
        let places = |r: &AiNowRow| (r.kind, r.id.clone(), r.act.clone());
        let was: Vec<_> = a.get_ai_now().iter().map(|r| places(&r)).collect();
        if was != rows.iter().map(places).collect::<Vec<_>>() {
            self.now_shape_at.set(Some(std::time::Instant::now()));
        }
        if let Some(list) = put(&a.get_ai_now(), rows) {
            a.set_ai_now(list);
        }
    }
    /// The answers Settings lists as remembered are not the ones kept any more: one was kept with a yes
    /// meanwhile, or went with its program or host. The page is shown again, while that list is open.
    pub(crate) fn ai_places_follow(&self) {
        let shown = {
            let st = self.state.borrow();
            if !st.ai_more.contains(MORE_TERMINALS) {
                return;
            }
            st.ai_forgettable.clone()
        };
        if self.gate_ready().is_none() {
            return;
        }
        let kept: Vec<(Option<String>, Id)> =
            self.core.ai_places().into_iter().map(|r| (r.program, r.host)).collect();
        if kept != shown {
            self.refresh_settings();
        }
    }
    fn now_rows(&self, gate: &Gate) -> Vec<AiNowRow> {
        let now = self.core.now();
        let programs = self.core.programs();
        let name = |program: Option<&str>| self.program_name_among(&programs, program);
        let mut rows = Vec::new();
        for call in gate.active() {
            let known = call.program.as_deref().and_then(|id| programs.iter().find(|p| p.id == id));
            // One Shellglow knows goes by the name it has here. One without a key is "an AI program", with
            // what it calls itself said as that: its own word, which the other lines about it don't use.
            let who = match known {
                Some(p) => p.name.clone(),
                None if call.client.trim().is_empty() => name(None),
                None => self.say("ai-self-named", &name(None), &call.client),
            };
            let host = call.host_id.as_deref().or(call.host.as_deref()).and_then(|h| self.core.host(h));
            let state = if call.waiting_for_person { "ai-waiting" } else { "ai-working" };
            let mut said: Vec<String> = host.map(|h| self.host_words(&h.id)).into_iter().collect();
            said.push(self.say("ai-since", &date(call.started_at), ""));
            said.push(self.say(state, "", ""));
            let tab = self.core.ai_tab_of(&call).unwrap_or_default();
            // What a button does is said by the name Shellglow knows the program by, never by what it calls
            // itself: a program without a key is "an AI program" there.
            let whose = name(call.program.as_deref());
            // With a tab, the line brings it forward and the tab's own strip stops the program. Without one
            // nothing else could: the line stops it on that host, or everywhere when the call names none.
            let (act, action, name, id) = if tab.is_empty() {
                let host = call.host_id.clone().filter(|h| self.core.host(h).is_some());
                let name = match &host {
                    Some(h) => self.say("ai-stop-on", &whose, &self.host_words(h)),
                    None => self.say("ai-stop-everywhere", &whose, ""),
                };
                let whom = call.program.as_deref().unwrap_or_default();
                let id = format!("{whom}{STOP_AT}{}", host.unwrap_or_default());
                ("stop", self.say("ai-stop", "", ""), name, id)
            } else {
                ("show", self.say("ai-show", "", ""), self.say("ai-show-named", &whose, ""), tab.to_string())
            };
            rows.push(AiNowRow {
                kind: 0,
                title: self.say("ai-line", &who, &call.tool).into(),
                detail: said.join("  \u{b7}  ").into(),
                icon: if call.waiting_for_person { "help" } else { "play" }.into(),
                act: act.into(),
                action: action.into(),
                name: name.into(),
                id: id.into(),
                show: tab.into(),
                level: -1.0,
            });
        }
        let paused = gate.pauses();
        // What isn't paused any more has no way to go on: one paused again later is new on screen.
        self.resume_shown.borrow_mut().retain(|p, _| paused.iter().any(|(q, _)| q == p));
        for (program, pause) in paused {
            self.resume_on_screen(program.as_deref(), Some(pause.at));
            let who = name(program.as_deref());
            let why = match pause.why {
                Why::Person => "ai-paused-you",
                Why::Window => "ai-paused-window",
                Why::Requests => "ai-paused-requests",
                Why::Failures => "ai-paused-failures",
            };
            rows.push(AiNowRow {
                kind: 1,
                id: program.unwrap_or_default().into(),
                detail: format!(
                    "{}  \u{b7}  {}",
                    self.say(why, "", ""),
                    self.say("ai-since", &date(pause.at), "")
                )
                .into(),
                icon: "pause".into(),
                act: "resume".into(),
                action: self.say("ai-resume", "", "").into(),
                name: self.say("ai-resume-named", &who, "").into(),
                title: who.into(),
                show: "".into(),
                level: -1.0,
            });
        }
        let limits = gate.limits();
        let metered = programs.iter().map(|p| Some(p.id.as_str())).chain(std::iter::once(None));
        for program in metered {
            let r = gate.reading(program);
            if !(r.open || r.used > 0 || r.failures > 0 || r.busy > 0) {
                continue;
            }
            let mut said = vec![match limits.per_window {
                Some(most) => self.say("ai-changes", &r.used.to_string(), &most.to_string()),
                None => self.say("ai-changes-plain", &r.used.to_string(), ""),
            }];
            if let Some(left) = r.left.filter(|l| r.open && *l > 0) {
                let left = i64::try_from(left).unwrap_or(i64::MAX);
                said.push(self.say("ai-window-left", &Self::minutes_left(left), ""));
            }
            if r.failures > 0 {
                said.push(self.say("ai-failed-row", &r.failures.to_string(), ""));
            }
            if r.busy > 0 {
                said.push(self.say("ai-busy-hosts", &r.busy.to_string(), ""));
            }
            let level = limits
                .per_window
                .filter(|most| *most > 0)
                .map_or(-1.0, |most| (f64::from(r.used) / f64::from(most)).clamp(0.0, 1.0) as f32);
            // A paused program has its own line, with the way to let it go on.
            let pausable = gate.paused(program).is_none();
            rows.push(AiNowRow {
                kind: 2,
                id: program.unwrap_or_default().into(),
                detail: said.join("  \u{b7}  ").into(),
                icon: "ai".into(),
                act: if pausable { "pause" } else { "" }.into(),
                action: self.say("ai-pause", "", "").into(),
                name: self.say("ai-pause-named", &name(program), "").into(),
                title: name(program).into(),
                show: "".into(),
                level,
            });
        }
        for raised in self.core.ai_raised().into_iter().filter(|r| r.until > now) {
            self.watch_raise_end(raised.until);
            let who = name(raised.program.as_deref());
            let host = self.host_words(&raised.host);
            let left = Self::minutes_left(raised.until.saturating_sub(now));
            rows.push(AiNowRow {
                kind: 3,
                id: raised.id.as_str().into(),
                title: self.say("ai-on-host", &who, &host).into(),
                detail: format!(
                    "{}  \u{b7}  {}",
                    self.level_words(Some(raised.level)),
                    self.say("ai-raised-left", &left, "")
                )
                .into(),
                icon: "up".into(),
                act: "end".into(),
                action: self.say("ai-end-now", "", "").into(),
                name: self.say("ai-end-named", &who, &host).into(),
                show: "".into(),
                level: -1.0,
            });
        }
        for s in self.core.sessions() {
            let Some(held) = s.held() else { continue };
            let view = held.kind == HeldAs::View;
            let holder = self.holder_name(&held);
            let title = Some(self.tab_title_of(&s.id)).filter(|t| !t.is_empty());
            let title = title.unwrap_or_else(|| self.name_of(&s));
            let words = if view { "ai-view-tab-plain" } else { "ai-held-tab-plain" };
            rows.push(AiNowRow {
                kind: 4,
                id: s.id.as_str().into(),
                detail: self.say(words, &holder, "").into(),
                icon: if view { "eye" } else { "terminal" }.into(),
                act: if view { "" } else { "take-over" }.into(),
                action: self.say("take-over", "", "").into(),
                name: self.say("ai-take-over-named", &title, "").into(),
                title: title.into(),
                show: s.id.as_str().into(),
                level: -1.0,
            });
        }
        rows
    }
    /// A button of a line of what is going on right now. Taking a terminal over, pausing or stopping a program
    /// and ending a raised profile only take from a program, so they are never dropped; letting a program go
    /// on and bringing a tab forward wait until the person is back.
    pub fn ai_now_do(self: &Rc<Self>, what: &str, id: &str) {
        match what {
            "take-over" => self.ai_do(id, "take-over"),
            "end" => self.ai_end_raised(id),
            "pause" => {
                let program = Some(id).filter(|p| !p.is_empty());
                match self.core.ai_pause(program) {
                    Ok(_) => self.toast(&self.say("ai-paused-done", &self.held_program_name(program), ""), 0),
                    Err(e) => self.toast_error(&e),
                }
                self.refresh_held();
            }
            "stop" => self.ai_stop_there(id),
            _ if self.is_locked() => return,
            "resume" => {
                let calm =
                    self.now_shape_at.get().is_none_or(|t| t.elapsed() > crate::pages::APPROVAL_SETTLE);
                let program = Some(id).filter(|p| !p.is_empty());
                self.ai_resume_pressed(program, &self.held_program_name(program), calm);
            }
            "show" => self.show_pane(id),
            _ => return,
        }
        self.refresh_now();
    }

    /// Stop a program that has no tab to stop it from: on the host its line names, or everywhere when it names
    /// none. Said with the way to let it go on, as the strip of a terminal says it.
    fn ai_stop_there(&self, id: &str) {
        let (program, host) = id.split_once(STOP_AT).unwrap_or((id, ""));
        let program = Some(program).filter(|p| !p.is_empty());
        let host = Some(host).filter(|h| !h.is_empty());
        let name = self.held_program_name(program);
        match self.core.ai_stop_program(program, host) {
            Ok(calls) => {
                let whom = match host {
                    Some(h) => self.say("ai-on-host", &name, &self.host_words(h)),
                    None => name,
                };
                let text = self.say("ai-stopped-there", &whom, &calls.to_string());
                let resume = format!("{}{}", crate::hands::RESUME, program.unwrap_or_default());
                self.toast_with(&text, 1, &self.say("ai-resume", "", ""), &resume);
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_tabs();
        self.refresh_held();
    }

    // ---- the record ----

    /// What a person did about AI programs, as a line of the record says it: the sentence, and anything more
    /// there is to it. None when the record's words for it aren't known; they are then shown as they are.
    pub(crate) fn control_words(
        &self,
        e: &AuditEntry,
        programs: &[shellglow_core::access::Program],
    ) -> Option<(String, String)> {
        let reason = e.reason.as_deref()?;
        // A program without a key of its own is on record by the name it gave. No program has one of these.
        let named = e.program.is_none() && !matches!(e.client.as_str(), "person" | "policy" | "shellglow");
        let who =
            if named { e.client.clone() } else { self.program_name_among(programs, e.program.as_deref()) };
        // The record names the host, or keeps its id: either way it is shown by its name.
        let host_of = |h: &str| match self.core.host(h) {
            Some(_) => self.host_words(h),
            None if h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()) => self.host_words(h),
            None => h.to_string(),
        };
        let host = e.host.as_deref().map(host_of);
        let there = || match &host {
            Some(host) => self.say("ai-on-host", &who, host),
            None => who.clone(),
        };
        let plain = |id: &str| Some((self.say(id, "", ""), String::new()));
        let about = |id: &str| Some((self.say(id, &there(), ""), String::new()));
        // Stopped on one host, or wherever it was: a terminal without a host has no "here".
        let stopped = reason
            .strip_prefix("stopped the program here: ")
            .or_else(|| reason.strip_prefix("stopped the program everywhere: "));
        if let Some(rest) = stopped {
            let counts: Vec<&str> =
                rest.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).collect();
            let more = match counts.as_slice() {
                [calls, terminals] => self.say("audit-stopped-more", calls, terminals),
                _ => String::new(),
            };
            return Some((self.say("audit-stopped", &there(), ""), more));
        }
        if let Some(rest) = reason.strip_prefix("raised the profile to ") {
            let (level, length) = rest.split_once(" for ")?;
            let level = self.level_words(Some(Autonomy::from_id(level)?));
            let minutes = length.strip_suffix(" minutes")?;
            return Some((self.say("audit-raised", &there(), &level), self.say("audit-for", minutes, "")));
        }
        if let Some(why) = reason.strip_prefix("the raised profile ended: ") {
            let id = match why {
                "Shellglow was locked" => "audit-raise-locked",
                "its time is over" => "audit-raise-over",
                "the program was disconnected" => "audit-raise-gone",
                "nothing is shared there any more" => "audit-raise-unbacked",
                _ => return None,
            };
            return about(id);
        }
        if let Some(level) = reason.strip_prefix("the profile is now ") {
            return Some(match Autonomy::from_id(level) {
                Some(level) => (self.say("audit-profile", &self.level_words(Some(level)), ""), String::new()),
                None => (self.say("audit-profile-none", "", ""), String::new()),
            });
        }
        if let Some(place) = reason.strip_prefix("programs now work: ") {
            let place = self.handling_words(Handling::from_id(place)?);
            return Some((self.say("audit-handling", &place, ""), String::new()));
        }
        if let Some(rest) = reason.strip_prefix("the raised profile on ") {
            let (on, id) = match rest.strip_suffix(" ended early") {
                Some(on) => (on, "audit-raise-early"),
                None => (rest.strip_suffix(" now ends sooner")?, "audit-raise-sooner"),
            };
            return Some((self.say(id, &host_of(on), ""), String::new()));
        }
        // What Shellglow took back by itself: why, and how many terminals.
        if let Some((why, rest)) = reason.split_once(": ")
            && let Some(terminals) = rest.strip_suffix(" terminals taken back")
            && !terminals.is_empty()
            && terminals.bytes().all(|b| b.is_ascii_digit())
        {
            let said = match why {
                "the program is not connected any more" => self.say("audit-gone", &who, ""),
                "the program was disconnected" => self.say("audit-disconnected", &who, ""),
                "AI access has been on for as long as it may" => self.say("audit-time-over", "", ""),
                _ => return None,
            };
            return Some((said, self.say("audit-taken-more", terminals, "")));
        }
        if let Some(why) = reason.strip_prefix("paused: ") {
            let why = [Why::Person, Why::Window, Why::Requests, Why::Failures]
                .into_iter()
                .find(|w| w.words() == why)?;
            let id = match why {
                Why::Person => "audit-paused",
                Why::Window => "audit-paused-window",
                Why::Requests => "audit-paused-requests",
                Why::Failures => "audit-paused-failures",
            };
            return Some((self.say(id, &who, ""), String::new()));
        }
        if let Some(place) =
            reason.strip_prefix("the person keeps this answer for the program on this host: ")
        {
            let id = match Handling::from_id(place)? {
                Handling::Background => "audit-kept-background",
                Handling::Dedicated => "audit-kept-tab",
                Handling::Ask => return None,
            };
            return about(id);
        }
        match reason {
            "the person shared this terminal with the program" => about("audit-shared"),
            // For good, on this host: the command is what the line is about.
            "always allowed" => Some((
                self.say("audit-always-on", host.as_deref().unwrap_or_default(), ""),
                e.detail.clone().unwrap_or_default(),
            )),
            "paused every program: who was paused couldn't be read" => plain("audit-paused-all"),
            "paused the program" => Some((self.say("audit-paused", &who, ""), String::new())),
            "let the program go on" => Some((self.say("audit-resumed", &who, ""), String::new())),
            "took the terminal back from the program" => about("audit-taken"),
            "shared a terminal with the program" => about("audit-shared"),
            "took back the raised profile" => about("audit-lowered"),
            "wants to be asked again where the program works" => about("audit-asks-where"),
            "the limits on what programs do on their own changed" => plain("audit-limits"),
            "terminals a person opened may be shared with programs" => plain("audit-sharing-on"),
            "terminals a person opened may no longer be shared with programs" => plain("audit-sharing-off"),
            "turned on" => plain("audit-on"),
            "turned off" => plain("audit-off"),
            "stopped with the kill switch" => plain("audit-kill"),
            _ => None,
        }
    }
    /// Why a call was let through, asked about or shown where it was, in the person's language where the
    /// record's words for it are known: the profile it was judged under, and where its output was shown.
    pub(crate) fn audit_reason(&self, reason: &str) -> String {
        // A sentence the core says whole is translated whole, also one with a semicolon in it.
        let numbered = |start: &str, end: &str| {
            let n = reason.strip_prefix(start)?.strip_suffix(end)?;
            n.parse::<u32>().ok().map(|n| n.to_string())
        };
        if let Some(n) = numbered("this program may make ", " changes a minute on its own; try again shortly")
        {
            return self.say("audit-rate", &n, "");
        }
        if let Some(n) = numbered("this program is busy on ", " hosts, and may work on no more at a time") {
            return self.say("audit-hosts", &n, "");
        }
        if reason.contains("; ") {
            let whole = shellglow_core::words::say(reason);
            if whole != reason {
                return whole;
            }
        }
        let part = |said: &str| {
            if let Some(level) = Autonomy::from_id(said) {
                return self.say("audit-under", &self.level_words(Some(level)), "");
            }
            let id = match said {
                "shown in the program's own tab" => "audit-own-tab",
                "in a terminal the person shared" => "audit-shared-terminal",
                "the person shared this terminal with the program" => "audit-you-shared",
                "the person chooses where it works" => "audit-you-choose",
                "it is a terminal the person opened" => "audit-your-terminal",
                "under Assisted, every change is asked about" => "audit-asks-assisted",
                "under Semi-autonomous, a change is asked about once in each session" => "audit-asks-semi",
                "every change is asked about" => "audit-asks-each",
                "a change is asked about once in each session" => "audit-asks-once",
                "always allowed" => "audit-always",
                // Whatever else the core gives as a reason, in the words it is translated with.
                _ => return shellglow_core::words::say(said),
            };
            self.say(id, "", "")
        };
        reason.split("; ").map(part).collect::<Vec<_>>().join("; ")
    }
}
