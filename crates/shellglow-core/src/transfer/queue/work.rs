// SPDX-License-Identifier: GPL-3.0-only
//! How a job is carried out: wait for its time, plan it, settle conflicts, copy the bytes, check them, and try
//! again what another try may get past.

use super::persist::{SavedItem, SavedOutcome};
use super::schedule::{Waits, quiet_until, waits};
use super::slots::Slot;
use super::{
    AuditAction, CHUNK, Conflict, ConflictPolicy, Control, Data, Inner, Item, Job, JobState, Outcome,
    ResumeChoice, ResumeProblem, ResumeQuestion, RetryPolicy, Start, Target, TransferEvent, across, lock,
    passing,
};
use crate::fs::{Capability, Entry, EntryKind, FileSystem, Sameness, VersionToken, join, parent};
use crate::tools::Cancel;
use crate::transfer::local::{partial_path, unfinished_name};
use crate::transfer::policy::Operation;
use crate::transfer::verify::{Running, VerifyPolicy, check_copy, sha256_prefix};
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

/// Runs a job from where it is to its end.
pub(super) async fn run(inner: Arc<Inner>, job: Arc<Job>) {
    let mut told = false;
    loop {
        {
            let mut d = job.data();
            d.attempts = d.attempts.saturating_add(1);
            d.next_try = None;
            d.first_try.get_or_insert_with(Instant::now);
        }
        let result = match wait_for_start(&inner, &job).await {
            Ok(()) => {
                if !std::mem::replace(&mut told, true) {
                    inner.audit(&job, AuditAction::Started, None);
                }
                carry_out(&inner, &job).await
            }
            Err(e) => Err(e),
        };
        let state = settle(&job, result);
        if state == JobState::Failed
            && let Some(wait) = next_try(&inner, &job)
        {
            {
                let mut d = job.data();
                d.next_try = Some(Instant::now() + wait);
                d.speed = 0.0;
            }
            inner.keep_state(&job);
            inner.tell(&job, true);
            if pass(&job, wait).await {
                let mut d = job.data();
                again(&mut d, |again| again);
                d.started = false;
                job.next.store(0, Ordering::SeqCst);
                continue;
            }
            job.data().next_try = None;
            finish(&inner, &job, JobState::Cancelled);
            return;
        }
        finish(&inner, &job, state);
        return;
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
            d.problems.push((job.request.from_path.clone(), e.to_string(), again));
            JobState::Failed
        }
        Ok(()) if !d.problems.is_empty() || d.items.iter().any(|i| failed(&i.outcome)) => JobState::Failed,
        Ok(()) if !d.items.is_empty() && d.items.iter().all(|i| i.outcome == Outcome::Skipped) => {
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

/// How long to wait before another try, when there is to be one.
fn next_try(inner: &Inner, job: &Job) -> Option<Duration> {
    let policy: RetryPolicy = job.options.retry.unwrap_or_else(|| *lock(&inner.retry));
    let d = job.data();
    if d.attempts >= policy.attempts.max(1) {
        return None;
    }
    let may = d.problems.iter().any(|(_, _, again)| *again)
        || d.items.iter().any(|i| i.again && matches!(i.outcome, Outcome::Failed(_)));
    let wait = policy.delay(d.attempts.saturating_add(1));
    let in_time = match (policy.window, d.first_try) {
        (Some(window), Some(first)) => first.elapsed().saturating_add(wait) <= window,
        _ => true,
    };
    (may && in_time).then_some(wait)
}

/// Waits `time`, held while the job is paused; false when it is cancelled meanwhile.
async fn pass(job: &Job, time: Duration) -> bool {
    let until = Instant::now() + time;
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

/// Waits for the job's start time, or for the jobs it comes after.
async fn wait_for_start(inner: &Inner, job: &Job) -> Result<()> {
    if job.options.start == Start::Now {
        return Ok(());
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
        // A start put back after a restart can have been missed; one set in this run can't.
        let missed = if job.restored { job.options.missed } else { super::Missed::RunLate };
        let wait = match waits(&job.options.start, missed, now, others_over) {
            Waits::Nothing => {
                job.data().starts_at = None;
                return Ok(());
            }
            Waits::Missed => {
                return Err(Error::Invalid("its start time passed while Shellglow was closed".into()));
            }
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

async fn carry_out(inner: &Arc<Inner>, job: &Arc<Job>) -> Result<()> {
    let slot = slot(inner, job).await?;
    let planned = {
        let mut d = job.data();
        d.started = true;
        d.planned
    };
    inner.tell(job, true);
    if !planned {
        tokio::select! {
            result = plan(inner, job) => result?,
            () = cancelled(job) => return Err(Error::Cancelled),
        }
        if let Some(store) = inner.store.get().filter(|_| job.kept.load(Ordering::SeqCst)) {
            store.put_items(job.id, job.data().items.iter().map(saved).collect());
        }
        inner.keep_state(job);
    }
    drop(slot);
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
            Outcome::Failed(why) => SavedOutcome::Failed(why.clone()),
        },
        target: i.target.as_ref().map(|t| (t.path.clone(), t.existed, t.seen.clone())),
        verification: i.verification.clone(),
    }
}

/// Writes down how one file of a kept job stands.
fn keep_item(inner: &Inner, job: &Job, index: usize) {
    if !job.kept.load(Ordering::SeqCst) {
        return;
    }
    if let (Some(store), Some(item)) = (inner.store.get(), job.data().items.get(index)) {
        store.put_item(job.id, index, saved(item));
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
        let finishing = AtomicBool::new(false);
        let result = {
            let copying = copy(&inner, &job, index, &finishing);
            tokio::pin!(copying);
            tokio::select! {
                result = &mut copying => result,
                // Cancelled while the file is being put in place: that goes on to its end, so the old file is
                // never left aside and nothing is tidied away from under it.
                () = cancelled(&job) => match finishing.load(Ordering::SeqCst) {
                    true => copying.await,
                    false => Err(Error::Cancelled),
                },
            }
        };
        if matches!(result, Err(Error::Cancelled)) {
            clean_up(&inner, &job, index).await;
            return Err(Error::Cancelled);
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
                Err(e) => Outcome::Failed(e.to_string()),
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

/// The files a job that is over left half-written.
pub(super) fn unfinished(job: &Job) -> Vec<usize> {
    let d = job.data();
    let half = |i: &Item| matches!(i.outcome, Outcome::Failed(_)) && i.target.is_some();
    d.items.iter().enumerate().filter(|(_, i)| half(i)).map(|(n, _)| n).collect()
}

/// Removes what an item left half-written, and forgets it. Only while this process holds the file: one a failed
/// job let go may be someone else's by now, and then it is left alone.
pub(super) async fn clean_up(inner: &Inner, job: &Job, index: usize) {
    let (target, held) = {
        let mut d = job.data();
        let Some(item) = d.items.get_mut(index) else { return };
        let counted = std::mem::take(&mut item.counted);
        let target = item.target.take();
        let held = item.claim.take();
        d.bytes = d.bytes.saturating_sub(counted);
        (target, held)
    };
    let to = &job.request.to;
    if let Some(target) = target.filter(|t| t.begun || t.written) {
        let held = held.or_else(|| claim(inner, to.as_ref(), &target.path));
        if held.is_some() {
            let _ = to.discard_unfinished(&target.path).await;
            // The file itself only when this job made it, and it is still the one this job made.
            let ours = match &target.placed {
                None => target.direct,
                Some(placed) => {
                    to.version(&target.path).await.is_ok_and(|now| now.compare(placed) == Sameness::Same)
                }
            };
            if !target.existed && ours {
                let _ = to.remove(&target.path, false).await;
            }
        }
        // Only now may another job write there.
        drop(held);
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
            let wait = Duration::from_secs(u64::try_from(end - inner.now()).unwrap_or(0).max(1)).min(LOOK);
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                changed = control.changed() => changed.map_err(|_| Error::Cancelled)?,
            }
            continue;
        }
        job.data().starts_at = None;
        tokio::select! {
            slot = inner.slots.acquire(job.ticket()) => return Ok(slot),
            changed = control.changed() => changed.map_err(|_| Error::Cancelled)?,
            _ = policy.changed() => {}
        }
    }
}

/// Whether the bytes should stop going now: paused, forbidden meanwhile, or a quiet time began.
fn hold_now(inner: &Inner, job: &Job) -> bool {
    *job.control.borrow() != Control::Run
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
    claim(inner, fs, path).ok_or_else(|| busy(path))
}

fn busy(path: &str) -> Error {
    Error::Invalid(format!("another transfer is writing to {path}"))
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
    above: Option<usize>,
    listed: bool,
}

/// Lists everything to copy, then makes the folders. Nothing is made before everything is listed, so a copy
/// can never find its own new folders and go on copying them.
async fn plan(inner: &Inner, job: &Job) -> Result<()> {
    let r = &job.request;
    let (from_root, to_root) = (r.from_path.trim_end_matches('/'), r.to_path.trim_end_matches('/'));
    let to_name = to_root.rsplit('/').next().unwrap_or_default();
    if (!is_plain(to_name) || unfinished_name(to_name).is_some()) && !to_root.is_empty() {
        return Err(Error::Invalid("that name isn't allowed".into()));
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
            return Err(Error::Invalid("a folder cannot be copied into itself".into()));
        }
        let mut folders =
            vec![Folder { from: r.from_path.clone(), to: r.to_path.clone(), above: None, listed: false }];
        // Files found: the folder they are in, where they are and go, and what they are.
        let mut found: Vec<(usize, String, String, Entry)> = Vec::new();
        let mut todo = vec![(0, 0)];
        let mut size = 0u64;
        while let Some((at, depth)) = todo.pop() {
            let Some(folder) = folders.get(at) else { continue };
            let (from, to) = (folder.from.clone(), folder.to.clone());
            let mut list = match r.from.list(&from).await {
                Ok(list) => list,
                Err(e) if depth == 0 => return Err(e),
                Err(e) => {
                    problems.push((from, e.to_string(), passing(&e)));
                    continue;
                }
            };
            if let Some(folder) = folders.get_mut(at) {
                folder.listed = true;
            }
            list.sort_by(|a, b| a.name.cmp(&b.name));
            for mut e in list {
                if !is_plain(&e.name) {
                    problems.push((from.clone(), format!("{:?} is not an allowed name", e.name), false));
                    continue;
                }
                if unfinished_name(&e.name).is_some() {
                    // Shaped like a file still being written here: copying it would be taken for one.
                    let at = join(&from, &e.name);
                    problems.push((at, "left out: the name is the one an unfinished file has".into(), false));
                    continue;
                }
                let (from, to) = (join(&from, &e.name), join(&to, &e.name));
                if e.kind == EntryKind::Link {
                    // Links to files are copied as files. Links to folders could go in circles.
                    match r.from.stat(&from).await {
                        Ok(real) if real.kind == EntryKind::Folder => continue,
                        Ok(real) => e = Entry { name: e.name, ..real },
                        Err(error) => {
                            problems.push((from, error.to_string(), passing(&error)));
                            continue;
                        }
                    }
                }
                if e.kind != EntryKind::Folder {
                    size = size.saturating_add(e.size);
                    found.push((at, from, to, e));
                } else if depth >= MAX_DEPTH {
                    problems.push((from, "the folders go too deep".into(), false));
                } else {
                    folders.push(Folder { from, to, above: Some(at), listed: false });
                    todo.push((folders.len() - 1, depth + 1));
                }
                if found.len().saturating_add(folders.len()) > MAX_ITEMS {
                    return Err(Error::Invalid("there are too many files for one transfer".into()));
                }
            }
            job.data().total_bytes = size;
            inner.tell(job, false);
        }
        // A folder comes after the one it is in, so that one is settled first. `None` is a folder that
        // could not be read or made: what is inside it is left out.
        let mut fresh: Vec<Option<bool>> = Vec::with_capacity(folders.len());
        for (n, folder) in folders.iter().enumerate() {
            let above = folder.above.map(|a| fresh.get(a).copied().flatten());
            let made = match above {
                _ if !folder.listed => None,
                Some(None) => None,
                // Inside a folder this job made, nothing can be in the way.
                Some(Some(true)) => Some(r.to.make_destination(&folder.to).await.map(|()| true)),
                _ => Some(match find(r.to.as_ref(), &folder.to).await {
                    Ok(Some(e)) if e.kind == EntryKind::File => {
                        Err(Error::Invalid(format!("{} is a file, not a folder", folder.to)))
                    }
                    Ok(Some(_)) => Ok(false),
                    Ok(None) => r.to.make_destination(&folder.to).await.map(|()| true),
                    Err(e) => Err(e),
                }),
            };
            fresh.push(match made {
                None => None,
                Some(Ok(new)) => Some(new),
                Some(Err(e)) if n == 0 => return Err(e),
                Some(Err(e)) => {
                    problems.push((folder.from.clone(), e.to_string(), passing(&e)));
                    None
                }
            });
        }
        for (at, from, to, e) in found {
            if let Some(Some(made)) = fresh.get(at) {
                items.push(new(from, to, e, *made));
            }
        }
    }
    if r.to.ignores_case() {
        // Two files that become one there would end up mixed.
        let mut seen = std::collections::HashSet::new();
        for item in &mut items {
            if !seen.insert(item.to.to_lowercase()) {
                item.outcome = Outcome::Failed("another file's name differs only in capital letters".into());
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
    d.planned = true;
    Ok(())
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
async fn copy(inner: &Arc<Inner>, job: &Arc<Job>, index: usize, finishing: &AtomicBool) -> Result<bool> {
    let Some(Begin { to, offset, existed, claim, before, whole }) = decide(inner, job, index).await? else {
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
            placed: None,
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
    let cancel = Cancel::new();
    let mut sent = None;
    if whole {
        // Only its end was compared so far. Before the original may go, all of it is.
        let verify = if job.options.move_source { VerifyPolicy::Always } else { verify };
        if verify != VerifyPolicy::Never {
            sent = Some(tokio::select! {
                hashed = sha256_prefix(r.from.as_ref(), &from, None, &cancel) => hashed?,
                () = cancelled(job) => return Err(Error::Cancelled),
            });
        }
        return settle_copy(inner, job, index, &from, &to, began.as_ref(), verify, sent, offset).await;
    }
    if source.size >= ROOM_FROM && r.to.capabilities().has(Capability::AvailableSpace) {
        // Better said now than after hours of copying. Where it can't be told, the copy just goes on.
        let left = source.size.saturating_sub(offset);
        if let Ok(space) = r.to.space(&parent(&to)).await
            && space.available < left
        {
            let why =
                format!("there is not enough room: {left} bytes are needed, {} are free", space.available);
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
        finishing.store(true, Ordering::SeqCst);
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
                if hashing {
                    sent = Some(tokio::select! {
                        hashed = sha256_prefix(r.from.as_ref(), &from, None, &cancel) => hashed?,
                        () = cancelled(job) => return Err(Error::Cancelled),
                    });
                }
                return settle_copy(inner, job, index, &from, &to, began.as_ref(), verify, sent, source.size)
                    .await;
            }
            Err(Error::Unsupported(_)) => finishing.store(false, Ordering::SeqCst),
            Err(e) => return Err(e),
        }
    }
    if hashing {
        // What was sent before counts too: the source's beginning is hashed again, as it was checked to be
        // what is there.
        sent = Some(match offset {
            0 => Running::default(),
            n => tokio::select! {
                hashed = sha256_prefix(r.from.as_ref(), &from, Some(n), &cancel) => hashed?,
                () = cancelled(job) => return Err(Error::Cancelled),
            },
        });
    }
    let mut at = offset;
    let mut restarted = false;
    loop {
        let slot = slot(inner, job).await?;
        {
            let mut d = job.data();
            d.current.clone_from(&from);
            if let Some(target) = d.items.get_mut(index).and_then(|i| i.target.as_mut()) {
                target.begun = true;
            }
        }
        match pump(inner, job, index, &from, &to, at, &mut sent).await {
            Ok((end, true)) => {
                if end == 0 {
                    r.to.write(&to, 0, &[]).await?;
                }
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
                            clean_up(inner, job, index).await;
                            return Ok(false);
                        }
                        // A file of another name has to be settled on its own, from its start.
                        ResumeChoice::Rename => {
                            return Err(Error::Invalid(
                                "this place can't continue the file; add it again".into(),
                            ));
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
            return Err(Error::Invalid("the source changed while it was being copied; try again".into()));
        }
    }
    let direct = {
        let d = job.data();
        d.items.get(index).and_then(|i| i.target.as_ref()).is_some_and(|t| t.direct)
    };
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
            return Err(Error::Invalid(format!(
                "{to} changed while it was being replaced; nothing there was touched"
            )));
        }
    }
    finishing.store(true, Ordering::SeqCst);
    {
        let _phase = Phase::new(job, false);
        inner.tell(job, false);
        if existed {
            r.to.finish(&to).await?;
        } else {
            // A private file ends as private as where it came from.
            r.to.finish_new(&to, source.mode.map(|m| m & 0o777)).await?;
        }
        if r.to.is_this_computer()
            && !r.from.is_this_computer()
            && let Ok(Some(path)) = crate::transfer::local::native(&to)
        {
            // Before the date is set, which writing the mark could change.
            crate::transfer::local::mark_from_elsewhere(path).await;
        }
        if r.preserve_dates
            && let Some(modified) = source.modified
        {
            // Not every place can set dates, and the file itself is fine without.
            let _ = r.to.set_modified(&to, modified).await;
        }
    }
    settle_copy(inner, job, index, &from, &to, began.as_ref(), verify, sent, at).await
}

/// Checks a copy that is in place, and for a move removes its source, but only once the copy has passed.
#[expect(clippy::too_many_arguments, reason = "what one file's end needs, all of it settled above")]
async fn settle_copy(
    inner: &Arc<Inner>,
    job: &Job,
    index: usize,
    from: &str,
    to: &str,
    began: Option<&VersionToken>,
    verify: VerifyPolicy,
    sent: Option<Running>,
    bytes: u64,
) -> Result<bool> {
    let r = &job.request;
    // Remembered, so that tidying up later never takes a file someone else put here meanwhile. Only a check that
    // may fail can leave anything to tidy up.
    if verify != VerifyPolicy::Never || job.options.move_source {
        let placed = r.to.version(to).await.ok();
        if let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
            target.placed = placed;
        }
    }
    let checked = {
        let _phase = (verify != VerifyPolicy::Never).then(|| Phase::new(job, true));
        inner.tell(job, false);
        let cancel = Cancel::new();
        let checking = check_copy(r.to.as_ref(), to, sent.map(Running::finish), bytes, verify, &cancel);
        tokio::select! {
            checked = checking => checked,
            () = cancelled(job) => return Err(Error::Cancelled),
        }
    };
    if let Some(item) = job.data().items.get_mut(index) {
        item.verification = Some(checked.clone());
    }
    if !checked.satisfies(verify) {
        return Err(Error::Invalid(format!(
            "{to} was copied, but checking it did not succeed: {}",
            words(&checked)
        )));
    }
    if job.options.move_source {
        // Looked at once more: a place that says the copy isn't there keeps its source.
        let there = r.to.stat(to).await?;
        if there.size != bytes {
            return Err(Error::Invalid(format!(
                "{to} has a different size than what was copied; the original was kept"
            )));
        }
        if let Some(began) = began
            && r.from.version(from).await?.compare(began) == Sameness::Changed
        {
            return Err(Error::Invalid(format!("{from} changed after it was copied, so it was kept")));
        }
        if let Err(why) = inner.policy.borrow().check_change(r.from.as_ref(), Operation::Delete) {
            return Err(Error::Denied(format!("the original was kept: {why}")));
        }
        r.from.remove(from, false).await.map_err(|e| {
            Error::Invalid(format!("it was copied, but the original could not be removed: {e}"))
        })?;
        inner.audit(job, AuditAction::SourceRemoved, Some(from));
    }
    Ok(true)
}

fn words(v: &crate::transfer::verify::Verification) -> String {
    use crate::transfer::verify::Verification as V;
    match v {
        V::Failed { expected, found, .. } => format!("expected {expected}, found {found}"),
        V::Unsupported { reason } | V::Inconclusive { reason } => reason.clone(),
        V::Verified { .. } => "only the size could be compared".into(),
        V::Skipped => "it was not checked".into(),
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
    let writer = async {
        let mut at = start;
        while let Some(data) = rx.recv().await {
            let len = data.len() as u64;
            inner.limits.take(len, way, &servers, Some(&job.rate)).await;
            r.to.write(to, at, &data).await?;
            if at == start {
                let direct = r.to.writes_in_place(to).await;
                if let Some(target) = job.data().items.get_mut(index).and_then(|i| i.target.as_mut()) {
                    target.direct = direct;
                }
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
    Ok((at, ended))
}

/// What is done with a file that was begun before.
enum Earlier {
    Begin(Begin),
    Skip,
    /// What is there now is someone else's: settled like any file that is in the way.
    Afresh,
}

/// Goes on with a file this job began before, as far as that is safe.
async fn go_on(inner: &Inner, job: &Job, index: usize, target: Target, source: &Entry) -> Result<Earlier> {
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
        return Err(busy(&path));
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
        if target.written
            && !ours
            && !partial
            && same
            && there.size == now.size
            && (now.size == 0 || continues(job, &from, &path, now.size).await)
        {
            // The app ended just after the file was put in place, before that was written down.
            let before = Some(version);
            return Ok(Earlier::Begin(Begin {
                to: path,
                offset: now.size,
                existed,
                claim,
                before,
                whole: true,
            }));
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
    let begin = |offset| Begin { to: path.clone(), offset, existed, claim, before, whole: false };
    // A copy that was put in place and then found wrong is not worth continuing.
    if !target.written || ours {
        return Ok(Earlier::Begin(begin(0)));
    }
    let offset = if same { resume_offset(job, &path, existing.as_ref(), source.size).await } else { 0 };
    let offset = if offset > 0 && continues(job, &from, &path, offset).await { offset } else { 0 };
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
                return Ok(Earlier::Begin(Begin {
                    to,
                    offset: 0,
                    existed: false,
                    claim,
                    before: None,
                    whole: false,
                }));
            }
            ResumeChoice::Cancel => {
                job.control.send_replace(Control::Cancel);
                return Err(Error::Cancelled);
            }
        }
    }
    Ok(Earlier::Begin(begin(offset)))
}

/// Settles what to do with a file that may already be there; `None` is to skip it.
async fn decide(inner: &Inner, job: &Job, index: usize) -> Result<Option<Begin>> {
    let r = &job.request;
    let (from, to, source, fresh, earlier) = {
        let d = job.data();
        let Some(i) = d.items.get(index) else { return Ok(None) };
        (i.from.clone(), i.to.clone(), i.source.clone(), i.fresh, i.target.clone())
    };
    // Two jobs writing one file at once would mix their contents.
    let start = |to: String, offset: u64, before: Option<&Entry>| match claim(inner, r.to.as_ref(), &to) {
        Some(claim) => Ok(Some(Begin {
            to,
            offset,
            existed: before.is_some(),
            claim,
            before: before.map(VersionToken::from_entry),
            whole: false,
        })),
        None => Err(busy(&to)),
    };
    let mut fresh = fresh;
    if let Some(target) = earlier {
        match go_on(inner, job, index, target, &source).await? {
            Earlier::Begin(begin) => return Ok(Some(begin)),
            Earlier::Skip => return Ok(None),
            Earlier::Afresh => fresh = false,
        }
    }
    let existing = if fresh { None } else { find(r.to.as_ref(), &to).await? };
    let standing = job.data().standing.unwrap_or(r.policy);
    let Some(existing) = existing else {
        let resume = standing == ConflictPolicy::Resume && !fresh;
        let offset = if resume { resume_offset(job, &to, None, source.size).await } else { 0 };
        return start(to, offset, None);
    };
    if existing.kind == EntryKind::Folder {
        return Err(Error::Invalid(format!("{to} is a folder, not a file")));
    }
    if let Some(expected) = &job.options.expected_destination {
        // Only the version that was looked at before may be replaced.
        let now = r.to.version(&to).await?;
        if now.compare(expected) != Sameness::Same {
            return Err(Error::Invalid(format!(
                "{to} changed since it was looked at; nothing there was touched"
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
            Ok(Some(Begin { to, offset: 0, existed: false, claim, before: None, whole: false }))
        }
        _ if itself => Err(Error::Invalid("a file cannot be copied onto itself".into())),
        ConflictPolicy::Overwrite => start(to, 0, Some(&existing)),
        ConflictPolicy::OnlyNewer if !newer() => Ok(None),
        ConflictPolicy::OnlyDifferent
            if source.size == existing.size && source.modified.is_some() && !newer() && {
                let old = existing.modified.unwrap_or(i64::MAX);
                source.modified.is_some_and(|new| old <= new.saturating_add(1))
            } =>
        {
            Ok(None)
        }
        ConflictPolicy::OnlyNewer | ConflictPolicy::OnlyDifferent => start(to, 0, Some(&existing)),
        ConflictPolicy::Resume => {
            if existing.size == source.size {
                return Ok(None);
            }
            let offset = resume_offset(job, &to, Some(&existing), source.size).await;
            // Its length alone doesn't say whose bytes they are.
            let offset = if offset > 0 && continues(job, &from, &to, offset).await { offset } else { 0 };
            if offset == 0 && existing.size > 0 && existing.size >= job.options.ask_before_restart {
                let problem = ResumeProblem::PartialDiffers;
                match ask_resume(inner, job, &from, &to, existing.size, source.size, problem).await? {
                    ResumeChoice::Restart => {}
                    ResumeChoice::Skip => return Ok(None),
                    ResumeChoice::Rename => {
                        let (to, claim) = free_name(inner, r.to.as_ref(), &to).await?;
                        return Ok(Some(Begin {
                            to,
                            offset: 0,
                            existed: false,
                            claim,
                            before: None,
                            whole: false,
                        }));
                    }
                    ResumeChoice::Cancel => {
                        job.control.send_replace(Control::Cancel);
                        return Err(Error::Cancelled);
                    }
                }
            }
            start(to, offset, Some(&existing))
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

/// Whether the bytes just before `offset` at the destination are the source's. Its length alone doesn't say
/// whose bytes they are; where they can't be read, or differ, the file is not continued but written afresh.
async fn continues(job: &Job, from: &str, to: &str, offset: u64) -> bool {
    let r = &job.request;
    let len = usize::try_from(offset).map_or(CHUNK, |o| o.min(CHUNK));
    let at = offset.saturating_sub(len as u64);
    let partial = partial_path(to);
    let there = match find(r.to.as_ref(), &partial).await {
        Ok(Some(_)) => partial.as_str(),
        _ => to,
    };
    let (ours, theirs) =
        tokio::join!(tail(r.from.as_ref(), from, at, len), tail(r.to.as_ref(), there, at, len));
    // The destination is only written from here on: what reading it left open would stay open for good.
    r.to.done_reading(there).await;
    let same = ours.is_some() && ours == theirs;
    if !same {
        // Read again from its start, so nothing is kept for a piece that is never asked for.
        r.from.done_reading(from).await;
    }
    same
}

/// `len` bytes of a file from `at`; `None` when it has fewer or can't be read.
async fn tail(fs: &dyn FileSystem, path: &str, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut found = Vec::with_capacity(len);
    while found.len() < len {
        let more = fs.read(path, at.saturating_add(found.len() as u64), len - found.len()).await.ok()?;
        if more.is_empty() {
            return None;
        }
        found.extend(more);
    }
    found.truncate(len);
    Some(found)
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
    {
        let mut d = job.data();
        if let Some(policy) = d.standing {
            return Ok(policy);
        }
        d.waiting = true;
        d.answer = Some(tx);
    }
    let question = Conflict {
        job: job.id,
        from: from.into(),
        to: to.into(),
        new: new.clone(),
        existing: existing.clone(),
    };
    // Kept too, for whoever missed the event: a question nobody saw would keep the job waiting for ever.
    job.data().question = Some(question.clone());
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
    Err(Error::Invalid(format!("there are too many copies of {name}")))
}
