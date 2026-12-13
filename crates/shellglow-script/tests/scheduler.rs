// SPDX-License-Identifier: GPL-3.0-only
//! When schedules run, and what keeps them from running.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use shellglow_script::error::Error;
use shellglow_script::execution::Status;
use shellglow_script::history::HistoryQuery;
use shellglow_script::permissions::Decision;
use shellglow_script::registry::Values;
use shellglow_script::scheduler::*;
use shellglow_script::zone::{LocalZone, Zone, to_unix};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

fn at(text: &str) -> i64 {
    OffsetDateTime::parse(text, &Rfc3339).unwrap().unix_timestamp()
}
fn show(t: i64) -> String {
    let o = time::UtcOffset::from_whole_seconds(Berlin.offset_at(t)).unwrap();
    OffsetDateTime::from_unix_timestamp(t).unwrap().to_offset(o).format(&Rfc3339).unwrap()
}

/// Central Europe in 2026: one hour ahead from 29 March 02:00 to 25 October 03:00.
struct Berlin;
impl Zone for Berlin {
    fn offset_at(&self, t: i64) -> i32 {
        if (at("2026-03-29T01:00:00Z")..at("2026-10-25T01:00:00Z")).contains(&t) { 7200 } else { 3600 }
    }
}

fn runs(when: &When, from: &str, n: usize) -> Vec<String> {
    let mut t = at(from);
    (0..n)
        .map(|_| {
            t = next(when, at(from), t, &Berlin).unwrap();
            show(t)
        })
        .collect()
}
fn cron(e: &str) -> When {
    When::Cron { expression: e.into() }
}

#[test]
fn plain_times() {
    let from = "2026-01-30T10:15:00+01:00";
    let day = |h, m| When::Day { hour: h, minute: m };
    assert_eq!(runs(&day(10, 15), from, 1), ["2026-01-31T10:15:00+01:00"], "never the same moment again");
    assert_eq!(runs(&day(10, 16), from, 2), ["2026-01-30T10:16:00+01:00", "2026-01-31T10:16:00+01:00"]);
    assert_eq!(
        runs(&When::Minutes { minutes: 20 }, from, 2),
        ["2026-01-30T10:35:00+01:00", "2026-01-30T10:55:00+01:00"]
    );
    assert_eq!(
        runs(&When::Hour { minute: 5 }, from, 2),
        ["2026-01-30T11:05:00+01:00", "2026-01-30T12:05:00+01:00"]
    );
    // 30 January 2026 is a Friday.
    let week = When::Week { days: vec![1, 7], hour: 8, minute: 0 };
    assert_eq!(runs(&week, from, 2), ["2026-02-01T08:00:00+01:00", "2026-02-02T08:00:00+01:00"]);
    let month = When::Month { day: 31, hour: 0, minute: 0 };
    assert_eq!(runs(&month, from, 2), ["2026-01-31T00:00:00+01:00", "2026-02-28T00:00:00+01:00"]);
    assert_eq!(next(&When::Once { at: 5 }, 0, 5, &Berlin), None);
}

#[test]
fn cron_expressions() {
    let from = "2026-01-30T10:15:00+01:00";
    assert_eq!(runs(&cron("*/15 9-17 * * 1-5"), from, 1), ["2026-01-30T10:30:00+01:00"]);
    assert_eq!(runs(&cron("0 6 * * 0"), from, 1), runs(&cron("0 6 * * 7"), from, 1));
    assert_eq!(runs(&cron("0 0 29 2 *"), from, 1), ["2028-02-29T00:00:00+01:00"]);
    assert_eq!(runs(&cron("0 0 1 * 1"), from, 2), ["2026-02-01T00:00:00+01:00", "2026-02-02T00:00:00+01:00"]);
    assert_eq!(next(&cron("0 0 31 2 *"), 0, at(from), &Berlin), None);
}

#[test]
fn clock_changes() {
    let spring = "2026-03-28T12:00:00+01:00";
    let half_two = When::Day { hour: 2, minute: 30 };
    assert_eq!(
        runs(&half_two, spring, 2),
        ["2026-03-29T03:00:00+02:00", "2026-03-30T02:30:00+02:00"],
        "skipped: as soon as the clock is past it"
    );
    assert_eq!(runs(&When::Day { hour: 8, minute: 0 }, spring, 1), ["2026-03-29T08:00:00+02:00"]);
    let autumn = "2026-10-24T12:00:00+02:00";
    assert_eq!(
        runs(&half_two, autumn, 2),
        ["2026-10-25T02:30:00+02:00", "2026-10-26T02:30:00+01:00"],
        "shown twice: once"
    );
    // Hourly follows real hours.
    for w in [When::Hour { minute: 0 }, cron("0 * * * *")] {
        assert_eq!(
            runs(&w, "2026-10-25T01:30:00+02:00", 3),
            ["2026-10-25T02:00:00+02:00", "2026-10-25T02:00:00+01:00", "2026-10-25T03:00:00+01:00"]
        );
        assert_eq!(
            runs(&w, "2026-03-29T01:30:00+01:00", 2),
            ["2026-03-29T03:00:00+02:00", "2026-03-29T04:00:00+02:00"]
        );
    }
}

#[test]
fn the_computers_zone_answers() {
    let t = at("2026-07-01T12:00:00Z");
    let local = t + i64::from(LocalZone.offset_at(t));
    assert_eq!(to_unix(&LocalZone, local), t);
}

struct Hand(AtomicI64);
impl Clock for Hand {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

struct Clocked {
    bed: Bed,
    clock: Arc<Hand>,
    s: Arc<Scheduler>,
    events: tokio::sync::broadcast::Receiver<ScheduleEvent>,
}

const START: &str = "2026-06-01T00:00:00+02:00";

fn clocked() -> Clocked {
    let bed = bed();
    let clock = Arc::new(Hand(AtomicI64::new(at(START))));
    let file = bed.folder.path("schedules.json");
    let s = Scheduler::with(bed.engine.clone(), Some(file), clock.clone(), Arc::new(Berlin)).unwrap();
    let events = s.subscribe();
    Clocked { bed, clock, s, events }
}

impl Clocked {
    fn script(&self, source: &str) -> String {
        self.bed.engine.library().create("job", "", source).unwrap().id
    }
    fn plan(&self, script: &str, when: When, missed: Missed) -> Schedule {
        let n = NewSchedule {
            name: "job".into(),
            script_id: script.into(),
            params: Values::new(),
            hosts: Vec::new(),
            local_read: Vec::new(),
            local_write: Vec::new(),
            when,
            missed,
            max_duration: None,
        };
        self.s.create(n).unwrap()
    }
    fn go(&self, to: &str) {
        self.clock.0.store(at(to), Ordering::SeqCst);
        self.s.tick();
    }
    async fn next(&mut self) -> Outcome {
        self.events.recv().await.unwrap().outcome
    }
    fn quiet(&mut self) -> bool {
        self.events.try_recv().is_err()
    }
}

const EIGHT: When = When::Day { hour: 8, minute: 0 };

#[tokio::test(flavor = "multi_thread")]
async fn a_due_schedule_runs_once() {
    let mut c = clocked();
    let script = c.script("return 1");
    let s = c.plan(&script, EIGHT, Missed::Skip);
    c.go("2026-06-01T07:59:59+02:00");
    assert!(c.quiet());
    c.go("2026-06-01T08:00:05+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(matches!(c.next().await, Outcome::Finished { status: Status::Completed, .. }));
    c.go("2026-06-01T08:00:25+02:00");
    // Clock set back: the same time comes again, and isn't run again; tomorrow is.
    c.go("2026-06-01T07:00:00+02:00");
    c.go("2026-06-01T08:00:05+02:00");
    assert!(c.quiet());
    c.go("2026-06-02T08:00:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(matches!(c.next().await, Outcome::Finished { .. }));
    let of = HistoryQuery { schedule_id: Some(s.id.clone()), ..HistoryQuery::default() };
    assert_eq!(c.bed.engine.history(&of).len(), 2);
    // Read back, it knows what it did.
    let again = Scheduler::with(
        c.bed.engine.clone(),
        Some(c.bed.folder.path("schedules.json")),
        c.clock.clone(),
        Arc::new(Berlin),
    )
    .unwrap();
    assert_eq!(again.list(), c.s.list());
    let mut heard = again.subscribe();
    again.tick();
    assert!(heard.try_recv().is_err());
    c.s.set_enabled(&s.id, false).unwrap();
    c.go("2026-06-03T08:00:01+02:00");
    assert!(c.quiet());
    assert_eq!(c.s.next_run(&s.id).unwrap(), None);
    c.s.delete(&s.id).unwrap();
    assert!(matches!(c.s.get(&s.id), Err(Error::NotFound(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clock_set_back_days_repeats_nothing() {
    let mut c = clocked();
    let script = c.script("return 1");
    c.plan(&script, EIGHT, Missed::Skip);
    for day in ["2026-06-01", "2026-06-02", "2026-06-03"] {
        c.go(&format!("{day}T08:00:01+02:00"));
        assert!(matches!(c.next().await, Outcome::Started { .. }));
        assert!(matches!(c.next().await, Outcome::Finished { .. }));
    }
    c.go("2026-06-01T07:00:00+02:00");
    for day in ["2026-06-01", "2026-06-02", "2026-06-03"] {
        c.go(&format!("{day}T08:00:01+02:00"));
    }
    assert!(c.quiet());
    c.go("2026-06-04T08:00:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    // A clock that was wrong by a year doesn't cost the year between.
    assert!(matches!(c.next().await, Outcome::Finished { .. }));
    c.go("2027-06-04T08:00:01+01:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(matches!(c.next().await, Outcome::Finished { .. }));
    c.go("2026-06-05T07:00:00+02:00");
    c.go("2026-06-05T08:00:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_saved_did_not_happen() {
    let c = clocked();
    let script = c.script("return 1");
    let s = c.plan(&script, EIGHT, Missed::Skip);
    // A folder in its place: nothing can replace that.
    let file = c.bed.folder.path("schedules.json");
    let text = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("x")).unwrap();
    assert!(c.s.delete(&s.id).is_err() && c.s.set_enabled(&s.id, false).is_err());
    assert_eq!(c.s.list(), std::slice::from_ref(&s));
    // And one that can't be read isn't an empty one.
    let open =
        || Scheduler::with(c.bed.engine.clone(), Some(file.clone()), c.clock.clone(), Arc::new(Berlin));
    assert!(open().is_err());
    // A time that was never valid is turned off.
    std::fs::remove_dir_all(&file).unwrap();
    let text = String::from_utf8(text).unwrap();
    let bad = text.replace("\"hour\": 8", "\"hour\": 24");
    assert_ne!(text, bad);
    std::fs::write(&file, bad).unwrap();
    let s = open().unwrap().list().remove(0);
    assert!(!s.enabled && matches!(s.last, Some(Outcome::Failed { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn missed_runs_are_skipped_or_run_once() {
    let mut c = clocked();
    let script = c.script("return 1");
    c.plan(&script, EIGHT, Missed::Skip);
    c.go("2026-06-04T12:00:00+02:00");
    assert!(matches!(c.next().await, Outcome::Missed { .. }));
    // Asleep for days and awake just in time: this one isn't missed.
    c.go("2026-06-09T08:02:00+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));

    let mut c = clocked();
    let script = c.script("return 1");
    c.plan(&script, EIGHT, Missed::RunOnce);
    c.go("2026-06-04T12:00:00+02:00");
    c.go("2026-06-04T12:00:20+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(matches!(c.next().await, Outcome::Finished { .. }));
    assert!(c.quiet());

    // Once means once.
    let once = c.plan(&script, When::Once { at: at("2026-06-05T00:00:00+02:00") }, Missed::Skip);
    c.s.delete(&c.s.list()[0].id).unwrap();
    c.go("2026-06-05T00:00:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(!c.s.get(&once.id).unwrap().enabled);
    assert!(matches!(c.s.set_when(&once.id, When::Once { at: 1 }, Missed::Skip), Err(Error::Invalid(_))));
    assert!(matches!(c.s.set_enabled(&once.id, true), Err(Error::Invalid(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_goes_on_is_not_run_again() {
    let mut c = clocked();
    let script = c.script("while true do shellglow.sleep(1) end");
    c.plan(&script, When::Minutes { minutes: 1 }, Missed::Skip);
    c.go("2026-06-01T00:01:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    c.go("2026-06-01T00:02:01+02:00");
    assert_eq!(c.next().await, Outcome::Overlap);
    c.bed.engine.cancel_all();
    assert!(matches!(c.next().await, Outcome::Failed { execution: Some(_), .. }));
    c.go("2026-06-01T00:03:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
}

fn reason(o: Outcome) -> String {
    match o {
        Outcome::Failed { reason, .. } => reason.code,
        o => panic!("{o:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_runs_without_its_approval() {
    let mut c = clocked();
    let script = c.script("-- @permission hosts.read\nreturn #shellglow.hosts.list()");
    let s = c.plan(&script, EIGHT, Missed::Skip);
    c.go("2026-06-01T08:00:01+02:00");
    assert_eq!(reason(c.next().await), "approval.required");

    // Approved for the schedule's own scope.
    let (id, _) = c.bed.engine.launch(c.s.request(&s.id).unwrap()).unwrap();
    c.bed.engine.decide(&id, Decision::AllowVersion, &[]).unwrap();
    c.go("2026-06-02T08:00:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(matches!(c.next().await, Outcome::Finished { status: Status::Completed, .. }));

    // The text changes: not until someone confirms it, and approves it.
    let hash = c.bed.engine.library().get(&script).unwrap().info.content_hash;
    c.bed.engine.library().save(&script, "-- @permission hosts.read\nreturn 2", &hash).unwrap();
    c.go("2026-06-03T08:00:01+02:00");
    assert_eq!(reason(c.next().await), "approval.required");
    c.s.confirm(&s.id).unwrap();
    c.go("2026-06-04T08:00:01+02:00");
    assert_eq!(reason(c.next().await), "approval.required");

    c.bed.policy.lock().unwrap().allow_scheduled = false;
    c.go("2026-06-05T08:00:01+02:00");
    assert_eq!(reason(c.next().await), "policy.denied");
    assert!(matches!(c.s.set_enabled(&s.id, true), Err(Error::Policy(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_vault_holds_or_fails_a_run() {
    let mut c = clocked();
    let script = c.script("return 1");
    c.plan(&script, EIGHT, Missed::RunOnce);
    c.bed.world.lock_vault(true);
    c.go("2026-06-01T08:00:01+02:00");
    c.go("2026-06-01T08:00:21+02:00");
    assert_eq!(c.next().await, Outcome::Locked);
    assert!(c.quiet());
    c.bed.world.lock_vault(false);
    c.go("2026-06-01T09:00:00+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));

    let mut c = clocked();
    let script = c.script("return 1");
    c.plan(&script, EIGHT, Missed::Skip);
    c.bed.world.lock_vault(true);
    c.go("2026-06-01T08:00:01+02:00");
    assert_eq!(reason(c.next().await), "vault.locked");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_loop_runs_by_itself_and_ends_with_the_scheduler() {
    let mut c = clocked();
    let task = c.s.run();
    let script = c.script("return 1");
    c.clock.0.store(at("2026-06-01T07:59:59+02:00"), Ordering::SeqCst);
    c.plan(&script, EIGHT, Missed::Skip);
    c.clock.0.store(at("2026-06-01T08:00:00+02:00"), Ordering::SeqCst);
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    assert!(matches!(c.next().await, Outcome::Finished { .. }));
    task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_schedules_are_refused() {
    let c = clocked();
    let script = c.script("return 1");
    let new = |when| NewSchedule {
        name: String::new(),
        script_id: script.clone(),
        params: Values::new(),
        hosts: Vec::new(),
        local_read: Vec::new(),
        local_write: Vec::new(),
        when,
        missed: Missed::Skip,
        max_duration: None,
    };
    for w in [
        When::Minutes { minutes: 0 },
        When::Day { hour: 24, minute: 0 },
        When::Week { days: vec![], hour: 1, minute: 0 },
        When::Month { day: 0, hour: 1, minute: 0 },
        When::Once { at: 1 },
        cron("* * * *"),
        cron("60 * * * *"),
        cron("*/0 * * * *"),
        cron("5-1 * * * *"),
        cron("0 0 31 2 *"),
    ] {
        assert!(matches!(c.s.create(new(w.clone())), Err(Error::Invalid(_))), "{w:?}");
    }
    let mut n = new(EIGHT);
    n.params.insert("nope".into(), 1.into());
    assert!(matches!(c.s.create(n), Err(Error::Invalid(_))));
    let mut n = new(EIGHT);
    n.script_id = "gone".into();
    assert!(matches!(c.s.create(n), Err(Error::NotFound(_))));
}

/// The app is gone in the middle of a run: what it wrote down before the run began is all the next one knows.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_in_the_middle_of_a_run_repeats_nothing() {
    let mut c = clocked();
    let script = c.script("while true do shellglow.sleep(1) end");
    c.plan(&script, EIGHT, Missed::RunOnce);
    c.go("2026-06-01T08:00:01+02:00");
    assert!(matches!(c.next().await, Outcome::Started { .. }));
    let left = std::fs::read(c.bed.folder.path("schedules.json")).unwrap();
    c.bed.engine.cancel_all();

    let file = c.bed.folder.path("after/schedules.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // A write that was cut off leaves its own file, never half of the real one.
    std::fs::write(file.with_file_name(".0123.tmp"), "[{").unwrap();
    std::fs::write(&file, &left).unwrap();
    let open = |file: &std::path::Path| {
        Scheduler::with(c.bed.engine.clone(), Some(file.into()), c.clock.clone(), Arc::new(Berlin)).unwrap()
    };
    let after = open(&file);
    let mut heard = after.subscribe();
    for now in ["2026-06-01T08:00:20+02:00", "2026-06-01T23:00:00+02:00"] {
        c.clock.0.store(at(now), Ordering::SeqCst);
        after.tick();
    }
    assert!(heard.try_recv().is_err(), "the same time isn't run again");
    c.clock.0.store(at("2026-06-02T08:00:01+02:00"), Ordering::SeqCst);
    after.tick();
    assert!(matches!(heard.recv().await.unwrap().outcome, Outcome::Started { .. }));
    c.bed.engine.cancel_all();

    // Half a file, should a disk still lose some of it, is set aside and runs nothing.
    // (In a place of its own: the scheduler above still writes down how its run ended.)
    let file = c.bed.folder.path("after/half.json");
    std::fs::write(&file, &left[..left.len() / 2]).unwrap();
    assert!(open(&file).list().is_empty());
    assert!(file.with_extension("json.damaged").exists());
}

#[tokio::test]
async fn joined_driver_stays_stopped_until_restart_and_dispatches_one_missed_run() {
    let mut c = clocked();
    let script = c.script("return 1");
    c.plan(&script, EIGHT, Missed::RunOnce);
    let task = c.s.run();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    c.clock.0.store(at("2026-06-03T09:00:00+02:00"), Ordering::SeqCst);
    assert!(c.quiet());
    let restarted = c.s.run();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        assert!(matches!(c.next().await, Outcome::Started { .. }));
        assert!(matches!(c.next().await, Outcome::Finished { .. }));
    })
    .await
    .unwrap();
    restarted.abort();
    assert!(restarted.await.unwrap_err().is_cancelled());
    c.s.tick();
    assert!(c.quiet());
}

#[tokio::test]
#[ignore = "issue #55: enable if dropping the handle becomes the supported stop sequence"]
async fn dropping_a_driver_handle_stops_it_while_the_scheduler_is_owned() {
    let c = clocked();
    let task = c.s.run();
    let observer = task.abort_handle();
    drop(task);
    // A current-thread runtime polls a newly spawned task after this task yields.
    tokio::task::yield_now().await;
    let stopped = observer.is_finished();
    observer.abort();
    assert!(stopped, "the driver was detached");
}
