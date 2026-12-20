// SPDX-License-Identifier: GPL-3.0-only
//! Limits on what an AI program does on its own (ADR 0021 R13). Each program has one meter, kept for as long as
//! Shellglow runs: connecting again, opening another terminal or asking many things at once starts nothing
//! anew. Only changes are counted (the act and transfer tiers); looking is never held back here.
//!
//! A window opens with the first change a program makes without a person being asked, and lasts as long as the
//! limits say. When it is over, or the program has made as many changes as a window allows, or too many in a
//! row went wrong, the program is paused until a person lets it go on. A person's own yes to one call is not
//! counted: they were there.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The limits. `None` leaves that one out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// How long a window lasts.
    pub window: Option<Duration>,
    /// Changes made without asking in one window.
    pub per_window: Option<u32>,
    /// Changes made without asking in any one minute.
    pub per_minute: Option<u32>,
    /// Changes made without asking that went wrong, one after the other.
    pub failures: Option<u32>,
    /// Hosts a program changes something on at the same moment.
    pub hosts: Option<u32>,
}

impl Limits {
    /// No limit at all: how it was before limits existed.
    pub const NONE: Self =
        Self { window: None, per_window: None, per_minute: None, failures: None, hosts: None };

    /// What a new installation starts with.
    pub const fn careful() -> Self {
        Self {
            window: Some(Duration::from_secs(15 * 60)),
            per_window: Some(50),
            per_minute: Some(20),
            failures: Some(3),
            hosts: Some(1),
        }
    }

    /// The stricter of each limit.
    #[must_use]
    pub fn stricter(self, other: Self) -> Self {
        fn least<T: Ord>(a: Option<T>, b: Option<T>) -> Option<T> {
            match (a, b) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        }
        Self {
            window: least(self.window, other.window),
            per_window: least(self.per_window, other.per_window),
            per_minute: least(self.per_minute, other.per_minute),
            failures: least(self.failures, other.failures),
            hosts: least(self.hosts, other.hosts),
        }
    }
}

/// Why a program is paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// A person paused it.
    Person,
    /// Its window ended.
    Window,
    /// It made as many changes as a window allows.
    Requests,
    /// Too many of its changes went wrong in a row.
    Failures,
}

impl Why {
    /// For the program that is told no, and for the record.
    pub fn words(self) -> &'static str {
        match self {
            Self::Person => "a person paused this program in Shellglow",
            Self::Window => "the time this program may work on its own is over",
            Self::Requests => "this program made as many changes as it may on its own",
            Self::Failures => "too many of this program's changes went wrong in a row",
        }
    }
}

/// A program that is paused: nothing of it changes anything until a person lets it go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pause {
    pub why: Why,
    /// Seconds since 1970.
    pub at: i64,
}

/// Why a change may not start now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The program is paused; `fresh` when this call is what paused it.
    Paused { pause: Pause, fresh: bool },
    /// Too many in the last minute; nothing else changed.
    Rate(u32),
    /// It is changing something on as many hosts as it may at once.
    Hosts(u32),
}

impl Stop {
    pub fn words(&self) -> String {
        match self {
            Self::Paused { pause, .. } => {
                format!("{}; a person can let it go on in Shellglow", pause.why.words())
            }
            Self::Rate(n) => {
                format!("this program may make {n} changes a minute on its own; try again shortly")
            }
            Self::Hosts(1) => "this program is busy on another host, and may work on one at a time".into(),
            Self::Hosts(n) => format!("this program is busy on {n} hosts, and may work on no more at a time"),
        }
    }
}

/// How a change that started ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Failed,
    /// Stopped before it ended: counts neither way.
    Cancelled,
    /// Nothing was tried, and whoever asked was told to come again: given back, as if it had never started.
    Untried,
}

/// What a program's meter shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reading {
    pub paused: Option<Pause>,
    /// Whether a window is open (it may be over: see `left`).
    pub open: bool,
    /// How long the open window still lasts, in seconds; 0 when it is over. None: no window, or no limit.
    pub left: Option<u64>,
    /// Changes made without asking in this window.
    pub used: u32,
    /// Changes made without asking that went wrong in a row.
    pub failures: u32,
    /// Hosts it is changing something on right now.
    pub busy: u32,
}

#[derive(Default)]
struct Meter {
    /// When the window opened, by the steady clock.
    opened: Option<Duration>,
    used: u32,
    /// When each change of the last minute started, oldest first.
    recent: VecDeque<Duration>,
    failures: u32,
    /// Hosts with a change under way, and how many each.
    busy: HashMap<String, u32>,
    paused: Option<Pause>,
}

/// A program, as the meters know it: its id, or `None` for all those without a key together.
type Who = Option<String>;

const MINUTE: Duration = Duration::from_secs(60);

/// The meters of every program.
#[derive(Default)]
pub struct Guard {
    meters: Mutex<HashMap<Who, Meter>>,
}

/// A change that is under way. Dropped without [`Ticket::done`], it counts as cancelled.
#[must_use]
pub struct Ticket<'a> {
    guard: &'a Guard,
    who: Who,
    host: Option<String>,
    /// Whether no person was asked for it.
    alone: bool,
    /// When it started, on the clock that never goes back.
    at: Duration,
    /// When the window it was counted in opened.
    window: Option<Duration>,
    open: bool,
}

impl Ticket<'_> {
    /// The change ended. Says so when that paused the program.
    pub fn done(mut self, outcome: Outcome, limits: &Limits, wall: i64) -> Option<Pause> {
        self.open = false;
        if outcome == Outcome::Untried && self.alone {
            self.guard.give_back(&self.who, self.at, self.window);
        }
        self.guard.end(&self.who, self.host.as_deref(), self.alone, outcome, limits, wall)
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        if self.open {
            let _ =
                self.guard.end(&self.who, self.host.as_deref(), false, Outcome::Cancelled, &Limits::NONE, 0);
        }
    }
}

impl Guard {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<Who, Meter>> {
        self.meters.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a change could start now, without starting it: for before a person is asked.
    pub fn check(&self, program: Option<&str>, host: Option<&str>, limits: &Limits) -> Result<(), Stop> {
        let meters = self.lock();
        let Some(m) = meters.get(&program.map(str::to_string)) else { return Ok(()) };
        if let Some(pause) = m.paused {
            return Err(Stop::Paused { pause, fresh: false });
        }
        m.room_for(host, limits)
    }

    /// Start a change. `alone`: no person was asked for this call, so it is counted against the window. Every
    /// check and the counting happen in one step, so calls that come at the same moment can't pass a limit
    /// together. `steady` is the clock that never goes back, `wall` seconds since 1970.
    pub fn start(
        &self,
        program: Option<&str>,
        host: Option<&str>,
        alone: bool,
        limits: &Limits,
        steady: Duration,
        wall: i64,
    ) -> Result<Ticket<'_>, Stop> {
        let who = program.map(str::to_string);
        let mut meters = self.lock();
        let m = meters.entry(who.clone()).or_default();
        if let Some(pause) = m.paused {
            return Err(Stop::Paused { pause, fresh: false });
        }
        // While no limit is set at all nothing is counted, so setting one later starts from nothing.
        let alone = alone && *limits != Limits::NONE;
        if alone {
            let over = match (m.opened, limits.window) {
                (Some(at), Some(long)) => steady.saturating_sub(at) >= long,
                _ => false,
            };
            let why = if over {
                Some(Why::Window)
            } else if limits.per_window.is_some_and(|most| m.used >= most) {
                Some(Why::Requests)
            } else {
                None
            };
            if let Some(why) = why {
                let pause = Pause { why, at: wall };
                m.paused = Some(pause);
                return Err(Stop::Paused { pause, fresh: true });
            }
            while m.recent.front().is_some_and(|at| steady.saturating_sub(*at) >= MINUTE) {
                m.recent.pop_front();
            }
            if let Some(most) = limits.per_minute
                && m.recent.len() >= most as usize
            {
                return Err(Stop::Rate(most));
            }
        }
        m.room_for(host, limits)?;
        if alone {
            if m.opened.is_none() {
                m.opened = Some(steady);
                m.used = 0;
            }
            m.used = m.used.saturating_add(1);
            m.recent.push_back(steady);
        }
        if let Some(h) = host {
            *m.busy.entry(h.to_string()).or_default() += 1;
        }
        let window = if alone { m.opened } else { None };
        Ok(Ticket { guard: self, who, host: host.map(str::to_string), alone, at: steady, window, open: true })
    }

    /// A change that was counted when it started was never tried: its place in the window and in the minute is
    /// free again.
    fn give_back(&self, who: &Who, at: Duration, window: Option<Duration>) {
        let mut meters = self.lock();
        let Some(m) = meters.get_mut(who) else { return };
        if let Some(i) = m.recent.iter().rposition(|t| *t == at) {
            m.recent.remove(i);
        }
        // Only in the window it was counted in: a person may have opened a new one since.
        if window.is_some() && m.opened == window {
            m.used = m.used.saturating_sub(1);
            if m.used == 0 {
                // Nothing was done in it on the program's own: no window is open.
                m.opened = None;
            }
        }
    }

    fn end(
        &self,
        who: &Who,
        host: Option<&str>,
        alone: bool,
        outcome: Outcome,
        limits: &Limits,
        wall: i64,
    ) -> Option<Pause> {
        let mut meters = self.lock();
        let m = meters.get_mut(who)?;
        if let Some(h) = host
            && let Some(n) = m.busy.get_mut(h)
        {
            *n = n.saturating_sub(1);
            if *n == 0 {
                m.busy.remove(h);
            }
        }
        match outcome {
            Outcome::Finished => m.failures = 0,
            Outcome::Failed if alone => {
                m.failures = m.failures.saturating_add(1);
                if limits.failures.is_some_and(|most| m.failures >= most) && m.paused.is_none() {
                    let pause = Pause { why: Why::Failures, at: wall };
                    m.paused = Some(pause);
                    return Some(pause);
                }
            }
            Outcome::Failed | Outcome::Cancelled | Outcome::Untried => {}
        }
        None
    }

    /// A person pauses a program. False when it was paused already.
    pub fn pause(&self, program: Option<&str>, wall: i64) -> bool {
        let mut meters = self.lock();
        let m = meters.entry(program.map(str::to_string)).or_default();
        if m.paused.is_some() {
            return false;
        }
        m.paused = Some(Pause { why: Why::Person, at: wall });
        true
    }

    /// A person lets a paused program go on: its next change opens a new window. The pause that ended, if it was
    /// paused.
    pub fn resume(&self, program: Option<&str>) -> Option<Pause> {
        let mut meters = self.lock();
        let m = meters.get_mut(&program.map(str::to_string))?;
        let was = m.paused.take()?;
        m.opened = None;
        m.used = 0;
        m.failures = 0;
        Some(was)
    }

    pub fn paused(&self, program: Option<&str>) -> Option<Pause> {
        self.lock().get(&program.map(str::to_string)).and_then(|m| m.paused)
    }

    /// Every paused program, for saving: a pause outlasts a restart.
    pub fn pauses(&self) -> Vec<(Who, Pause)> {
        let mut all: Vec<_> =
            self.lock().iter().filter_map(|(who, m)| m.paused.map(|p| (who.clone(), p))).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    /// Put back the pauses that were saved. Only ever adds pauses.
    pub fn restore(&self, pauses: Vec<(Who, Pause)>) {
        let mut meters = self.lock();
        for (who, pause) in pauses {
            meters.entry(who).or_default().paused.get_or_insert(pause);
        }
    }

    pub fn reading(&self, program: Option<&str>, limits: &Limits, steady: Duration) -> Reading {
        let meters = self.lock();
        let Some(m) = meters.get(&program.map(str::to_string)) else { return Reading::default() };
        let left = match (m.opened, limits.window) {
            (Some(at), Some(long)) => Some(long.saturating_sub(steady.saturating_sub(at)).as_secs()),
            _ => None,
        };
        Reading {
            paused: m.paused,
            open: m.opened.is_some(),
            left,
            used: m.used,
            failures: m.failures,
            busy: u32::try_from(m.busy.len()).unwrap_or(u32::MAX),
        }
    }
}

impl Meter {
    fn room_for(&self, host: Option<&str>, limits: &Limits) -> Result<(), Stop> {
        match (host, limits.hosts) {
            (Some(h), Some(most)) if !self.busy.contains_key(h) && self.busy.len() >= most as usize => {
                Err(Stop::Hosts(most))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    const P: Option<&str> = Some("claude");

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }
    fn limits() -> Limits {
        Limits {
            window: Some(at(600)),
            per_window: Some(3),
            per_minute: Some(100),
            failures: Some(2),
            hosts: Some(1),
        }
    }
    /// One change that starts and ends well.
    fn one(g: &Guard, l: &Limits, when: u64) -> Result<(), Stop> {
        g.start(P, Some("web"), true, l, at(when), NOW).map(|t| {
            let _ = t.done(Outcome::Finished, l, NOW);
        })
    }
    fn paused_for(stop: Result<(), Stop>) -> Option<(Why, bool)> {
        match stop {
            Err(Stop::Paused { pause, fresh }) => Some((pause.why, fresh)),
            _ => None,
        }
    }

    #[test]
    fn the_last_change_a_window_allows_goes_ahead_and_the_next_pauses() {
        let (g, l) = (Guard::new(), limits());
        for n in 0..3 {
            assert_eq!(one(&g, &l, n), Ok(()), "change {n}");
        }
        assert_eq!(g.reading(P, &l, at(3)).used, 3);
        assert_eq!(paused_for(one(&g, &l, 3)), Some((Why::Requests, true)));
        // Paused: nothing more, and the next refusal is no news.
        assert_eq!(paused_for(one(&g, &l, 4)), Some((Why::Requests, false)));
        assert_eq!(g.paused(P).map(|p| p.why), Some(Why::Requests));
        // Another program has its own meter.
        assert!(g.start(Some("codex"), Some("web"), true, &l, at(4), NOW).is_ok());
    }

    #[test]
    fn a_window_ends_by_the_steady_clock_and_pauses() {
        let (g, l) = (Guard::new(), limits());
        assert_eq!(one(&g, &l, 0), Ok(()));
        assert_eq!(g.reading(P, &l, at(100)).left, Some(500));
        assert_eq!(one(&g, &l, 599), Ok(()));
        assert_eq!(paused_for(one(&g, &l, 600)), Some((Why::Window, true)));
        assert_eq!(g.reading(P, &l, at(900)).left, Some(0));
        // A person lets it go on: the next change opens a new window, counted from nothing.
        assert_eq!(g.resume(P).map(|p| p.why), Some(Why::Window));
        assert_eq!(g.reading(P, &l, at(900)), Reading::default());
        assert_eq!(one(&g, &l, 900), Ok(()));
        assert_eq!(g.reading(P, &l, at(900)).used, 1);
        assert_eq!(g.resume(P), None, "nothing to let go on");
    }

    #[test]
    fn no_window_opens_for_what_a_person_said_yes_to() {
        let (g, l) = (Guard::new(), limits());
        for n in 0..10 {
            let t = g.start(P, Some("web"), false, &l, at(n), NOW).unwrap();
            assert_eq!(t.done(Outcome::Failed, &l, NOW), None);
        }
        let r = g.reading(P, &l, at(10));
        assert_eq!((r.open, r.used, r.failures, r.paused), (false, 0, 0, None));
    }

    #[test]
    fn a_change_that_was_never_tried_is_given_back_and_is_not_one_that_went_wrong() {
        let g = Guard::new();
        let l = Limits { per_minute: Some(2), per_window: Some(3), failures: Some(2), ..limits() };
        // Told to come again, as often as it likes: nothing is used up and nothing went wrong.
        for n in 0..10 {
            let t = g.start(P, Some("web"), true, &l, at(n), NOW).unwrap();
            assert_eq!(t.done(Outcome::Untried, &l, NOW), None);
        }
        let r = g.reading(P, &l, at(10));
        assert_eq!((r.open, r.used, r.failures, r.paused), (false, 0, 0, None));
        // Among others, only its own place is given back.
        let kept = g.start(P, Some("web"), true, &l, at(11), NOW).unwrap();
        let untried = g.start(P, Some("web"), true, &l, at(12), NOW).unwrap();
        assert_eq!(untried.done(Outcome::Untried, &l, NOW), None);
        assert_eq!(kept.done(Outcome::Finished, &l, NOW), None);
        assert_eq!(g.reading(P, &l, at(13)).used, 1);
        assert_eq!(one(&g, &l, 13), Ok(()));
        assert_eq!(one(&g, &l, 14), Err(Stop::Rate(2)));
        // One that a person was asked about was never counted, so there is nothing to give back.
        let asked = g.start(P, Some("web"), false, &l, at(15), NOW).unwrap();
        assert_eq!(asked.done(Outcome::Untried, &l, NOW), None);
        assert_eq!(g.reading(P, &l, at(16)).used, 2);
    }

    #[test]
    fn a_minute_holds_only_so_many_and_then_makes_room_again() {
        let g = Guard::new();
        let l = Limits { per_minute: Some(2), per_window: Some(100), ..limits() };
        assert_eq!(one(&g, &l, 0), Ok(()));
        assert_eq!(one(&g, &l, 30), Ok(()));
        assert_eq!(one(&g, &l, 59), Err(Stop::Rate(2)));
        // Refused for the minute, not paused, and not counted.
        assert_eq!(g.paused(P), None);
        assert_eq!(g.reading(P, &l, at(59)).used, 2);
        assert_eq!(one(&g, &l, 60), Ok(()));
        assert_eq!(one(&g, &l, 61), Err(Stop::Rate(2)));
        assert_eq!(one(&g, &l, 90), Ok(()));
    }

    #[test]
    fn failures_in_a_row_pause_and_one_that_works_starts_the_count_again() {
        let (g, l) = (Guard::new(), Limits { per_window: Some(100), ..limits() });
        let end = |when: u64, how: Outcome| {
            g.start(P, Some("web"), true, &l, at(when), NOW).unwrap().done(how, &l, NOW)
        };
        assert_eq!(end(0, Outcome::Failed), None);
        assert_eq!(end(1, Outcome::Finished), None);
        assert_eq!(end(2, Outcome::Failed), None);
        // One that was stopped counts neither way.
        assert_eq!(end(3, Outcome::Cancelled), None);
        assert_eq!(g.reading(P, &l, at(3)).failures, 1);
        assert_eq!(end(4, Outcome::Failed).map(|p| p.why), Some(Why::Failures));
        assert_eq!(paused_for(one(&g, &l, 5)), Some((Why::Failures, false)));
        g.resume(P);
        assert_eq!(g.reading(P, &l, at(5)).failures, 0);
    }

    #[test]
    fn only_so_many_hosts_at_the_same_moment_whoever_said_yes() {
        let (g, l) = (Guard::new(), limits());
        let web = g.start(P, Some("web"), true, &l, at(0), NOW).unwrap();
        // The same host again is no other host; one without a host takes no place.
        let again = g.start(P, Some("web"), false, &l, at(0), NOW).unwrap();
        assert!(g.start(P, None, false, &l, at(0), NOW).is_ok());
        assert_eq!(g.check(P, Some("db"), &l), Err(Stop::Hosts(1)));
        assert!(matches!(g.start(P, Some("db"), false, &l, at(0), NOW), Err(Stop::Hosts(1))));
        assert!(matches!(g.start(P, Some("db"), true, &l, at(0), NOW), Err(Stop::Hosts(1))));
        // What was refused took nothing of the window.
        assert_eq!(g.reading(P, &l, at(0)).used, 1);
        drop(web);
        assert_eq!(g.check(P, Some("db"), &l), Err(Stop::Hosts(1)), "the other call still runs there");
        let _ = again.done(Outcome::Finished, &l, NOW);
        assert_eq!(g.check(P, Some("db"), &l), Ok(()));
        assert!(g.start(P, Some("db"), true, &l, at(1), NOW).is_ok());
    }

    #[test]
    fn calls_at_the_same_moment_cannot_pass_a_limit_together() {
        let g = std::sync::Arc::new(Guard::new());
        let l = Limits { per_window: Some(5), ..Limits::NONE };
        let passed: usize = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..32)
                .map(|_| {
                    let g = g.clone();
                    s.spawn(move || {
                        g.start(P, Some("web"), true, &l, at(1), NOW)
                            .map(|t| {
                                let _ = t.done(Outcome::Finished, &l, NOW);
                            })
                            .is_ok()
                    })
                })
                .collect();
            jobs.into_iter().map(|j| usize::from(j.join().unwrap_or(false))).sum()
        });
        assert_eq!(passed, 5);
        assert_eq!(g.reading(P, &l, at(1)).used, 5);
    }

    #[test]
    fn a_person_pauses_and_a_pause_outlasts_a_restart() {
        let (g, l) = (Guard::new(), limits());
        assert!(g.pause(P, NOW));
        assert!(!g.pause(P, NOW + 1), "paused already");
        assert_eq!(paused_for(one(&g, &l, 0)), Some((Why::Person, false)));
        // Also what a person would be asked about is held back.
        assert!(matches!(g.check(P, Some("web"), &l), Err(Stop::Paused { fresh: false, .. })));
        let saved = g.pauses();
        assert_eq!(saved, vec![(Some("claude".to_string()), Pause { why: Why::Person, at: NOW })]);
        let after = Guard::new();
        after.restore(saved);
        assert_eq!(after.paused(P).map(|p| p.why), Some(Why::Person));
        assert_eq!(after.paused(Some("codex")), None);
    }

    #[test]
    fn without_limits_nothing_is_held_back() {
        let g = Guard::new();
        for n in 0..500 {
            let t = g.start(None, Some(if n % 2 == 0 { "a" } else { "b" }), true, &Limits::NONE, at(n), NOW);
            assert_eq!(t.map(|t| t.done(Outcome::Failed, &Limits::NONE, NOW)).ok(), Some(None));
        }
        // And nothing is counted: limits set later start from nothing, not from what went before them.
        assert_eq!(g.reading(None, &Limits::NONE, at(500)), Reading::default());
        let l = limits();
        assert_eq!(one(&g, &l, 10_000), Ok(()));
        let r = g.reading(P, &l, at(10_000));
        assert_eq!((r.open, r.used, r.failures, r.left), (true, 1, 0, Some(600)));
        // The stricter of two sets of limits, one by one.
        let both =
            Limits::careful().stricter(Limits { hosts: Some(4), per_window: Some(10), ..Limits::NONE });
        assert_eq!((both.per_window, both.hosts, both.per_minute), (Some(10), Some(1), Some(20)));
        assert_eq!(Limits::NONE.stricter(Limits::NONE), Limits::NONE);
    }
}
