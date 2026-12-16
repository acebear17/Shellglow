// SPDX-License-Identifier: GPL-3.0-only
//! How a job is carried out: wait for its time, plan it, settle conflicts, copy the bytes, check them, and try
//! again what another try may get past.

use super::persist::{SavedItem, SavedOutcome, SavedTarget};
use super::schedule::{Waits, quiet_until, waits};
use super::slots::Slot;
use super::{
    AuditAction, CHUNK, Conflict, ConflictPolicy, Control, Data, Inner, Item, Job, JobState, Outcome,
    ResumeChoice, ResumeProblem, ResumeQuestion, RetryPolicy, Start, Target, TransferEvent, across, lock,
    passing,
};
use crate::fs::{Capability, Entry, EntryKind, FileSystem, Sameness, VersionToken, join, parent};
use crate::monitor::human;
use crate::tools::Cancel;
use crate::transfer::local::{partial_path, unfinished_name};
use crate::transfer::policy::Operation;
use crate::transfer::verify::{Algorithm, Running, Verification, VerifyPolicy, check_copy, sha256_prefix};
use crate::words::{self, fill, say};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::Instant;

const MAX_ITEMS: usize = 1_000_000;
const MAX_DEPTH: usize = 128;
/// From this size up, a file is looked at again before its copy is put in place, to see that neither it nor what
/// it replaces changed meanwhile. Smaller ones are read in one piece.
const WATCH_FROM: u64 = CHUNK as u64;
/// From this size up, the room at the destination is looked at first, where it can be told.
const ROOM_FROM: u64 = 16 * 1024 * 1024;
/// How long a wait for a time of day goes between looks at the clock, which may be set meanwhile.
const LOOK: Duration = Duration::from_secs(30);
/// The longest wait there is; a longer one could not even be put on the clock.
const FOREVER: Duration = Duration::from_secs(30 * 365 * 24 * 60 * 60);
/// How long a place whose connection may be gone is waited for when a file is let go of.
const LETTING_GO: Duration = Duration::from_secs(10);

/// Runs a job from where it is to its end.
pub(super) async fn run(inner: Arc<Inner>, job: Arc<Job>) {
    // Only those of this run count: after a restart, and when a person asks for it, there are new ones.
    let mut tries = 0u32;
    loop {
        let result = match wait_for_start(&inner, &job).await {
            Ok(true) => carry_out(&inner, &job, &mut tries).await,
            Ok(false) => {
                job.data().note = Some(say("its start time passed while Shellglow was closed"));
                finish(&inner, &job, JobState::Skipped);
                return;
            }
            Err(e) => Err(e),
        };
        let state = settle(&job, result);
        if state == JobState::Failed
            && let Some((wait, window)) = next_try(&inner, &job, tries)
        {
            {
                let mut d = job.data();
                d.next_try = Some(Instant::now() + wait);
                d.speed = 0.0;
            }
            inner.keep_state(&job);
            inner.tell(&job, true);
            let go_on = pass(&job, wait).await;
            let in_time = {
                let mut d = job.data();
                d.next_try = None;
                // A pause meanwhile can have used up the time there was for another try.
                let in_time = window.zip(d.first_try).is_none_or(|(window, first)| first.elapsed() <= window);
                if go_on && in_time {
                    again(&mut d, |again| again);
                    d.started = false;
                }
                in_time
            };
            if !go_on {
                tidy(&inner, &job).await;
                finish(&inner, &job, JobState::Cancelled);
                return;
            }
            if !in_time {
                // With what went wrong as it is, and not for the pause.
                finish(&inner, &job, JobState::Failed);
                return;
            }
            job.next.store(0, Ordering::SeqCst);
            continue;
        }
        if state == JobState::Cancelled {
            tidy(&inner, &job).await;
        }
        finish(&inner, &job, state);
        return;
    }
}

/// Removes everything a cancelled job left half-written, as far as it is its own.
async fn tidy(inner: &Inner, job: &Job) {
    for index in unfinished(job) {
        if clean_up(inner, job, index).await.is_err_and(|e| passing(&e)) {
            // The connection is gone, so the rest can't be reached either.
            return;
        }
    }
}

/// Puts what may be tried again back to waiting: every item and problem `which` lets through.
pub(super) fn again(d: &mut Data, which: impl Fn(bool) -> bool) {
    if d.problems.iter().any(|(_, _, again)| which(*again)) {
        // Some folders could not be read: look again at what there is to copy.
        d.problems.retain(|(_, _, again)| !which(*again));
        d.planned = false;
    }
    d.beat = None;
    d.speed = 0.0;
    for item in &mut d.items {
        if matches!(item.outcome, Outcome::Failed(_)) && which(item.again) {
            item.outcome = Outcome::Waiting;
            item.again = false;
        }
    }
}

/// The state a job ends this try in, with what went wrong written down.
fn settle(job: &Job, result: Result<()>) -> JobState {
    let mut d = job.data();
    d.waiting = false;
    d.answer = None;
    d.question = None;
    d.resume_answer = None;
    d.resume_question = None;
    let failed = |o: &Outcome| matches!(o, Outcome::Failed(_));
    match result {
        Err(Error::Cancelled) => JobState::Cancelled,
        Err(e) => {
            let again = passing(&e);
            d.problems.push((job.request.from_path.clone(), words::plain(&e), again));
            JobState::Failed
        }
        Ok(()) if !d.problems.is_empty() || d.items.iter().any(|i| failed(&i.outcome)) => JobState::Failed,
        Ok(())
            if (!d.items.is_empty() || d.left_out)
                && d.items.iter().all(|i| i.outcome == Outcome::Skipped) =>
        {
            JobState::Skipped
        }
        Ok(()) => JobState::Completed,
    }
}

fn finish(inner: &Arc<Inner>, job: &Job, state: JobState) {
    job.data().over = Some(state);
    inner.keep_state(job);
    let action = match state {
        JobState::Cancelled => AuditAction::Cancelled,
        JobState::Failed => AuditAction::Failed,
        _ => AuditAction::Completed,
    };
    inner.audit(job, action, None);
    inner.over.send_modify(|n| *n = n.wrapping_add(1));
    inner.tell(job, true);
}

/// How long to wait before another try, when there is to be one, and the time all of them have together.
fn next_try(inner: &Inner, job: &Job, tries: u32) -> Option<(Duration, Option<Duration>)> {
    let policy: RetryPolicy = job.options.retry.unwrap_or_else(|| *lock(&inner.retry));
    if tries == 0 || tries >= policy.attempts.max(1) {
        return None;
    }
    let d = job.data();
    let may = d.problems.iter().any(|(_, _, again)| *again)
        || d.items.iter().any(|i| i.again && matches!(i.outcome, Outcome::Failed(_)));
    let wait = policy.delay(tries.saturating_add(1)).min(FOREVER);
    let in_time = match (policy.window, d.first_try) {
        (Some(window), Some(first)) => first.elapsed().saturating_add(wait) <= window,
        _ => true,
    };
    (may && in_time).then_some((wait, policy.window))
}

/// Waits `time`, held while the job is paused; false when it is cancelled meanwhile.
async fn pass(job: &Job, time: Duration) -> bool {
    let until = Instant::now() + time.min(FOREVER);
    let mut control = job.control.subscribe();
    loop {
        let now = *control.borrow_and_update();
        match now {
            Control::Cancel => return false,
            Control::Run if Instant::now() >= until => return true,
            _ => {}
        }
        tokio::select! {
            () = tokio::time::sleep_until(until), if now == Control::Run => {}
            changed = control.changed() => if changed.is_err() { return false },
        }
    }
}

/// Waits for the job's start time, or for the jobs it comes after; false when it missed its time and was to be
/// left out then.
async fn wait_for_start(inner: &Inner, job: &Job) -> Result<bool> {
    if job.options.start == Start::Now {
        return Ok(true);
    }
    let mut over = inner.over.subscribe();
    let mut control = job.control.subscribe();
    loop {
        if *control.borrow_and_update() == Control::Cancel {
            return Err(Error::Cancelled);
        }
        over.borrow_and_update();
        // Scheduling itself may be forbidden; the policy is looked at with everything else before the first file.
        let gone = |id: &super::JobId| {
            !lock(&inner.restored).contains_key(id) && lock(&inner.jobs).get(id).is_none_or(|j| j.is_over())
        };
        let others_over = job.after.iter().all(gone);
        let now = inner.now();
        // A start put back after a restart can have been missed. One set in this run can't, and neither can that of
        // a job that had begun: it goes on.
        let may_miss = job.restored && !job.data().begun;
        let missed = if may_miss { job.options.missed } else { super::Missed::RunLate };
        let wait = match waits(&job.options.start, missed, now, others_over) {
            Waits::Nothing => {
                job.data().starts_at = None;
                return Ok(true);
            }
            Waits::Missed => return Ok(false),
            Waits::Until(t) => {
                job.data().starts_at = Some(t);
                inner.tell(job, true);
                Duration::from_secs(u64::try_from(t.saturating_sub(now)).unwrap_or(0)).min(LOOK)
            }
            Waits::Jobs => Duration::from_secs(3600),
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = over.changed() => {}
            changed = control.changed() => changed.map_err(|_| Error::Cancelled)?,
        }
    }
}

async fn carry_out(inner: &Arc<Inner>, job: &Arc<Job>, tries: &mut u32) -> Result<()> {
    let slot = slot(inner, job).await?;
    *tries = tries.saturating_add(1);
    let (planned, first) = {
        let mut d = job.data();
        d.started = true;
        d.attempts = d.attempts.saturating_add(1);
        // The time for all tries runs from here, not from when the job was added to wait for its turn.
        d.first_try.get_or_insert_with(Instant::now);
        (d.planned, !std::mem::replace(&mut d.begun, true))
    };
    if *tries == 1 {
        inner.audit(job, AuditAction::Started, None);
    }
    if first {
        // Known after a restart too: what has begun can't miss its start any more.
        inner.keep_state(job);
    }
    inner.tell(job, true);
    if !planned {
        tokio::select! {
            result = plan(inner, job, slot) => result?,
            () = cancelled(job) => return Err(Error::Cancelled),
        }
        inner.keep_items(job);
        inner.keep_state(job);
    } else {
        drop(slot);
    }
    let mut workers = JoinSet::new();
    let limit = inner.concurrency().total.max(1);
    let many = limit.min(job.data().items.len());
    for _ in 0..many {
        workers.spawn(work(inner.clone(), job.clone()));
    }
    // Each worker ends by itself, so none is stopped while it tidies up.
    let mut result = Ok(());
    while let Some(done) = workers.join_next().await {
        let done = done.map_err(|e| Error::Protocol(e.to_string())).and_then(|r| r);
        result = result.and(done);
    }
    result
}

/// What is kept on disk of a file.
pub(super) fn saved(i: &Item) -> SavedItem {
    SavedItem {
        from: i.from.clone(),
        to: i.to.clone(),
        source: i.source.clone(),
        outcome: match &i.outcome {
            Outcome::Waiting => SavedOutcome::Waiting,
            Outcome::Copied => SavedOutcome::Copied,
            Outcome::Skipped => SavedOutcome::Skipped,
            Outcome::Failed(why) => SavedOutcome::Failed { why: why.clone(), again: i.again },
        },
        target: i.target.as_ref().map(|t| SavedTarget {
            path: t.path.clone(),
            existed: t.existed,
            seen: t.seen.clone(),
            left: t.left.clone(),
        }),
        verification: i.verification.clone(),
    }
}

/// Writes down how one file of a kept job stands.
fn keep_item(inner: &Inner, job: &Job, index: usize) {
    let _keeping = lock(&inner.keeping);
    if !job.kept.load(Ordering::SeqCst) {
        return;
    }
    if let (Some(store), Some(item)) = (inner.store.get(), job.data().items.get(index)) {
        store.put_item(job.id, index, saved(item));
    }
}

/// Held while something is being done that has to come to its end before the app may go: bytes on their way, or a
/// file being put in place. See [`super::TransferQueue::stop`].
struct Moving(Arc<Inner>);

impl Moving {
    /// `None` when the app is ending and nothing new may begin.
    fn new(inner: &Arc<Inner>) -> Option<Self> {
        inner.moving.send_modify(|n| *n = n.saturating_add(1));
        // Counted first and looked at then, so whoever stops everything sees one or the other.
        let moving = Self(inner.clone());
        (!inner.stopping.load(Ordering::SeqCst)).then_some(moving)
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        self.0.moving.send_modify(|n| *n = n.saturating_sub(1));
    }
}

/// Whether a file is being put in place: from then on it is seen through, whoever cancels or quits.
#[derive(Default)]
struct Finishing {
    on: AtomicBool,
    moving: Mutex<Option<Moving>>,
}

impl Finishing {
    /// Begins; when the app is ending, it never does.
    async fn begin(&self, inner: &Arc<Inner>) {
        let Some(moving) = Moving::new(inner) else { return std::future::pending().await };
        *lock(&self.moving) = Some(moving);
        self.on.store(true, Ordering::SeqCst);
    }

    /// It can't be done this way after all.
    fn undo(&self) {
        self.on.store(false, Ordering::SeqCst);
        lock(&self.moving).take();
    }
}

/// Copies files until none is left.
async fn work(inner: Arc<Inner>, job: Arc<Job>) -> Result<()> {
    loop {
        let index = job.next.fetch_add(1, Ordering::SeqCst);
        let waiting = match job.data().items.get(index) {
            None => return Ok(()),
            Some(item) => item.outcome == Outcome::Waiting,
        };
        if !waiting {
            continue;
        }
        let finishing = Finishing::default();
        let result = {
            let copying = copy(&inner, &job, index, &finishing);
            tokio::pin!(copying);
            tokio::select! {
                result = &mut copying => result,
                // Cancelled while the file is being put in place: that goes on to its end, so the old file is
                // never left aside and nothing is tidied away from under it.
                () = cancelled(&job) => match finishing.on.load(Ordering::SeqCst) {
                    true => copying.await,
                    false => Err(Error::Cancelled),
                },
            }
        };
        if matches!(result, Err(Error::Cancelled)) {
            let_go(&job, index).await;
            // What can't be removed now is said when somebody asks for it to be.
            let _ = clean_up(&inner, &job, index).await;
            return Err(Error::Cancelled);
        }
        if result.is_err() {
            let_go(&job, index).await;
        }
        {
            let mut d = job.data();
            let Some(item) = d.items.get_mut(index) else { return Ok(()) };
            let size = item.source.size;
            let counted = item.counted;
            item.claim = None;
            item.again = result.as_ref().is_err_and(passing);
            item.outcome = match result {
                Ok(true) => Outcome::Copied,
                Ok(false) => Outcome::Skipped,
                Err(e) => Outcome::Failed(words::plain(&e)),
            };
            match item.outcome {
                // The real size can differ from the listed one.
                Outcome::Copied => d.total_bytes = d.total_bytes.saturating_add(counted).saturating_sub(size),
                Outcome::Skipped => d.total_bytes = d.total_bytes.saturating_sub(size),
                _ => {
                    item.counted = 0;
                    d.bytes = d.bytes.saturating_sub(counted);
                }
            }
        }
        keep_item(&inner, &job, index);
        inner.tell(&job, false);
    }
}

/// Lets go of what a file that was given up in the middle left open, and remembers what its unfinished copy is
/// like now: the file is this job's alone until here, and anybody's afterwards.
async fn let_go(job: &Job, index: usize) {
    let (from, target) = {
        let d = job.data();
        let Some(item) = d.items.get(index) else { return };
        (item.from.clone(), item.target.clone())
    };
    let r = &job.request;
    let letting = async {
        r.from.done_reading(&from).await;
        let target = target?;
        let partial = partial_path(&target.path);
        r.to.done_reading(&partial).await;
        r.to.done_reading(&target.path).await;
        let place = if target.direct { &target.path } else { &partial };
        if target.begun || target.written { r.to.version(place).await.ok() } else { None }
    };
    let left = tokio::time::timeout(LETTING_GO, letting).await.ok().flatten();
    if let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
        target.left = left;
    }
}

/// The files a job that is over, or between two tries, left half-written.
pub(super) fn unfinished(job: &Job) -> Vec<usize> {
    let d = job.data();
    let half = |i: &Item| !matches!(i.outcome, Outcome::Copied | Outcome::Skipped) && i.target.is_some();
    d.items.iter().enumerate().filter(|(_, i)| half(i)).map(|(n, _)| n).collect()
}

/// Removes what an item left half-written, and forgets it. Only what this job can be shown to have written: it
/// held the file all along, or what is there is still what it let go of, or holds nothing but the beginning of
/// what it copies. Anything else stays, and so does the memory of it, and the error says why.
pub(super) async fn clean_up(inner: &Inner, job: &Job, index: usize) -> Result<()> {
    let (from, target, held) = {
        let mut d = job.data();
        let Some(item) = d.items.get_mut(index) else { return Ok(()) };
        let counted = std::mem::take(&mut item.counted);
        let found = (item.from.clone(), item.target.clone(), item.claim.take());
        d.bytes = d.bytes.saturating_sub(counted);
        found
    };
    let Some(target) = target else { return Ok(()) };
    if target.begun || target.written {
        let to = job.request.to.as_ref();
        let all_along = held.is_some();
        let held = match held {
            Some(held) => held,
            None => keep(inner, to, &target.path)?,
        };
        let source = (job.request.from.as_ref(), from.as_str());
        let partial = partial_path(&target.path);
        if let Some(found) = find(to, &partial).await? {
            if !all_along && !owns(source, to, &partial, &found, target.left.as_ref()).await? {
                return Err(not_ours(&partial));
            }
            gone(to.discard_unfinished(&target.path).await)?;
        }
        // The file itself only when this job made it, and it is still the one this job made.
        if !target.existed && (target.direct || target.placed.is_some()) {
            match &target.placed {
                Some(placed) => {
                    if to.version(&target.path).await.is_ok_and(|now| now.compare(placed) == Sameness::Same) {
                        gone(to.remove(&target.path, false).await)?;
                    }
                }
                None => {
                    if let Some(found) = find(to, &target.path).await? {
                        let left = target.left.as_ref();
                        if !all_along && !owns(source, to, &target.path, &found, left).await? {
                            return Err(not_ours(&target.path));
                        }
                        gone(to.remove(&target.path, false).await)?;
                    }
                }
            }
        }
        // Only now may another job write there.
        drop(held);
    }
    if let Some(item) = job.data().items.get_mut(index) {
        item.target = None;
    }
    Ok(())
}

/// Removed, or not there any more.
fn gone(removed: Result<()>) -> Result<()> {
    match removed {
        Err(Error::NotFound(_)) => Ok(()),
        other => other,
    }
}

fn not_ours(path: &str) -> Error {
    Error::Invalid(fill("{} may not be from this transfer, so it was left there", &[path]))
}

/// Whether an unfinished file nobody held meanwhile is still the one a job left: the version it let go of, or
/// nothing but the beginning of what it copies.
pub(super) async fn owns(
    source: (&dyn FileSystem, &str),
    to: &dyn FileSystem,
    path: &str,
    found: &Entry,
    left: Option<&VersionToken>,
) -> Result<bool> {
    if found.kind != EntryKind::File {
        return Ok(false);
    }
    if found.size == 0 {
        return Ok(true);
    }
    if let Some(left) = left
        && to.version(path).await?.compare(left) == Sameness::Same
    {
        return Ok(true);
    }
    let (from, from_path) = source;
    let mut check = Check { from, from_path, to, path, at: 0, sent: Running::default() };
    let same = check.up_to(found.size, || false).await;
    from.done_reading(from_path).await;
    to.done_reading(path).await;
    match same {
        Ok(_) => Ok(check.at == found.size),
        Err(e) if passing(&e) => Err(e),
        // The source is gone, or either can't be read: nothing shows whose it is.
        Err(_) => Ok(false),
    }
}

/// Compares the beginning of two files, piece by piece.
struct Check<'a> {
    from: &'a dyn FileSystem,
    from_path: &'a str,
    to: &'a dyn FileSystem,
    path: &'a str,
    /// Up to here they are the same.
    at: u64,
    /// What the source has up to there.
    sent: Running,
}

impl Check<'_> {
    /// Goes on up to `end`, as long as they are the same and `hold` doesn't stop it. Whether it got as far as it
    /// can: false only when `hold` stopped it.
    async fn up_to(&mut self, end: u64, hold: impl Fn() -> bool) -> Result<bool> {
        while self.at < end {
            if hold() {
                return Ok(false);
            }
            let len = usize::try_from(end - self.at).map_or(CHUNK, |left| left.min(CHUNK));
            let (ours, theirs) = tokio::join!(
                piece(self.from, self.from_path, self.at, len),
                piece(self.to, self.path, self.at, len)
            );
            let (ours, theirs) = (ours?, theirs?);
            if ours.len() != len || ours != theirs {
                return Ok(true);
            }
            self.sent.update(&ours);
            self.at = self.at.saturating_add(len as u64);
        }
        Ok(true)
    }
}

pub(super) async fn cancelled(job: &Job) {
    let mut control = job.control.subscribe();
    if control.wait_for(|c| *c == Control::Cancel).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// What policy has against this job now.
fn refused(inner: &Inner, job: &Job) -> Option<String> {
    let policy = inner.policy.borrow();
    let mut wanted = vec![Operation::Transfer(job.direction())];
    if !matches!(job.options.start, Start::Now) {
        wanted.push(Operation::Schedule);
    }
    if job.options.move_source && !job.request.from.is_this_computer() {
        wanted.push(Operation::Delete);
    }
    wanted.into_iter().find_map(|op| policy.check(op).err()).map(|r| r.to_string())
}

/// Waits until the job may run: not paused, not in a quiet time, allowed by policy, and with room for one more.
async fn slot(inner: &Arc<Inner>, job: &Job) -> Result<Slot> {
    let mut control = job.control.subscribe();
    let mut policy = inner.policy.subscribe();
    loop {
        if inner.stopping.load(Ordering::SeqCst) {
            // The app is ending: where it got to is kept, and nothing new begins.
            return std::future::pending().await;
        }
        let now = *control.borrow_and_update();
        match now {
            Control::Cancel => return Err(Error::Cancelled),
            Control::Pause => {
                control.changed().await.map_err(|_| Error::Cancelled)?;
                continue;
            }
            Control::Run => {}
        }
        policy.borrow_and_update();
        if let Some(why) = refused(inner, job) {
            if job.data().refused.replace(why).is_none() {
                inner.audit(job, AuditAction::Refused, None);
                inner.keep_state(job);
                inner.tell(job, true);
            }
            tokio::select! {
                _ = policy.changed() => {}
                changed = control.changed() => changed.map_err(|_| Error::Cancelled)?,
            }
            continue;
        }
        if job.data().refused.take().is_some() {
            inner.keep_state(job);
            inner.tell(job, true);
        }
        if let Some(end) = quiet_until(&job.options.quiet, inner.now()) {
            job.data().starts_at = Some(end);
            inner.tell(job, true);
            let left = u64::try_from(end.saturating_sub(inner.now())).unwrap_or(0);
            let wait = Duration::from_secs(left.max(1)).min(LOOK);
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                changed = control.changed() => changed.map_err(|_| Error::Cancelled)?,
            }
            continue;
        }
        job.data().starts_at = None;
        tokio::select! {
            // Waiting for it can have taken until the quiet time, or anything else that holds the job.
            slot = inner.slots.acquire(job.ticket()) => if !hold_now(inner, job) { return Ok(slot) },
            changed = control.changed() => changed.map_err(|_| Error::Cancelled)?,
            _ = policy.changed() => {}
        }
    }
}

/// Whether the bytes should stop going now: paused, forbidden meanwhile, a quiet time began, or the app is ending.
fn hold_now(inner: &Inner, job: &Job) -> bool {
    inner.stopping.load(Ordering::SeqCst)
        || *job.control.borrow() != Control::Run
        || refused(inner, job).is_some()
        || quiet_until(&job.options.quiet, inner.now()).is_some()
}

/// Both ends are the same place: the same file system, or this computer twice.
fn same_place(job: &Job) -> bool {
    let (from, to) = (&job.request.from, &job.request.to);
    Arc::ptr_eq(from, to) || (from.is_this_computer() && to.is_this_computer())
}

/// A file one job is writing. Another job may not write it at the same time; it is let go when dropped.
pub(crate) struct Claim {
    busy: Arc<Mutex<HashSet<(String, String)>>>,
    /// One for each name the place goes by.
    keys: Vec<(String, String)>,
    /// The same against other processes, where that can be done.
    across: Vec<across::Held>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // Before the file is free here, so the next writer in this process never finds it still locked.
        self.across.clear();
        let mut busy = lock(&self.busy);
        for key in &self.keys {
            busy.remove(key);
        }
    }
}

fn claim(inner: &Inner, fs: &dyn FileSystem, path: &str) -> Option<Claim> {
    let path = if fs.ignores_case() { path.to_lowercase() } else { path.to_string() };
    // Every name the place goes by holds the file, so one reached two ways, or by a key that was replaced
    // meanwhile, is still one place.
    let mut keys: Vec<(String, String)> = Vec::new();
    for name in std::iter::once(fs.identity()).chain(fs.other_identities()) {
        if !keys.iter().any(|(n, _)| *n == name) {
            keys.push((name, path.clone()));
        }
    }
    let taken = |keys: &[(String, String)]| {
        let mut busy = lock(&inner.busy);
        for key in keys {
            busy.remove(key);
        }
    };
    {
        let mut busy = lock(&inner.busy);
        if keys.iter().any(|k| busy.contains(k)) {
            return None;
        }
        busy.extend(keys.iter().cloned());
    }
    let mut across = Vec::new();
    if let Some(folder) = inner.claims.get() {
        for (name, path) in &keys {
            match across::hold(folder, name, path) {
                Ok(held) => across.extend(held),
                Err(across::Elsewhere) => {
                    // Let go in this order, so what was taken here is free before it is looked for again.
                    across.clear();
                    taken(&keys);
                    return None;
                }
            }
        }
    }
    Some(Claim { busy: inner.busy.clone(), keys, across })
}

pub(super) fn keep(inner: &Inner, fs: &dyn FileSystem, path: &str) -> Result<Claim> {
    claim(inner, fs, path).ok_or_else(busy)
}

fn busy() -> Error {
    Error::Invalid(say("another transfer is writing to this file"))
}

/// A name a server sent must be one plain name: anything else could write outside the chosen folder.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0'])
}

async fn find(fs: &dyn FileSystem, path: &str) -> Result<Option<Entry>> {
    match fs.stat(path).await {
        Ok(e) => Ok(Some(e)),
        Err(Error::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A folder to copy: where it is, where it goes, and the folder it is in (an index into the list).
struct Folder {
    from: String,
    to: String,
    /// What it is, to ask about.
    entry: Entry,
    above: Option<usize>,
    listed: bool,
}

/// Lists everything to copy, then makes the folders. Nothing is made before everything is listed, so a copy
/// can never find its own new folders and go on copying them.
async fn plan(inner: &Arc<Inner>, job: &Job, slot: Slot) -> Result<()> {
    let mut slot = Some(slot);
    let mut left_out = false;
    let r = &job.request;
    let (from_root, to_root) = (r.from_path.trim_end_matches('/'), r.to_path.trim_end_matches('/'));
    let to_name = to_root.rsplit('/').next().unwrap_or_default();
    if (!is_plain(to_name) || unfinished_name(to_name).is_some()) && !to_root.is_empty() {
        return Err(Error::Invalid(say("that name isn't allowed")));
    }
    let root = r.from.stat(&r.from_path).await?;
    let new = |from: String, to: String, source: Entry, fresh: bool| Item {
        from,
        to,
        source,
        outcome: Outcome::Waiting,
        fresh,
        target: None,
        counted: 0,
        again: false,
        verification: None,
        claim: None,
    };
    let mut items = Vec::new();
    let mut problems: Vec<(String, String, bool)> = Vec::new();
    if root.kind != EntryKind::Folder {
        items.push(new(r.from_path.clone(), r.to_path.clone(), root, false));
    } else {
        if same_place(job) && format!("{to_root}/").starts_with(&format!("{from_root}/")) {
            return Err(Error::Invalid(say("a folder cannot be copied into itself")));
        }
        let mut folders = vec![Folder {
            from: r.from_path.clone(),
            to: to_root.into(),
            entry: root,
            above: None,
            listed: false,
        }];
        // Files found: the folder they are in, where they are and go, and what they are.
        let mut found: Vec<(usize, String, Entry)> = Vec::new();
        let mut todo = vec![(0, 0)];
        let mut size = 0u64;
        while let Some((at, depth)) = todo.pop() {
            let Some(folder) = folders.get(at) else { continue };
            let from = folder.from.clone();
            let mut list = match r.from.list(&from).await {
                Ok(list) => list,
                Err(e) if depth == 0 => return Err(e),
                Err(e) => {
                    problems.push((from, words::plain(&e), passing(&e)));
                    continue;
                }
            };
            if let Some(folder) = folders.get_mut(at) {
                folder.listed = true;
            }
            list.sort_by(|a, b| a.name.cmp(&b.name));
            for mut e in list {
                if !is_plain(&e.name) {
                    problems.push((
                        from.clone(),
                        fill("{} is not an allowed name", &[&format!("{:?}", e.name)]),
                        false,
                    ));
                    continue;
                }
                if unfinished_name(&e.name).is_some() {
                    // Shaped like a file still being written here: copying it would be taken for one.
                    let at = join(&from, &e.name);
                    problems.push((at, say("left out: it has the name of an unfinished transfer"), false));
                    continue;
                }
                let from = join(&from, &e.name);
                if e.kind == EntryKind::Link {
                    if !job.options.copy_links {
                        problems.push((from, say("left out: it is a link"), false));
                        continue;
                    }
                    // Links to files are copied as files. Links to folders could go in circles.
                    match r.from.stat(&from).await {
                        Ok(real) if real.kind == EntryKind::Folder => continue,
                        Ok(real) => e = Entry { name: e.name, ..real },
                        Err(error) => {
                            problems.push((from, words::plain(&error), passing(&error)));
                            continue;
                        }
                    }
                }
                if e.kind != EntryKind::Folder {
                    size = size.saturating_add(e.size);
                    found.push((at, from, e));
                } else if depth >= MAX_DEPTH {
                    problems.push((from, say("the folders go too deep"), false));
                } else {
                    // Where it goes is settled once the folder it is in is.
                    folders.push(Folder {
                        from,
                        to: String::new(),
                        entry: e,
                        above: Some(at),
                        listed: false,
                    });
                    todo.push((folders.len() - 1, depth + 1));
                }
                if found.len().saturating_add(folders.len()) > MAX_ITEMS {
                    return Err(Error::Invalid(say("there are too many files for one transfer")));
                }
            }
            job.data().total_bytes = size;
            inner.tell(job, false);
        }
        // A folder comes after the one it is in, so that one is settled first. `None` is a folder that
        // could not be read or made: what is inside it is left out.
        let mut settled: Vec<Option<(String, bool)>> = Vec::with_capacity(folders.len());
        for (n, folder) in folders.iter_mut().enumerate() {
            let above = folder.above.map(|a| settled.get(a).cloned().flatten());
            if let Some(Some((above, _))) = &above {
                folder.to = join(above, &folder.entry.name);
            }
            let made = match above {
                _ if !folder.listed => Ok(None),
                Some(None) => Ok(None),
                // Inside a folder this job made, nothing can be in the way.
                Some(Some((_, true))) => {
                    r.to.make_destination(&folder.to).await.map(|()| Some((folder.to.clone(), true)))
                }
                _ => match into_folder(inner, job, &mut slot, folder, &mut problems).await {
                    Ok(None) => {
                        left_out = true;
                        Ok(None)
                    }
                    other => other,
                },
            };
            settled.push(match made {
                Ok(place) => place,
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) if n == 0 => return Err(e),
                Err(e) => {
                    problems.push((folder.from.clone(), words::plain(&e), passing(&e)));
                    None
                }
            });
        }
        for (at, from, e) in found {
            if let Some(Some((folder, made))) = settled.get(at) {
                items.push(new(from, join(folder, &e.name), e, *made));
            }
        }
    }
    if r.to.ignores_case() {
        // Two files that become one there would end up mixed.
        let mut seen = std::collections::HashSet::new();
        for item in &mut items {
            if !seen.insert(item.to.to_lowercase()) {
                item.outcome = Outcome::Failed(say("another file's name differs only in capital letters"));
            }
        }
    }
    let mut d = job.data();
    // On a second look, files that are done stay done.
    let mut before: HashMap<String, Item> = d.items.drain(..).map(|i| (i.from.clone(), i)).collect();
    for item in &mut items {
        if let Some(old) = before.remove(&item.from).filter(|_| item.outcome == Outcome::Waiting) {
            item.outcome = old.outcome;
            item.target = old.target;
            item.counted = old.counted;
            item.verification = old.verification;
        }
    }
    d.total_bytes = items
        .iter()
        .filter(|i| i.outcome != Outcome::Skipped)
        .map(|i| i.source.size)
        .fold(0u64, u64::saturating_add);
    d.items = items;
    d.problems = problems;
    d.left_out = left_out;
    d.planned = true;
    Ok(())
}

/// Where a folder's contents go, and whether this job made that folder; `None` leaves the folder out. A file that
/// has its name is settled like any other that is in the way.
async fn into_folder(
    inner: &Arc<Inner>,
    job: &Job,
    working: &mut Option<Slot>,
    folder: &Folder,
    problems: &mut Vec<(String, String, bool)>,
) -> Result<Option<(String, bool)>> {
    let r = &job.request;
    let to = folder.to.as_str();
    let existing = match find(r.to.as_ref(), to).await? {
        Some(e) if e.kind == EntryKind::File => e,
        Some(_) => return Ok(Some((to.into(), false))),
        None => {
            r.to.make_destination(to).await?;
            return Ok(Some((to.into(), true)));
        }
    };
    // On a second look, it stays with the folder that was made beside the file the first time.
    if let Some(before) = went_to(job, &folder.from).filter(|before| before != to)
        && find(r.to.as_ref(), &before).await?.is_some_and(|e| e.kind == EntryKind::Folder)
    {
        return Ok(Some((before, false)));
    }
    let standing = job.data().standing.unwrap_or(r.policy);
    let policy = match standing {
        ConflictPolicy::Ask => {
            // Nobody else waits while a person thinks.
            working.take();
            let policy = ask(inner, job, &folder.from, to, &folder.entry, &existing).await?;
            *working = Some(slot(inner, job).await?);
            policy
        }
        policy => policy,
    };
    match policy {
        ConflictPolicy::Ask | ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Rename => {
            let (to, _claim) = free_name(inner, r.to.as_ref(), to).await?;
            r.to.make_destination(&to).await?;
            Ok(Some((to, true)))
        }
        ConflictPolicy::Overwrite if job.options.expected_destination.is_none() => {
            match find(r.to.as_ref(), to).await? {
                None => r.to.make_destination(to).await?,
                Some(now) if now.kind == EntryKind::Folder => return Ok(Some((to.into(), false))),
                Some(now) if now.size == existing.size && now.modified == existing.modified => {
                    if let Some(left) = swap_for_folder(inner, job, to).await? {
                        let why =
                            fill("the replaced file could not be removed and is now called {}", &[&left]);
                        problems.push((folder.from.clone(), why, false));
                    }
                }
                Some(_) => {
                    return Err(Error::Invalid(say(
                        "the file there changed while it was being replaced, so it was left as it is",
                    )));
                }
            }
            Ok(Some((to.into(), true)))
        }
        _ => Err(Error::Invalid(say(
            "there's a file with this folder's name there. Rename or move it, then try again.",
        ))),
    }
}

/// Where the files of a folder went when this job looked at it before.
fn went_to(job: &Job, from: &str) -> Option<String> {
    let below = format!("{}/", from.trim_end_matches('/'));
    job.data().items.iter().find_map(|i| {
        let rest = i.from.strip_prefix(&below)?;
        i.to.strip_suffix(rest)?.strip_suffix('/').map(str::to_string)
    })
}

/// Makes a folder where a file is. The file only steps aside until the folder is there, and comes back if it can't
/// be made. The name it is left with, when it could not be removed afterwards.
async fn swap_for_folder(inner: &Arc<Inner>, job: &Job, path: &str) -> Result<Option<String>> {
    let to = job.request.to.clone();
    for change in [Operation::Modify, Operation::Delete] {
        inner.policy.borrow().check_change(to.as_ref(), change)?;
    }
    let held = keep(inner, to.as_ref(), path)?;
    // Never over something a crash left there: that may be the only copy of somebody's file.
    let (aside, aside_held) = free_name(inner, to.as_ref(), &format!("{}-old", partial_path(path))).await?;
    let Some(moving) = Moving::new(inner) else { return std::future::pending().await };
    let path = path.to_string();
    // On its own, so that cancelling the job never stops it half-way, with the file nowhere to be seen.
    let swapping = tokio::spawn(async move {
        let _held = (held, aside_held, moving);
        to.rename_new(&path, &aside).await?;
        if let Err(e) = to.make_destination(&path).await {
            return match to.rename_new(&aside, &path).await {
                Ok(()) => Err(e),
                Err(_) => Err(Error::Invalid(fill(
                    "the folder could not be made, and the file that was there is now called {}",
                    &[&aside],
                ))),
            };
        }
        Ok(match to.remove(&aside, false).await {
            Ok(()) | Err(Error::NotFound(_)) => None,
            Err(_) => Some(aside),
        })
    });
    swapping.await.map_err(|e| Error::Store(e.to_string()))?
}

/// Where and from which byte a file is written.
struct Begin {
    to: String,
    offset: u64,
    existed: bool,
    claim: Claim,
    /// What was there when this was settled.
    before: Option<VersionToken>,
    /// The whole file is there already, from a try that ended before it could say so.
    whole: bool,
    /// The source up to `offset`, which what is there was compared with.
    sent: Option<Running>,
}

impl Begin {
    /// A file written from its start.
    fn afresh(to: String, claim: Claim, before: Option<VersionToken>) -> Self {
        Self { to, offset: 0, existed: before.is_some(), claim, before, whole: false, sent: None }
    }
}

/// Counts one more file being checked or put in place while it lives.
struct Phase<'a> {
    job: &'a Job,
    verifying: bool,
}

impl<'a> Phase<'a> {
    fn new(job: &'a Job, verifying: bool) -> Self {
        let mut d = job.data();
        if verifying {
            d.verifying += 1
        } else {
            d.finalising += 1
        }
        drop(d);
        Self { job, verifying }
    }
}

impl Drop for Phase<'_> {
    fn drop(&mut self) {
        let mut d = self.job.data();
        let n = if self.verifying { &mut d.verifying } else { &mut d.finalising };
        *n = n.saturating_sub(1);
    }
}

/// Copies one file; false when it was skipped.
async fn copy(inner: &Arc<Inner>, job: &Arc<Job>, index: usize, finishing: &Finishing) -> Result<bool> {
    let Some(Begin { to, offset, existed, claim, before, whole, sent: compared }) =
        decide(inner, job, index).await?
    else {
        return Ok(false);
    };
    let r = &job.request;
    let (from, source) = {
        let mut d = job.data();
        let Some(item) = d.items.get_mut(index) else { return Ok(false) };
        item.target = Some(Target {
            path: to.clone(),
            existed,
            begun: false,
            written: offset > 0,
            direct: false,
            seen: before.clone(),
            // One the whole of was found there already is as it was when it was compared.
            placed: before.clone().filter(|_| whole),
            left: None,
        });
        item.claim = Some(claim);
        item.counted = offset;
        item.verification = None;
        let found = (item.from.clone(), item.source.clone());
        d.bytes = d.bytes.saturating_add(offset);
        found
    };
    keep_item(inner, job, index);
    let verify = job.options.verify.at_least(inner.policy.borrow().minimum_verification);
    // A move checks the copy before its source goes, however little was asked for.
    let hashing = verify != VerifyPolicy::Never;
    let watched = source.size >= WATCH_FROM || job.options.move_source;
    let began = if watched { r.from.version(&from).await.ok() } else { None };
    if (offset > 0 || whole)
        && let Some(began) = &began
        && began.compare(&VersionToken::from_entry(&source)) == Sameness::Changed
    {
        // What was compared a moment ago is not what would be copied, or removed, now.
        return Err(Error::Invalid(say("the source changed while it was being copied; try again")));
    }
    let placed = |sent, bytes, checked| Placed {
        index,
        from: &from,
        to: &to,
        began: began.as_ref(),
        replaced: existed,
        verify,
        sent,
        bytes,
        checked,
    };
    if whole {
        // All of it was just compared with the source, which says more than any check after would.
        let digest = compared.map(Running::finish);
        let checked = Verification::Verified { algorithm: Algorithm::Sha256, digest, independent: true };
        finishing.begin(inner).await;
        return settle_copy(inner, job, placed(None, offset, Some(checked))).await;
    }
    if source.size >= ROOM_FROM && r.to.capabilities().has(Capability::AvailableSpace) {
        // Better said now than after hours of copying. Where it can't be told, the copy just goes on.
        let left = source.size.saturating_sub(offset);
        if let Ok(space) = r.to.space(&parent(&to)).await
            && space.available < left
        {
            let (needed, free) = (human(left as f64), human(space.available as f64));
            let why = fill("there is not enough room: {} needed, {} free", &[&needed, &free]);
            return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::StorageFull, why)));
        }
    }
    // Without a file beside it, continuing a file adds to the file itself.
    let in_place = offset > 0 && find(r.to.as_ref(), &partial_path(&to)).await?.is_none();
    if in_place && let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
        target.seen = None;
    }
    if offset == 0
        && !existed
        // Copying here gains little from it, and could be neither paused nor watched.
        && !r.to.is_this_computer()
        && job.options.server_side_copy
        && r.from.identity() == r.to.identity()
        && r.to.capabilities().has(Capability::ServerSideCopy)
    {
        // The server does it itself; only a new file, so nothing there can be lost by it.
        let _slot = slot(inner, job).await?;
        job.data().current = from.clone();
        finishing.begin(inner).await;
        match r.to.copy_within(&from, &to).await {
            Ok(()) => {
                {
                    let mut d = job.data();
                    if let Some(item) = d.items.get_mut(index) {
                        item.counted = source.size;
                        if let Some(target) = &mut item.target {
                            target.written = true;
                        }
                    }
                    d.bytes = d.bytes.saturating_add(source.size);
                }
                if r.preserve_dates
                    && let Some(modified) = source.modified
                {
                    let _ = r.to.set_modified(&to, modified).await;
                }
                let sent = match hashing {
                    true => Some(
                        unless_cancelled(job, |c| {
                            let from = &from;
                            async move { sha256_prefix(r.from.as_ref(), from, None, &c).await }
                        })
                        .await?,
                    ),
                    false => None,
                };
                return settle_copy(inner, job, placed(sent, source.size, None)).await;
            }
            Err(Error::Unsupported(_)) => finishing.undo(),
            Err(e) => return Err(e),
        }
    }
    // What was sent before counts too: it was hashed as it was compared with what is there.
    let mut sent = hashing.then(|| compared.unwrap_or_default());
    let mut at = offset;
    let mut restarted = false;
    loop {
        let slot = slot(inner, job).await?;
        let Some(moving) = Moving::new(inner) else { continue };
        {
            let mut d = job.data();
            d.current.clone_from(&from);
            if let Some(target) = d.items.get_mut(index).and_then(|i| i.target.as_mut()) {
                target.begun = true;
            }
        }
        let pumped = pump(inner, job, index, &from, &to, at, &mut sent).await;
        drop(moving);
        match pumped {
            Ok((end, true)) => {
                at = end;
                break;
            }
            // Paused: make room for others and wait.
            Ok((end, false)) => at = end,
            Err(Error::Unsupported(_)) if at > 0 && !restarted => {
                // This place cannot continue files, so start over, unless that throws away a lot.
                if at >= job.options.ask_before_restart {
                    let problem = ResumeProblem::NotSupported;
                    match ask_resume(inner, job, &from, &to, at, source.size, problem).await? {
                        ResumeChoice::Restart => {}
                        ResumeChoice::Skip => {
                            drop(slot);
                            clean_up(inner, job, index).await?;
                            return Ok(false);
                        }
                        // A file of another name has to be settled on its own, from its start.
                        ResumeChoice::Rename => {
                            return Err(Error::Invalid(say(
                                "this place can't continue the file; add it again",
                            )));
                        }
                        ResumeChoice::Cancel => {
                            job.control.send_replace(Control::Cancel);
                            return Err(Error::Cancelled);
                        }
                    }
                }
                restarted = true;
                at = 0;
                if hashing {
                    sent = Some(Running::default());
                }
                let mut d = job.data();
                let counted = d.items.get_mut(index).map_or(0, |i| std::mem::take(&mut i.counted));
                d.bytes = d.bytes.saturating_sub(counted);
            }
            Err(e) => return Err(e),
        }
        drop(slot);
    }
    if let Some(began) = &began {
        // A place that can't say is no proof of a change.
        if let Ok(now) = r.from.version(&from).await
            && now.compare(began) == Sameness::Changed
        {
            return Err(Error::Invalid(say("the source changed while it was being copied; try again")));
        }
    }
    let direct = {
        let d = job.data();
        d.items.get(index).and_then(|i| i.target.as_ref()).is_some_and(|t| t.direct)
    };
    let mut checked = None;
    // The copy that passed, as it waits: what is in place afterwards has to be that one.
    let mut passed = None;
    let mut dated = false;
    if hashing
        && !direct
        && let Some(staged) = r.to.staged(&to).await?
    {
        // Read back while it still waits beside: what is there now stays if the copy turns out wrong.
        let found = check(inner, job, &staged, sent.clone(), at, verify).await?;
        note_check(job, index, &found);
        if !found.satisfies(verify) {
            let _ = r.to.remove(&staged, false).await;
            if let Some(item) = job.data().items.get_mut(index) {
                item.target = None;
            }
            let why = result_words(&found);
            return Err(Error::Invalid(fill(
                "the copy did not pass its check and was not put in place: {}",
                &[&why],
            )));
        }
        checked = Some(found);
        // Dated here, so putting it in place is the last thing that happens to it. On this computer it is marked
        // after that, and dated again.
        if r.preserve_dates
            && let Some(modified) = source.modified
        {
            dated = r.to.set_modified(&staged, modified).await.is_ok() && !r.to.is_this_computer();
        }
        passed = r.to.version(&staged).await.ok();
    }
    if !direct && (existed || watched || r.to.is_this_computer()) {
        let now = match r.to.version(&to).await {
            Ok(v) => Some(v),
            Err(Error::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        let changed = match (&before, &now) {
            (Some(a), Some(b)) => a.compare(b) == Sameness::Changed,
            (None, Some(_)) => true,
            _ => false,
        };
        if changed {
            // What was written is ours and goes; what someone else put there stays.
            let _ = r.to.discard_unfinished(&to).await;
            if let Some(item) = job.data().items.get_mut(index) {
                item.target = None;
            }
            return Err(Error::Invalid(say(
                "the file there changed while it was being replaced, so it was left as it is",
            )));
        }
    }
    finishing.begin(inner).await;
    {
        let _phase = Phase::new(job, false);
        inner.tell(job, false);
        if existed {
            r.to.finish(&to).await?;
        } else {
            // A private file ends as private as where it came from.
            r.to.finish_new(&to, source.mode.map(|m| m & 0o777)).await?;
        }
        let landed = match &passed {
            Some(_) => r.to.version(&to).await.ok(),
            None => None,
        };
        if r.to.is_this_computer()
            && !r.from.is_this_computer()
            && let Ok(Some(path)) = crate::transfer::local::native(&to)
        {
            // Before the date is set, which writing the mark could change.
            crate::transfer::local::mark_from_elsewhere(path).await;
        }
        if r.preserve_dates
            && !dated
            && let Some(modified) = source.modified
        {
            // Not every place can set dates, and the file itself is fine without.
            let _ = r.to.set_modified(&to, modified).await;
        }
        if let Some(passed) = passed {
            // Another file put there since is never taken for the copy: the source of a move stays then, and
            // tidying up leaves that file alone.
            let is_ours = landed.as_ref().is_some_and(|l| l.compare(&passed) != Sameness::Changed);
            let now = match (is_ours, r.to.is_this_computer()) {
                (true, true) => {
                    r.to.version(&to)
                        .await
                        .ok()
                        .filter(|now| now.size == passed.size && now.file_id == passed.file_id)
                }
                (true, false) => landed,
                (false, _) => None,
            };
            if let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
                target.placed = Some(now.unwrap_or(passed));
            }
        }
    }
    settle_copy(inner, job, placed(sent, at, checked)).await
}

/// Runs something that ends by itself, and lets go of what it opened, when its button is pressed; it is, when the
/// job is cancelled.
async fn unless_cancelled<T, F: Future<Output = Result<T>>>(
    job: &Job,
    work: impl FnOnce(Cancel) -> F,
) -> Result<T> {
    let cancel = Cancel::new();
    let work = work(cancel.clone());
    tokio::pin!(work);
    tokio::select! {
        done = &mut work => done,
        () = cancelled(job) => {
            cancel.cancel();
            let _ = work.await;
            Err(Error::Cancelled)
        }
    }
}

/// Reads a copy back from `at` and compares it with what was sent.
async fn check(
    inner: &Inner,
    job: &Job,
    at: &str,
    sent: Option<Running>,
    bytes: u64,
    verify: VerifyPolicy,
) -> Result<Verification> {
    let _phase = (verify != VerifyPolicy::Never).then(|| Phase::new(job, true));
    inner.tell(job, false);
    let to = job.request.to.as_ref();
    let sent = sent.map(Running::finish);
    unless_cancelled(job, |cancel| async move { check_copy(to, at, sent, bytes, verify, &cancel).await })
        .await
}

fn note_check(job: &Job, index: usize, found: &Verification) {
    if let Some(item) = job.data().items.get_mut(index) {
        item.verification = Some(found.clone());
    }
}

/// A copy that is in place.
struct Placed<'a> {
    index: usize,
    from: &'a str,
    to: &'a str,
    /// The source when the copy began.
    began: Option<&'a VersionToken>,
    /// Something was there before, and is gone now.
    replaced: bool,
    verify: VerifyPolicy,
    sent: Option<Running>,
    bytes: u64,
    /// What it showed, when it was checked before it was put in place.
    checked: Option<Verification>,
}

/// Checks a copy that is in place, unless it was checked before, and for a move removes its source, but only once
/// the copy has passed and is still the one that did.
async fn settle_copy(inner: &Arc<Inner>, job: &Job, copy: Placed<'_>) -> Result<bool> {
    let r = &job.request;
    let Placed { index, from, to, began, replaced, verify, sent, bytes, checked } = copy;
    let target = |change: &dyn Fn(&mut Target)| {
        if let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
            change(target);
        }
    };
    let mut placed = None;
    if verify != VerifyPolicy::Never || job.options.move_source {
        // Remembered, so that tidying up later never takes a file someone else put here meanwhile. Only a check
        // that may fail can leave anything to tidy up.
        let known = job.data().items.get(index).and_then(|i| i.target.as_ref()?.placed.clone());
        placed = match known {
            Some(known) => Some(known),
            None => r.to.version(to).await.ok(),
        };
        target(&|t| t.placed.clone_from(&placed));
    }
    let checked = match checked {
        Some(checked) if verify == VerifyPolicy::Never => {
            // Compared for another reason; nobody asked for a check.
            drop(checked);
            Verification::Skipped
        }
        Some(checked) => checked,
        None => check(inner, job, to, sent, bytes, verify).await?,
    };
    note_check(job, index, &checked);
    if !checked.satisfies(verify) {
        let why = result_words(&checked);
        return Err(Error::Invalid(match replaced {
            // This place has nowhere to check a copy before it counts, and that is said as it is.
            true => fill(
                "it was copied, but did not pass its check: {}. The file that was there before is already replaced.",
                &[&why],
            ),
            false => fill("it was copied, but did not pass its check: {}", &[&why]),
        }));
    }
    if job.options.move_source {
        // Looked at once more: only the very copy that was checked is worth its source.
        let now = r.to.version(to).await?;
        if now.size != bytes {
            return Err(Error::Invalid(say(
                "the copy has a different size than the original; the original was kept",
            )));
        }
        if !placed.is_some_and(|placed| now.compare(&placed) == Sameness::Same) {
            return Err(Error::Invalid(say(
                "the copy may have changed since it was made; the original was kept",
            )));
        }
        if let Some(began) = began
            && r.from.version(from).await?.compare(began) == Sameness::Changed
        {
            return Err(Error::Invalid(say("the original changed after it was copied, so it was kept")));
        }
        if let Err(why) = inner.policy.borrow().check_change(r.from.as_ref(), Operation::Delete) {
            return Err(Error::Denied(fill("the original was kept: {}", &[&why.to_string()])));
        }
        r.from.remove(from, false).await.map_err(|e| {
            let why = words::plain(&e);
            Error::Invalid(fill("it was copied, but the original could not be removed: {}", &[&why]))
        })?;
        inner.audit(job, AuditAction::SourceRemoved, Some(from));
    }
    Ok(true)
}

fn result_words(v: &Verification) -> String {
    use Verification as V;
    match v {
        V::Failed { .. } => say("what it holds is not what was sent"),
        V::Unsupported { reason } | V::Inconclusive { reason } => reason.clone(),
        V::Verified { .. } => say("only the size could be compared"),
        V::Skipped => say("it was not checked"),
    }
}

/// Moves bytes, reading ahead while writing. Returns the place reached and whether that was the end.
async fn pump(
    inner: &Arc<Inner>,
    job: &Job,
    index: usize,
    from: &str,
    to: &str,
    start: u64,
    sent: &mut Option<Running>,
) -> Result<(u64, bool)> {
    let r = &job.request;
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(4);
    let (way, servers) = (job.direction(), job.servers());
    let servers: Vec<&str> = servers.iter().map(String::as_str).collect();
    let reader = async move {
        let mut at = start;
        loop {
            if hold_now(inner, job) {
                return Ok::<_, Error>(false);
            }
            let data = r.from.read(from, at, CHUNK).await?;
            if data.is_empty() {
                return Ok(true);
            }
            at = at.saturating_add(data.len() as u64);
            if tx.send(data).await.is_err() {
                return Ok(false);
            }
        }
    };
    let written_in_place = async || {
        let direct = r.to.writes_in_place(to).await;
        if let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
            target.direct = direct;
        }
    };
    let writer = async {
        let mut at = start;
        while let Some(data) = rx.recv().await {
            let len = data.len() as u64;
            inner.limits.take(len, way, &servers, Some(&job.rate)).await;
            r.to.write(to, at, &data).await?;
            if at == start {
                written_in_place().await;
            }
            at = at.saturating_add(len);
            if let Some(sent) = sent.as_mut() {
                sent.update(&data);
            }
            {
                let mut d = job.data();
                d.bytes = d.bytes.saturating_add(len);
                d.moved = d.moved.saturating_add(len);
                if let Some(item) = d.items.get_mut(index) {
                    item.counted = item.counted.saturating_add(len);
                    if let Some(target) = &mut item.target {
                        target.written = true;
                    }
                }
            }
            inner.tell(job, false);
        }
        Ok(at)
    };
    let (ended, at) = tokio::try_join!(reader, writer)?;
    if ended && at == start {
        // Nothing was left to send. The place is told all the same: it may only know of a file it was given
        // something for, be it an empty one or one all of which arrived over another connection.
        r.to.write(to, at, &[]).await?;
        written_in_place().await;
    }
    Ok((at, ended))
}

/// What is done with a file that was begun before.
enum Earlier {
    Begin(Box<Begin>),
    Skip,
    /// What is there now is someone else's: settled like any file that is in the way.
    Afresh,
}

/// Goes on with a file this job began before, as far as that is safe.
async fn go_on(
    inner: &Arc<Inner>,
    job: &Job,
    index: usize,
    target: Target,
    source: &Entry,
) -> Result<Earlier> {
    let r = &job.request;
    let path = target.path.clone();
    let from = job.data().items.get(index).map(|i| i.from.clone()).unwrap_or_default();
    let forget = || {
        if let Some(item) = job.data().items.get_mut(index) {
            item.target = None;
        }
    };
    // The file is held first, so what is there is looked at only once nobody else can be writing it: the job let
    // it go when it failed, and someone else may have written there since.
    let Some(claim) = claim(inner, r.to.as_ref(), &path) else {
        // Held by someone else now: what was left there is no longer this job's to clean up.
        forget();
        return Err(busy());
    };
    // Continue there if the source is still the same file, and what is there is still its beginning.
    let now = r.from.stat(&from).await?;
    let same = now.size == source.size && now.modified == source.modified;
    let existing = find(r.to.as_ref(), &path).await?;
    let (mut existed, mut before, mut ours) = (target.existed, None, false);
    if !target.direct
        && let Some(there) = &existing
    {
        let version = r.to.version(&path).await?;
        ours = target.placed.as_ref().is_some_and(|p| version.compare(p) == Sameness::Same);
        let partial = find(r.to.as_ref(), &partial_path(&path)).await?.is_some();
        if target.written && !ours && !partial && same && there.size == now.size {
            // The app may have ended just after the file was put in place, before that was written down. Only a
            // comparison of all of it says so: another file can be as long, and end the same.
            let sent = match now.size {
                0 => Some(Running::default()),
                size => beginning(inner, job, &from, &path, size).await?,
            };
            if sent.is_some() {
                let before = Some(version);
                let offset = now.size;
                return Ok(Earlier::Begin(Box::new(Begin {
                    to: path,
                    offset,
                    existed,
                    claim,
                    before,
                    whole: true,
                    sent,
                })));
            }
        }
        let as_seen = existed && target.seen.as_ref().is_none_or(|s| version.compare(s) != Sameness::Changed);
        if !ours && !as_seen {
            forget();
            return Ok(Earlier::Afresh);
        }
        existed = true;
        before = Some(version);
    }
    if !same && let Some(item) = job.data().items.get_mut(index) {
        // The file was looked at again: what it is now is what is copied.
        item.source = Entry { name: item.source.name.clone(), ..now.clone() };
    }
    let begin = |offset, sent| Begin { to: path.clone(), offset, existed, claim, before, whole: false, sent };
    // A copy that was put in place and then found wrong is not worth continuing.
    if !target.written || ours {
        return Ok(Earlier::Begin(Box::new(begin(0, None))));
    }
    let offset = if same { resume_offset(job, &path, existing.as_ref(), source.size).await } else { 0 };
    let sent = beginning(inner, job, &from, &path, offset).await?;
    let offset = if sent.is_some() { offset } else { 0 };
    let kept = unfinished_size(job, &path, existing.as_ref().filter(|_| target.direct)).await;
    if offset == 0 && kept > 0 && kept >= job.options.ask_before_restart {
        // Starting over would throw away a lot: a person says so first.
        let problem = if same { ResumeProblem::PartialDiffers } else { ResumeProblem::SourceChanged };
        match ask_resume(inner, job, &from, &path, kept, now.size, problem).await? {
            ResumeChoice::Restart => {}
            ResumeChoice::Skip => {
                forget();
                return Ok(Earlier::Skip);
            }
            ResumeChoice::Rename => {
                let (to, claim) = free_name(inner, r.to.as_ref(), &path).await?;
                return Ok(Earlier::Begin(Box::new(Begin::afresh(to, claim, None))));
            }
            ResumeChoice::Cancel => {
                job.control.send_replace(Control::Cancel);
                return Err(Error::Cancelled);
            }
        }
    }
    Ok(Earlier::Begin(Box::new(begin(offset, sent))))
}

/// Settles what to do with a file that may already be there; `None` is to skip it.
async fn decide(inner: &Arc<Inner>, job: &Job, index: usize) -> Result<Option<Begin>> {
    let r = &job.request;
    let (from, to, source, fresh, earlier) = {
        let d = job.data();
        let Some(i) = d.items.get(index) else { return Ok(None) };
        (i.from.clone(), i.to.clone(), i.source.clone(), i.fresh, i.target.clone())
    };
    // Two jobs writing one file at once would mix their contents.
    let hold = |to: &str| keep(inner, r.to.as_ref(), to);
    let start = |to: String, before: Option<&Entry>| {
        let claim = hold(&to)?;
        Ok(Some(Begin::afresh(to, claim, before.map(VersionToken::from_entry))))
    };
    let mut fresh = fresh;
    if let Some(target) = earlier {
        match go_on(inner, job, index, target, &source).await? {
            Earlier::Begin(begin) => return Ok(Some(*begin)),
            Earlier::Skip => return Ok(None),
            Earlier::Afresh => fresh = false,
        }
    }
    let existing = if fresh { None } else { find(r.to.as_ref(), &to).await? };
    let standing = job.data().standing.unwrap_or(r.policy);
    let Some(existing) = existing else {
        if job.options.expected_destination.is_some() {
            return Err(Error::Invalid(say(
                "the file changed since it was compared, so nothing was replaced",
            )));
        }
        if let Some(expected) = &job.options.expected_source
            && r.from.version(&from).await?.compare(expected) != Sameness::Same
        {
            return Err(Error::Invalid(say(
                "the file changed since it was compared, so nothing was replaced",
            )));
        }
        if standing != ConflictPolicy::Resume || fresh {
            return start(to, None);
        }
        // Held before it is looked at, so what is compared is what is continued.
        let claim = hold(&to)?;
        let offset = resume_offset(job, &to, None, source.size).await;
        let sent = beginning(inner, job, &from, &to, offset).await?;
        let offset = if sent.is_some() { offset } else { 0 };
        return Ok(Some(Begin { offset, sent, ..Begin::afresh(to, claim, None) }));
    };
    if existing.kind == EntryKind::Folder {
        // A whole folder is never replaced, so being told to replace files settles nothing here.
        let policy = match standing {
            ConflictPolicy::Skip | ConflictPolicy::Rename => standing,
            _ if r.policy == ConflictPolicy::Ask => ask(inner, job, &from, &to, &source, &existing).await?,
            policy => policy,
        };
        return match policy {
            ConflictPolicy::Ask | ConflictPolicy::Skip => Ok(None),
            ConflictPolicy::Rename => {
                let (to, claim) = free_name(inner, r.to.as_ref(), &to).await?;
                Ok(Some(Begin::afresh(to, claim, None)))
            }
            _ => Err(Error::Invalid(say(
                "there's a folder with this name there. Rename or move it, then try again.",
            ))),
        };
    }
    // Only the version that was looked at before may be replaced, and only by the one that was looked at.
    let looked_at = [
        (&job.options.expected_destination, &r.to, to.as_str()),
        (&job.options.expected_source, &r.from, from.as_str()),
    ];
    for (expected, place, path) in looked_at {
        let Some(expected) = expected else { continue };
        if place.version(path).await?.compare(expected) != Sameness::Same {
            return Err(Error::Invalid(say(
                "the file changed since it was compared, so nothing was replaced",
            )));
        }
    }
    let policy = match standing {
        ConflictPolicy::Ask => ask(inner, job, &from, &to, &source, &existing).await?,
        policy => policy,
    };
    let itself = same_place(job) && from == to;
    let newer = || match (source.modified, existing.modified) {
        // Some places round dates, so one second does not count.
        (Some(new), Some(old)) => new > old.saturating_add(1),
        _ => true,
    };
    match policy {
        ConflictPolicy::Ask | ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Rename => {
            let (to, claim) = free_name(inner, r.to.as_ref(), &to).await?;
            Ok(Some(Begin::afresh(to, claim, None)))
        }
        _ if itself => Err(Error::Invalid(say("a file cannot be copied onto itself"))),
        ConflictPolicy::Overwrite => start(to, Some(&existing)),
        ConflictPolicy::OnlyNewer if !newer() => Ok(None),
        ConflictPolicy::OnlyDifferent
            if source.size == existing.size && source.modified.is_some() && !newer() && {
                let old = existing.modified.unwrap_or(i64::MAX);
                source.modified.is_some_and(|new| old <= new.saturating_add(1))
            } =>
        {
            Ok(None)
        }
        ConflictPolicy::OnlyNewer | ConflictPolicy::OnlyDifferent => start(to, Some(&existing)),
        ConflictPolicy::Resume => {
            if existing.size == source.size {
                return Ok(None);
            }
            let claim = hold(&to)?;
            let offset = resume_offset(job, &to, Some(&existing), source.size).await;
            // Its length alone doesn't say whose bytes they are.
            let sent = beginning(inner, job, &from, &to, offset).await?;
            let offset = if sent.is_some() { offset } else { 0 };
            if offset == 0 && existing.size > 0 && existing.size >= job.options.ask_before_restart {
                let problem = ResumeProblem::PartialDiffers;
                match ask_resume(inner, job, &from, &to, existing.size, source.size, problem).await? {
                    ResumeChoice::Restart => {}
                    ResumeChoice::Skip => return Ok(None),
                    ResumeChoice::Rename => {
                        let (to, claim) = free_name(inner, r.to.as_ref(), &to).await?;
                        return Ok(Some(Begin::afresh(to, claim, None)));
                    }
                    ResumeChoice::Cancel => {
                        job.control.send_replace(Control::Cancel);
                        return Err(Error::Cancelled);
                    }
                }
            }
            let before = Some(VersionToken::from_entry(&existing));
            Ok(Some(Begin { offset, sent, ..Begin::afresh(to, claim, before) }))
        }
    }
}

/// How many bytes wait at the destination in a file that isn't whole.
async fn unfinished_size(job: &Job, to: &str, whole: Option<&Entry>) -> u64 {
    let partial = find(job.request.to.as_ref(), &partial_path(to)).await.ok().flatten();
    partial.as_ref().or(whole).map_or(0, |e| e.size)
}

/// Asks whether a half-copied file that can't be continued may start over.
async fn ask_resume(
    inner: &Inner,
    job: &Job,
    from: &str,
    to: &str,
    kept: u64,
    size: u64,
    problem: ResumeProblem,
) -> Result<ResumeChoice> {
    let _turn = job.asking.lock().await;
    let (tx, rx) = oneshot::channel();
    let question = ResumeQuestion { job: job.id, from: from.into(), to: to.into(), kept, size, problem };
    {
        let mut d = job.data();
        d.waiting = true;
        d.asked = d.asked.saturating_add(1);
        d.resume_answer = Some(tx);
        d.resume_question = Some(question.clone());
    }
    inner.keep_state(job);
    inner.tell(job, true);
    let _ = inner.events.send(TransferEvent::ResumeQuestion(question));
    let choice = rx.await.map_err(|_| Error::Cancelled)?;
    {
        let mut d = job.data();
        d.waiting = false;
        d.resume_question = None;
    }
    inner.tell(job, true);
    Ok(choice)
}

/// How much of a file is already there: in its unfinished form, or under its own name.
async fn resume_offset(job: &Job, to: &str, existing: Option<&Entry>, size: u64) -> u64 {
    let partial = find(job.request.to.as_ref(), &partial_path(to)).await.ok().flatten();
    let have = partial.as_ref().or(existing).map_or(0, |e| e.size);
    if have <= size { have } else { 0 }
}

/// The source up to `offset`, when all of what is at the destination up to there is the same; `None` when it
/// differs or can't be read, and the file is not continued but written afresh. Its length, or its last piece,
/// says nothing about the rest. A lost connection is no difference: that is an error, and tried again.
async fn beginning(
    inner: &Arc<Inner>,
    job: &Job,
    from: &str,
    to: &str,
    offset: u64,
) -> Result<Option<Running>> {
    if offset == 0 {
        return Ok(None);
    }
    let r = &job.request;
    let partial = partial_path(to);
    let there = match find(r.to.as_ref(), &partial).await? {
        Some(_) => partial.as_str(),
        None => to,
    };
    let mut check = Check {
        from: r.from.as_ref(),
        from_path: from,
        to: r.to.as_ref(),
        path: there,
        at: 0,
        sent: Running::default(),
    };
    let compared = loop {
        // It is work like copying is: one slot, and none while the job is held.
        let _slot = slot(inner, job).await?;
        job.data().current = from.to_string();
        match check.up_to(offset, || hold_now(inner, job)).await {
            Ok(false) => {}
            Ok(true) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    let (at, sent) = (check.at, check.sent);
    // The destination is only written from here on: what reading it left open would stay open for good.
    r.to.done_reading(there).await;
    if at != offset {
        // Read again from its start, so nothing is kept for a piece that is never asked for.
        r.from.done_reading(from).await;
    }
    match compared {
        Err(e) if passing(&e) => Err(e),
        _ => Ok((at == offset).then_some(sent)),
    }
}

/// Up to `len` bytes of a file from `at`; fewer only at its end.
async fn piece(fs: &dyn FileSystem, path: &str, at: u64, len: usize) -> Result<Vec<u8>> {
    let mut found = Vec::new();
    while found.len() < len {
        let more = fs.read(path, at.saturating_add(found.len() as u64), len - found.len()).await?;
        if more.is_empty() {
            break;
        }
        found.extend(more);
    }
    found.truncate(len);
    Ok(found)
}

async fn ask(
    inner: &Inner,
    job: &Job,
    from: &str,
    to: &str,
    new: &Entry,
    existing: &Entry,
) -> Result<ConflictPolicy> {
    // One question at a time: the answer may be meant for all.
    let _turn = job.asking.lock().await;
    let (tx, rx) = oneshot::channel();
    let question = Conflict {
        job: job.id,
        from: from.into(),
        to: to.into(),
        new: new.clone(),
        existing: existing.clone(),
    };
    {
        let mut d = job.data();
        // What was said for all the files is no answer about a whole folder.
        let about_folder = existing.kind == EntryKind::Folder;
        if let Some(policy) = d.standing
            && (!about_folder || matches!(policy, ConflictPolicy::Skip | ConflictPolicy::Rename))
        {
            return Ok(policy);
        }
        d.waiting = true;
        d.asked = d.asked.saturating_add(1);
        d.answer = Some(tx);
        // Kept too, for whoever missed the event: a question nobody saw would keep the job waiting for ever.
        d.question = Some(question.clone());
    }
    inner.tell(job, true);
    let _ = inner.events.send(TransferEvent::Conflict(question));
    let answer = rx.await.map_err(|_| Error::Cancelled)?;
    {
        let mut d = job.data();
        d.waiting = false;
        d.question = None;
        if answer.for_all {
            // Asking again is never the answer for all.
            let skip = answer.policy == ConflictPolicy::Ask;
            d.standing = Some(if skip { ConflictPolicy::Skip } else { answer.policy });
        }
    }
    inner.tell(job, true);
    Ok(answer.policy)
}

/// `name (1).txt`, or the next number that is free, here and among the files other jobs are writing.
async fn free_name(inner: &Inner, fs: &dyn FileSystem, path: &str) -> Result<(String, Claim)> {
    let folder = parent(path);
    let name = path.rsplit('/').next().unwrap_or_default();
    let (stem, end) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let candidate = join(&folder, &format!("{stem} ({n}){end}"));
        if find(fs, &candidate).await?.is_none()
            && let Some(claim) = claim(inner, fs, &candidate)
        {
            return Ok((candidate, claim));
        }
    }
    Err(Error::Invalid(say("there are too many copies with this name")))
}
