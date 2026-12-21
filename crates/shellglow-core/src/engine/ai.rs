// SPDX-License-Identifier: GPL-3.0-only
//! AI access: the one door, and what is behind it.

use super::Core;
use crate::access::programs::WEB;
use crate::access::{
    AccessPolicy, Audit, Autonomy, Candidate, CommandOutput, Control, Effective, Elevation, Event, FileInfo,
    FileSink, ForwardInfo, Gate, GateOptions, GateParts, Grant, Handling, Holder, HostInfo, HostScope,
    Limits, Mode, NewEntry, Outline, Pause, PermissionSet, Place, Placed, Preview, Program, Reading,
    Remembered, Scope, SessionInfo, SnippetInfo, Standing, Tool, Why, Workspace,
};
use crate::fs::BoxFuture;
use crate::live::{Held, HeldAs, Live, NotHanded, Sent, State};
use crate::model::{Forward, Snippet};
use crate::{Error, Result, hosts, tunnel};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

/// When the person last turned AI access on.
const TURNED_ON: &str = "ai.turned_on";
const ENABLED: &str = "ai_access.enabled";
/// How long until a stop that couldn't be written down is tried again.
const SAVE_AGAIN: Duration = Duration::from_secs(5);
/// Commands allowed for good.
const STANDING: &str = "ai.standing";
/// The AI programs a person connected.
const PROGRAMS: &str = "ai.programs";
/// How long a burst of changes the AI access page is told of may last before it is told.
const AI_SETTLE: Duration = Duration::from_millis(250);
/// Whether this profile used AI access before there were profiles to choose from (ADR 0021 R12). Written once.
const AS_BEFORE: &str = "ai.as_before";
/// The programs that are paused: a pause outlasts a restart (ADR 0021 R13).
const PAUSED: &str = "ai.paused";
/// What the person said to do for one program on one host, when asked where it should work (ADR 0021 R14).
const PLACES: &str = "ai.places";
const AUTONOMY: &str = "ai_access.autonomy";
const HANDLING: &str = "ai_terminals.handling";
/// The most terminals of its own one program has open at once.
const MOST_OWN: usize = 8;
/// Why a profile isn't raised where the rules share nothing a program could change.
const UNBACKED: &str =
    "your rules give this program nothing to change on this host, so there is nothing to raise";

/// A terminal an AI program holds, or a view of its commands, as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiTerminal {
    pub held: Held,
    /// The profile that counts for that program on this terminal's host.
    pub effective: Effective,
    /// Why the program is paused, if it is.
    pub paused: Option<Pause>,
    /// What its meter shows against its limits.
    pub reading: Reading,
    pub limits: Limits,
    /// Whether a call of that program about this host or terminal is under way.
    pub busy: bool,
    /// Whether one of them waits for the person.
    pub waiting: bool,
}

impl Core {
    /// Whether a program Shellglow set up came in with its key since Shellglow started: it really loaded
    /// Shellglow, not only has it in its settings. Nothing came in before the door was built.
    pub fn program_seen(&self, id: &str) -> bool {
        self.gate.get().is_some_and(|g| g.has_seen(id))
    }
    /// Call `told` (on one of the runtime's threads) whenever something the AI access page shows may have changed:
    /// a program set up or coming in for the first time with its key, the rules, the kill switch, a call on
    /// record. A burst is told once, a moment later, so a busy program doesn't keep the page reading. Stops when
    /// the door is gone.
    pub fn watch_ai(&self, told: impl Fn() + Send + 'static) -> Result<()> {
        let mut heard = self.gate()?.status();
        heard.mark_unchanged();
        self.runtime.spawn(async move {
            while heard.changed().await.is_ok() {
                tokio::time::sleep(AI_SETTLE).await;
                heard.mark_unchanged();
                told();
            }
        });
        Ok(())
    }
    /// Says what the removal of a download that didn't finish left, and where: to the person, and in the
    /// record of AI access, which is kept. Nothing else would say it: the call it happened in was cancelled or
    /// has failed for another reason, and nothing is written through `log`. The person is told whether or not
    /// the record could be written, and the page that shows the record is told to read it again: this may
    /// come long after the cancelled call's own lines were shown.
    pub(crate) fn left_over(&self, left: &Leftover) {
        let (place, reason, partial) = match left {
            Leftover::Beside(at) => {
                (at, "what took the name of a cancelled download couldn't go back to it", false)
            }
            Leftover::Partial(at) => {
                (at, "what was fetched of a download that didn't finish couldn't be removed", true)
            }
        };
        let at = place.display().to_string();
        if let Some(gate) = self.gate.get() {
            let entry = NewEntry {
                detail: Some(at),
                reason: Some(reason.into()),
                ..NewEntry::new(0, Event::Control, "download", "download_file")
            };
            if gate.audit().record(entry).is_ok() {
                gate.stirred();
            }
        }
        self.tell(super::Event::Toast(super::Toast::LeftBehind { partial, at: place.clone() }));
    }
    /// The gate, if it is built already. For what only shows something: building it reads the whole record,
    /// which a window never waits for on its own thread.
    pub fn gate_ready(&self) -> Option<Arc<Gate>> {
        self.gate.get().cloned()
    }
    /// The one door for AI programs. Built on first use.
    pub fn gate(&self) -> Result<Arc<Gate>> {
        if let Some(g) = self.gate.get() {
            return Ok(g.clone());
        }
        // One at a time: two gates would write two records into the same file, each with its own chain.
        let _building = BUILDING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(g) = self.gate.get() {
            return Ok(g.clone());
        }
        crate::store::make_private(self.profile())?;
        let sink = Arc::new(FileSink::open(self.profile().join("audit.jsonl"))?);
        let audit = Audit::open(sink, self.clock.clone())?.with_scrub(self.secrets.clone());
        let grants = self.store.setting("ai.grants")?.unwrap_or_default();
        let (permissions, problems) = self.permissions(grants);
        let g = Gate::new(GateParts {
            workspace: Arc::new(AiWorkspace(self.me.clone())),
            permissions,
            audit,
            approver: self.approvals.clone(),
            clock: self.clock.clone(),
            scrub: self.secrets.clone(),
            options: GateOptions::default(),
        });
        note_problems(&g, problems);
        // A program that was paused stays paused until a person lets it go on, also after a restart.
        // Read so that a list that is there and can't be made sense of is an error too, never "nobody".
        let paused = match self.store.checked_setting(PAUSED) {
            Ok(all) => all.unwrap_or_default(),
            Err(e) => {
                // Who was paused isn't known, so everyone is: a person lets go on whoever should.
                log::warn!("which AI programs were paused couldn't be read, so all of them are paused: {e}");
                let pause = Pause { why: Why::Person, at: self.now() };
                g.paused_everyone();
                let known = self.programs().into_iter().map(|p| Some(p.id));
                known.chain([None]).map(|who| (who, pause)).collect()
            }
        };
        g.restore_pauses(paused);
        // The web door's key is never kept across a restart: a person turns it on each time.
        let mut programs = self.programs();
        if programs.iter().any(|p| p.id == WEB) {
            programs.retain(|p| p.id != WEB);
            self.store.set_setting(PROGRAMS, &programs)?;
        }
        g.set_programs(programs);
        Ok(self.gate.get_or_init(|| g).clone())
    }
    /// Grants, under the policy as it is now, and the rules of it that couldn't be used.
    fn permissions(&self, grants: Vec<Grant>) -> (PermissionSet, Vec<String>) {
        let mut p = PermissionSet::with_grants(grants);
        p.standing = self.standing();
        p.local_folders = self
            .settings
            .list("ai_access.local_folders")
            .into_iter()
            .filter(|f| !f.trim().is_empty())
            .map(std::path::PathBuf::from)
            .collect();
        if self.settings.bool("ai_access.enabled") {
            // From when the person turned it on: closing and opening the app doesn't start the time again.
            let since = self.store.setting(TURNED_ON).ok().flatten().unwrap_or_else(|| self.now());
            p.enable(since);
        }
        // How much programs do on their own, and where (ADR 0021 R12 to R15). A profile that used AI access
        // before any of this existed keeps its rules as they counted then, without a profile and without limits,
        // until the person chooses a profile: from then on everything counts as for anyone else. Before that a
        // limit counts once the person set it themselves; what the organisation limits always counts
        // ([`ai_policy`](Self::ai_policy)).
        let s = &self.settings;
        let as_before = self.ai_as_before() && s.own(AUTONOMY).is_none();
        let set = |key: &str| !as_before || s.own(key).is_some();
        // What the person chose themselves, where they did: what the organisation allows is applied to it by the
        // rules, which can then say why a program gets less than was chosen.
        let chosen = || s.own(AUTONOMY).and_then(|v| v.as_str().and_then(Autonomy::from_id));
        let resolved = || Autonomy::from_id(&s.text(AUTONOMY)).unwrap_or_default();
        p.autonomy = set(AUTONOMY).then(|| chosen().unwrap_or_else(resolved));
        let limit = |key: &str| set(key).then(|| u32::try_from(s.int(key)).unwrap_or(1).max(1));
        p.limits = Limits {
            window: limit("ai_access.window_minutes").map(|m| Duration::from_secs(u64::from(m) * 60)),
            per_window: limit("ai_access.max_changes_per_window"),
            per_minute: limit("ai_access.max_changes_per_minute"),
            failures: limit("ai_access.max_failures"),
            hosts: limit("ai_access.max_hosts"),
        };
        p.handling = Handling::from_id(&s.text(HANDLING)).unwrap_or_default();
        // Read once, when the rules are first built. From then on the gate has them, also one that couldn't be
        // saved yet: what was kept or forgotten meanwhile is never undone by reading an older list.
        p.places = match self
            .gate
            .get()
            .map(|g| Ok(Some(g.permissions().places)))
            .unwrap_or_else(|| self.store.setting(PLACES))
        {
            Ok(all) => all.unwrap_or_default(),
            Err(e) => {
                // Without them the person is asked again, which is the careful way round.
                log::warn!("the kept answers about where AI programs work couldn't be read: {e}");
                Vec::new()
            }
        };
        p.sharing = s.bool("ai_access.share_terminals");
        // Rules that can't be used are made stricter, never left out, so there is nothing to ask the person.
        let problems = p.tighten(&self.ai_policy());
        (p, problems)
    }
    fn ai_policy(&self) -> AccessPolicy {
        let s = &self.settings;
        let list = |k: &str| {
            let v = s.list(k);
            (!v.iter().any(|x| x == "*")).then(|| v.into_iter().collect::<BTreeSet<_>>())
        };
        AccessPolicy {
            enabled: Some(s.bool("ai_access.enabled")),
            max_mode: Some(match s.text("ai_access.max_mode").as_str() {
                "allow" => Mode::Allow,
                "ask_once" => Mode::AskOnce,
                "ask" => Mode::Ask,
                "read" => Mode::Read,
                _ => Mode::Off,
            }),
            allowed_tools: list("ai_access.allowed_tools")
                .map(|v| v.iter().filter_map(|t| Tool::from_id(t)).collect()),
            allowed_tiers: list("ai_access.allowed_tiers")
                .map(|v| v.iter().filter_map(|t| crate::access::Tier::from_id(t)).collect()),
            allowed_hosts: list("ai_access.allowed_hosts"),
            denied_commands: s.list("ai_access.denied_commands"),
            max_session_minutes: u32::try_from(s.int("ai_access.max_session_minutes")).ok(),
            web_allowed: Some(s.bool("ai_access.web_allowed")),
            allowed_programs: list("ai_access.allowed_programs"),
            // The most the organisation allows, whatever the person chose: what the setting comes to when the
            // person asks for everything.
            max_autonomy: {
                let most = s.policy().resolve(AUTONOMY, Some(&shellglow_policy::Value::Str("full".into())));
                most.value.as_str().and_then(Autonomy::from_id)
            },
            elevation_allowed: Some(s.bool("ai_access.elevation_allowed")),
            max_elevation_minutes: u32::try_from(s.int("ai_access.elevation_minutes")).ok(),
            allowed_places: Some(
                s.list("ai_access.session_handling_allowed")
                    .iter()
                    .filter_map(|h| Handling::from_id(h))
                    .collect(),
            ),
            // The organisation's own limits, whatever the person set and whether or not this profile has limits
            // of its own yet.
            limits: {
                let most = |key: &str| {
                    let most = s.policy().ceiling(key)?.as_int()?;
                    Some(u32::try_from(most).unwrap_or(1).max(1))
                };
                Limits {
                    window: most("ai_access.window_minutes").map(|m| Duration::from_secs(u64::from(m) * 60)),
                    per_window: most("ai_access.max_changes_per_window"),
                    per_minute: most("ai_access.max_changes_per_minute"),
                    failures: most("ai_access.max_failures"),
                    hosts: most("ai_access.max_hosts"),
                }
            },
            // What the organisation allows, not what the person chose: a person who turned sharing off isn't
            // told their organisation forbids it.
            sharing_allowed: s
                .policy()
                .resolve("ai_access.share_terminals", Some(&shellglow_policy::Value::Bool(true)))
                .value
                .as_bool(),
        }
    }
    /// Whether this profile used AI access before there were profiles to choose from: then its rules count as
    /// they did (no profile, no limits, commands out of sight) until the person chooses a profile. Anyone else
    /// starts with the careful defaults, and so does a profile where this couldn't be written down.
    pub fn ai_as_before(&self) -> bool {
        self.store.setting::<bool>(AS_BEFORE).ok().flatten().unwrap_or(false)
    }
    /// Decide whether this profile used AI access before there were profiles, once, when the core starts on it:
    /// before anything in this run can save a rule and so look like an earlier version did. Kept from then on.
    pub(super) fn settle_ai_start(&self) -> Result<()> {
        if self.store.setting::<bool>(AS_BEFORE)?.is_some() {
            return Ok(());
        }
        // Found once in a run, before anything was saved in it. Where it couldn't be written down then, it is
        // what is written later ([`Self::ai_settled`]), not what the profile looks like by then.
        let found = *self.ai_start.lock().unwrap_or_else(PoisonError::into_inner);
        let used = match found {
            Some(used) => used,
            None => {
                !self.grants().is_empty()
                    || !self.programs().is_empty()
                    || !self.standing().is_empty()
                    || self.store.setting::<i64>(TURNED_ON)?.is_some()
                    || self.settings.own(ENABLED).is_some()
            }
        };
        *self.ai_start.lock().unwrap_or_else(PoisonError::into_inner) = Some(used);
        // Not where the organisation decides where programs work: then that is what counts anyway.
        if used && self.settings.own(HANDLING).is_none() && !self.settings.get(HANDLING).locked {
            // Commands stay out of sight, as they were. Written down, so the settings show it as chosen.
            self.settings.set(HANDLING, shellglow_policy::Value::Str(Handling::Background.id().into()))?;
        }
        // Last: what went wrong halfway is decided anew the next time.
        self.store.set_setting(AS_BEFORE, &used)
    }
    /// Before anything is saved that an earlier version could have saved too (a rule, a program, a command
    /// allowed for good, AI access turned on): whether AI access was used before is written down first, as it
    /// was found when this run started. Refused while that can't be written, so nothing saved now can pass
    /// for earlier use the next time Shellglow starts.
    fn ai_settled(&self) -> Result<()> {
        self.settle_ai_start()
    }
    /// Whether the rules still count as they did before there were profiles: this profile used AI access then,
    /// and nobody has chosen a profile since.
    pub fn ai_profile_unchosen(&self) -> bool {
        self.gate().is_ok_and(|g| g.permissions().autonomy.is_none())
    }
    /// Whether this program may use AI access at all (`None`: one without a key). What the AI access page offers
    /// to connect follows it. Read from the settings by the gate's own rule, without building the gate, which
    /// reads the whole record: the window asks this on its own thread.
    pub fn program_allowed(&self, id: Option<&str>) -> bool {
        let only = self.ai_policy().allowed_programs;
        let mut p = PermissionSet::new();
        drop(p.tighten(&AccessPolicy { allowed_programs: only, ..AccessPolicy::default() }));
        p.policy_allows_program(id)
    }
    pub fn grants(&self) -> Vec<Grant> {
        self.store.setting("ai.grants").ok().flatten().unwrap_or_default()
    }
    /// Turn AI access on or off. Policy still decides how far it goes.
    pub fn set_ai(&self, on: bool) -> Result<()> {
        if on {
            self.ai_settled()?;
            self.settings.set(ENABLED, shellglow_policy::Value::Bool(true))?;
            self.store.set_setting(TURNED_ON, &self.now())?;
        } else {
            self.stay_off(ENABLED)?;
        }
        let (fresh, problems) = self.permissions(self.grants());
        let gate = self.gate()?;
        note_problems(&gate, problems);
        gate.update(|p| {
            let stopped = p.kill_switch;
            // Yeses of this session and profiles raised for a while end when it is turned off or on anew.
            *p = fresh;
            p.kill_switch = stopped;
        });
        if !on {
            // Off: no program types anywhere any more. What runs in those terminals is left alone.
            self.ai_let_go(None, None);
        }
        if on {
            // Turning it on is how a person takes the kill switch back.
            gate.release();
            // Assist may act again, if its own switch is on.
            self.assist_refresh();
        }
        Ok(())
    }
    /// Change a setting, and let what depends on it know at once.
    pub fn change_setting(&self, key: &str, value: shellglow_policy::Value) -> Result<()> {
        self.log_days_fit(key, &value)?;
        if key == ENABLED {
            // The switch, by its setting: whether AI access was used before is written down first, as for
            // [`Core::set_ai`], so this can't pass for earlier use the next time Shellglow starts. Turning it
            // off is never held up by that.
            let settled = self.ai_settled();
            if value == shellglow_policy::Value::Bool(true) {
                settled?;
            } else if let Err(e) = settled {
                log::warn!("whether AI access was used before couldn't be written down: {e}");
            }
        }
        self.settings.set(key, value)?;
        self.setting_changed(key)
    }
    /// Give up the person's own choice: back to what the organisation recommends, or the default.
    pub fn reset_setting(&self, key: &str) -> Result<()> {
        self.log_days_fit(key, &self.settings.policy().resolve(key, None).value)?;
        if key == AUTONOMY && self.settings.own(AUTONOMY).is_some() && self.ai_as_before() {
            // A profile had already been chosen, so resetting it returns to Assisted, never back to legacy mode.
            self.store.set_setting(AS_BEFORE, &false)?;
        }
        self.settings.reset(key)?;
        self.setting_changed(key)
    }
    fn log_days_fit(&self, key: &str, value: &shellglow_policy::Value) -> Result<()> {
        // Logs are deleted after a time, but never before the time they must be kept.
        let n = value.as_int().unwrap_or(0);
        let (delete, keep) =
            (self.settings.int("logs.retention_days"), self.settings.int("logs.min_keep_days"));
        if key == "logs.retention_days" && n > 0 && n < keep {
            return Err(Error::Invalid(format!(
                "logs are kept at least {keep} days, so they can't be deleted sooner"
            )));
        }
        if key == "logs.min_keep_days" && delete > 0 && n > delete {
            return Err(Error::Invalid(format!(
                "logs are deleted after {delete} days, so they can't be kept longer"
            )));
        }
        Ok(())
    }
    /// What depends on a setting learns that it changed.
    fn setting_changed(&self, key: &str) -> Result<()> {
        if key == crate::scrollback::SETTING {
            self.fit_scrollback();
        }
        if key == "ai_terminals.keep_open" && !self.settings.bool(key) {
            // Views that are open and resting close after their while too, not only those a command ends in
            // from now on.
            for view in self.sessions() {
                if view.held().is_some_and(|h| h.kind == HeldAs::View) {
                    self.ai_view_rests(&view);
                }
            }
        }
        if key.starts_with("ai_access.") || key == HANDLING {
            // A profile was chosen: from here on this profile is like any other, also when the choice is taken
            // back later. Written down last: the rules follow the choice also when that can't be.
            let chosen = key == AUTONOMY && self.settings.own(AUTONOMY).is_some() && self.ai_as_before();
            let gate = self.gate()?;
            let now = gate.permissions();
            let (mut fresh, problems) = self.permissions(now.grants.clone());
            note_problems(&gate, problems);
            fresh.enabled_at = now.enabled_at.or(fresh.enabled_at);
            let off = key == ENABLED && !self.settings.bool(ENABLED);
            gate.update(|p| {
                // As it is this moment, not as it was when the rules were read: a stop that came in between
                // stays a stop.
                fresh.kill_switch = p.kill_switch;
                // Yeses for this session stay; the new rules still decide whether they count. So do profiles
                // raised for a while, as far as the new rules still allow them. Turned off, both end, as with
                // the switch itself.
                if !off {
                    fresh.once = std::mem::take(&mut p.once);
                    fresh.keep_raised(std::mem::take(&mut p.elevations));
                }
                *p = fresh;
            });
            if off {
                // Off, whichever way it was turned off: no program types anywhere any more.
                self.ai_let_go(None, None);
            }
            if !self.settings.bool("ai_access.share_terminals") {
                // Sharing was turned off: what was shared goes back to the person.
                self.ai_let_go_shared();
            }
            if chosen {
                self.store.set_setting(AS_BEFORE, &false)?;
            }
            if key == "ai_access.web_allowed" && !self.settings.bool(key) {
                // Its key goes too, so nothing is left that could open it when it is allowed again.
                self.forget_program(WEB)?;
            }
        }
        if key == "vault.auto_lock_minutes" {
            self.secrets.set_auto_lock(super::vault::never_or(&self.settings, key, 15, 1440));
        }
        if key.starts_with("vault.") {
            self.secrets.vault().set_rules(super::vault::vault_rules(&self.settings));
        }
        if key == super::PASSBOLT_ADDRESS {
            // Another server means Passbolt has to be connected again before its key goes anywhere.
            self.passbolt.set_address(&self.settings.text(key));
        }
        if key == "vault.provider_cache_seconds" {
            self.secrets.set_provider_cache(super::provider_cache(&self.settings));
        }
        if key.starts_with("transfer.") || key == "sftp.max_parallel" {
            self.transfer_settings_changed();
        }
        if key.starts_with("ai_assist.") {
            self.assist_setting_changed(key);
        }
        Ok(())
    }
    /// Lock the app: secrets are wiped, and assistants stop.
    pub fn lock(&self) {
        self.secrets.lock();
        self.locked_now();
    }
    pub(super) fn locked_now(&self) {
        if let Some(g) = self.gate.get() {
            if self.secrets.is_locked() {
                // A profile raised for a while doesn't outlast the person being away.
                g.end_elevations("Shellglow was locked");
            }
            g.recheck();
        }
    }
    /// Stop every call, and leave AI access off until a person turns it on again.
    pub fn stop_ai(&self) -> Result<()> {
        self.gate()?.kill();
        // The kill switch stops Assist too, and it stays off (ADR 0032 §1).
        self.assist_kill();
        self.set_ai(false)
    }
    /// Turns an AI setting off so that it stays off. It is off at once, even when the file can't be written; then
    /// the person is told, and it is tried again until it is written or turned on again.
    pub(super) fn stay_off(&self, key: &'static str) -> Result<()> {
        if key == ENABLED
            && let Err(e) = self.ai_settled()
        {
            // Off all the same: it is only so that this switch can't pass for earlier use the next time.
            log::warn!("whether AI access was used before couldn't be written down: {e}");
        }
        match self.settings.turn_off(key) {
            Ok(()) => return Ok(()),
            Err(e @ (Error::Denied(_) | Error::Invalid(_) | Error::NotFound(_))) => return Err(e),
            Err(e) => crate::crash::note(&format!("{key} is off, but that couldn't be saved: {e}")),
        }
        let first = {
            let mut waiting = self.waiting_stops();
            let first = waiting.is_empty();
            waiting.insert(key);
            // Told while nobody else can change it, so that the last thing told is how it is.
            if first {
                self.tell(super::Event::StopsUnsaved(true));
            }
            first
        };
        if first {
            let me = self.me.clone();
            self.runtime.spawn(async move {
                loop {
                    tokio::time::sleep(SAVE_AGAIN).await;
                    if me.upgrade().is_none_or(|core| core.save_stops()) {
                        return;
                    }
                }
            });
        }
        Ok(())
    }
    /// Writes down the stops that couldn't be before. Whether none is left.
    pub(super) fn save_stops(&self) -> bool {
        let mut waiting = self.waiting_stops();
        if waiting.is_empty() {
            return true;
        }
        waiting.retain(|key| self.settings.save_off(key).is_err());
        if waiting.is_empty() {
            self.tell(super::Event::StopsUnsaved(false));
        }
        waiting.is_empty()
    }
    fn waiting_stops(&self) -> MutexGuard<'_, BTreeSet<&'static str>> {
        self.unsaved_stops.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Whether AI use was stopped and that isn't written down yet.
    pub fn stops_unsaved(&self) -> bool {
        !self.waiting_stops().is_empty()
    }
    /// Whether the record of what assistants did is still whole.
    pub fn audit_problem(&self) -> Option<String> {
        self.gate().and_then(|g| g.audit().verify()).err().map(|e| e.to_string())
    }
    /// Commands allowed for good, from questions.
    pub fn standing(&self) -> Vec<Standing> {
        self.store.setting(STANDING).ok().flatten().unwrap_or_default()
    }
    /// "Always allow" on a waiting question. The question itself still has to be answered.
    pub fn allow_always(&self, question: u64) -> Result<()> {
        self.ai_settled()?;
        let gate = self.gate()?;
        gate.allow_always(question)?;
        self.store.set_setting(STANDING, &gate.permissions().standing)
    }
    pub fn remove_standing(&self, id: &str) -> Result<()> {
        let mut all = self.standing();
        all.retain(|s| s.id != id);
        self.store.set_setting(STANDING, &all)?;
        self.gate()?.update(|p| p.standing = all);
        Ok(())
    }
    /// The AI programs a person connected, each known by its own key.
    pub fn programs(&self) -> Vec<Program> {
        self.store.setting(PROGRAMS).ok().flatten().unwrap_or_default()
    }
    /// A program gets a new key, which replaces any it had. Give the key to that program and nobody else.
    pub fn connect_program(&self, id: &str, name: &str) -> Result<zeroize::Zeroizing<String>> {
        let (program, key) = self.new_program(id, name)?;
        self.save_program(program)?;
        Ok(key)
    }
    /// A key for a program that may be connected, with nothing saved yet.
    fn new_program(&self, id: &str, name: &str) -> Result<(Program, zeroize::Zeroizing<String>)> {
        self.ai_settled()?;
        // The gate first, so the old programs are read the way it reads them.
        self.gate()?;
        if id == WEB && !self.settings.bool("ai_access.web_allowed") {
            return Err(Error::Denied("assistants on the web aren't allowed".into()));
        }
        if !self.program_allowed(Some(id)) {
            return Err(Error::Denied(
                "your organisation doesn't allow this program to use AI access".into(),
            ));
        }
        Program::connect(id, name, self.now())
    }
    fn save_program(&self, program: Program) -> Result<()> {
        let mut all = self.programs();
        all.retain(|p| p.id != program.id);
        all.push(program);
        self.save_programs(all)
    }
    /// A program gets a new key, handed to `write` (which puts it in that program's settings) before anything
    /// is saved here. If that fails, nothing changed: the key the program had still opens, what it holds and
    /// its connections stay as they are, and the key it never got opens nothing.
    pub fn connect_program_with(
        &self,
        id: &str,
        name: &str,
        write: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        let (program, key) = self.new_program(id, name)?;
        write(&key)?;
        self.save_program(program)
    }
    /// Its key stops opening anything, and what was kept about where it works is asked again should a program
    /// be connected under that name later.
    pub fn forget_program(&self, id: &str) -> Result<()> {
        let gate = self.gate()?;
        let mut all = self.programs();
        all.retain(|p| p.id != id);
        self.save_programs(all)?;
        gate.keep_places(|r| r.program.as_deref() != Some(id));
        Ok(())
    }
    fn save_programs(&self, all: Vec<Program>) -> Result<()> {
        self.store.set_setting(PROGRAMS, &all)?;
        self.gate()?.set_programs(all);
        Ok(())
    }
    pub fn set_grants(&self, grants: Vec<Grant>) -> Result<()> {
        for g in &grants {
            g.validate()?;
        }
        self.ai_settled()?;
        self.store.set_setting("ai.grants", &grants)?;
        self.gate()?.update(|p| p.grants = grants);
        self.ai_end_unbacked();
        Ok(())
    }
    /// End the raised profiles the rules no longer back: a raise gives nothing by itself, and one whose rule was
    /// removed, ran out or was narrowed away doesn't wait for a rule to come back. Looked at when the rules
    /// change, and now and then for what changes by itself (a rule's time, a host that is deleted).
    fn ai_end_unbacked(&self) {
        let Some(gate) = self.gate.get() else { return };
        let raised = gate.elevations();
        if raised.is_empty() {
            return;
        }
        let rules = gate.permissions();
        let backed = |e: &&Elevation| self.ai_backs(&rules, e.program.as_deref(), &e.host);
        let gone: Vec<crate::model::Id> =
            raised.iter().filter(|e| !backed(e)).map(|e| e.id.clone()).collect();
        if !gone.is_empty() {
            gate.end_unbacked(&gone);
        }
    }

    /// Whether these rules give a program anything to change on a host: what a raised profile there needs,
    /// since it raises how much is asked about and shares nothing by itself.
    fn ai_backs(&self, rules: &PermissionSet, program: Option<&str>, host: &str) -> bool {
        let Some(scope) = self.ai_scope(host) else { return false };
        let now = self.now();
        Tool::ALL
            .into_iter()
            .filter(|t| t.tier() != crate::access::Tier::Read)
            .any(|t| rules.outlook(t, Some(&scope), program, now) != crate::access::Outlook::Refused)
    }

    // Who a terminal listens to, where programs work, and how a person steps in (ADR 0021 R12 to R15).

    /// A host as the rules look at it.
    fn ai_scope(&self, host: &str) -> Option<HostScope> {
        let h = self.host(host)?;
        let groups = self.groups();
        Some(HostScope {
            groups: hosts::ancestors(h.group.as_deref(), &groups).iter().map(|g| g.id.clone()).collect(),
            id: h.id,
            address: h.address,
        })
    }
    fn host_name(&self, host: Option<&str>) -> Option<String> {
        let h = self.host(host?)?;
        Some(if h.label.is_empty() { h.address } else { h.label })
    }
    /// The name people know a connected program by; empty for one without a key.
    fn program_name(&self, program: Option<&str>) -> String {
        program
            .and_then(|id| self.programs().into_iter().find(|p| p.id == id))
            .map(|p| p.name)
            .unwrap_or_default()
    }
    /// Why a terminal can't be handed to a program right now, if so.
    fn ai_unfit(&self, s: &Live) -> Option<&'static str> {
        if self.assist.broadcasting.load(Ordering::Acquire) {
            return Some("typing goes to several terminals at once right now");
        }
        s.unfit_for_ai()
    }
    /// Take back terminals programs hold (see [`Workspace::let_go`]). What runs in them goes on.
    fn ai_let_go(&self, program: Option<Option<&str>>, host: Option<&str>) -> usize {
        self.sessions()
            .into_iter()
            .filter(|s| host.is_none_or(|h| s.host.as_deref() == Some(h)))
            .filter(|s| s.held().is_some_and(|h| program.is_none_or(|p| h.program.as_deref() == p)))
            .filter(|s| s.take_back().is_some())
            .count()
    }
    /// Called now and then ([`Core::tick`]): what the gate does by the clock, and terminals back to the
    /// person once AI access has been on for as long as it may.
    pub(super) fn ai_tick(&self) {
        let Some(gate) = self.gate.get() else { return };
        if self.ai_unsaved.swap(false, Ordering::SeqCst) {
            gate.save_again();
        }
        self.ai_end_unbacked();
        if !gate.permissions().places.is_empty() {
            let saved: std::collections::HashSet<crate::model::Id> =
                self.hosts().into_iter().map(|h| h.id).collect();
            gate.keep_places(|r| saved.contains(&r.host));
        }
        if gate.tick() {
            let terminals = self.ai_let_go(None, None);
            if terminals > 0 {
                gate.took_back(terminals, "AI access has been on for as long as it may");
            }
        }
    }
    fn ai_let_go_shared(&self) -> usize {
        self.sessions()
            .into_iter()
            .filter(|s| s.held().is_some_and(|h| h.kind == HeldAs::Shared))
            .filter(|s| s.take_back().is_some())
            .count()
    }

    /// What the window shows about a terminal an AI program holds, or a view of its commands. None: the
    /// terminal is the person's.
    pub fn ai_terminal(&self, session: &str) -> Option<AiTerminal> {
        let s = self.session(session)?;
        let held = s.held()?;
        let gate = self.gate.get()?;
        let program = held.program.as_deref();
        let scope = s.host.as_deref().and_then(|h| self.ai_scope(h));
        // A view shows the program's commands on its host; a terminal, what is typed into it.
        let about = (held.kind != HeldAs::View).then_some(session);
        let (busy, waiting) = gate.busy(program, s.host.as_deref(), about);
        Some(AiTerminal {
            effective: gate.effective(scope.as_ref(), program),
            paused: gate.paused(program),
            reading: gate.reading(program),
            limits: gate.limits(),
            busy,
            waiting,
            held,
        })
    }

    /// The tab a call under way is shown in, if it is shown in one: the terminal it is about, or the view of
    /// that program's commands on that host.
    pub fn ai_tab_of(&self, call: &crate::access::ActiveCall) -> Option<crate::model::Id> {
        if let Some(session) = &call.session {
            return self.session(session).map(|s| s.id.clone());
        }
        let host = call.host_id.as_deref()?;
        self.sessions()
            .into_iter()
            .find(|s| {
                s.host.as_deref() == Some(host)
                    && s.held().is_some_and(|h| h.kind == HeldAs::View && h.program == call.program)
            })
            .map(|s| s.id.clone())
    }

    /// The person takes a terminal back from the program that holds it. From then on only they type there; the
    /// program's calls about it are cancelled, and it gets the terminal again only when the person shares it
    /// anew. Nothing is typed or stopped in the terminal itself.
    pub fn ai_take_over(&self, session: &str) -> Result<()> {
        let s = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let Some(was) = s.take_back() else { return Ok(()) };
        if let Some(gate) = self.gate.get() {
            gate.taken_over(session, was.program.as_deref(), self.host_name(s.host.as_deref()).as_deref());
        }
        Ok(())
    }

    /// Why this terminal can't be shared with this program, if so: for the question before sharing.
    pub fn ai_share_problem(&self, session: &str, program: Option<&str>) -> Option<String> {
        let gate = self.gate().ok()?;
        let Some(s) = self.session(session) else { return Some("that session is gone".into()) };
        let p = gate.permissions();
        if let Some(why) = gate.closed_for(program) {
            return Some(why.into());
        }
        if !p.may_share() {
            return Some("sharing terminals with AI programs is turned off".into());
        }
        if let Some(held) = s.held() {
            return Some(format!("{} has it already", held.name));
        }
        let scope = s.host.as_deref().and_then(|h| self.ai_scope(h));
        if s.host.is_some() && scope.is_none() {
            return Some("its host isn't saved any more".into());
        }
        // As the rules stand for typing: a rule that only lets the program look doesn't let it type.
        if p.outlook(Tool::SendInput, scope.as_ref(), program, self.now()) == crate::access::Outlook::Refused
        {
            return Some("your rules don't let this program type on this host".into());
        }
        self.ai_unfit(&s).map(str::to_string)
    }

    /// The person shares a terminal of theirs with a connected program, from the terminal itself: from then on
    /// only that program types there, as far as the rules let it, until the person takes it back.
    pub fn ai_share(&self, session: &str, program: Option<&str>) -> Result<()> {
        if let Some(why) = self.ai_share_problem(session, program) {
            return Err(Error::Denied(why));
        }
        let s = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let to = Held {
            program: program.map(str::to_string),
            name: self.program_name(program),
            kind: HeldAs::Shared,
        };
        let gate = self.gate()?;
        gate.sharing(session, program);
        s.hand_to(to, true).map_err(not_handed)?;
        // A program that isn't connected right now has its time to come in for the terminal. That wait runs on
        // the core's own threads: the window, which this is called from, has none for it.
        let _on = self.runtime.enter();
        let shared = gate.shared(session, program, self.host_name(s.host.as_deref()).as_deref());
        if shared.is_err() {
            // Not on record, so not shared.
            s.take_back();
        }
        shared
    }

    /// Pause a program: nothing of it changes anything until [`Core::ai_resume`].
    pub fn ai_pause(&self, program: Option<&str>) -> Result<bool> {
        Ok(self.gate()?.pause(program))
    }
    /// Let a paused program go on.
    pub fn ai_resume(&self, program: Option<&str>) -> Result<bool> {
        self.gate()?.resume(program)
    }
    /// Stop what the program that holds this terminal (or whose commands this view shows) does on its host: its
    /// calls there are cancelled, its terminals there go back to the person, and it is paused. How many calls
    /// were cancelled. What already runs on the server may go on there.
    pub fn ai_stop(&self, session: &str) -> Result<usize> {
        let s = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let Some(held) = s.held() else { return Ok(0) };
        let named = self.host_name(s.host.as_deref());
        Ok(self.gate()?.stop_on(held.program.as_deref(), s.host.as_deref(), named.as_deref()))
    }
    /// The same for a program by its id (None: those without a key of their own), on one host or, with none,
    /// everywhere: for stopping one that has no tab to stop it from.
    pub fn ai_stop_program(&self, program: Option<&str>, host: Option<&str>) -> Result<usize> {
        let named = self.host_name(host);
        Ok(self.gate()?.stop_on(program, host, named.as_deref()))
    }

    /// What a program may do on a host as the rules stand, for showing.
    pub fn ai_preview(&self, host: Option<&str>, program: Option<&str>) -> Result<Preview> {
        let scope = host.and_then(|h| self.ai_scope(h));
        Ok(self.gate()?.preview(scope.as_ref(), program))
    }
    /// Whether AI access is the person's to turn on: not where their organisation keeps it off.
    fn ai_can_turn_on(&self) -> bool {
        self.settings.bool(ENABLED) || !self.settings.get(ENABLED).locked
    }
    /// What the rules come to for every program on every host, under the profile chosen or under another one:
    /// for Settings, and for showing before the person chooses a profile. The rules themselves are asked, with
    /// only the profile changed, and as they would answer once AI access is on: what stands between that and
    /// a call right now is said beside it ([`Outline`]).
    pub fn ai_outline(&self, profile: Option<Autonomy>) -> Result<Outline> {
        let mut rules = self.gate()?.permissions();
        if profile.is_some() {
            rules.autonomy = profile;
        }
        let mut outline = rules.outline(None, None, self.now(), self.ai_can_turn_on());
        // The list of programs is always there: it is only worth saying where it leaves one out.
        let known = shellglow_policy::Schema::embedded().setting("ai_access.allowed_programs");
        let allowed = self.settings.list("ai_access.allowed_programs");
        outline.programs_named &= known.is_some_and(|s| s.values.iter().any(|v| !allowed.contains(v)));
        Ok(outline)
    }
    /// The same where one rule reaches: every host, one host, or a host that is in one group and has no rule
    /// of its own, for one program or for every one. None when that host or group isn't saved any more. A
    /// group has no address: where the organisation names the hosts programs may reach, the lines are for the
    /// hosts of the group that it allows, as [`Outline::hosts_named`] says for every host.
    pub fn ai_preview_at(
        &self,
        profile: Autonomy,
        scope: &Scope,
        program: Option<&str>,
    ) -> Result<Option<Preview>> {
        let at = match scope {
            Scope::All => None,
            Scope::Host(id) => match self.ai_scope(id) {
                Some(host) => Some(host),
                None => return Ok(None),
            },
            Scope::Group(id) => {
                let groups = self.groups();
                let above: Vec<crate::model::Id> =
                    hosts::ancestors(Some(id), &groups).iter().map(|g| g.id.clone()).collect();
                if above.is_empty() {
                    return Ok(None);
                }
                Some(HostScope { id: String::new(), address: String::new(), groups: above })
            }
        };
        let mut rules = self.gate()?.permissions();
        rules.autonomy = Some(profile);
        Ok(Some(rules.outline(at.as_ref(), program, self.now(), self.ai_can_turn_on()).preview))
    }
    /// The same, as it would be with the profile raised for this program on this host: for showing before the
    /// person raises it. A copy of the rules is asked, with only that raised profile added, and it is refused
    /// there exactly as [`Core::ai_raise`] would refuse it. Nothing is kept and nothing is put on record.
    pub fn ai_preview_raised(
        &self,
        level: Autonomy,
        host: &str,
        program: Option<&str>,
        minutes: u32,
    ) -> Result<Preview> {
        if self.host(host).is_none() {
            return Err(Error::NotFound("that host".into()));
        }
        let scope = self.ai_scope(host);
        let gate = self.gate()?;
        let mut rules = gate.permissions();
        if gate.closed_for(program).is_none() && !self.ai_backs(&rules, program, host) {
            return Err(Error::Denied(UNBACKED.into()));
        }
        let now = self.now();
        rules.raise(Elevation {
            id: crate::model::new_id(),
            program: program.map(str::to_string),
            host: host.to_string(),
            level,
            made_at: now,
            until: now.saturating_add(i64::from(minutes).saturating_mul(60)),
            named: None,
        })?;
        Ok(rules.preview(scope.as_ref(), program, now))
    }

    /// Raise the profile for one program on one host for some minutes. Not where the rules give that program
    /// nothing to change: there is nothing to raise, and a rule added later finds no raise waiting for it.
    pub fn ai_raise(
        &self,
        program: Option<&str>,
        host: &str,
        level: Autonomy,
        minutes: u32,
    ) -> Result<Elevation> {
        if self.host(host).is_none() {
            return Err(Error::NotFound("that host".into()));
        }
        let gate = self.gate()?;
        // Why AI use is closed comes first, said by the gate itself.
        if gate.closed_for(program).is_none() && !self.ai_backs(&gate.permissions(), program, host) {
            return Err(Error::Denied(UNBACKED.into()));
        }
        gate.raise(program, host, self.host_name(Some(host)).as_deref(), level, minutes)
    }
    /// Take a raised profile back before its time.
    pub fn ai_lower(&self, id: &str) -> Result<bool> {
        Ok(self.gate()?.lower(id))
    }
    /// The profiles raised right now.
    pub fn ai_raised(&self) -> Vec<Elevation> {
        self.gate.get().map(|g| g.elevations()).unwrap_or_default()
    }

    /// Answer a question that also asks where the call should work: yes, and there. `remember`: keep the place
    /// for that program on that host, which never keeps a terminal of the person's (the gate does the keeping,
    /// once the call really goes ahead there). False when the question is gone or didn't offer that place.
    pub fn ai_answer_at(&self, question: u64, place: Place, remember: bool) -> Result<bool> {
        let gate = self.gate()?;
        let asked = gate.pending().into_iter().find(|q| q.id == question);
        if !asked.is_some_and(|q| q.place.as_ref().is_some_and(|p| p.offers(&place))) {
            return Ok(false);
        }
        Ok(self.approvals.answer_at(question, Placed { place, remember }))
    }
    /// What the person said to do for a program on a host, when asked where it should work.
    pub fn ai_places(&self) -> Vec<Remembered> {
        if let Some(gate) = self.gate.get() {
            return gate.permissions().places;
        }
        self.store.setting(PLACES).ok().flatten().unwrap_or_default()
    }
    /// Ask again next time, for this program on this host.
    pub fn ai_forget_place(&self, program: Option<&str>, host: &str) -> Result<()> {
        self.gate()?.forget_place(program, host, self.host_name(Some(host)).as_deref());
        Ok(())
    }
}

fn not_handed(why: NotHanded) -> Error {
    Error::Denied(match why {
        NotHanded::Busy(name) if name.is_empty() => "another AI program has that terminal".into(),
        NotHanded::Busy(name) => format!("{name} has that terminal"),
        NotHanded::Taken => "that terminal is the person's again and hasn't been shared since".into(),
        NotHanded::Unfit(why) => format!("that terminal can't be shared right now: {why}"),
    })
}

/// What the AI server may reach. Every call has passed the gate already.
struct AiWorkspace(Weak<Core>);
impl AiWorkspace {
    fn core(&self) -> Result<Arc<Core>> {
        self.0.upgrade().ok_or(Error::Cancelled)
    }
}

impl Workspace for AiWorkspace {
    fn list_hosts(&self) -> BoxFuture<'_, Result<Vec<HostInfo>>> {
        Box::pin(async move {
            let c = self.core()?;
            let groups = c.groups();
            let info = |h: crate::model::Host| HostInfo {
                groups: hosts::ancestors(h.group.as_deref(), &groups).iter().map(|g| g.id.clone()).collect(),
                id: h.id,
                label: h.label,
                address: h.address,
                protocol: h.protocol.id().into(),
                os: h.os,
                tags: h.tags,
            };
            Ok(c.hosts().into_iter().map(info).collect())
        })
    }
    fn list_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionInfo>>> {
        Box::pin(async move {
            let sessions = self.core()?.sessions();
            let info = |s: &Arc<crate::live::Live>| SessionInfo {
                id: s.id.clone(),
                title: s.title(),
                host: s.host.clone(),
                protocol: s.protocol.id().into(),
            };
            // A view of a program's commands is no terminal: there is nothing in it to read that the program
            // wasn't given, and nothing can be typed there.
            Ok(sessions.iter().filter(|s| !s.is_view()).map(info).collect())
        })
    }
    fn read_terminal<'a>(&'a self, session: &'a str, lines: usize) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let s = self.core()?.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
            Ok(s.with(|t| t.tail_text(lines)))
        })
    }
    fn run_command<'a>(
        &'a self,
        host: &'a str,
        command: &'a str,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<CommandOutput>> {
        Box::pin(async move {
            let core = self.core()?;
            core.allowed(crate::model::Protocol::Ssh)?;
            let o = core.ssh(host).await?.exec(command, None, 1 << 20, timeout).await?;
            // What a server printed may hold a secret: the raw bytes are wiped once read.
            let (raw_out, raw_err) = (zeroize::Zeroizing::new(o.stdout), zeroize::Zeroizing::new(o.stderr));
            Ok(CommandOutput {
                stdout: crate::wiped::lossy(&raw_out),
                stderr: crate::wiped::lossy(&raw_err),
                exit_code: o.code.map(|c| c as i32),
                cut: o.truncated,
            })
        })
    }
    fn send_input<'a>(&'a self, session: &'a str, text: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let s = self.core()?.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
            if s.send(text.as_bytes().to_vec()) {
                return Ok(());
            }
            Err(Error::Connect("the session is not connected".into()))
        })
    }
    fn stopped(&self) {
        if let Some(c) = self.0.upgrade() {
            // As when a person stops it: Assist too (ADR 0032 §1), until a person turns them on, also after the
            // app was closed. Refused only where policy has it off already.
            c.assist_kill();
            let _ = c.stay_off(ENABLED);
        }
    }
    fn locked(&self) -> bool {
        self.0.upgrade().is_none_or(|c| c.secrets.is_locked())
    }
    fn asks_secret(&self, session: &str) -> bool {
        // When in doubt, what is typed isn't kept.
        self.0.upgrade().and_then(|c| c.session(session)).is_none_or(|s| s.asks_secret())
    }
    fn resolve_path<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            // Asked of the file server. A shell would read the path in its own way, and could run parts of it.
            let fs = self.core()?.files(host).await?;
            let path = match (path, path.strip_prefix("~/")) {
                ("~", _) => fs.home().await?,
                (_, Some(rest)) => crate::fs::join(&fs.home().await?, rest),
                _ if path.starts_with('~') => {
                    return Err(Error::Denied("that home folder isn't known".into()));
                }
                _ => path.to_string(),
            };
            let found = fs.real_path(&path).await?;
            if found.starts_with('/') { Ok(found) } else { Err(Error::NotFound("that path".into())) }
        })
    }
    fn list_files<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<Vec<FileInfo>>> {
        Box::pin(async move {
            let fs = self.core()?.files(host).await?;
            let info = |e: crate::fs::Entry| FileInfo {
                name: e.name,
                kind: format!("{:?}", e.kind).to_lowercase(),
                size: e.size,
                modified: e.modified,
            };
            Ok(fs.list(path).await?.into_iter().map(info).collect())
        })
    }
    fn read_file<'a>(&'a self, host: &'a str, path: &'a str, max: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let core = self.core()?;
            core.may_download()?;
            core.files(host).await?.read(path, 0, max).await
        })
    }
    fn write_file<'a>(&'a self, host: &'a str, path: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let core = self.core()?;
            let fs = core.files(host).await?;
            // Kept until the file is in place, which goes on even when this call is cancelled.
            let held = core.transfers.keep(&*fs, path)?;
            // Where policy allows uploads but no changes, only a file that isn't there yet may be written: what
            // is there, a link included, stays, and so does what comes there meanwhile.
            let new = match fs.may_modify() {
                Ok(()) => None,
                Err(refused) => match fs.stat_link(path).await {
                    Err(Error::NotFound(_)) => Some(0o600),
                    _ => return Err(refused),
                },
            };
            fs.write(path, 0, data).await?;
            let done = crate::fs::finish_whole(&fs, path, new, held).await;
            if done.is_err() && new.is_some() {
                let _ = fs.discard_unfinished(path).await;
            }
            done
        })
    }
    fn list_forwards(&self) -> BoxFuture<'_, Result<Vec<ForwardInfo>>> {
        Box::pin(async move {
            let c = self.core()?;
            let running = c.running_forwards().await;
            let info = |f: Forward| ForwardInfo {
                running: running.iter().any(|(id, _, _)| *id == f.id),
                summary: tunnel::describe(&f, &c.host(&f.host).map(|h| h.label).unwrap_or_default()),
                kind: format!("{:?}", f.kind).to_lowercase(),
                id: f.id,
                label: f.label,
                host: f.host,
            };
            Ok(c.store.all::<Forward>()?.into_iter().map(info).collect())
        })
    }
    fn start_forward<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.core()?.start_forward(id).await.map(|_| ()) })
    }
    fn stop_forward<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.core()?.stop_forward(id).await;
            Ok(())
        })
    }
    fn list_snippets(&self) -> BoxFuture<'_, Result<Vec<SnippetInfo>>> {
        Box::pin(async move {
            let c = self.core()?;
            // Running one looks it up here first, so this keeps both listing and running them off.
            if !c.settings.bool("snippets.enabled") {
                return Err(Error::Denied("your organisation turned snippets off".into()));
            }
            let all = c.store.all::<Snippet>()?;
            let info =
                |s: Snippet| SnippetInfo { id: s.id, label: s.label, script: s.script, targets: s.targets };
            Ok(all.into_iter().map(info).collect())
        })
    }
    fn open_session<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<crate::model::Id>> {
        Box::pin(async move {
            let c = self.core()?;
            let s = c.open_host(host, (80, 24))?;
            c.tell(super::Event::Opened(s.id.clone()));
            Ok(s.id.clone())
        })
    }
    fn close_session<'a>(&'a self, session: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let c = self.core()?;
            if c.session(session).is_none() {
                return Err(Error::NotFound("that session".into()));
            }
            c.close_session(session);
            c.tell(super::Event::Closed(session.into()));
            Ok(())
        })
    }
    fn close_own_session<'a>(
        &'a self,
        session: &'a str,
        program: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let c = self.core()?;
            let s = c.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
            if !s.close_as(program) {
                return Err(Error::Denied("that terminal doesn't listen to this program any more".into()));
            }
            c.close_session(session);
            c.tell(super::Event::Closed(session.into()));
            Ok(())
        })
    }
    fn close_approved_session<'a>(
        &'a self,
        session: &'a str,
        program: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let c = self.core()?;
            let s = c.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
            if !s.close_not_others(program) {
                return Err(Error::Denied("another AI program has that terminal".into()));
            }
            c.close_session(session);
            c.tell(super::Event::Closed(session.into()));
            Ok(())
        })
    }
    fn upload_file<'a>(
        &'a self,
        host: &'a str,
        local: &'a std::path::Path,
        remote: &'a str,
    ) -> BoxFuture<'a, Result<u64>> {
        Box::pin(async move {
            use tokio::io::AsyncReadExt;
            let fs = self.core()?.files(host).await?;
            let mut file = tokio::fs::File::open(local).await?;
            if file.metadata().await?.len() > MAX_TRANSFER {
                return Err(Error::Invalid("the file is too big to send this way".into()));
            }
            let mut chunk = vec![0u8; CHUNK];
            let mut sent = 0u64;
            let held = self.core()?.transfers.keep(&*fs, remote)?;
            loop {
                let n = file.read(&mut chunk).await?;
                let Some(part) = chunk.get(..n).filter(|p| !p.is_empty()) else { break };
                fs.write(remote, sent, part).await?;
                sent += n as u64;
                if sent > MAX_TRANSFER {
                    return Err(Error::Invalid("the file is too big to send this way".into()));
                }
            }
            if sent == 0 {
                fs.write(remote, 0, &[]).await?;
            }
            crate::fs::finish_whole(&fs, remote, None, held).await?;
            Ok(sent)
        })
    }
    fn download_file<'a>(
        &'a self,
        host: &'a str,
        remote: &'a str,
        local: &'a std::path::Path,
    ) -> BoxFuture<'a, Result<u64>> {
        Box::pin(async move {
            self.core()?.may_download()?;
            let fs = self.core()?.files(host).await?;
            let entry = fs.stat(remote).await?;
            if entry.kind != crate::fs::EntryKind::File {
                return Err(Error::Invalid("only a file can be fetched".into()));
            }
            if entry.size > MAX_TRANSFER {
                return Err(Error::Invalid("the file is too big to fetch this way".into()));
            }
            // New, never replacing or following anything already there.
            let path = local.to_path_buf();
            // The cleanup may run after this call was cancelled, when nothing is answered any more.
            let core = self.0.clone();
            let left: Left = Box::new(move |left| {
                if let Some(core) = core.upgrade() {
                    core.left_over(left);
                }
            });
            let mut file = tokio::task::spawn_blocking(move || Download::create(path, left))
                .await
                .map_err(|e| Error::Store(e.to_string()))??;
            async {
                let mut got = 0u64;
                loop {
                    let part = fs.read(remote, got, CHUNK).await?;
                    if part.is_empty() {
                        break;
                    }
                    got += part.len() as u64;
                    if got > MAX_TRANSFER {
                        return Err(Error::Invalid("the file is too big to fetch this way".into()));
                    }
                    // The blocking operation owns cleanup too; cancellation cannot leave a write in flight
                    // holding the destination open while its name is being removed on Windows.
                    file = tokio::task::spawn_blocking(move || {
                        use std::io::Write;
                        file.writer()?.write_all(&part)?;
                        Ok::<_, Error>(file)
                    })
                    .await
                    .map_err(|e| Error::Store(e.to_string()))??;
                }
                file = tokio::task::spawn_blocking(move || {
                    use std::io::Write;
                    file.writer()?.flush()?;
                    Ok::<_, Error>(file)
                })
                .await
                .map_err(|e| Error::Store(e.to_string()))??;
                file.keep();
                Ok(got)
            }
            .await
        })
    }
    fn delete_file<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let fs = self.core()?.files(host).await?;
            if fs.stat(path).await?.kind == crate::fs::EntryKind::Folder {
                return Err(Error::Invalid("only a file can be removed".into()));
            }
            fs.remove(path, false).await
        })
    }
    fn used_by(&self, session: &str, program: &str) {
        if let Some(s) = self.0.upgrade().and_then(|c| c.session(session)) {
            s.used_by_ai(program);
        }
    }
    fn control(&self, session: &str) -> Control {
        // What can't be looked at is nobody's to have.
        let gone = Control::Person { barred: true, blocker: None };
        let Some(c) = self.0.upgrade() else { return gone };
        let Some(s) = c.session(session) else { return gone };
        let hands = s.hands();
        match hands.held {
            Some(held) => Control::Program { own: held.kind == HeldAs::Own, id: held.program },
            None => Control::Person { barred: hands.taken, blocker: c.ai_unfit(&s) },
        }
    }
    fn shareable(&self, host: &str) -> Vec<Candidate> {
        let Some(c) = self.0.upgrade() else { return Vec::new() };
        c.sessions()
            .into_iter()
            .filter(|s| s.host.as_deref() == Some(host))
            .filter(|s| {
                let hands = s.hands();
                hands.held.is_none() && !hands.taken && c.ai_unfit(s).is_none()
            })
            .map(|s| Candidate { session: s.id.clone(), title: s.title() })
            .collect()
    }
    fn hand_over(&self, session: &str, to: &Holder) -> Result<()> {
        let c = self.core()?;
        let s = c.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        if let Some(why) = c.ai_unfit(&s) {
            return Err(Error::Denied(format!("that terminal can't be shared right now: {why}")));
        }
        let held = Held { program: to.id.clone(), name: to.name.clone(), kind: HeldAs::Shared };
        let turn = s.hand_to(held, false).map_err(not_handed)?;
        // Recheck after handoff so a concurrent turn-off or sharing prohibition cannot leave the terminal stuck,
        // releasing only the turn established by this handoff.
        if c.gate.get().is_some_and(|g| {
            let p = g.permissions();
            !p.enabled || p.kill_switch || !p.may_share()
        }) {
            s.take_back_turn(turn);
            return Err(Error::Denied("AI access is off".into()));
        }
        Ok(())
    }
    fn turn(&self, session: &str) -> u64 {
        self.0.upgrade().and_then(|c| c.session(session)).map_or(0, |s| s.hands().turn)
    }
    fn send_input_as<'a>(
        &'a self,
        session: &'a str,
        text: &'a str,
        program: Option<&'a str>,
        turn: u64,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let s = self.core()?.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
            match s.type_as(program, Some(turn), text.as_bytes().to_vec()) {
                Sent::Yes => Ok(()),
                Sent::SettingUp => {
                    Err(Error::Busy("that terminal is still being set up; try again in a moment".into()))
                }
                Sent::Late => Err(Error::Busy(crate::access::gate::LINE_ANEW.into())),
                // On its way: the next try finds it connected, or finds it gone.
                Sent::NotConnected if !s.is_closed() && matches!(s.state(), State::Connecting(_)) => {
                    Err(Error::Busy("that terminal is still connecting; try again in a moment".into()))
                }
                // Connected, with more on its way to the server than it takes at once.
                Sent::NotConnected if !s.is_closed() && matches!(s.state(), State::Ready) => {
                    Err(Error::Busy("that terminal can't take more right now; try again in a moment".into()))
                }
                Sent::NotConnected | Sent::Nothing => {
                    Err(Error::Connect("the session is not connected".into()))
                }
                Sent::NotTheirs => {
                    Err(Error::Denied("that terminal doesn't listen to this program any more".into()))
                }
            }
        })
    }
    fn open_session_for<'a>(
        &'a self,
        host: &'a str,
        to: &'a Holder,
    ) -> BoxFuture<'a, Result<crate::model::Id>> {
        Box::pin(async move {
            let c = self.core()?;
            // Counted and opened in one step: two calls at the same moment get the same terminal, or are counted
            // one after the other. Nothing in here waits on a server.
            let _one = c.ai_opening.lock().unwrap_or_else(PoisonError::into_inner);
            let own: Vec<Arc<Live>> = c
                .sessions()
                .into_iter()
                .filter(|s| s.held().is_some_and(|h| h.kind == HeldAs::Own && h.program == to.id))
                .collect();
            // One it opened here before and still has, rather than a new tab for each time it asks.
            let usable = |s: &&Arc<Live>| {
                s.host.as_deref() == Some(host)
                    && !s.is_closed()
                    && matches!(s.state(), State::Ready | State::Connecting(_))
            };
            if c.settings.bool("ai_terminals.reuse")
                && let Some(s) = own.iter().find(usable)
            {
                return Ok(s.id.clone());
            }
            if own.len() >= MOST_OWN {
                return Err(Error::Denied(
                    "this program has as many terminals open as it may; close one first".into(),
                ));
            }
            let s = c.open_host(host, (80, 24))?;
            let held = Held { program: to.id.clone(), name: to.name.clone(), kind: HeldAs::Own };
            // Held before the window hears of it, so it is shown as the program's from the start. One that
            // can't be handed over is closed again: it was opened for the program, not for the person.
            if let Err(e) = s.hand_to(held, false) {
                c.close_session(&s.id);
                return Err(not_handed(e));
            }
            // Recheck after handoff so turning AI access off concurrently cannot leave a newly opened terminal
            // stuck in AI ownership.
            if c.gate.get().is_some_and(|g| {
                let p = g.permissions();
                !p.enabled || p.kill_switch
            }) {
                s.take_back();
                c.close_session(&s.id);
                return Err(Error::Denied("AI access is off".into()));
            }
            if !to.name.is_empty() {
                s.set_title(&format!("{} \u{b7} {}", s.title(), to.name));
            }
            c.tell(super::Event::Opened(s.id.clone()));
            Ok(s.id.clone())
        })
    }
    fn run_shown<'a>(
        &'a self,
        host: &'a str,
        command: &'a str,
        timeout: Duration,
        by: &'a Holder,
    ) -> BoxFuture<'a, Result<CommandOutput>> {
        Box::pin(async move {
            let core = self.core()?;
            core.allowed(crate::model::Protocol::Ssh)?;
            let view = core.ai_view(host, by)?;
            let named = core.host_name(Some(host)).unwrap_or_else(|| host.to_string());
            let mut run = super::ai_view::Run::begin(&core, view, by, &named, command);
            // The same channel, the same limits and the same answer as a command that isn't shown.
            let ran = async {
                let ssh = core.ssh(host).await?;
                ssh.exec_watched(command, None, 1 << 20, timeout, &|_, piece| run.show(piece)).await
            }
            .await;
            let o = match ran {
                Ok(o) => o,
                Err(e) => {
                    run.failed(&e);
                    return Err(e);
                }
            };
            run.ended(o.code, o.truncated);
            let (raw_out, raw_err) = (zeroize::Zeroizing::new(o.stdout), zeroize::Zeroizing::new(o.stderr));
            Ok(CommandOutput {
                stdout: crate::wiped::lossy(&raw_out),
                stderr: crate::wiped::lossy(&raw_err),
                exit_code: o.code.map(|c| c as i32),
                cut: o.truncated,
            })
        })
    }
    fn take_back(&self, session: &str) {
        if let Some(s) = self.0.upgrade().and_then(|c| c.session(session)) {
            s.take_back();
        }
    }
    fn let_go(&self, program: Option<Option<&str>>, host: Option<&str>) -> usize {
        self.0.upgrade().map_or(0, |c| c.ai_let_go(program, host))
    }
    fn pauses_changed(&self, all: &[(Option<String>, Pause)]) {
        if let Some(c) = self.0.upgrade()
            && let Err(e) = c.store.set_setting(PAUSED, &all)
        {
            // Tried again with the next tick, until it is written.
            log::warn!("which programs are paused couldn't be saved: {e}");
            c.ai_unsaved.store(true, Ordering::SeqCst);
        }
    }
    fn places_changed(&self, all: &[Remembered]) {
        if let Some(c) = self.0.upgrade()
            && let Err(e) = c.store.set_setting(PLACES, &all)
        {
            log::warn!("where a program should work couldn't be saved: {e}");
            c.ai_unsaved.store(true, Ordering::SeqCst);
        }
    }
}

/// The largest file an AI program may send or fetch at once.
const MAX_TRANSFER: u64 = 256 << 20;
/// How much is moved at a time.
const CHUNK: usize = 256 << 10;

/// What the removal of a download that didn't finish left behind, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Leftover {
    /// Something else took the download's name, was moved beside it to be looked at, and couldn't be given
    /// the name back.
    // Only made where a name can be taken from an open file (Unix); told the same way everywhere.
    #[cfg_attr(not(unix), allow(dead_code))]
    Beside(std::path::PathBuf),
    /// The download itself, which couldn't be removed.
    Partial(std::path::PathBuf),
}

/// Told what the removal of a download left, when it left anything.
type Left = Box<dyn Fn(&Leftover) + Send>;

/// A newly created download is removed on errors and cancellation, including cancellation during creation.
/// What that leaves anywhere, the download itself or something that took its name, is told through `left`.
struct Download {
    file: Option<std::fs::File>,
    path: std::path::PathBuf,
    keep: bool,
    left: Left,
}
impl Download {
    fn create(path: std::path::PathBuf, left: Left) -> Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Shared for reading and writing but not deleting: nothing can move it or take its name while it is open.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0x1 | 0x2);
        let file = options.open(&path)?;
        Ok(Self { file: Some(file), path, keep: false, left })
    }
    fn writer(&mut self) -> Result<&mut std::fs::File> {
        self.file.as_mut().ok_or(Error::Cancelled)
    }
    fn keep(mut self) {
        self.keep = true;
    }
    /// Removes the download while its name is still its own, and tells what was left anywhere.
    #[cfg(unix)]
    fn remove(&mut self, steps: impl FnMut(Step)) {
        let Some(file) = self.file.take() else { return };
        if let Some(left) = remove_if_ours(&file, &self.path, steps, || random_hex(4)) {
            (self.left)(&left);
        }
    }
}
/// How far a removal has come, for what happens beside it just then.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The name was seen to be the download's.
    Looked,
    /// What had the name was moved aside, and is not the download.
    Aside,
}
/// Whether `path` names the open `file`, not another put there since.
#[cfg(unix)]
fn still_at(file: &std::fs::File, path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(open), Ok(named)) = (file.metadata(), std::fs::symlink_metadata(path)) else { return false };
    (open.dev(), open.ino()) == (named.dev(), named.ino())
}
/// Removes `path` while it still names `file`. The system has no way to do both at once, so what has the name
/// is first moved beside it and looked at again there: one that took the name in between is put back, or stays
/// beside it where it can't be, but never removed. `steps` hears how far this has come, and `tags` gives the
/// names tried beside it.
///
/// Whatever does not end where it was is given back, to be told, at every way out of here:
/// - the download itself, where it couldn't be moved or removed, under the name it has then;
/// - what took the name and couldn't be given it back, beside the name, where it shows.
///
/// One moment is left in which neither holds: what took the name in the instant between the look and the
/// move is beside it, under a name that shows and says what it was called, from the move until it is back,
/// which is the very next thing done. A process that ends in that moment has told no one. Nothing the system
/// offers removes a name only while it is a given file's, so that moment can be made short, not taken away.
#[cfg(unix)]
fn remove_if_ours(
    file: &std::fs::File,
    path: &std::path::Path,
    mut steps: impl FnMut(Step),
    tags: impl FnMut() -> Option<String>,
) -> Option<Leftover> {
    if !still_at(file, path) {
        return None;
    }
    steps(Step::Looked);
    let Some(aside) = move_aside(path, tags) else {
        // Nothing was moved, so whatever has the name keeps it. The download, when that is still what has it,
        // stays for want of a way to take it away safely, and is said to be there.
        return still_at(file, path).then(|| Leftover::Partial(path.to_path_buf()));
    };
    if still_at(file, &aside) {
        let stays = std::fs::remove_file(&aside).is_err() && still_at(file, &aside);
        return stays.then_some(Leftover::Partial(aside));
    }
    // Someone else's: back at once, before anything else is done.
    steps(Step::Aside);
    put_back(&aside, path).map(Leftover::Beside)
}
/// Moves what `path` names to a name beside it that nothing has, and says which: `report` becomes
/// `report.displaced-` and a tag from `tags`. Never a hidden name, and one that says what it was called: should
/// this process end before it is removed or put back, its owner finds it right where it was. Nothing already
/// under such a name is replaced: the move itself refuses a name that is taken, and another tag is asked for.
/// That is one step, so not even something made there in the same instant is replaced. With no name to be had, or
/// on a file system that can't do it in one step, nothing is moved.
#[cfg(unix)]
fn move_aside(
    path: &std::path::Path,
    mut tags: impl FnMut() -> Option<String>,
) -> Option<std::path::PathBuf> {
    let was = path.file_name()?.to_string_lossy().into_owned();
    for _ in 0..DISPLACED_TRIES {
        let aside = path.with_file_name(displaced_name(&was, &tags()?));
        match shellglow_osbind::rename_no_replace(path, &aside) {
            Ok(()) => return Some(aside),
            Err(taken) if taken.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
    }
    None
}
/// That many random bytes, written as hexadecimal digits.
pub(super) fn random_hex(bytes: usize) -> Option<String> {
    let mut random = vec![0u8; bytes];
    getrandom::fill(&mut random).ok()?;
    Some(random.iter().map(|b| format!("{b:02x}")).collect())
}
/// How many names are tried for what is moved aside, when the one made for it is taken.
#[cfg(unix)]
const DISPLACED_TRIES: usize = 16;
/// Gives back what took the name while it was looked at, never over what has the name by now, whatever that
/// is: the move refuses a name that is taken (`shellglow_osbind::rename_no_replace`).
/// What can't go back stays beside the name where it was moved aside, which is not hidden and says what it was
/// called, and that place is given back, to be told.
#[cfg(unix)]
fn put_back(aside: &std::path::Path, path: &std::path::Path) -> Option<std::path::PathBuf> {
    shellglow_osbind::rename_no_replace(aside, path).err().map(|_| aside.to_path_buf())
}
/// The most bytes one name may have on the file systems of Unix.
#[cfg(any(unix, test))]
const NAME_MAX: usize = 255;
/// What goes in front of a name that starts with a dot, which hides it.
#[cfg(any(unix, test))]
const SHOWN: &str = "hidden";
/// `was` with `.displaced-` and `tag` after it, and `hidden` before it when it starts with a dot, so that it
/// is never a hidden name: `.report` becomes `hidden.report.displaced-` and the tag. The whole name fits in what
/// a name may have, in bytes: a long one loses its end, at a whole character, so what is put before and after
/// it always has room.
#[cfg(any(unix, test))]
fn displaced_name(was: &str, tag: &str) -> String {
    let prefix = if was.starts_with('.') { SHOWN } else { "" };
    let suffix = format!(".displaced-{tag}");
    let room = NAME_MAX.saturating_sub(prefix.len() + suffix.len()).min(was.len());
    let end = (0..=room).rev().find(|at| was.is_char_boundary(*at)).unwrap_or(0);
    format!("{prefix}{}{suffix}", was.get(..end).unwrap_or_default())
}
/// Elsewhere (Windows) the name can't be taken from an open download, which has just been closed, so nothing
/// is ever moved beside it. A download that can't be removed (another program has it open) is given back, to
/// be told.
#[cfg(not(unix))]
fn remove_if_ours(file: std::fs::File, path: &std::path::Path) -> Option<Leftover> {
    drop(file);
    let stays = std::fs::remove_file(path).is_err() && std::fs::symlink_metadata(path).is_ok();
    stays.then(|| Leftover::Partial(path.to_path_buf()))
}
impl Drop for Download {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        #[cfg(unix)]
        self.remove(|_| {});
        #[cfg(not(unix))]
        if let Some(left) = self.file.take().and_then(|file| remove_if_ours(file, &self.path)) {
            (self.left)(&left);
        }
    }
}

/// One at a time builds a gate.
static BUILDING: Mutex<()> = Mutex::new(());

/// Rules of the policy that couldn't be used were made stricter; that goes on record, so someone can mend them.
fn note_problems(gate: &Gate, problems: Vec<String>) {
    for p in problems {
        let _ = gate.audit().record(NewEntry {
            reason: Some(format!("a rule of the policy couldn't be used, so it was made stricter: {p}")),
            ..NewEntry::new(0, Event::Control, "policy", "ai_access")
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_cancelled_download_removes_only_the_file_it_created() {
        use std::io::Write;
        let dir = profile();
        let path = dir.join("partial");
        let mut download = Download::create(path.clone(), Box::new(|_| {})).unwrap();
        download.writer().unwrap().write_all(b"partial").unwrap();
        let (ready, waiting) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let _download = download;
            ready.send(()).unwrap();
            std::future::pending::<()>().await;
        });
        waiting.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(!path.exists());
        std::fs::write(&path, "existing").unwrap();
        assert!(Download::create(path.clone(), Box::new(|_| {})).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "existing");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_file_put_in_place_during_cleanup_is_not_removed() {
        let dir = profile();
        let path = dir.join("report");
        let file = std::fs::File::create(&path).unwrap();
        // Another file takes the name right after it was looked at.
        let left = remove_if_ours(
            &file,
            &path,
            |step| {
                if step == Step::Looked {
                    std::fs::rename(&path, dir.join("aside")).unwrap();
                    std::fs::write(&path, "another").unwrap();
                }
            },
            || random_hex(4),
        );
        assert_eq!(left, None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "another");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_folder_put_in_place_during_cleanup_is_put_back() {
        let dir = profile();
        let path = dir.join("report");
        let file = std::fs::File::create(&path).unwrap();
        let left = remove_if_ours(
            &file,
            &path,
            |step| {
                if step == Step::Looked {
                    std::fs::rename(&path, dir.join("aside")).unwrap();
                    std::fs::create_dir(&path).unwrap();
                    std::fs::write(path.join("inside"), "kept").unwrap();
                }
            },
            || random_hex(4),
        );
        assert_eq!(left, None);
        assert_eq!(std::fs::read_to_string(path.join("inside")).unwrap(), "kept");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn ending_right_after_the_move_aside_leaves_it_in_plain_sight_beside_its_name() {
        let dir = profile();
        let path = dir.join("report");
        for folder in [false, true] {
            // What took the name of the download, as the cleanup finds it.
            if folder {
                std::fs::create_dir(&path).unwrap();
                std::fs::write(path.join("inside"), "another").unwrap();
            } else {
                std::fs::write(&path, "another").unwrap();
            }
            // All that is done if the process ends here: nothing is hidden, and the name says whose it was.
            let aside = move_aside(&path, || Some("01234567".into())).unwrap();
            assert_eq!(aside, dir.join("report.displaced-01234567"));
            let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
            assert_eq!(names, ["report.displaced-01234567"]);
            let found = if folder { aside.join("inside") } else { aside.clone() };
            assert_eq!(std::fs::read_to_string(found).unwrap(), "another");
            // And when it goes on, it is given back.
            assert_eq!(put_back(&aside, &path), None);
            let back = if folder { path.join("inside") } else { path.clone() };
            assert_eq!(std::fs::read_to_string(back).unwrap(), "another");
            assert!(!aside.exists());
            if folder {
                std::fs::remove_dir_all(&path).unwrap();
            } else {
                std::fs::remove_file(&path).unwrap();
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn what_cannot_be_put_back_stays_beside_the_name_where_it_can_be_found() {
        let dir = profile();
        let path = dir.join("report");
        // Each was moved aside by the cleanup, and the name was taken again before it could go back.
        for folder in [false, true] {
            let aside = dir.join("report.displaced-01234567");
            if folder {
                std::fs::create_dir(&aside).unwrap();
                std::fs::write(aside.join("inside"), "displaced").unwrap();
            } else {
                std::fs::write(&aside, "displaced").unwrap();
            }
            std::fs::write(&path, "newer").unwrap();
            // Where it stays is given back, to be told.
            assert_eq!(put_back(&aside, &path), Some(aside.clone()));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "newer");
            let found = if folder { aside.join("inside") } else { aside.clone() };
            assert_eq!(std::fs::read_to_string(found).unwrap(), "displaced");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
            if folder {
                std::fs::remove_dir_all(&aside).unwrap();
            } else {
                std::fs::remove_file(&aside).unwrap();
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn what_is_moved_aside_never_replaces_what_is_already_called_that() {
        let dir = profile();
        let path = dir.join("report");
        for folder in [false, true] {
            // Something is already called what the first tag gives: a file, or a folder with nothing in it.
            let taken = dir.join("report.displaced-01234567");
            if folder {
                std::fs::create_dir(&path).unwrap();
                std::fs::write(path.join("inside"), "another").unwrap();
                std::fs::create_dir(&taken).unwrap();
            } else {
                std::fs::write(&path, "another").unwrap();
                std::fs::write(&taken, "earlier").unwrap();
            }
            let was = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&taken).unwrap());
            let mut tags = ["01234567", "89abcdef"].into_iter();
            let aside = move_aside(&path, || tags.next().map(String::from)).unwrap();
            assert_eq!(aside, dir.join("report.displaced-89abcdef"));
            assert_eq!(std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&taken).unwrap()), was);
            if folder {
                assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);
                assert_eq!(std::fs::read_to_string(aside.join("inside")).unwrap(), "another");
                std::fs::remove_dir_all(&aside).unwrap();
                std::fs::remove_dir(&taken).unwrap();
            } else {
                assert_eq!(std::fs::read_to_string(&taken).unwrap(), "earlier");
                assert_eq!(std::fs::read_to_string(&aside).unwrap(), "another");
                std::fs::remove_file(&aside).unwrap();
                std::fs::remove_file(&taken).unwrap();
            }
            assert!(!path.exists());
        }
        // With every name taken nothing is moved at all, not even the download itself, and nothing is lost.
        let file = std::fs::File::create(&path).unwrap();
        std::fs::write(dir.join("report.displaced-01234567"), "earlier").unwrap();
        assert!(move_aside(&path, || Some("01234567".into())).is_none());
        assert!(still_at(&file, &path));
        assert_eq!(std::fs::read_to_string(dir.join("report.displaced-01234567")).unwrap(), "earlier");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_folder_is_never_moved_over_an_empty_one_made_there_meanwhile() {
        let dir = profile();
        let (aside, path) = (dir.join("report.displaced-01234567"), dir.join("report"));
        std::fs::create_dir(&aside).unwrap();
        std::fs::write(aside.join("inside"), "older").unwrap();
        // Made after the name was last seen free. A rename alone would replace it, empty as it is.
        std::fs::create_dir(&path).unwrap();
        let newer = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&path).unwrap());
        let refused = shellglow_osbind::rename_no_replace(&aside, &path).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&path).unwrap()), newer);
        assert_eq!(std::fs::read_to_string(aside.join("inside")).unwrap(), "older");
        // So what was moved aside stays beside it instead.
        assert_eq!(put_back(&aside, &path), Some(aside.clone()));
        assert_eq!(std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&path).unwrap()), newer);
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
        assert_eq!(std::fs::read_to_string(aside.join("inside")).unwrap(), "older");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_long_name_in_another_script_is_still_moved_beside_itself() {
        let dir = profile();
        // 240 bytes: a name the system takes, with no room left for the tag.
        let name = "界".repeat(80);
        let path = dir.join(&name);
        std::fs::write(&path, "another").unwrap();
        let aside = move_aside(&path, || Some("01234567".into())).unwrap();
        assert_eq!(aside, dir.join(displaced_name(&name, "01234567")));
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "another");
        assert!(!path.exists());
        // And goes back under the whole name.
        assert_eq!(put_back(&aside, &path), None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "another");
        assert!(!aside.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn the_name_of_what_is_left_beside_fits_in_bytes_with_its_tag() {
        assert_eq!(displaced_name("report", "01234567"), "report.displaced-01234567");
        // 80 characters of three bytes each: counted in characters it would keep them all and be too long.
        let long = displaced_name(&"界".repeat(80), "01234567");
        assert_eq!(long, format!("{}.displaced-01234567", "界".repeat(78)));
        assert!(long.len() <= NAME_MAX);
        // Cut at a whole character, and never into the tag.
        let mixed = displaced_name(&format!("a{}", "界".repeat(80)), "01234567");
        assert_eq!(mixed, format!("a{}.displaced-01234567", "界".repeat(78)));
        assert_eq!(displaced_name(&"x".repeat(300), "01234567").len(), NAME_MAX);
    }
    #[test]
    fn a_hidden_name_is_left_beside_under_one_that_shows() {
        assert_eq!(displaced_name(".report", "01234567"), "hidden.report.displaced-01234567");
        assert_eq!(displaced_name("..", "01234567"), "hidden...displaced-01234567");
        // What is put before it counts too: 240 bytes after the dot would otherwise make 264.
        let long = displaced_name(&format!(".{}", "界".repeat(80)), "01234567");
        assert_eq!(long, format!("hidden.{}.displaced-01234567", "界".repeat(76)));
        assert!(long.len() <= NAME_MAX);
        assert_eq!(displaced_name(&format!(".{}", "x".repeat(300)), "01234567").len(), NAME_MAX);
    }
    #[cfg(unix)]
    #[test]
    fn a_hidden_file_that_took_the_name_is_moved_to_a_name_that_shows() {
        let dir = profile();
        // The second is 241 bytes: a name the system takes, with room for neither end.
        for name in [".report".to_string(), format!(".{}", "界".repeat(80))] {
            let path = dir.join(&name);
            std::fs::write(&path, "another").unwrap();
            let aside = move_aside(&path, || Some("01234567".into())).unwrap();
            let called = aside.file_name().unwrap().to_str().unwrap();
            assert!(called.starts_with("hidden.") && called.ends_with(".displaced-01234567"), "{called}");
            assert!(called.len() <= NAME_MAX);
            let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
            assert_eq!(names, [called]);
            assert_eq!(std::fs::read_to_string(&aside).unwrap(), "another");
            // And goes back under its own name, dot and all.
            assert_eq!(put_back(&aside, &path), None);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "another");
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn what_cannot_go_back_after_a_cancelled_download_is_told_with_where_it_stays() {
        let dir = profile();
        let path = dir.join("report");
        let told = Arc::new(Mutex::new(Vec::new()));
        let hears = told.clone();
        let mut download =
            Download::create(path.clone(), Box::new(move |left| hears.lock().unwrap().push(left.clone())))
                .unwrap();
        download.remove(|step| match step {
            // Another file takes the name right after it was looked at,
            Step::Looked => {
                std::fs::rename(&path, dir.join("partial")).unwrap();
                std::fs::write(&path, "another").unwrap();
            }
            // and a third takes it again while that one is beside it.
            Step::Aside => std::fs::write(&path, "newer").unwrap(),
        });
        drop(download);
        let told = told.lock().unwrap().clone();
        let [Leftover::Beside(left)] = told.as_slice() else { panic!("told once: {told:?}") };
        assert!(left.file_name().unwrap().to_str().unwrap().starts_with("report.displaced-"));
        assert_eq!(left.parent(), Some(dir.as_path()));
        assert_eq!(std::fs::read_to_string(left).unwrap(), "another");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "newer");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_download_that_cannot_be_taken_away_is_told_with_where_it_stays() {
        let dir = profile();
        let path = dir.join("report");
        let file = std::fs::File::create(&path).unwrap();
        // No name beside it is to be had, so nothing is moved: it stays, and that is said.
        let left = remove_if_ours(&file, &path, |_| {}, || None);
        assert_eq!(left, Some(Leftover::Partial(path.clone())));
        assert!(still_at(&file, &path));
        // What someone else put under the name meanwhile is theirs: it stays too, and nothing is said of it.
        let left = remove_if_ours(
            &file,
            &path,
            |_| {
                std::fs::rename(&path, dir.join("elsewhere")).unwrap();
                std::fs::write(&path, "another").unwrap();
            },
            || None,
        );
        assert_eq!(left, None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "another");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn a_download_another_program_holds_open_is_told_with_where_it_stays() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = profile();
        let path = dir.join("report");
        let told = Arc::new(Mutex::new(Vec::new()));
        let hears = told.clone();
        let download =
            Download::create(path.clone(), Box::new(move |left| hears.lock().unwrap().push(left.clone())))
                .unwrap();
        // Opened without sharing it for deleting, as a scanner or an editor may.
        let other = std::fs::OpenOptions::new().read(true).share_mode(0x1 | 0x2).open(&path).unwrap();
        drop(download);
        assert_eq!(*told.lock().unwrap(), [Leftover::Partial(path.clone())]);
        drop(other);
        // Removed without anyone in the way, nothing is said.
        let download =
            Download::create(dir.join("other"), Box::new(|left| panic!("nothing is left: {left:?}")))
                .unwrap();
        drop(download);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn after_the_gate_stops_itself_all_ai_use_stays_off_after_a_restart() {
        let dir = profile();
        let c = core_telling(&dir, Arc::new(|_| {}));
        c.set_ai(true).unwrap();
        c.settings.set("ai_assist.enabled", shellglow_policy::Value::Bool(true)).unwrap();
        AiWorkspace(c.me.clone()).stopped();
        let file = crate::settings::Settings::load(&c.store, Default::default()).unwrap();
        for key in [ENABLED, "ai_assist.enabled"] {
            assert!(!c.settings.bool(key) && !file.bool(key), "{key}");
        }
        assert!(!c.stops_unsaved());
        let _ = std::fs::remove_dir_all(dir);
    }
    #[tokio::test]
    async fn a_download_that_stayed_reaches_the_person_and_the_record() {
        let dir = profile();
        let said = Arc::new(Mutex::new(Vec::new()));
        let hears = said.clone();
        let c = core_telling(&dir, Arc::new(move |e| hears.lock().unwrap().push(e)));
        let gate = c.gate().unwrap();
        let left = dir.join("report");
        c.left_over(&Leftover::Partial(left.clone()));
        let warned =
            crate::engine::Event::Toast(crate::engine::Toast::LeftBehind { partial: true, at: left.clone() });
        assert!(said.lock().unwrap().contains(&warned));
        let kept = gate.audit().query(&Default::default()).unwrap();
        let entry = kept.iter().find(|e| e.tool == "download_file").expect("on record");
        assert_eq!(entry.detail.as_deref(), Some(left.display().to_string().as_str()));
        assert!(entry.reason.as_deref().is_some_and(|why| why.contains("couldn't be removed")));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[tokio::test]
    async fn what_was_left_beside_a_cancelled_download_reaches_the_person_and_the_record() {
        let dir = profile();
        let said = Arc::new(Mutex::new(Vec::new()));
        let hears = said.clone();
        let c = core_telling(&dir, Arc::new(move |e| hears.lock().unwrap().push(e)));
        let gate = c.gate().unwrap();
        let mut page = gate.status();
        page.mark_unchanged();
        let left = dir.join("report.displaced-01234567");
        c.left_over(&Leftover::Beside(left.clone()));
        // The page that shows the record reads it again, however long after the call this comes.
        assert!(page.has_changed().unwrap());
        let toasts: Vec<_> = said
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                crate::engine::Event::Toast(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(toasts, [crate::engine::Toast::LeftBehind { partial: false, at: left.clone() }]);
        // Kept, for whoever wasn't looking just then.
        let kept = gate.audit().query(&Default::default()).unwrap();
        let entry = kept.iter().find(|e| e.tool == "download_file").expect("on record");
        assert_eq!(entry.detail.as_deref(), Some(left.display().to_string().as_str()));
        assert_eq!(entry.event, Event::Control);
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn a_cancelled_download_never_removes_a_file_put_in_its_place() {
        let dir = profile();
        let path = dir.join("report");
        let download = Download::create(path.clone(), Box::new(|_| {})).unwrap();
        let aside = dir.join("report.partial");
        let moved = std::fs::rename(&path, &aside);
        if cfg!(windows) {
            assert!(moved.is_err(), "an open download keeps its name");
            drop(download);
            assert!(!path.exists());
        } else {
            moved.unwrap();
            std::fs::write(&path, "another").unwrap();
            drop(download);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "another");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    use crate::access::SystemClock;
    use crate::engine::Parts;
    use crate::secrets::MemoryKeychain;
    use crate::store::Store;

    fn core(profile: &std::path::Path) -> Arc<Core> {
        core_telling(profile, Arc::new(|_| {}))
    }

    fn core_telling(
        profile: &std::path::Path,
        tell: Arc<dyn Fn(crate::engine::Event) + Send + Sync>,
    ) -> Arc<Core> {
        Core::new(Parts {
            store: Store::memory().unwrap(),
            policy: Default::default(),
            keychain: Arc::new(MemoryKeychain::new()),
            vault: crate::secrets::VaultPlace::pretend(
                std::env::temp_dir().join("shellglow-vault-test").join(crate::model::new_id()),
            ),
            runner: Arc::new(crate::secrets::NoRunner),
            dialer: Arc::new(crate::session::net::Tcp::default()),
            clock: Arc::new(SystemClock::new()),
            profile: profile.to_path_buf(),
            claims: None,
            tell,
            runtime: tokio::runtime::Handle::current(),
            web: None,
            passbolt: None,
            keepassxc: None,
            knock: None,
        })
        .unwrap()
    }

    fn profile() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("sy-ai-{}", crate::model::new_id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn the_web_door_key_does_not_outlive_the_app() {
        let dir = profile();
        let c = core(&dir);
        // As a key kept from an earlier run would be.
        let (web, _key) = Program::connect(WEB, "Web", 0).unwrap();
        let (cli, _key) = Program::connect("cli", "Cli", 0).unwrap();
        c.store.set_setting(PROGRAMS, &vec![web, cli]).unwrap();
        let gate = c.gate().unwrap();
        assert!(gate.program(WEB).is_none());
        assert!(gate.program("cli").is_some());
        assert!(c.programs().iter().all(|p| p.id != WEB));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn a_fresh_profile_keeps_the_web_door_shut_until_it_is_allowed() {
        // ADR 0021 R1: assistants on the web are off until the person allows them.
        let dir = profile();
        let c = core(&dir);
        assert!(!c.settings.bool("ai_access.web_allowed"));
        assert!(matches!(c.connect_program(WEB, "Web"), Err(Error::Denied(_))));
        c.change_setting("ai_access.web_allowed", shellglow_policy::Value::Bool(true)).unwrap();
        assert!(c.connect_program(WEB, "Web").is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn snippets_turned_off_are_neither_listed_nor_run_for_an_assistant() {
        let dir = profile();
        let c = core(&dir);
        let w = AiWorkspace(Arc::downgrade(&c));
        assert!(w.list_snippets().await.is_ok());
        c.change_setting("snippets.enabled", shellglow_policy::Value::Bool(false)).unwrap();
        // run_snippet finds the snippet through the same list, so it is refused as well.
        assert!(matches!(w.list_snippets().await, Err(Error::Denied(_))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn policy_against_the_web_is_kept_by_the_core_itself() {
        let dir = profile();
        let c = core(&dir);
        c.change_setting("ai_access.web_allowed", shellglow_policy::Value::Bool(true)).unwrap();
        let _key = c.connect_program(WEB, "Web").unwrap();
        assert!(c.gate().unwrap().program(WEB).is_some());
        c.change_setting("ai_access.web_allowed", shellglow_policy::Value::Bool(false)).unwrap();
        let gate = c.gate().unwrap();
        // Its key is gone, a new one can't be made, and the gate refuses it whatever it is given.
        assert!(gate.program(WEB).is_none());
        assert!(matches!(c.connect_program(WEB, "Web"), Err(Error::Denied(_))));
        assert!(gate.closed_for(Some(WEB)).is_some());
        let r = gate.call_from("web", Some(WEB), "list_hosts", serde_json::json!({})).await;
        assert!(matches!(r, Err(Error::Denied(_))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn asking_whether_a_program_is_allowed_does_not_open_the_record() {
        let dir = profile();
        let c = core(&dir);
        let only = shellglow_policy::Value::List(vec!["codex".into()]);
        c.settings.set("ai_access.allowed_programs", only).unwrap();
        assert!(c.program_allowed(Some("codex")) && !c.program_allowed(Some("cursor")));
        assert!(!c.program_allowed(None) && c.program_allowed(Some(WEB)));
        // The gate reads the whole record when it is built: the window asks this on its own thread.
        assert!(c.gate.get().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn policy_can_keep_ai_access_to_the_programs_it_lists() {
        let dir = profile();
        let c = core(&dir);
        c.set_ai(true).unwrap();
        let only = shellglow_policy::Value::List(vec!["codex".into()]);
        c.change_setting("ai_access.allowed_programs", only).unwrap();
        assert!(c.program_allowed(Some("codex")) && !c.program_allowed(Some("cursor")));
        assert!(!c.program_allowed(None));
        // One left out can't be connected, and the gate refuses it and a program without a key, whatever they ask.
        assert!(matches!(c.connect_program("cursor", "Cursor"), Err(Error::Denied(_))));
        assert!(c.connect_program("codex", "Codex").is_ok());
        let gate = c.gate().unwrap();
        for who in [Some("cursor"), None] {
            assert!(gate.closed_for(who).is_some());
            assert!(gate.tools_for(None).is_empty());
            let r = gate.call_from("x", who, "list_hosts", serde_json::json!({})).await;
            assert!(matches!(r, Err(Error::Denied(_))), "{who:?}");
        }
        // Assistants on the web keep their own setting.
        assert!(c.program_allowed(Some(WEB)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
