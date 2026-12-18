// SPDX-License-Identifier: GPL-3.0-only
//! Putting the queue back after a restart or a crash (ADR 0050).
//!
//! Nothing goes on by itself unless the app says so: jobs come back interrupted, without their places. Going on
//! opens both places again, checks that they are the ones the job was made for, and only then hands the job to
//! the queue, where each half-copied file is checked against its source before anything is added to it.

use super::persist::{Counts, QueueStore, SavedItem, SavedJob, SavedOutcome, Spec};
use super::schedule::Start;
use super::work::owns;
use super::{
    AuditAction, AuditRecord, Control, Data, EndpointResolver, Inner, Item, Job, JobId, JobOptions, JobState,
    JobStatus, Outcome, Target, TransferEvent, TransferQueue, TransferRequest, VerificationCounts, lock,
};
use crate::fs::FileSystem;
use crate::transfer::local::partial_path;
use crate::transfer::policy::Operation;
use crate::words::{self, fill, say};
use crate::{Error, Result};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// A job from disk whose places are not open yet.
pub struct Restored {
    saved: SavedJob,
    state: JobState,
    /// Why it waits.
    why: Option<String>,
    /// Its places are being opened now, which goes on whatever is asked of the job meanwhile: what it is to do
    /// then is `state`, as it was asked last.
    opening: bool,
    /// Places that are not the same ones are taken as they are: a person said so.
    trust: bool,
    /// Its places opened last time, but one of them is not the server or account the job was made for: going on
    /// needs a person to say so ([`TransferQueue::resume_anyway`]).
    changed: bool,
}

/// What came back from disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub jobs: Vec<JobId>,
    /// Jobs that could not be read, and why.
    pub problems: Vec<String>,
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
        files_failed: count(|o| matches!(o, SavedOutcome::Failed { again: false, .. })),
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
        problems: 0,
        question: None,
        asks: None,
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
        inner.note_changed(id);
        let _ = inner.events.send(TransferEvent::Changed(s));
    }
}

/// Writes down how a job is. To be called while the list is held, so what is on disk is what was true last.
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

/// Changes a job that is still on the list, and writes it down; false when it isn't there any more.
fn change(inner: &Inner, id: JobId, change: impl FnOnce(&mut Restored)) -> bool {
    {
        let mut all = lock(&inner.restored);
        let Some(r) = all.get_mut(&id) else { return false };
        change(r);
        keep(inner, &describe(r), None);
    }
    tell(inner, id);
    true
}

/// False when there is no such job here.
pub(super) fn pause(inner: &Inner, id: JobId) -> bool {
    change(inner, id, |r| {
        r.state = JobState::Paused;
        r.why = None;
    })
}

/// False when there is no such job here.
pub(super) fn set_bandwidth(inner: &Inner, id: JobId, bytes_per_second: u64) -> bool {
    let mut all = lock(&inner.restored);
    let Some(r) = all.get_mut(&id) else { return false };
    r.saved.spec.bandwidth = bytes_per_second;
    if let Some(store) = inner.store.get() {
        store.put_spec(id, r.saved.spec.clone());
    }
    true
}

/// Writes every job here down whole.
pub(super) fn keep_all(inner: &Inner, store: &QueueStore) {
    for r in lock(&inner.restored).values() {
        store.put_job(SavedJob { state: r.state.name().into(), ..r.saved.clone() });
    }
}

/// Takes the job off the list; false when it isn't there. What it left half-written stays where it is: its places
/// are not open, and may not be the same ones any more. [`TransferQueue::remove_restored_partials`] removes it on
/// request.
pub(super) fn cancel(inner: &Inner, id: JobId) -> bool {
    let (r, s) = {
        let mut all = lock(&inner.restored);
        let Some(r) = all.remove(&id) else { return false };
        let mut s = describe(&r);
        s.state = JobState::Cancelled;
        keep(inner, &s, Some(inner.now()));
        (r, s)
    };
    audit(inner, &r.saved.spec, &s, AuditAction::Cancelled);
    inner.over.send_modify(|n| *n = n.wrapping_add(1));
    inner.note_removed(id);
    let _ = inner.events.send(TransferEvent::Changed(s));
    let _ = inner.events.send(TransferEvent::Removed(id));
    true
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
    let (jobs, problems) = store.unfinished()?;
    let old = store.last_id()?;
    let keeping = lock(&inner.keeping);
    if inner.store.get().is_some() {
        return Err(Error::Invalid(say("the queue is kept in a file already")));
    }
    if lock(&inner.jobs).keys().next().is_some_and(|first| *first <= old) {
        // Jobs were added before this file could be opened, with numbers its own jobs and history have.
        return Err(Error::Store(say("there are transfers already; they are kept from the next start on")));
    }
    // New jobs never take the number of an old one, which the history still has.
    inner.last_id.fetch_max(old, Ordering::SeqCst);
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
    // What was added before there was a file to keep it in.
    queue.keep_all(&keeping);
    drop(keeping);
    let mut report = Report { jobs: Vec::new(), problems };
    let mut going = Vec::new();
    for saved in jobs {
        let id = saved.id;
        let paused = saved.state == JobState::Paused.name();
        let spec = saved.spec.clone();
        let state = if paused { JobState::Paused } else { JobState::Interrupted };
        lock(&inner.restored)
            .insert(id, Restored { saved, state, why: None, opening: false, trust: false, changed: false });
        change(inner, id, |_| {});
        if let Some(s) = status(inner, id) {
            audit(inner, &spec, &s, AuditAction::Restored);
        }
        report.jobs.push(id);
        if resume && !paused {
            going.push(id);
        }
    }
    for id in going {
        go_on(queue, id, false);
    }
    Ok(report)
}

/// Opens the job's places again and hands it to the queue. `trust` accepts places that are not the same ones.
/// False when there is no such job here.
pub(super) fn go_on(queue: &TransferQueue, id: JobId, trust: bool) -> bool {
    let mut opening = false;
    let here = change(&queue.inner, id, |r| {
        // Whatever was asked before, it is to run now.
        r.state = JobState::Interrupted;
        r.why = None;
        r.trust |= trust;
        r.changed = false;
        opening = std::mem::replace(&mut r.opening, true);
    });
    if !here || opening {
        return here;
    }
    let queue = queue.clone();
    let runtime = queue.inner.runtime.clone();
    runtime.spawn(async move {
        loop {
            let asked = lock(&queue.inner.restored).get(&id).map(|r| (r.saved.spec.clone(), r.trust));
            // Cancelled meanwhile.
            let Some((spec, trust)) = asked else { return };
            let (why, changed) = match open(&queue.inner, &spec, trust).await {
                Ok((from, to)) => return hand_over(&queue, id, from, to),
                Err(Opened::Changed(e)) => (e, true),
                Err(Opened::Failed(e)) => (e, false),
            };
            let mut once_more = false;
            change(&queue.inner, id, |r| {
                // Somebody said meanwhile that the places are right as they are.
                once_more = r.trust && !trust;
                r.opening = once_more;
                if !once_more && r.state != JobState::Paused {
                    r.state = match why {
                        Error::Auth(_) => JobState::AwaitingAuthentication,
                        _ => JobState::Interrupted,
                    };
                }
                r.why = (!once_more).then(|| words::plain(&why));
                r.changed = changed && !once_more;
                if !once_more {
                    r.trust = false;
                }
            });
            if !once_more {
                return;
            }
        }
    });
    true
}

type Places = (Arc<dyn FileSystem>, Arc<dyn FileSystem>);

/// Why a job's places could not be taken.
enum Opened {
    /// They opened, but one is not the server or account the job was made for.
    Changed(Error),
    Failed(Error),
}

impl From<Opened> for Error {
    fn from(o: Opened) -> Self {
        match o {
            Opened::Changed(e) | Opened::Failed(e) => e,
        }
    }
}

async fn open(inner: &Inner, spec: &Spec, trust: bool) -> std::result::Result<Places, Opened> {
    let resolver = inner
        .resolver
        .get()
        .ok_or_else(|| Opened::Failed(Error::Invalid(say("nothing can open its places again"))))?;
    let from = resolver.resolve(&spec.from).await.map_err(Opened::Failed)?;
    let to = resolver.resolve(&spec.to).await.map_err(Opened::Failed)?;
    for (fs, place) in [(&from, &spec.from), (&to, &spec.to)] {
        if !trust && fs.identity() != place.identity {
            return Err(Opened::Changed(Error::Invalid(fill(
                "{} is not the same server or account as when this transfer was made",
                &[&place.label],
            ))));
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
            // It was to be tried again by itself, and now it is.
            SavedOutcome::Failed { again: true, .. } => Outcome::Waiting,
            SavedOutcome::Failed { why, again: false } => Outcome::Failed(why),
        },
        again: false,
        // Time has passed: something may be in the way by now.
        fresh: false,
        // How far it got is not known, so it is taken as written to and checked.
        target: i.target.map(|t| Target {
            path: t.path,
            existed: t.existed,
            begun: true,
            direct: false,
            written: true,
            seen: t.seen,
            placed: None,
            left: t.left,
        }),
        counted,
        claim: None,
        verification: i.verification,
    }
}

fn hand_over(queue: &TransferQueue, id: JobId, from: Arc<dyn FileSystem>, to: Arc<dyn FileSystem>) {
    let inner = &queue.inner;
    let job = {
        let keeping = lock(&inner.keeping);
        // Held until the job is in the queue: whoever looks finds it in one of the two, or in both.
        let mut all = lock(&inner.restored);
        // Cancelled while its places were being opened.
        let Some(r) = all.remove(&id) else { return };
        let job = to_job(queue, r, from, to);
        lock(&inner.jobs).insert(id, job.clone());
        inner.keep_job_now(&job, &keeping);
        job
    };
    queue.start(job);
}

fn to_job(
    queue: &TransferQueue,
    restored: Restored,
    from: Arc<dyn FileSystem>,
    to: Arc<dyn FileSystem>,
) -> Arc<Job> {
    let (saved, paused) = (restored.saved, restored.state == JobState::Paused);
    let id = saved.id;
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
    let after = spec.after;
    let options = JobOptions {
        priority: saved.priority,
        verify: spec.verify,
        retry: spec.retry.map(Into::into),
        bandwidth: spec.bandwidth,
        move_source: spec.move_source,
        server_side_copy: spec.server_side_copy,
        ask_before_restart: spec.ask_before_restart,
        expected_destination: spec.expected_destination,
        expected_source: spec.expected_source,
        copy_links: spec.copy_links,
        endpoints: Some(ends),
        start: spec.start,
        quiet: spec.quiet,
        missed: spec.missed,
    };
    let job = queue.make(id, request, options, after, saved.position, true);
    if paused {
        job.control.send_replace(Control::Pause);
    }
    {
        let items: Vec<Item> = saved.items.into_iter().map(item).collect();
        let sum = |f: fn(&Item) -> u64| items.iter().map(f).fold(0u64, u64::saturating_add);
        *job.data() = Data {
            planned: saved.planned,
            attempts: saved.attempts,
            begun: saved.attempts > 0,
            bytes: sum(|i| i.counted),
            total_bytes: sum(|i| if i.outcome == Outcome::Skipped { 0 } else { i.source.size }),
            items,
            ..Data::default()
        };
    }
    job
}

impl TransferQueue {
    /// Whether the job came back from before a restart and waits for its places to be opened again.
    pub fn is_restored(&self, id: JobId) -> bool {
        lock(&self.inner.restored).contains_key(&id)
    }

    /// Whether the job came back from before a restart and one of its places is no longer the server or account
    /// it was made for. Only a person can let it go on then ([`TransferQueue::resume_anyway`]).
    pub fn place_changed(&self, id: JobId) -> bool {
        lock(&self.inner.restored).get(&id).is_some_and(|r| r.changed)
    }

    /// Removes the hidden unfinished files a job from before the restart left at its destination, once its
    /// places open and are the same ones. Files that are whole stay, and so do those that can't be shown to be from
    /// this job.
    /// How many were removed.
    pub async fn remove_restored_partials(&self, id: JobId) -> Result<usize> {
        let (spec, items) = {
            let all = lock(&self.inner.restored);
            let r = all.get(&id).ok_or_else(|| missing(id))?;
            let half = r.saved.items.iter().filter(|i| i.outcome != SavedOutcome::Copied);
            let items: Vec<_> = half.filter_map(|i| Some((i.from.clone(), i.target.clone()?))).collect();
            (r.saved.spec.clone(), items)
        };
        let (from, to) = open(&self.inner, &spec, false).await?;
        let mut removed = 0;
        for (source, target) in items {
            // Held by someone means it is being written now, and not ours.
            let Ok(_held) = self.keep(to.as_ref(), &target.path) else { continue };
            let partial = partial_path(&target.path);
            let found = match to.stat(&partial).await {
                Ok(found) => found,
                Err(Error::NotFound(_)) => continue,
                Err(e) => return Err(e),
            };
            // Nobody held it while the app was closed, so it has to show itself whose it is.
            let source = (from.as_ref(), source.as_str());
            if !owns(source, to.as_ref(), &partial, &found, target.left.as_ref()).await? {
                continue;
            }
            match to.discard_unfinished(&target.path).await {
                Ok(()) => removed += 1,
                Err(Error::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(removed)
    }
}
