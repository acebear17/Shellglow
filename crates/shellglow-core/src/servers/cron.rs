// SPDX-License-Identifier: GPL-3.0-only
//! Runs commands on a schedule, from a standard crontab.
//!
//! Times are in the clock's own time zone offset. `%` in a command has no special meaning, and
//! `NAME=value` lines are refused rather than silently ignored.

use super::Ctx;
use super::shell::{PlatformShell, plain, quiet_command, shell_argument};
use crate::fs::BoxFuture;
use crate::{Error, Result};
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use time::{Date, Month, OffsetDateTime, Time};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::task::JoinSet;

/// Tells the time and waits.
pub trait Clock: Send + Sync {
    fn now(&self) -> OffsetDateTime;
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
}

/// The computer's clock, in local time (UTC where the local offset can't be read).
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
    }
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutcome {
    /// `None` when it was ended by a signal.
    pub code: Option<i32>,
    /// The beginning of what it printed.
    pub output: String,
}

/// Runs one command line.
pub trait CommandRunner: Send + Sync {
    fn run(&self, command: &str, folder: &Path) -> BoxFuture<'static, Result<CommandOutcome>>;
}

/// Runs commands with the platform's shell; they end when the server stops.
#[derive(Clone, Debug, Default)]
pub struct PlatformRunner {
    pub shell: PlatformShell,
}

impl CommandRunner for PlatformRunner {
    fn run(&self, command: &str, folder: &Path) -> BoxFuture<'static, Result<CommandOutcome>> {
        let run = Some((self.shell.command_flag.as_str(), command));
        let mut process = match super::shell::outside(&self.shell.program, run, &[], folder) {
            Ok(Some((program, args))) => {
                let mut process = quiet_command(program);
                process.args(args).current_dir(super::shell::home());
                process
            }
            Ok(None) => {
                let mut process = quiet_command(&self.shell.program);
                shell_argument(&mut process, &self.shell.command_flag, command);
                process.current_dir(plain(folder));
                process
            }
            Err(e) => return Box::pin(async move { Err(e) }),
        };
        process.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        Box::pin(async move {
            let mut child = process.spawn()?;
            let mut tree = super::shell::Tree::of(&child);
            let (out, err) = (Kept::default(), Kept::default());
            let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
            let (o, e) = (out.clone(), err.clone());
            let reading = async move {
                tokio::join!(beginning(stdout, o), beginning(stderr, e));
            };
            tokio::pin!(reading);
            let mut all_read = false;
            let status = tokio::select! {
                status = child.wait() => status,
                // Both ends closed: only the program itself is left to wait for.
                () = &mut reading => {
                    all_read = true;
                    child.wait().await
                }
            };
            tree.ended();
            if !all_read {
                // Something it started in the background may keep its output open: wait a moment for
                // the last of what it printed, not for that.
                let _ = tokio::time::timeout(OUTPUT_GRACE, &mut reading).await;
            }
            Ok(CommandOutcome { code: status?.code(), output: out.text() + &err.text() })
        })
    }
}

/// How long the output of a command that has ended is read on.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// The first part of some output, as far as it has been read.
#[derive(Clone, Default)]
struct Kept(Arc<std::sync::Mutex<Vec<u8>>>);

impl Kept {
    const MOST: usize = 16 * 1024;

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
            .into_owned()
    }
}

/// Keep the first part of some output, and read the rest so the program doesn't get stuck.
async fn beginning(from: Option<impl AsyncRead + Unpin>, kept: Kept) {
    let Some(mut from) = from else { return };
    let mut buffer = vec![0u8; 4096];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        let mut all = kept.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let room = Kept::MOST.saturating_sub(all.len());
        all.extend(buffer.get(..n.min(room)).unwrap_or_default());
    }
}

/// What a command printed, on one line and short, for the server's log.
fn summary(output: &str) -> String {
    let all: String = output.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut clean = all.chars().filter(|c| !c.is_control() && !crate::session::is_deceptive(*c));
    let mut text: String = clean.by_ref().take(200).collect();
    if clean.next().is_some() {
        text.push('…');
    }
    text
}

/// `: what it printed`, or nothing when it printed nothing.
fn said(output: &str) -> String {
    match summary(output) {
        s if s.is_empty() => String::new(),
        s => format!(": {s}"),
    }
}

/// When a job runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule(When);

#[derive(Clone, Debug, PartialEq, Eq)]
enum When {
    AtStart,
    Fields {
        /// One bit per allowed value.
        minutes: u64,
        hours: u64,
        days: u64,
        months: u64,
        weekdays: u64,
        /// With both days given, either one is enough.
        either_day: bool,
    },
}

const MONTHS: [&str; 12] =
    ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
/// A 29 February can be up to eight years away.
const SEARCH_DAYS: u32 = 366 * 9;

impl Schedule {
    /// Five fields, or `@hourly`, `@daily`, `@midnight`, `@weekly`, `@monthly`, `@yearly`,
    /// `@annually`, `@reboot` (once, when the server starts).
    pub fn parse(text: &str) -> Result<Self> {
        let text = match text.trim() {
            "@reboot" => return Ok(Self(When::AtStart)),
            "@hourly" => "0 * * * *",
            "@daily" | "@midnight" => "0 0 * * *",
            "@weekly" => "0 0 * * 0",
            "@monthly" => "0 0 1 * *",
            "@yearly" | "@annually" => "0 0 1 1 *",
            other => other,
        };
        let fields: Vec<&str> = text.split_whitespace().collect();
        let &[minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err(Error::Invalid(format!("a schedule has five fields or an @word, not {text:?}")));
        };
        let sunday_is_0 = |bits: u64| if bits & (1 << 7) != 0 { (bits | 1) & 0x7F } else { bits };
        Ok(Self(When::Fields {
            minutes: field(minute, 0, 59, &[])?,
            hours: field(hour, 0, 23, &[])?,
            days: field(day, 1, 31, &[])?,
            months: field(month, 1, 12, &MONTHS)?,
            weekdays: sunday_is_0(field(weekday, 0, 7, &WEEKDAYS)?),
            either_day: !day.starts_with('*') && !weekday.starts_with('*'),
        }))
    }

    /// The first time after `time`; `None` if there is none (like 30 February).
    pub fn next_after(&self, time: OffsetDateTime) -> Option<OffsetDateTime> {
        let When::Fields { minutes, hours, days, months, weekdays, either_day } = self.0 else {
            return None;
        };
        let has = |bits: u64, value: u8| bits & (1u64 << u32::from(value).min(63)) != 0;
        let start = time.replace_second(0).ok()?.replace_nanosecond(0).ok()?;
        let start = start.checked_add(time::Duration::MINUTE)?;
        let mut date: Date = start.date();
        let mut earliest = (start.hour(), start.minute());
        for _ in 0..SEARCH_DAYS {
            let day = has(days, date.day());
            let weekday = has(weekdays, date.weekday().number_days_from_sunday());
            let day_fits = if either_day { day || weekday } else { day && weekday };
            if has(months, u8::from(date.month())) && day_fits {
                for hour in (earliest.0..24).filter(|h| has(hours, *h)) {
                    let first = if hour == earliest.0 { earliest.1 } else { 0 };
                    if let Some(minute) = (first..60).find(|m| has(minutes, *m)) {
                        let at = Time::from_hms(hour, minute, 0).ok()?;
                        return Some(date.with_time(at).assume_offset(time.offset()));
                    }
                }
            }
            date = date.next_day()?;
            earliest = (0, 0);
        }
        None
    }

    fn at_start(&self) -> bool {
        self.0 == When::AtStart
    }
}

/// One field as a bit set: `*`, `5`, `1-5`, `*/10`, `1-31/2`, names, and lists of these.
fn field(text: &str, low: u8, high: u8, names: &[&str]) -> Result<u64> {
    let bad = || Error::Invalid(format!("{text:?} is not valid in a schedule"));
    let value = |text: &str| -> Result<u8> {
        let named = names.iter().position(|name| name.eq_ignore_ascii_case(text));
        let number = match named {
            // Month names count from 1, weekdays from 0.
            Some(index) => u8::try_from(index).ok().map(|index| index + low),
            None if text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok(),
            None => None,
        };
        number.filter(|n| (low..=high).contains(n)).ok_or_else(bad)
    };
    let mut bits = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, Some(step.parse::<u8>().ok().filter(|s| *s > 0).ok_or_else(bad)?)),
            None => (part, None),
        };
        let (first, last) = match range.split_once('-') {
            _ if range == "*" => (low, high),
            Some((first, last)) => (value(first)?, value(last)?),
            // `5/10` means from 5 on.
            None if step.is_some() => (value(range)?, high),
            None => (value(range)?, value(range)?),
        };
        if first > last {
            return Err(bad());
        }
        for n in (first..=last).step_by(usize::from(step.unwrap_or(1))) {
            bits |= 1 << n;
        }
    }
    Ok(bits)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CronJob {
    pub schedule: Schedule,
    pub command: String,
}

/// Read a crontab; the error names the line.
pub fn parse_crontab(text: &str) -> Result<Vec<CronJob>> {
    let mut jobs = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields = if line.starts_with('@') { 1 } else { 5 };
        let mut rest = line;
        for _ in 0..fields {
            rest = rest.split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim_start());
        }
        let schedule = line.strip_suffix(rest).unwrap_or(line);
        let at = |e: Error| Error::Invalid(format!("crontab line {}: {e}", index + 1));
        if rest.is_empty() {
            return Err(at(Error::Invalid("expected a schedule and a command".into())));
        }
        jobs.push(CronJob { schedule: Schedule::parse(schedule).map_err(at)?, command: rest.to_string() });
    }
    Ok(jobs)
}

/// A wait is never longer than this, so a changed clock is noticed.
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// Jobs missed by more than this (the computer slept) are skipped.
const MISSED: time::Duration = time::Duration::minutes(10);

pub(super) async fn serve(jobs: Vec<CronJob>, runner: Arc<dyn CommandRunner>, ctx: Ctx) {
    let clock = ctx.config.clock.clone();
    let mut running: JoinSet<usize> = JoinSet::new();
    let mut busy: HashSet<usize> = HashSet::new();
    let mut last = clock.now();
    let start = |index: usize, job: &CronJob, busy: &mut HashSet<usize>, running: &mut JoinSet<usize>| {
        if !busy.insert(index) {
            ctx.warn(format!("skipped {:?}: it is still running", job.command));
            return;
        }
        let work = runner.run(&job.command, ctx.root.path());
        let (ctx, command) = (ctx.clone(), job.command.clone());
        running.spawn(async move {
            match work.await {
                Ok(CommandOutcome { code: Some(0), output }) => {
                    ctx.client("cron", format!("ran {command}{}", said(&output)));
                }
                Ok(CommandOutcome { code: Some(code), output }) => {
                    ctx.warn(format!("{command} failed with code {code}{}", said(&output)));
                }
                Ok(CommandOutcome { output, .. }) => {
                    ctx.warn(format!("{command} was ended{}", said(&output)))
                }
                Err(e) => ctx.emit(super::ServerEvent::Error(format!("could not run {command}: {e}"))),
            }
            index
        });
    };
    for (index, job) in jobs.iter().enumerate().filter(|(_, job)| job.schedule.at_start()) {
        start(index, job, &mut busy, &mut running);
    }
    loop {
        let now = clock.now();
        // The clock moved to summer or winter time: times are read in the new offset from here on.
        if last.offset() != now.offset() {
            last = last.to_offset(now.offset());
        }
        let due = jobs.iter().filter_map(|job| job.schedule.next_after(last)).min();
        let wait = match due {
            Some(due) if due <= now => {
                if now - due > MISSED {
                    ctx.warn("skipped jobs that came due while the computer was asleep");
                    last = now;
                } else {
                    for (index, job) in jobs.iter().enumerate() {
                        if job.schedule.next_after(last) == Some(due) {
                            start(index, job, &mut busy, &mut running);
                        }
                    }
                    last = due;
                }
                continue;
            }
            Some(due) => Duration::try_from(due - now).unwrap_or_default().min(LONGEST_WAIT),
            None => LONGEST_WAIT,
        };
        tokio::select! {
            () = clock.sleep(wait) => {}
            Some(ended) = running.join_next() => match ended {
                Ok(index) => {
                    busy.remove(&index);
                }
                // A job that panicked can't say which one it was; let all of them start again.
                Err(_) => busy.clear(),
            },
        }
        // The clock was set back: plan from there, or nothing would run until it catches up.
        let now = clock.now();
        if last - now > time::Duration::minutes(1) {
            last = now;
        }
    }
}

const _: () = assert!(Month::January as u8 == 1, "months count from 1, like the bits");
