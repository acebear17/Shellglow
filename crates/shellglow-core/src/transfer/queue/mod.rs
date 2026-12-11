// SPDX-License-Identifier: GPL-3.0-only
//! Copies files and folders between any two file systems, a few at a time.

mod across;
pub(crate) mod compare;
mod edit;
#[cfg(test)]
mod tests;
mod work;

pub use compare::{Change, Difference, compare_folders};
pub use edit::{EditEvent, EditSession};

use crate::fs::{Entry, FileSystem};
use crate::{Error, Result};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, broadcast, oneshot, watch};
use tokio::time::Instant;

pub type JobId = u64;

/// How much is read and written at once.
pub const CHUNK: usize = 256 * 1024;
/// Progress is told at most ten times a second.
const BEAT: Duration = Duration::from_millis(100);
const MAX_PARALLEL: usize = 32;

/// What to do when the file is already there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictPolicy {
    #[default]
    Ask,
    Overwrite,
    Skip,
    /// Keep both: the new one becomes `name (1).txt`.
    Rename,
    /// Continue where an earlier copy stopped.
    Resume,
    /// Overwrite only when the source has a later date.
    OnlyNewer,
}

/// The answer to a [`Conflict`]. [`ConflictPolicy::Ask`] as an answer means skip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConflictAnswer {
    pub policy: ConflictPolicy,
    /// Use this for the rest of the job too.
    pub for_all: bool,
}

#[derive(Clone)]
pub struct TransferRequest {
    pub from: Arc<dyn FileSystem>,
    pub from_path: String,
    pub to: Arc<dyn FileSystem>,
    /// The full path of the copy, its name included.
    pub to_path: String,
    pub policy: ConflictPolicy,
    pub preserve_dates: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Paused,
    /// Needs an answer to a conflict.
    Waiting,
    Done,
    /// Nothing had to be copied.
    Skipped,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Skipped | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct JobStatus {
    pub id: JobId,
    pub state: JobState,
    pub from: String,
    pub to: String,
    pub from_label: String,
    pub to_label: String,
    /// The file being copied now.
    pub current: String,
    pub bytes: u64,
    pub total_bytes: u64,
    pub files_done: usize,
    pub files_total: usize,
    pub files_skipped: usize,
    pub files_failed: usize,
    /// Bytes per second.
    pub speed: u64,
    pub eta: Option<Duration>,
    /// The first problem, when there is one.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Waiting,
    Copied,
    Skipped,
    Failed(String),
}

/// What happened to one file of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileResult {
    pub from: String,
    pub to: String,
    pub outcome: Outcome,
}

/// A file that is already there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub job: JobId,
    pub from: String,
    pub to: String,
    pub new: Entry,
    pub existing: Entry,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferEvent {
    Changed(JobStatus),
    /// Answer with [`TransferQueue::answer`].
    Conflict(Conflict),
    Removed(JobId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Run,
    Pause,
    Cancel,
}

/// Where a file is being written, so that cancelling can clean up.
#[derive(Clone)]
struct Target {
    path: String,
    existed: bool,
    /// Something was written to it, so what is there now is ours to continue.
    written: bool,
}

struct Item {
    from: String,
    to: String,
    source: Entry,
    outcome: Outcome,
    /// The folder it goes into was made by this job, so nothing can be in the way.
    fresh: bool,
    target: Option<Target>,
    /// How much of it is in the job's byte count.
    counted: u64,
    /// Keeps other jobs from writing the same file while this one does.
    claim: Option<work::Claim>,
}

#[derive(Default)]
struct Data {
    started: bool,
    planned: bool,
    over: Option<JobState>,
    waiting: bool,
    items: Vec<Item>,
    problems: Vec<(String, String)>,
    current: String,
    bytes: u64,
    total_bytes: u64,
    moved: u64,
    speed: f64,
    beat: Option<(Instant, u64)>,
    standing: Option<ConflictPolicy>,
    answer: Option<oneshot::Sender<ConflictAnswer>>,
    /// The conflict waiting for that answer.
    question: Option<Conflict>,
}

struct Job {
    id: JobId,
    request: TransferRequest,
    control: watch::Sender<Control>,
    asking: tokio::sync::Mutex<()>,
    next: AtomicUsize,
    data: Mutex<Data>,
}

struct Inner {
    runtime: Handle,
    jobs: Mutex<BTreeMap<JobId, Arc<Job>>>,
    last_id: AtomicU64,
    slots: Arc<Semaphore>,
    parallel: AtomicUsize,
    events: broadcast::Sender<TransferEvent>,
    /// The files being written now, by the place's identity and path.
    busy: Arc<Mutex<HashSet<(String, String)>>>,
    /// Where the lock files that keep other processes off those files are.
    claims: OnceLock<PathBuf>,
}

/// The queue. Cloning gives another handle to the same queue.
#[derive(Clone)]
pub struct TransferQueue {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Job {
    fn data(&self) -> MutexGuard<'_, Data> {
        lock(&self.data)
    }

    fn status(&self) -> JobStatus {
        let control = *self.control.borrow();
        let d = self.data();
        let state = match d.over {
            Some(state) => state,
            None if control == Control::Pause => JobState::Paused,
            None if d.waiting => JobState::Waiting,
            None if d.started => JobState::Running,
            None => JobState::Queued,
        };
        let count = |f: fn(&Outcome) -> bool| d.items.iter().filter(|i| f(&i.outcome)).count();
        let files_skipped = count(|o| *o == Outcome::Skipped);
        let first_failed = d.items.iter().find_map(|i| match &i.outcome {
            Outcome::Failed(why) => Some(format!("{}: {why}", i.from)),
            _ => None,
        });
        let first_problem = d.problems.first().map(|(path, why)| format!("{path}: {why}"));
        let moving = state == JobState::Running && d.speed >= 1.0;
        let left = d.total_bytes.saturating_sub(d.bytes);
        JobStatus {
            id: self.id,
            state,
            from: self.request.from_path.clone(),
            to: self.request.to_path.clone(),
            from_label: self.request.from.label(),
            to_label: self.request.to.label(),
            current: if state.is_over() { String::new() } else { d.current.clone() },
            bytes: d.bytes,
            total_bytes: d.total_bytes,
            files_done: count(|o| *o == Outcome::Copied),
            files_total: d.items.len().saturating_sub(files_skipped),
            files_skipped,
            files_failed: count(|o| matches!(o, Outcome::Failed(_))) + d.problems.len(),
            speed: if moving { d.speed as u64 } else { 0 },
            eta: moving.then(|| Duration::from_secs((left as f64 / d.speed) as u64)),
            error: first_problem.or(first_failed),
        }
    }

    fn is_over(&self) -> bool {
        self.data().over.is_some()
    }
}

impl Inner {
    /// Tells everybody how a job is doing; unless it matters now, at most once per beat.
    fn tell(&self, job: &Job, now: bool) {
        {
            let mut d = job.data();
            let time = Instant::now();
            let (last, moved) = *d.beat.get_or_insert((time, 0));
            let passed = time.duration_since(last);
            if passed >= BEAT {
                let rate = d.moved.saturating_sub(moved) as f64 / passed.as_secs_f64();
                d.speed = if d.speed < 1.0 { rate } else { d.speed * 0.7 + rate * 0.3 };
                d.beat = Some((time, d.moved));
            } else if !now {
                return;
            }
        }
        let _ = self.events.send(TransferEvent::Changed(job.status()));
    }
}

impl TransferQueue {
    /// Copies up to `parallel` files at a time on the given runtime.
    pub fn new(parallel: usize, runtime: Handle) -> Self {
        let parallel = parallel.clamp(1, MAX_PARALLEL);
        Self {
            inner: Arc::new(Inner {
                runtime,
                jobs: Mutex::default(),
                last_id: AtomicU64::new(0),
                slots: Arc::new(Semaphore::new(parallel)),
                claims: OnceLock::new(),
                parallel: AtomicUsize::new(parallel),
                events: broadcast::channel(1024).0,
                busy: Arc::default(),
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.inner.events.subscribe()
    }

    /// Changes how many files are copied at a time.
    pub fn set_parallel(&self, parallel: usize) {
        let new = parallel.clamp(1, MAX_PARALLEL);
        let old = self.inner.parallel.swap(new, Ordering::SeqCst);
        if new > old {
            self.inner.slots.add_permits(new - old);
        } else if new < old {
            let slots = self.inner.slots.clone();
            let gone = u32::try_from(old - new).unwrap_or(1);
            // Running copies finish first.
            self.inner.runtime.spawn(async move {
                if let Ok(permits) = slots.acquire_many(gone).await {
                    permits.forget();
                }
            });
        }
    }

    /// Holds destinations against other Shellglow processes too, through lock files in `folder`. The first
    /// call counts.
    pub fn claim_across(&self, folder: PathBuf) {
        let _ = self.inner.claims.set(folder);
    }

    /// Adds a job at the end of the queue.
    /// Keeps `path` for one writer from outside the queue, as a queued file does; refused while something else
    /// is writing it.
    pub(crate) fn keep(&self, fs: &dyn FileSystem, path: &str) -> Result<work::Claim> {
        work::keep(&self.inner, fs, path)
    }

    pub fn add(&self, request: TransferRequest) -> JobId {
        let id = self.inner.last_id.fetch_add(1, Ordering::SeqCst) + 1;
        let job = Arc::new(Job {
            id,
            request,
            control: watch::channel(Control::Run).0,
            asking: tokio::sync::Mutex::default(),
            next: AtomicUsize::new(0),
            data: Mutex::default(),
        });
        lock(&self.inner.jobs).insert(id, job.clone());
        self.inner.tell(&job, true);
        self.inner.runtime.spawn(work::run(self.inner.clone(), job));
        id
    }

    fn job(&self, id: JobId) -> Result<Arc<Job>> {
        lock(&self.inner.jobs).get(&id).cloned().ok_or_else(|| Error::NotFound(format!("transfer {id}")))
    }

    fn set_control(&self, id: JobId, control: Control) -> Result<()> {
        let job = self.job(id)?;
        if job.is_over() {
            return Ok(());
        }
        job.control.send_modify(|c| {
            if *c != Control::Cancel {
                *c = control;
            }
        });
        self.inner.tell(&job, true);
        Ok(())
    }

    /// Stops after the piece being copied now. The place it reached is kept.
    pub fn pause(&self, id: JobId) -> Result<()> {
        self.set_control(id, Control::Pause)
    }
    pub fn resume(&self, id: JobId) -> Result<()> {
        self.set_control(id, Control::Run)
    }
    /// Stops now and removes the unfinished file.
    pub fn cancel(&self, id: JobId) -> Result<()> {
        self.set_control(id, Control::Cancel)
    }

    /// Runs a failed or cancelled job again. Finished files are kept, half-copied ones continued.
    pub fn retry(&self, id: JobId) -> Result<()> {
        let job = self.job(id)?;
        {
            let mut d = job.data();
            if !matches!(d.over, Some(JobState::Failed | JobState::Cancelled)) {
                return Ok(());
            }
            d.over = None;
            d.beat = None;
            d.speed = 0.0;
            if !d.problems.is_empty() {
                // Some folders could not be read: look again at what there is to copy.
                d.problems.clear();
                d.planned = false;
            }
            for item in &mut d.items {
                if matches!(item.outcome, Outcome::Failed(_)) {
                    item.outcome = Outcome::Waiting;
                }
            }
        }
        job.next.store(0, Ordering::SeqCst);
        job.control.send_replace(Control::Run);
        self.inner.tell(&job, true);
        self.inner.runtime.spawn(work::run(self.inner.clone(), job));
        Ok(())
    }

    /// Answers the job's open conflict.
    pub fn answer(&self, id: JobId, answer: ConflictAnswer) -> Result<()> {
        if let Some(open) = self.job(id)?.data().answer.take() {
            let _ = open.send(answer);
        }
        Ok(())
    }

    /// The conflicts waiting for an answer. Events can be missed (a slow listener loses the oldest), so a
    /// front end that lagged asks here.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        jobs.iter().filter_map(|j| j.data().question.clone()).collect()
    }

    pub fn status(&self, id: JobId) -> Result<JobStatus> {
        Ok(self.job(id)?.status())
    }

    /// Every job, oldest first.
    pub fn jobs(&self) -> Vec<JobStatus> {
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        jobs.iter().map(|j| j.status()).collect()
    }

    /// What happened to each file of a job, folders that could not be read included.
    pub fn results(&self, id: JobId) -> Result<Vec<FileResult>> {
        let job = self.job(id)?;
        let d = job.data();
        let problems = d.problems.iter().map(|(path, why)| FileResult {
            from: path.clone(),
            to: String::new(),
            outcome: Outcome::Failed(why.clone()),
        });
        let items = d.items.iter().map(|i| FileResult {
            from: i.from.clone(),
            to: i.target.as_ref().map_or_else(|| i.to.clone(), |t| t.path.clone()),
            outcome: i.outcome.clone(),
        });
        Ok(problems.chain(items).collect())
    }

    /// Takes jobs that are over off the list. What failed jobs left half-written can no longer be continued,
    /// so it is removed.
    pub fn clear_finished(&self) {
        let gone: Vec<Arc<Job>> = {
            let mut jobs = lock(&self.inner.jobs);
            let gone = jobs.values().filter(|j| j.is_over()).cloned().collect::<Vec<_>>();
            for job in &gone {
                jobs.remove(&job.id);
            }
            gone
        };
        for job in gone {
            let _ = self.inner.events.send(TransferEvent::Removed(job.id));
            let unfinished: Vec<usize> = {
                let d = job.data();
                let half = |i: &Item| matches!(i.outcome, Outcome::Failed(_)) && i.target.is_some();
                d.items.iter().enumerate().filter(|(_, i)| half(i)).map(|(n, _)| n).collect()
            };
            if !unfinished.is_empty() {
                let inner = self.inner.clone();
                self.inner.runtime.spawn(async move {
                    for index in unfinished {
                        work::clean_up(&inner, &job, index).await;
                    }
                });
            }
        }
    }
}
