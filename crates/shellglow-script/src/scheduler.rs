// SPDX-License-Identifier: GPL-3.0-only
//! Schedules. They run only while Shellglow runs (its tray icon is enough): there is no system service.
//!
//! A schedule grants nothing. When it is due, the engine checks the script again with today's policy and only
//! runs it when a person already approved this exact version for this scope; nobody is asked anything. (A script
//! that asks for no permission has nothing to approve, and runs as scheduled.) Each due time is written down
//! before it runs, so a crash or restart never runs it twice.

use crate::audit::{AuditEvent, AuditRecord};
use crate::error::{Error, Result, ScriptError, code, lock};
use crate::events::now_ms;
use crate::execution::{ExecutionRequest, Handle, ScriptEngine, Status, Trigger};
use crate::registry::Values;
use crate::zone::{LocalZone, Zone, to_unix};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};
use std::time::Duration;
use time::{Date, OffsetDateTime};
use tokio::sync::{Notify, broadcast};

/// Later than this, a run counts as missed (Shellglow was closed, or the computer asleep).
const LATE: i64 = 120;
/// The longest wait before looking at the clock again, so sleep and clock changes are noticed.
const LOOK: u64 = 20;
const DAY: i64 = 86_400;
/// Stretches of due times remembered for when the clock is set back.
const STRETCHES: usize = 32;

/// When a schedule runs. Times are local, as the clock on the wall shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "every", rename_all = "snake_case")]
pub enum When {
    /// Seconds since 1970.
    Once {
        at: i64,
    },
    Minutes {
        minutes: u32,
    },
    Hour {
        minute: u8,
    },
    Day {
        hour: u8,
        minute: u8,
    },
    /// Days from 1 (Monday) to 7 (Sunday).
    Week {
        days: Vec<u8>,
        hour: u8,
        minute: u8,
    },
    /// Day 31 is the last day of a shorter month.
    Month {
        day: u8,
        hour: u8,
        minute: u8,
    },
    /// Five cron fields: minute, hour, day of month, month, day of week (0 and 7 are Sunday).
    Cron {
        expression: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missed {
    /// Wait for the next time.
    #[default]
    Skip,
    /// Run once as soon as possible, however many were missed. A due run also waits for a locked vault.
    RunOnce,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    pub script_id: String,
    /// The text that was scheduled. Another text needs [`Scheduler::confirm`].
    pub content_hash: String,
    pub params: Values,
    pub hosts: Vec<String>,
    pub local_read: Vec<PathBuf>,
    pub local_write: Vec<PathBuf>,
    pub when: When,
    pub missed: Missed,
    pub max_duration_ms: Option<u64>,
    pub enabled: bool,
    pub created_at: i64,
    /// Every due time up to here was dealt with.
    pub done_until: i64,
    pub last_due: Option<i64>,
    /// Due times that were dealt with, as stretches without a gap between them: after the clock is set back the
    /// same times come again, and don't run again.
    #[serde(default)]
    pub dealt: Vec<(i64, i64)>,
    pub last: Option<Outcome>,
}

/// What a person fills in.
#[derive(Clone, Debug, PartialEq)]
pub struct NewSchedule {
    pub name: String,
    pub script_id: String,
    pub params: Values,
    pub hosts: Vec<String>,
    pub local_read: Vec<PathBuf>,
    pub local_write: Vec<PathBuf>,
    pub when: When,
    pub missed: Missed,
    pub max_duration: Option<Duration>,
}

/// How a due time ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Started {
        execution: String,
    },
    Finished {
        execution: String,
        status: Status,
    },
    /// It was due and didn't run, or didn't complete.
    Failed {
        execution: Option<String>,
        reason: ScriptError,
    },
    Missed {
        due: i64,
    },
    /// The run before hasn't ended.
    Overlap,
    /// Waits for the vault to be unlocked.
    Locked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleEvent {
    pub schedule: String,
    pub name: String,
    pub outcome: Outcome,
}

/// The wall clock; tests give their own.
pub trait Clock: Send + Sync {
    /// Seconds since 1970.
    fn now(&self) -> i64;
}

pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> i64 {
        OffsetDateTime::now_utc().unix_timestamp()
    }
}

pub struct Scheduler {
    engine: ScriptEngine,
    path: Option<PathBuf>,
    clock: Arc<dyn Clock>,
    zone: Arc<dyn Zone>,
    schedules: Mutex<Vec<Schedule>>,
    /// Schedule id → its execution, until that ends.
    running: Mutex<HashMap<String, Arc<Handle>>>,
    /// Schedules already said to wait for the vault.
    waiting: Mutex<HashSet<String>>,
    events: broadcast::Sender<ScheduleEvent>,
    changed: Notify,
    me: Weak<Scheduler>,
}

/// The loop started by [`Scheduler::run`]. Dropping it stops the loop, as [`abort`](Self::abort) does; awaiting it
/// after that says when it has ended. A script that was started already goes on: the engine stops those.
#[must_use = "schedules stop running when this is dropped"]
pub struct Driver(tokio::task::JoinHandle<()>);

impl Driver {
    pub fn abort(&self) {
        self.0.abort();
    }
    pub fn abort_handle(&self) -> tokio::task::AbortHandle {
        self.0.abort_handle()
    }
}

impl Future for Driver {
    type Output = std::result::Result<(), tokio::task::JoinError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx)
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Scheduler {
    /// Reads the schedules kept in `path`. A damaged file is set aside: nothing runs on guesswork. One that
    /// can't be read is an error, so it is never mistaken for an empty one and written over. A schedule whose
    /// time isn't valid is turned off, and says so as its last outcome.
    pub fn open(engine: ScriptEngine, path: Option<PathBuf>) -> Result<Arc<Self>> {
        Self::with(engine, path, Arc::new(SystemClock), Arc::new(LocalZone))
    }

    pub fn with(
        engine: ScriptEngine,
        path: Option<PathBuf>,
        clock: Arc<dyn Clock>,
        zone: Arc<dyn Zone>,
    ) -> Result<Arc<Self>> {
        let mut schedules: Vec<Schedule> = match &path {
            Some(p) => crate::registry::read_store(p)?,
            None => Vec::new(),
        };
        for s in &mut schedules {
            if let Err(e) = check(&s.when) {
                s.enabled = false;
                let reason = ScriptError::new(code::INVALID_ARGUMENT, format!("its time isn't valid: {e}"));
                s.last = Some(Outcome::Failed { execution: None, reason });
            }
        }
        Ok(Arc::new_cyclic(|me| Self {
            engine,
            path,
            clock,
            zone,
            schedules: Mutex::new(schedules),
            running: Mutex::new(HashMap::new()),
            waiting: Mutex::new(HashSet::new()),
            events: broadcast::Sender::new(256),
            changed: Notify::new(),
            me: me.clone(),
        }))
    }

    /// Runs schedules until what this returns is dropped or aborted, or the scheduler is. Start it once: each
    /// call is another loop.
    pub fn run(self: &Arc<Self>) -> Driver {
        let me = self.me.clone();
        Driver(self.engine.runtime().spawn(async move {
            loop {
                let Some(s) = me.upgrade() else { return };
                let next = s.tick();
                let wait =
                    next.map_or(LOOK, |t| u64::try_from(t - s.clock.now()).unwrap_or(0).clamp(1, LOOK));
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(wait)) => {}
                    () = s.changed.notified() => {}
                }
            }
        }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ScheduleEvent> {
        self.events.subscribe()
    }

    pub fn list(&self) -> Vec<Schedule> {
        lock(&self.schedules).clone()
    }
    pub fn get(&self, id: &str) -> Result<Schedule> {
        self.list().into_iter().find(|s| s.id == id).ok_or_else(|| Error::NotFound(format!("schedule {id}")))
    }

    /// When it runs next, for an enabled schedule.
    pub fn next_run(&self, id: &str) -> Result<Option<i64>> {
        let s = self.get(id)?;
        Ok(if s.enabled { self.after(&s, self.clock.now()) } else { None })
    }

    /// The first due time after `t` that wasn't dealt with yet.
    fn after(&self, s: &Schedule, t: i64) -> Option<i64> {
        let mut due = next(&s.when, s.created_at, t, &*self.zone)?;
        while let Some((_, last)) = s.dealt.iter().find(|(a, b)| (*a..=*b).contains(&due)) {
            due = next(&s.when, s.created_at, *last, &*self.zone)?;
        }
        Some(due)
    }

    /// Adds a schedule. It runs nothing that isn't approved: see [`request`](Self::request).
    pub fn create(&self, n: NewSchedule) -> Result<Schedule> {
        self.allowed()?;
        let now = self.clock.now();
        self.comes_due(&n.when, now, now)?;
        let script = self.engine.library().get(&n.script_id)?;
        crate::parameters::resolve(&script.info.meta.parameters, &n.params)
            .map_err(|e| Error::Invalid(e.join("; ")))?;
        let s = Schedule {
            id: crate::registry::random_id()?,
            name: if n.name.trim().is_empty() { script.info.name } else { n.name },
            script_id: n.script_id,
            content_hash: script.info.content_hash,
            params: n.params,
            hosts: n.hosts,
            local_read: n.local_read,
            local_write: n.local_write,
            when: n.when,
            missed: n.missed,
            max_duration_ms: n.max_duration.map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX).max(1)),
            enabled: true,
            created_at: now,
            done_until: now,
            last_due: None,
            dealt: Vec::new(),
            last: None,
        };
        self.edit(|all| {
            all.push(s.clone());
            Ok(())
        })?;
        Ok(s)
    }

    /// Whether the time is valid and lies ahead.
    fn comes_due(&self, when: &When, anchor: i64, now: i64) -> Result<()> {
        check(when)?;
        match next(when, anchor, now, &*self.zone) {
            Some(_) => Ok(()),
            None => Err(Error::Invalid("that never comes due".into())),
        }
    }

    fn allowed(&self) -> Result<()> {
        let p = self.engine.policy();
        if p.enabled && p.allow_scheduled { Ok(()) } else { Err(Error::Policy("scheduled scripts".into())) }
    }

    /// Changes the schedules, on disk first: what couldn't be saved didn't happen.
    fn edit<T>(&self, f: impl FnOnce(&mut Vec<Schedule>) -> Result<T>) -> Result<T> {
        let mut all = lock(&self.schedules);
        let mut new = all.clone();
        let out = f(&mut new)?;
        self.save(&new)?;
        *all = new;
        drop(all);
        self.changed.notify_one();
        Ok(out)
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut Schedule) -> Result<()>) -> Result<()> {
        self.edit(|all| {
            let s = all.iter_mut().find(|s| s.id == id);
            f(s.ok_or_else(|| Error::NotFound(format!("schedule {id}")))?)
        })
    }

    /// Turns a schedule on or off. What came due while it was off isn't made up for.
    pub fn set_enabled(&self, id: &str, on: bool) -> Result<()> {
        if on {
            self.allowed()?;
        }
        let now = self.clock.now();
        self.change(id, |s| {
            if on {
                self.comes_due(&s.when, s.created_at, now)?;
            }
            s.enabled = on;
            s.done_until = now;
            Ok(())
        })
    }

    pub fn set_when(&self, id: &str, when: When, missed: Missed) -> Result<()> {
        self.allowed()?;
        let now = self.clock.now();
        self.change(id, |s| {
            self.comes_due(&when, s.created_at, now)?;
            if s.when != when {
                s.dealt.clear();
            }
            s.when = when;
            s.missed = missed;
            s.done_until = now;
            Ok(())
        })
    }

    /// Accepts the script's present text for this schedule. Approving that text is still the engine's question.
    pub fn confirm(&self, id: &str) -> Result<()> {
        let hash = self.engine.library().get(&self.get(id)?.script_id)?.info.content_hash;
        self.change(id, |s| {
            s.content_hash = hash;
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.edit(|all| {
            let before = all.len();
            all.retain(|s| s.id != id);
            if all.len() == before { Err(Error::NotFound(format!("schedule {id}"))) } else { Ok(()) }
        })
    }

    /// What the schedule runs, as a manual request. The app validates it when a schedule is made, so a person
    /// can allow this version for exactly the schedule's scope.
    pub fn request(&self, id: &str) -> Result<ExecutionRequest> {
        Ok(request(&self.get(id)?))
    }

    fn save(&self, all: &[Schedule]) -> Result<()> {
        match &self.path {
            Some(p) => crate::registry::write_atomic(p, &serde_json::to_vec_pretty(all)?),
            None => Ok(()),
        }
    }

    /// Looks at the clock and runs what is due. Returns when the next one is.
    pub fn tick(&self) -> Option<i64> {
        let now = self.clock.now();
        let mut soonest = None;
        for mut s in self.list().into_iter().filter(|s| s.enabled) {
            if s.done_until > now + LATE {
                // The clock was set back: what was planned from here on is ahead again, except for what was
                // dealt with already.
                s.done_until = now;
                let _ = self.change(&s.id, |s| {
                    s.done_until = now;
                    Ok(())
                });
            }
            if let Some(first) = self.after(&s, s.done_until).filter(|d| *d <= now) {
                // Of several, the one that is on time, so days of sleep don't cost this one too.
                let on_time = self.after(&s, (now - LATE).max(first) - 1).filter(|d| *d <= now);
                self.due(&s, on_time.unwrap_or(first), now);
            }
            if let Some(n) = self.after(&s, now) {
                soonest = Some(soonest.map_or(n, |x: i64| x.min(n)));
            }
        }
        soonest
    }

    /// Notes that `due` is dealt with, unless someone else did or the schedule changed since `s` was read.
    /// Returns the schedule as it is now.
    fn claim(&self, s: &Schedule, due: i64, now: i64) -> Result<Option<Schedule>> {
        self.edit(|all| {
            let found = all.iter_mut().find(|x| x.id == s.id && x.enabled && same(x, s));
            Ok(found.map(|x| {
                x.done_until = now;
                x.last_due = Some(due);
                // The next one after a stretch makes it longer; anything else begins a new one.
                let before = x
                    .dealt
                    .iter_mut()
                    .find(|(_, last)| next(&s.when, s.created_at, *last, &*self.zone) == Some(due));
                match before {
                    Some((_, last)) => *last = due,
                    None => x.dealt.push((due, due)),
                }
                if x.dealt.len() > STRETCHES {
                    x.dealt.remove(0);
                }
                if matches!(x.when, When::Once { .. }) {
                    x.enabled = false;
                }
                x.clone()
            }))
        })
    }

    /// Takes a claim back, because the vault was locked before the script began: it is due again once the vault
    /// is open. Not when the schedule was changed meanwhile.
    fn wait_for_vault(&self, before: &Schedule, claimed: &Schedule) {
        let back = self.edit(|all| {
            let found = all.iter_mut().find(|x| same(x, claimed));
            Ok(found.is_some_and(|x| {
                *x = Schedule { last: x.last.clone(), ..before.clone() };
                true
            }))
        });
        match back {
            Ok(true) => {
                if lock(&self.waiting).insert(before.id.clone()) {
                    self.tell(before, Outcome::Locked);
                }
            }
            Ok(false) => {}
            Err(e) => self.failed(before, None, ScriptError::new(code::INTERNAL, e.to_string())),
        }
    }

    fn due(&self, s: &Schedule, due: i64, now: i64) {
        if self.engine.vault_locked() && s.missed == Missed::RunOnce {
            if lock(&self.waiting).insert(s.id.clone()) {
                self.tell(s, Outcome::Locked);
            }
            return;
        }
        let claimed = match self.claim(s, due, now) {
            Ok(Some(c)) => c,
            Ok(None) => return,
            // Not written down, it might run again after a restart. Not running is the safer mistake.
            Err(e) => return self.failed(s, None, ScriptError::new(code::INTERNAL, e.to_string())),
        };
        lock(&self.waiting).remove(&s.id);
        if now - due > LATE && s.missed == Missed::Skip {
            return self.tell(s, Outcome::Missed { due });
        }
        let before = lock(&self.running).get(&s.id).cloned();
        if before.is_some_and(|h| !h.record().status.is_final()) {
            return self.tell(s, Outcome::Overlap);
        }
        if let Err(e) = self.start(s, &claimed) {
            let e = ScriptError::from(e);
            if e.code == code::VAULT_LOCKED && s.missed == Missed::RunOnce {
                return self.wait_for_vault(s, &claimed);
            }
            self.failed(s, None, e);
        }
    }

    fn start(&self, s: &Schedule, claimed: &Schedule) -> Result<()> {
        if self.engine.vault_locked() {
            return Err(ScriptError::new(code::VAULT_LOCKED, "Shellglow was locked").into());
        }
        let mut r = request(s);
        r.trigger = Trigger::Scheduled { schedule: s.id.clone() };
        r.interactive = false;
        // The engine compares it with the text it really runs.
        r.expected_hash = Some(s.content_hash.clone());
        let (held, v) = self.engine.launch_held(r)?;
        let record = held.record();
        let id = record.id;
        if v.status != Status::Pending {
            let e = record.error.unwrap_or_else(|| ScriptError::new(code::INTERNAL, "it didn't start"));
            self.failed(s, Some(id), e);
            return Ok(());
        }
        let held = Arc::new(held);
        lock(&self.running).insert(s.id.clone(), held.clone());
        self.tell(s, Outcome::Started { execution: id.clone() });
        let (me, s, claimed) = (self.me.clone(), s.clone(), claimed.clone());
        self.engine.runtime().spawn(async move {
            let r = held.ended().await;
            let Some(me) = me.upgrade() else { return };
            let locked = r.error.as_ref().is_some_and(|e| e.code == code::VAULT_LOCKED);
            let end = match r.error {
                Some(reason) if r.status != Status::Completed => {
                    Outcome::Failed { execution: Some(id.clone()), reason }
                }
                _ => Outcome::Finished { execution: id.clone(), status: r.status },
            };
            me.say(&s, end, Some(&id));
            {
                let mut running = lock(&me.running);
                if running.get(&s.id).is_some_and(|h| Arc::ptr_eq(h, &held)) {
                    running.remove(&s.id);
                }
            }
            if locked && r.started_at.is_none() && s.missed == Missed::RunOnce {
                me.wait_for_vault(&s, &claimed);
            }
        });
        Ok(())
    }

    fn failed(&self, s: &Schedule, execution: Option<String>, reason: ScriptError) {
        self.tell(s, Outcome::Failed { execution, reason });
    }

    fn tell(&self, s: &Schedule, outcome: Outcome) {
        self.say(s, outcome, None);
    }

    /// Tells who listens, and keeps it as the last outcome. The end of an execution (`of`) is only kept while
    /// its start is still the last thing that happened.
    fn say(&self, s: &Schedule, outcome: Outcome, of: Option<&str>) {
        let why = match &outcome {
            Outcome::Missed { .. } => Some("missed"),
            Outcome::Overlap => Some("the run before hasn't ended"),
            Outcome::Locked => Some("waits for the vault"),
            Outcome::Failed { execution: None, reason } => Some(reason.code.as_str()),
            _ => None,
        };
        if let Some(reason) = why {
            // Runs that start are recorded by the engine; these never reach it.
            let _ = self.engine.audit().write(&AuditRecord {
                at_ms: now_ms(),
                execution_id: String::new(),
                script_id: s.script_id.clone(),
                script_version: String::new(),
                content_hash: s.content_hash.clone(),
                targets: s.hosts.clone(),
                event: AuditEvent::ScheduleSkipped { schedule: s.id.clone(), reason: reason.into() },
            });
        }
        let mut kept = outcome.clone();
        if let Outcome::Failed { reason, .. } = &mut kept {
            // As in the history: a script's own words may quote a server, and aren't kept.
            *reason = crate::execution::without_output(reason.clone());
        }
        let mut all = lock(&self.schedules);
        let newest = |x: &Schedule| {
            of.is_none_or(|id| matches!(&x.last, Some(Outcome::Started { execution }) if execution == id))
        };
        if let Some(x) = all.iter_mut().find(|x| x.id == s.id && newest(x)) {
            x.last = Some(kept);
            let _ = self.save(&all);
        }
        drop(all);
        let _ = self.events.send(ScheduleEvent { schedule: s.id.clone(), name: s.name.clone(), outcome });
    }
}

/// Whether nothing but the last outcome differs.
fn same(a: &Schedule, b: &Schedule) -> bool {
    *a == Schedule { last: a.last.clone(), ..b.clone() }
}

fn request(s: &Schedule) -> ExecutionRequest {
    let mut r = ExecutionRequest::script(&s.script_id);
    r.params = s.params.clone();
    r.hosts = s.hosts.clone();
    r.local_read = s.local_read.clone();
    r.local_write = s.local_write.clone();
    r.max_duration = s.max_duration_ms.map(Duration::from_millis);
    r
}

// ---- when ----

fn check(w: &When) -> Result<()> {
    let clock = |h: u8, m: u8| h < 24 && m < 60;
    let good = match w {
        When::Once { .. } => true,
        When::Minutes { minutes } => (1..=527_040).contains(minutes),
        When::Hour { minute } => *minute < 60,
        When::Day { hour, minute } => clock(*hour, *minute),
        When::Week { days, hour, minute } => {
            !days.is_empty() && days.iter().all(|d| (1..=7).contains(d)) && clock(*hour, *minute)
        }
        When::Month { day, hour, minute } => (1..=31).contains(day) && clock(*hour, *minute),
        When::Cron { expression } => return Cron::parse(expression).map(|_| ()).map_err(Error::Invalid),
    };
    if good { Ok(()) } else { Err(Error::Invalid("that isn't a time".into())) }
}

/// The first due time after `after`. `anchor` is what "every N minutes" counts from.
pub fn next(w: &When, anchor: i64, after: i64, zone: &dyn Zone) -> Option<i64> {
    match w {
        When::Once { at } => (*at > after).then_some(*at),
        When::Minutes { minutes } => {
            // Real time passing, whatever the clock on the wall does.
            let step = i64::from(*minutes).max(1) * 60;
            Some(anchor + ((after - anchor).max(0) / step + 1) * step)
        }
        When::Hour { minute } => Cron { hours: u32::MAX, ..Cron::at(0, *minute) }.next(after, zone),
        When::Day { hour, minute } => Cron::at(*hour, *minute).next(after, zone),
        When::Week { days, hour, minute } => {
            let weekdays = days.iter().fold(0u32, |m, d| m | 1 << (d % 7));
            Cron { weekdays, any_weekday: false, ..Cron::at(*hour, *minute) }.next(after, zone)
        }
        When::Month { day, hour, minute } => {
            Cron { days: 1 << *day, any_day: false, month_end: true, ..Cron::at(*hour, *minute) }
                .next(after, zone)
        }
        When::Cron { expression } => Cron::parse(expression).ok()?.next(after, zone),
    }
}

/// Allowed values as bits.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cron {
    minutes: u64,
    hours: u32,
    days: u32,
    months: u32,
    /// 0 is Sunday.
    weekdays: u32,
    any_day: bool,
    any_weekday: bool,
    /// A day the month doesn't have means its last one.
    month_end: bool,
}

impl Cron {
    fn at(hour: u8, minute: u8) -> Self {
        Self {
            minutes: 1 << minute.min(59),
            hours: 1 << hour.min(23),
            days: u32::MAX,
            months: u32::MAX,
            weekdays: u32::MAX,
            any_day: true,
            any_weekday: true,
            month_end: false,
        }
    }

    fn parse(text: &str) -> std::result::Result<Self, String> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err("a cron expression has five fields: minute, hour, day, month, weekday".into());
        };
        let low = |bits: u64| u32::try_from(bits).unwrap_or(0);
        let mut weekdays = low(field(weekday, 0, 7)?);
        if weekdays & 1 << 7 != 0 {
            weekdays |= 1;
        }
        Ok(Self {
            minutes: field(minute, 0, 59)?,
            hours: low(field(hour, 0, 23)?),
            days: low(field(day, 1, 31)?),
            months: low(field(month, 1, 12)?),
            weekdays,
            any_day: day.starts_with('*'),
            any_weekday: weekday.starts_with('*'),
            month_end: false,
        })
    }

    fn on(&self, d: Date) -> bool {
        if self.months & 1 << u8::from(d.month()) == 0 {
            return false;
        }
        let weekday = self.weekdays & 1 << d.weekday().number_days_from_sunday() != 0;
        let last = d.next_day().is_none_or(|n| n.day() == 1);
        let day = self.days & 1 << d.day() != 0 || self.month_end && last && self.days >> d.day() != 0;
        // As cron has always done: with both given, either will do.
        if self.any_day || self.any_weekday { day && weekday } else { day || weekday }
    }

    fn next(&self, after: i64, zone: &dyn Zone) -> Option<i64> {
        let local = after + i64::from(zone.offset_at(after));
        let mut date = OffsetDateTime::from_unix_timestamp(local).ok()?.date();
        // One day early, since a change of clock may have moved the date. Eight years reach any 29 February.
        date = date.previous_day()?;
        for _ in 0..(366 * 8) {
            if self.on(date) {
                let midnight = date.midnight().assume_utc().unix_timestamp();
                if let Some(t) = self.times(midnight, after, zone) {
                    return Some(t);
                }
            }
            date = date.next_day()?;
        }
        None
    }

    /// The first due time of one day that is later than `after`.
    fn times(&self, midnight: i64, after: i64, zone: &dyn Zone) -> Option<i64> {
        let hits =
            |bits: u64, n: i64| u32::try_from(n).is_ok_and(|n| bits.checked_shr(n).unwrap_or(0) & 1 != 0);
        let all_hours = self.hours & 0x00ff_ffff == 0x00ff_ffff;
        if all_hours {
            // Every hour means every hour that passes: the repeated one twice, the skipped one not at all.
            let (mut t, end) = (to_unix(zone, midnight), to_unix(zone, midnight + DAY));
            if after >= t {
                t += ((after - t) / 60 + 1) * 60;
            }
            while t < end {
                if hits(self.minutes, (t + i64::from(zone.offset_at(t))).rem_euclid(3600) / 60) {
                    return Some(t);
                }
                t += 60;
            }
            return None;
        }
        (0..24)
            .filter(|h| hits(u64::from(self.hours), *h))
            .flat_map(|h| {
                (0..60).filter(|m| hits(self.minutes, *m)).map(move |m| midnight + h * 3600 + m * 60)
            })
            .map(|wall| to_unix(zone, wall))
            .filter(|t| *t > after)
            .min()
    }
}

/// `*`, `5`, `1-5`, `*/10`, `1-30/5`, and lists of them.
fn field(text: &str, min: u32, max: u32) -> std::result::Result<u64, String> {
    let bad = || format!("'{text}' isn't a cron field from {min} to {max}");
    let mut bits = 0u64;
    for part in text.split(',') {
        let (range, step) = part.split_once('/').map_or((part, None), |(r, s)| (r, Some(s)));
        let step: usize = step.map_or(Ok(1), str::parse).map_err(|_| bad())?;
        let (lo, hi) = match range.split_once('-') {
            _ if range == "*" => (min, max),
            Some((a, b)) => (a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?),
            None => {
                let n: u32 = range.parse().map_err(|_| bad())?;
                (n, if part.contains('/') { max } else { n })
            }
        };
        if lo < min || hi > max || lo > hi || step == 0 {
            return Err(bad());
        }
        bits |= (lo..=hi).step_by(step).fold(0, |b, n| b | 1 << n);
    }
    Ok(bits)
}
