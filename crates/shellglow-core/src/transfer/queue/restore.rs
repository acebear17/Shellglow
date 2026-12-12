// SPDX-License-Identifier: GPL-3.0-only
//! Putting the queue back after a restart or a crash (ADR 0050).
//!
//! Nothing goes on by itself unless the app says so: jobs come back interrupted, without their places. Going on
//! opens both places again, checks that they are the ones the job was made for, and only then hands the job to
//! the queue, where each half-copied file is checked against its source before anything is added to it.

use super::persist::{Counts, QueueStore, SavedItem, SavedJob, SavedOutcome, Spec};
use super::schedule::Start;
use super::{
    AuditAction, AuditRecord, Control, Data, EndpointResolver, Inner, Item, JobId, JobOptions, JobState,
    JobStatus, Outcome, Target, TransferEvent, TransferQueue, TransferRequest, VerificationCounts, lock,
};
use crate::fs::FileSystem;
use crate::transfer::local::partial_path;
use crate::transfer::policy::Operation;
use crate::{Error, Result};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// A job from disk whose places are not open yet.
pub struct Restored {
    saved: SavedJob,
    state: JobState,
    /// Why it waits.
    why: Option<String>,
    /// Its places are being opened now.
    opening: bool,
}

/// What came back from disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub jobs: Vec<JobId>,
    /// Jobs that could not be read, and why.
    pub problems: Vec<String>,
}

pub(super) fn is_restored(inner: &Inner, id: JobId) -> bool {
    lock(&inner.restored).contains_key(&id)
}

fn missing(id: JobId) -> Error {
    Error::NotFound(format!("transfer {id}"))
}

fn describe(r: &Restored) -> JobStatus {
    let s = &r.saved;
    let count = |f: fn(&SavedOutcome) -> bool| s.items.iter().filter(|i| f(&i.outcome)).count();
    let skipped = count(|o| *o == SavedOutcome::Skipped);
    JobStatus {
        id: s.id,
        state: r.state,
        from: s.spec.from_path.clone(),
        to: s.spec.to_path.clone(),
        from_label: s.spec.from.label.clone(),
        to_label: s.spec.to.label.clone(),
        current: String::new(),
        bytes: s.bytes,
        total_bytes: s.total_bytes,
        files_done: count(|o| *o == SavedOutcome::Copied),
        files_total: s.items.len().saturating_sub(skipped),
        files_skipped: skipped,
        files_failed: count(|o| matches!(o, SavedOutcome::Failed(_))),
        speed: 0,
        average_speed: 0,
        eta: None,
        error: r.why.clone().or_else(|| s.error.clone()),
        priority: s.priority,
        position: s.position,
        attempts: s.attempts,
        next_try: None,
        starts_at: match s.spec.start {
            Start::At(t) => Some(t),
            _ => None,
        },
        verification: VerificationCounts::default(),
    }
}

pub(super) fn status(inner: &Inner, id: JobId) -> Option<JobStatus> {
    lock(&inner.restored).get(&id).map(describe)
}

pub(super) fn statuses(inner: &Inner) -> Vec<JobStatus> {
    lock(&inner.restored).values().map(describe).collect()
}

fn tell(inner: &Inner, id: JobId) {
    if let Some(s) = status(inner, id) {
        let _ = inner.events.send(TransferEvent::Changed(s));
    }
}

fn keep(inner: &Inner, s: &JobStatus, finished: Option<i64>) {
    if let Some(store) = inner.store.get() {
        let counts = Counts {
            bytes: s.bytes,
            total_bytes: s.total_bytes,
            files: s.files_done as u64,
            failed: s.files_failed as u64,
        };
        store.set_state(s.id, s.state.name(), s.attempts, s.error.clone(), counts, finished);
    }
}

/// Writes down a new state, and why.
fn set(inner: &Inner, id: JobId, state: JobState, why: Option<String>) {
    let now = {
        let mut all = lock(&inner.restored);
        let Some(r) = all.get_mut(&id) else { return };
        r.state = state;
        r.why = why;
        r.opening = false;
        describe(r)
    };
    keep(inner, &now, None);
    tell(inner, id);
}

pub(super) fn set_paused(inner: &Inner, id: JobId, paused: bool) -> Result<()> {
    if !is_restored(inner, id) {
        return Err(missing(id));
    }
    set(inner, id, if paused { JobState::Paused } else { JobState::Interrupted }, None);
    Ok(())
}

/// Takes the job off the list. What it left half-written stays where it is: its places are not open, and may
/// not be the same ones any more. [`TransferQueue::remove_restored_partials`] removes it on request.
pub(super) fn cancel(inner: &Inner, id: JobId) -> Result<()> {
    let r = lock(&inner.restored).remove(&id).ok_or_else(|| missing(id))?;
    let mut s = describe(&r);
    s.state = JobState::Cancelled;
    keep(inner, &s, Some(inner.now()));
    audit(inner, &r.saved.spec, &s, AuditAction::Cancelled);
    inner.over.send_modify(|n| *n = n.wrapping_add(1));
    let _ = inner.events.send(TransferEvent::Changed(s));
    let _ = inner.events.send(TransferEvent::Removed(id));
    Ok(())
}

fn audit(inner: &Inner, spec: &Spec, s: &JobStatus, action: AuditAction) {
    use super::Direction as D;
    let Some(audit) = inner.audit.get() else { return };
    audit.record(AuditRecord {
        at: inner.now(),
        job: s.id,
        action,
        direction: match (spec.from.kind == "local", spec.to.kind == "local") {
            (true, true) => D::Local,
            (true, false) => D::Upload,
            (false, true) => D::Download,
            (false, false) => D::Between,
        },
        from_label: s.from_label.clone(),
        from: s.from.clone(),
        to_label: s.to_label.clone(),
        to: s.to.clone(),
        bytes: s.bytes,
        files: s.files_done,
        failed: s.files_failed,
        error: s.error.clone(),
    });
}

pub(super) fn restore(
    queue: &TransferQueue,
    store: QueueStore,
    resolver: Arc<dyn EndpointResolver>,
    resume: bool,
) -> Result<Report> {
    let inner = &queue.inner;
    if inner.store.get().is_some() {
        return Err(Error::Invalid("the queue is kept in a file already".into()));
    }
    let (jobs, problems) = store.unfinished()?;
    // New jobs never take the number of an old one, which the history still has.
    inner.last_id.fetch_max(store.last_id()?, Ordering::SeqCst);
    let last = jobs.iter().map(|j| j.position).max().unwrap_or(0);
    inner.last_position.fetch_max(last, Ordering::SeqCst);
    let _ = inner.resolver.set(resolver);
    let _ = inner.store.set(Arc::new(store));
    if inner.policy.borrow().check(Operation::Persist).is_err() {
        // Not allowed to be kept any more, so what was is forgotten rather than carried on.
        if let Some(store) = inner.store.get() {
            store.remove_unfinished();
        }
        return Ok(Report { jobs: Vec::new(), problems });
    }
    let mut report = Report { jobs: Vec::new(), problems };
    let mut going = Vec::new();
    for saved in jobs {
        let id = saved.id;
        let paused = saved.state == JobState::Paused.name();
        let spec = saved.spec.clone();
        let state = if paused { JobState::Paused } else { JobState::Interrupted };
        lock(&inner.restored).insert(id, Restored { saved, state, why: None, opening: false });
        if let Some(s) = status(inner, id) {
            keep(inner, &s, None);
            audit(inner, &spec, &s, AuditAction::Restored);
        }
        tell(inner, id);
        report.jobs.push(id);
        if resume && !paused {
            going.push(id);
        }
    }
    for id in going {
        go_on(queue, id, false)?;
    }
    Ok(report)
}

/// Opens the job's places again and hands it to the queue. `trust` accepts places that are not the same ones.
pub(super) fn go_on(queue: &TransferQueue, id: JobId, trust: bool) -> Result<()> {
    let spec = {
        let mut all = lock(&queue.inner.restored);
        let r = all.get_mut(&id).ok_or_else(|| missing(id))?;
        if std::mem::replace(&mut r.opening, true) {
            return Ok(());
        }
        r.saved.spec.clone()
    };
    let queue = queue.clone();
    let runtime = queue.inner.runtime.clone();
    runtime.spawn(async move {
        match open(&queue.inner, &spec, trust).await {
            Ok((from, to)) => hand_over(&queue, id, from, to),
            Err(e) => {
                let state = match e {
                    Error::Auth(_) => JobState::AwaitingAuthentication,
                    _ => JobState::Interrupted,
                };
                set(&queue.inner, id, state, Some(e.to_string()));
            }
        }
    });
    Ok(())
}

type Places = (Arc<dyn FileSystem>, Arc<dyn FileSystem>);

async fn open(inner: &Inner, spec: &Spec, trust: bool) -> Result<Places> {
    let resolver =
        inner.resolver.get().ok_or_else(|| Error::Invalid("nothing can open its places again".into()))?;
    let from = resolver.resolve(&spec.from).await?;
    let to = resolver.resolve(&spec.to).await?;
    for (fs, place) in [(&from, &spec.from), (&to, &spec.to)] {
        if !trust && fs.identity() != place.identity {
            return Err(Error::Invalid(format!(
                "{} is not the same server or account as when this transfer was made",
                place.label
            )));
        }
    }
    Ok((from, to))
}

fn item(i: SavedItem) -> Item {
    let counted = if i.outcome == SavedOutcome::Copied { i.source.size } else { 0 };
    Item {
        from: i.from,
        to: i.to,
        source: i.source,
        outcome: match i.outcome {
            SavedOutcome::Waiting => Outcome::Waiting,
            SavedOutcome::Copied => Outcome::Copied,
            SavedOutcome::Skipped => Outcome::Skipped,
            SavedOutcome::Failed(why) => Outcome::Failed(why),
        },
        again: false,
        // Time has passed: something may be in the way by now.
        fresh: false,
        // How far it got is not known, so it is taken as written to and checked.
        target: i.target.map(|(path, existed, seen)| Target {
            path,
            existed,
            begun: true,
            direct: false,
            written: true,
            seen,
            placed: None,
        }),
        counted,
        claim: None,
        verification: i.verification,
    }
}

fn hand_over(queue: &TransferQueue, id: JobId, from: Arc<dyn FileSystem>, to: Arc<dyn FileSystem>) {
    let inner = &queue.inner;
    let (saved, paused) = {
        let mut all = lock(&inner.restored);
        // Cancelled while its places were being opened.
        let Some(r) = all.remove(&id) else { return };
        (r.saved, r.state == JobState::Paused && !r.opening)
    };
    let spec = saved.spec;
    let mut ends = (spec.from, spec.to);
    // Accepted as they are now, so the next restart compares with these.
    ends.0.identity = from.identity();
    ends.1.identity = to.identity();
    let request = TransferRequest {
        from,
        from_path: spec.from_path,
        to,
        to_path: spec.to_path,
        policy: spec.policy,
        preserve_dates: spec.preserve_dates,
    };
    let after = match spec.start {
        Start::After(id) => vec![id],
        // Those from before it that are still there.
        Start::AfterQueue => queue.waiting_ids().into_iter().filter(|other| *other < id).collect(),
        _ => Vec::new(),
    };
    let options = JobOptions {
        priority: saved.priority,
        verify: spec.verify,
        retry: spec.retry.map(Into::into),
        bandwidth: spec.bandwidth,
        move_source: spec.move_source,
        server_side_copy: spec.server_side_copy,
        ask_before_restart: spec.ask_before_restart,
        expected_destination: spec.expected_destination,
        endpoints: Some(ends),
        start: spec.start,
        quiet: spec.quiet,
        missed: spec.missed,
    };
    let job = queue.make(id, request, options, after, saved.position, true);
    if paused {
        job.control.send_replace(Control::Pause);
    }
    if saved.planned {
        let items: Vec<Item> = saved.items.into_iter().map(item).collect();
        let sum = |f: fn(&Item) -> u64| items.iter().map(f).fold(0u64, u64::saturating_add);
        *job.data() = Data {
            planned: true,
            bytes: sum(|i| i.counted),
            total_bytes: sum(|i| if i.outcome == Outcome::Skipped { 0 } else { i.source.size }),
            items,
            ..Data::default()
        };
    }
    inner.keep_job(&job);
    queue.begin(job);
}

impl TransferQueue {
    /// Removes the hidden unfinished files a job from before the restart left at its destination, once its
    /// places open and are the same ones. Files that are whole, and those of anyone else, stay.
    /// How many were removed.
    pub async fn remove_restored_partials(&self, id: JobId) -> Result<usize> {
        let (spec, paths) = {
            let all = lock(&self.inner.restored);
            let r = all.get(&id).ok_or_else(|| missing(id))?;
            let half = r.saved.items.iter().filter(|i| i.outcome != SavedOutcome::Copied);
            let paths: Vec<String> = half.filter_map(|i| i.target.as_ref().map(|t| t.0.clone())).collect();
            (r.saved.spec.clone(), paths)
        };
        let (_, to) = open(&self.inner, &spec, false).await?;
        let mut removed = 0;
        for path in paths {
            // Held by someone means it is being written now, and not ours.
            let Ok(_held) = self.keep(to.as_ref(), &path) else { continue };
            match to.remove(&partial_path(&path), false).await {
                Ok(()) => removed += 1,
                Err(Error::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(removed)
    }
}
