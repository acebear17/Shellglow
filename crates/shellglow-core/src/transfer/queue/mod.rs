// SPDX-License-Identifier: GPL-3.0-only
//! Copies files and folders between any two places, a few at a time (ADRs 0050 to 0053).
//!
//! A job is one file or folder and everything in it. Every file of it is settled on its own: claimed against
//! every other writer (this process, and other Shellglow processes through [`TransferQueue::claim_across`]),
//! continued only where the bytes already there are provably the source's, written beside what it replaces and put
//! in place only when whole, and checked afterwards as asked. What may start, how fast, and whether policy allows
//! it, are decided before each file and looked at again between pieces, so a change applies to jobs already
//! queued, running or restored.

mod across;
pub(crate) use across::{open as open_lock, prepared as prepared_for_locks};
mod edit;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod engine_tests;
pub mod limit;
pub mod persist;
pub mod restore;
pub mod schedule;
pub mod slots;
#[cfg(test)]
mod tests;
mod work;

pub use edit::{
    EditConflict, EditConflictKind, EditEvent, EditInfo, EditManager, EditManagerEvent, EditResolution,
    EditSession, EditState, UnsentEdits, clear_left_edits,
};
pub use limit::{Bandwidth, Direction};
pub use persist::{EndpointRef, EndpointResolver, HistoryEntry, QueueStore};
pub use schedule::{Missed, QuietPeriod, Start};
pub use slots::Concurrency;

use crate::access::clock::{Clock, SystemClock};
use crate::fs::{Entry, FileSystem, VersionToken};
use crate::transfer::policy::{Operation, TransferPolicy, direction};
use crate::transfer::verify::{Verification, VerifyPolicy};
use crate::words::fill;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use slots::{Order, Slots, Ticket};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::{broadcast, oneshot, watch};
use tokio::time::Instant;

pub type JobId = u64;

/// How much is read and written at once.
pub const CHUNK: usize = 256 * 1024;
/// Progress is told at most ten times a second.
const BEAT: Duration = Duration::from_millis(100);
const MAX_PARALLEL: usize = 32;
/// Bytes already copied that would be thrown away by starting over are asked about from here up.
const ASK_BEFORE_RESTART: u64 = 16 * 1024 * 1024;

/// What to do when the file is already there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictPolicy {
    #[default]
    Ask,
    Overwrite,
    Skip,
    /// Keep both: the new one becomes `name (1).txt`.
    Rename,
    /// Continue where an earlier copy stopped, when what is there is provably its beginning.
    Resume,
    /// Overwrite only when the source has a later date.
    OnlyNewer,
    /// Overwrite only when the size or the date differs.
    OnlyDifferent,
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

/// Trying again by itself after a failure that another try may get past (a lost connection, say; never a
/// refusal or a full disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// How many tries in all; 0 and 1 are a single one.
    pub attempts: u32,
    /// The wait before the second try; each one after waits twice as long.
    pub base: Duration,
    pub longest: Duration,
    /// No new try begins this long after the first one did.
    pub window: Option<Duration>,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self { attempts: 1, base: Duration::from_secs(2), longest: Duration::from_secs(5 * 60), window: None }
    }
}

impl RetryPolicy {
    /// The wait before try number `next` (the second is 2).
    pub fn delay(&self, next: u32) -> Duration {
        let doubled = 2u32.saturating_pow(next.saturating_sub(2).min(30));
        self.base.saturating_mul(doubled).min(self.longest)
    }
}

/// Everything about a job beyond what is copied where.
#[derive(Clone, Debug)]
pub struct JobOptions {
    /// Higher goes first.
    pub priority: i32,
    /// How each copy is checked; policy may ask for more.
    pub verify: VerifyPolicy,
    /// `None` is the queue's usual one.
    pub retry: Option<RetryPolicy>,
    /// Bytes per second for this job; 0 is no limit of its own.
    pub bandwidth: u64,
    /// Removes each source file once its copy is in place and checked as asked. Source folders stay.
    pub move_source: bool,
    /// Lets the server copy a new file itself when both ends are one place that can.
    pub server_side_copy: bool,
    /// From this many bytes up, starting a half-copied file over is asked about first
    /// ([`TransferEvent::ResumeQuestion`]); below, it just starts over. 0 always asks.
    pub ask_before_restart: u64,
    /// The version of the one file that may be replaced: any other one there is left alone.
    pub expected_destination: Option<VersionToken>,
    /// The version of the one file that may replace another: with any other one, nothing is replaced.
    pub expected_source: Option<VersionToken>,
    /// Copies the links to files that a folder holds, as the files they lead to. Without it they are left out, and
    /// the job says so: whoever may have the folder may not have what its links lead to.
    pub copy_links: bool,
    /// Names for the two places by which the app finds them again after a restart. Without them, the names the
    /// places give themselves ([`FileSystem::endpoint`]) are used; with neither, the job ends with the app.
    pub endpoints: Option<(EndpointRef, EndpointRef)>,
    pub start: Start,
    pub quiet: Vec<QuietPeriod>,
    pub missed: Missed,
}

impl Default for JobOptions {
    fn default() -> Self {
        Self {
            priority: 0,
            verify: VerifyPolicy::Never,
            retry: None,
            bandwidth: 0,
            move_source: false,
            server_side_copy: true,
            ask_before_restart: ASK_BEFORE_RESTART,
            expected_destination: None,
            expected_source: None,
            copy_links: true,
            endpoints: None,
            start: Start::Now,
            quiet: Vec::new(),
            missed: Missed::RunLate,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobState {
    /// Waiting for its turn, its start time or its next try.
    Queued,
    /// Looking at what there is to copy.
    Preparing,
    Running,
    Paused,
    /// Stopped by a restart or a crash; it goes on with [`TransferQueue::resume`].
    Interrupted,
    /// A person has to sign in to one of the two places first.
    AwaitingAuthentication,
    /// Needs an answer: to a [`Conflict`] or to a [`ResumeQuestion`].
    AwaitingConflictResolution,
    /// Company policy does not allow it now; it goes on by itself if that changes.
    AwaitingPolicyApproval,
    /// Reading copies back to check them.
    Verifying,
    /// Putting whole files in place.
    Finalising,
    Completed,
    /// Nothing had to be copied.
    Skipped,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Skipped | Self::Failed | Self::Cancelled)
    }
    /// Files are being moved, checked or put in place now.
    pub fn is_moving(self) -> bool {
        matches!(self, Self::Running | Self::Verifying | Self::Finalising)
    }
    /// The name kept on disk and in the audit record.
    pub fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Preparing => "preparing",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Interrupted => "interrupted",
            Self::AwaitingAuthentication => "awaiting-authentication",
            Self::AwaitingConflictResolution => "awaiting-conflict-resolution",
            Self::AwaitingPolicyApproval => "awaiting-policy-approval",
            Self::Verifying => "verifying",
            Self::Finalising => "finalising",
            Self::Completed => "completed",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// How the checks of a job's files came out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VerificationCounts {
    /// Read back and hashed, and the same.
    pub verified: usize,
    /// Only the sizes were compared.
    pub size_only: usize,
    pub failed: usize,
    pub unsupported: usize,
    pub inconclusive: usize,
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
    /// Bytes per second over all the time it has been moving.
    pub average_speed: u64,
    pub eta: Option<Duration>,
    /// The first problem, when there is one, or why it waits.
    pub error: Option<String>,
    pub priority: i32,
    /// Its place in the queue; lower goes first.
    pub position: i64,
    /// Tries so far, the first one included.
    pub attempts: u32,
    /// How long until it tries again by itself.
    pub next_try: Option<Duration>,
    /// When it is meant to start, in seconds since 1970.
    pub starts_at: Option<i64>,
    pub verification: VerificationCounts,
    /// Those of `files_failed` that are folders, or names in one, and so in none of the other counts.
    pub problems: usize,
    /// The number of the question it waits with, for [`TransferQueue::reply`]; each new one has its own.
    pub question: Option<u64>,
    /// That question.
    pub asks: Option<Box<Asked>>,
}

impl JobStatus {
    /// From 0 to 100.
    pub fn percent(&self) -> f32 {
        if self.total_bytes == 0 {
            if self.state.is_over() { 100.0 } else { 0.0 }
        } else {
            (self.bytes as f64 / self.total_bytes as f64 * 100.0).clamp(0.0, 100.0) as f32
        }
    }
    pub fn remaining_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.bytes)
    }
    pub fn files_remaining(&self) -> usize {
        let failed = self.files_failed.saturating_sub(self.problems);
        self.files_total.saturating_sub(self.files_done).saturating_sub(failed)
    }
}

/// Which jobs to show. Empty parts let everything through.
#[derive(Clone, Debug, Default)]
pub struct JobFilter {
    pub states: Vec<JobState>,
    /// In a path or a place's name, in any letter case.
    pub text: String,
    /// The label of either place.
    pub place: Option<String>,
}

impl JobFilter {
    fn takes(&self, s: &JobStatus) -> bool {
        let text = self.text.to_lowercase();
        let holds = |t: &str| t.to_lowercase().contains(&text);
        (self.states.is_empty() || self.states.contains(&s.state))
            && (text.is_empty() || [&s.from, &s.to, &s.from_label, &s.to_label].into_iter().any(|t| holds(t)))
            && self.place.as_ref().is_none_or(|p| *p == s.from_label || *p == s.to_label)
    }
}

/// The whole queue at a glance.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueStatistics {
    /// How many jobs are in each state, in the order of [`JobState`].
    pub jobs: BTreeMap<&'static str, usize>,
    pub bytes: u64,
    pub total_bytes: u64,
    pub files_done: usize,
    pub files_failed: usize,
    pub files_remaining: usize,
    /// Bytes per second of everything together.
    pub speed: u64,
    pub eta: Option<Duration>,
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
    /// How its copy was checked, once it was.
    pub verification: Option<Verification>,
}

/// Something that is already there: a file where a file goes, or a file and a folder that can't both have the name.
/// A folder there is only ever kept, whatever the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub job: JobId,
    pub from: String,
    pub to: String,
    pub new: Entry,
    pub existing: Entry,
}

/// Why a half-copied file can't simply go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumeProblem {
    /// The source is not the file it was when the copy began.
    SourceChanged,
    /// What is at the destination is not the beginning of the source.
    PartialDiffers,
    /// This place can't continue a file from the middle.
    NotSupported,
}

/// What a job waits to be told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Conflict(Conflict),
    Resume(ResumeQuestion),
}

/// A half-copied file that can't go on safely, and would lose `kept` bytes by starting over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeQuestion {
    pub job: JobId,
    pub from: String,
    pub to: String,
    pub kept: u64,
    pub size: u64,
    pub problem: ResumeProblem,
}

/// The answer to a [`ResumeQuestion`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeChoice {
    /// Copy the file again from its start.
    Restart,
    /// Copy it from its start under a free name, leaving the destination as it is.
    Rename,
    /// Leave this file out.
    Skip,
    /// Cancel the whole job.
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferEvent {
    Changed(JobStatus),
    /// Answer with [`TransferQueue::answer`].
    Conflict(Conflict),
    /// Answer with [`TransferQueue::answer_resume`].
    ResumeQuestion(ResumeQuestion),
    Removed(JobId),
}

/// What changed in the queue since a caller's last revision.
#[derive(Clone, Debug)]
pub enum JobChanges {
    /// Too many changes happened since `since` (or `since == 0`): replace from the full list.
    Full { rev: u64, jobs: Vec<JobStatus> },
    /// Only these jobs changed or were removed since `since`.
    Delta { rev: u64, changed: Vec<JobStatus>, removed: Vec<JobId> },
}

const CHANGE_LOG_CAP: usize = 4096;

#[derive(Clone, Copy, Debug)]
enum ChangeKind {
    Changed(JobId),
    Removed(JobId),
}

#[derive(Default)]
struct ChangeLog {
    rev: u64,
    floor: u64,
    entries: std::collections::VecDeque<(u64, ChangeKind)>,
}

impl ChangeLog {
    fn push(&mut self, kind: ChangeKind) {
        self.rev = self.rev.wrapping_add(1).max(1);
        if self.entries.len() >= CHANGE_LOG_CAP
            && let Some((dropped, _)) = self.entries.pop_front()
        {
            self.floor = dropped;
        }
        self.entries.push_back((self.rev, kind));
    }
}

/// What the audit is told about: never what a file holds, and never a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditAction {
    Queued,
    Started,
    Completed,
    Failed,
    Cancelled,
    /// A source was removed after a move.
    SourceRemoved,
    /// Policy held it.
    Refused,
    /// Put back after a restart.
    Restored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRecord {
    /// Seconds since 1970.
    pub at: i64,
    pub job: JobId,
    pub action: AuditAction,
    pub direction: Direction,
    pub from_label: String,
    pub from: String,
    pub to_label: String,
    pub to: String,
    pub bytes: u64,
    pub files: usize,
    pub failed: usize,
    pub error: Option<String>,
}

/// Where transfers are written down for an audit.
pub trait TransferAudit: Send + Sync {
    fn record(&self, record: AuditRecord);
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
    /// A first piece may have gone out, so something of ours may be there.
    begun: bool,
    /// It is the file itself that is being written, not one beside it.
    direct: bool,
    /// Something was written to it, so what is there now is ours to continue.
    written: bool,
    /// The version there before, which the person agreed to replace.
    seen: Option<VersionToken>,
    /// The version this job put in place.
    placed: Option<VersionToken>,
    /// The unfinished file as it was when this job let go of it.
    left: Option<VersionToken>,
}

struct Item {
    from: String,
    to: String,
    source: Entry,
    outcome: Outcome,
    /// Another try may get past what went wrong.
    again: bool,
    /// The folder it goes into was made by this job, so nothing can be in the way.
    fresh: bool,
    target: Option<Target>,
    /// How much of it is in the job's byte count.
    counted: u64,
    /// Keeps other jobs from writing the same file while this one does.
    claim: Option<work::Claim>,
    verification: Option<Verification>,
}

#[derive(Default)]
struct Data {
    started: bool,
    /// Its first try has begun, in this run of the app or an earlier one: it can't miss its start any more.
    begun: bool,
    /// Why it was left out.
    note: Option<String>,
    /// How many questions it has asked.
    asked: u64,
    planned: bool,
    over: Option<JobState>,
    waiting: bool,
    /// Files being checked and put in place now.
    verifying: usize,
    finalising: usize,
    /// Why policy holds it.
    refused: Option<String>,
    attempts: u32,
    first_try: Option<Instant>,
    next_try: Option<Instant>,
    starts_at: Option<i64>,
    items: Vec<Item>,
    /// A folder was left out because of a file with its name, as the person or the job said.
    left_out: bool,
    /// Folders that could not be listed or made, and whether another try may get past it.
    problems: Vec<(String, String, bool)>,
    current: String,
    bytes: u64,
    total_bytes: u64,
    moved: u64,
    speed: f64,
    /// How long it has been moving, for the average.
    active: Duration,
    beat: Option<(Instant, u64)>,
    standing: Option<ConflictPolicy>,
    answer: Option<oneshot::Sender<ConflictAnswer>>,
    /// The conflict waiting for that answer.
    question: Option<Conflict>,
    resume_answer: Option<oneshot::Sender<ResumeChoice>>,
    resume_question: Option<ResumeQuestion>,
}

struct Job {
    id: JobId,
    request: TransferRequest,
    options: JobOptions,
    order: Arc<Order>,
    rate: limit::Rate,
    /// The jobs it starts after.
    after: Vec<JobId>,
    /// Put back from disk rather than added now.
    restored: bool,
    /// Kept on disk as well.
    kept: AtomicBool,
    control: watch::Sender<Control>,
    asking: tokio::sync::Mutex<()>,
    next: AtomicUsize,
    data: Mutex<Data>,
}

struct Inner {
    runtime: Handle,
    jobs: Mutex<BTreeMap<JobId, Arc<Job>>>,
    /// Jobs from disk whose places are not open yet.
    restored: Mutex<BTreeMap<JobId, restore::Restored>>,
    last_id: AtomicU64,
    last_position: AtomicI64,
    slots: Arc<Slots>,
    parallel: AtomicUsize,
    /// What the person set, before policy has its say.
    per_host: AtomicUsize,
    per_protocol: Mutex<HashMap<String, usize>>,
    bandwidth: Mutex<Bandwidth>,
    limits: limit::Limits,
    policy: watch::Sender<TransferPolicy>,
    retry: Mutex<RetryPolicy>,
    all_paused: AtomicBool,
    /// Rings each time a job is over.
    over: watch::Sender<u64>,
    events: broadcast::Sender<TransferEvent>,
    /// Bounded change log for incremental UI refreshes.
    changes: Mutex<ChangeLog>,
    /// The files being written now, by the place's identity and path.
    busy: Arc<Mutex<HashSet<(String, String)>>>,
    /// Where the lock files that keep other processes off those files are.
    claims: OnceLock<PathBuf>,
    store: OnceLock<Arc<QueueStore>>,
    resolver: OnceLock<Arc<dyn EndpointResolver>>,
    audit: OnceLock<Arc<dyn TransferAudit>>,
    clock: OnceLock<Arc<dyn Clock>>,
    /// Held while something about a job is read and handed to the store, so what is on disk ends up as what was
    /// true last, and nothing is written after policy said to keep nothing. Taken before `restored`, `jobs` and
    /// a job's data, never after.
    keeping: Mutex<()>,
    /// The queue's file is being opened on another thread, and what rings when it no longer is.
    opening: Mutex<bool>,
    opened: Condvar,
    /// The app is ending: nothing new begins.
    stopping: AtomicBool,
    /// How many things are being done that must come to their end first.
    moving: watch::Sender<usize>,
}

/// How long the end of the app waits for what is on its way.
const STOPPING: Duration = Duration::from_secs(5);

/// While it lives, the queue's file is being opened: new jobs wait for it, because their numbers and their place in
/// the order come after those in the file.
pub struct Opening(TransferQueue);

impl Drop for Opening {
    fn drop(&mut self) {
        *lock(&self.0.inner.opening) = false;
        self.0.inner.opened.notify_all();
    }
}

/// The queue. Cloning gives another handle to the same queue.
#[derive(Clone)]
pub struct TransferQueue {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether trying again may get past it. A refusal, a missing file or a full disk stays what it is.
fn passing(e: &Error) -> bool {
    use std::io::ErrorKind as K;
    match e {
        Error::Connect(_) | Error::Protocol(_) => true,
        Error::Io(e) => !matches!(
            e.kind(),
            K::StorageFull
                | K::QuotaExceeded
                | K::PermissionDenied
                | K::NotFound
                | K::ReadOnlyFilesystem
                | K::InvalidInput
                | K::IsADirectory
                | K::NotADirectory
        ),
        _ => false,
    }
}

impl Job {
    fn data(&self) -> MutexGuard<'_, Data> {
        lock(&self.data)
    }

    fn direction(&self) -> Direction {
        direction(self.request.from.as_ref(), self.request.to.as_ref())
    }

    /// The servers involved, each once; this computer is not one.
    fn servers(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for fs in [&self.request.from, &self.request.to] {
            if !fs.is_this_computer() {
                let id = fs.identity();
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out
    }

    fn ticket(&self) -> Ticket {
        let mut protocols: Vec<String> = Vec::new();
        for fs in [&self.request.from, &self.request.to] {
            let name = fs.protocol().to_string();
            if !protocols.contains(&name) {
                protocols.push(name);
            }
        }
        Ticket { job: self.id, order: self.order.clone(), hosts: self.servers(), protocols }
    }

    fn status(&self) -> JobStatus {
        let control = *self.control.borrow();
        let d = self.data();
        let state = match d.over {
            Some(state) => state,
            None if control == Control::Pause => JobState::Paused,
            None if d.refused.is_some() => JobState::AwaitingPolicyApproval,
            None if d.waiting => JobState::AwaitingConflictResolution,
            None if d.next_try.is_some() || !d.started => JobState::Queued,
            None if !d.planned => JobState::Preparing,
            None if d.verifying > 0 => JobState::Verifying,
            None if d.finalising > 0 => JobState::Finalising,
            None => JobState::Running,
        };
        let count = |f: fn(&Outcome) -> bool| d.items.iter().filter(|i| f(&i.outcome)).count();
        let files_skipped = count(|o| *o == Outcome::Skipped);
        let first_failed = d.items.iter().find_map(|i| match &i.outcome {
            Outcome::Failed(why) => Some(self.about(&i.from, why)),
            _ => None,
        });
        let first_problem = d.problems.first().map(|(path, why, _)| self.about(path, why));
        let files_failed = count(|o| matches!(o, Outcome::Failed(_))) + d.problems.len();
        let wrong = first_problem.or(first_failed).map(|first| match files_failed {
            0 | 1 => first,
            n => fill("{} (and {} more)", &[&first, &n.saturating_sub(1).to_string()]),
        });
        let moving = state.is_moving() && d.speed >= 1.0;
        let left = d.total_bytes.saturating_sub(d.bytes);
        let mut verification = VerificationCounts::default();
        for v in d.items.iter().filter_map(|i| i.verification.as_ref()) {
            use crate::transfer::verify::Algorithm;
            match v {
                Verification::Verified { algorithm: Algorithm::Sha256, .. } => verification.verified += 1,
                Verification::Verified { algorithm: Algorithm::Size, .. } => verification.size_only += 1,
                Verification::Failed { .. } => verification.failed += 1,
                Verification::Unsupported { .. } => verification.unsupported += 1,
                Verification::Inconclusive { .. } => verification.inconclusive += 1,
                Verification::Skipped => {}
            }
        }
        let active = d.active.as_secs_f64();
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
            files_failed,
            speed: if moving { d.speed as u64 } else { 0 },
            average_speed: if active > 0.0 { (d.moved as f64 / active) as u64 } else { 0 },
            eta: moving.then(|| Duration::from_secs((left as f64 / d.speed) as u64)),
            error: d.refused.clone().filter(|_| !state.is_over()).or(wrong).or_else(|| d.note.clone()),
            priority: self.order.priority.load(Ordering::Relaxed),
            position: self.order.position.load(Ordering::Relaxed),
            attempts: d.attempts,
            next_try: d.next_try.map(|t| t.saturating_duration_since(Instant::now())),
            starts_at: d.starts_at,
            verification,
            problems: d.problems.len(),
            question: d.waiting.then_some(d.asked),
            asks: d
                .question
                .clone()
                .map(Asked::Conflict)
                .or_else(|| d.resume_question.clone().map(Asked::Resume))
                .filter(|_| d.waiting)
                .map(Box::new),
        }
    }

    /// What went wrong with a file, and which one it is when the job is about more than that one.
    fn about(&self, path: &str, why: &str) -> String {
        let root = self.request.from_path.trim_end_matches('/');
        match path.strip_prefix(root).map(|rest| rest.trim_matches('/')) {
            Some("") => why.to_string(),
            Some(rest) => format!("{rest}: {why}"),
            None => format!("{path}: {why}"),
        }
    }

    fn is_over(&self) -> bool {
        self.data().over.is_some()
    }

    /// Its files as they are kept, and whether they are all there is to copy: a folder that could not be read may
    /// hold more, so then everything is listed again after a restart.
    fn saved_items(&self) -> (Vec<persist::SavedItem>, bool) {
        let d = self.data();
        (d.items.iter().map(work::saved).collect(), d.planned && d.problems.is_empty())
    }
}

impl Inner {
    fn now(&self) -> i64 {
        self.clock.get().map_or_else(|| SystemClock::new().unix(), |c| c.unix())
    }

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
                if d.moved > moved {
                    d.active = d.active.saturating_add(passed);
                }
            } else if !now {
                return;
            }
        }
        self.note_changed(job.id);
        let _ = self.events.send(TransferEvent::Changed(job.status()));
    }

    pub(super) fn note_changed(&self, id: JobId) {
        lock(&self.changes).push(ChangeKind::Changed(id));
    }

    pub(super) fn note_removed(&self, id: JobId) {
        lock(&self.changes).push(ChangeKind::Removed(id));
    }

    fn audit(&self, job: &Job, action: AuditAction, path: Option<&str>) {
        let Some(audit) = self.audit.get() else { return };
        let s = job.status();
        audit.record(AuditRecord {
            at: self.now(),
            job: job.id,
            action,
            direction: job.direction(),
            from_label: s.from_label,
            from: path.map_or(s.from, str::to_string),
            to_label: s.to_label,
            to: s.to,
            bytes: s.bytes,
            files: s.files_done,
            failed: s.files_failed,
            error: s.error,
        });
    }

    /// How many may copy at once: what the person set, within what policy allows.
    fn concurrency(&self) -> Concurrency {
        let policy = self.policy.borrow().clone();
        let least = |a: usize, b: usize| match (a, b) {
            (0, x) | (x, 0) => x,
            (a, b) => a.min(b),
        };
        Concurrency {
            total: least(self.parallel.load(Ordering::SeqCst), policy.max_parallel),
            per_host: least(self.per_host.load(Ordering::SeqCst), policy.max_per_host),
            per_protocol: lock(&self.per_protocol).clone(),
        }
    }

    fn apply_limits(&self) {
        let policy = self.policy.borrow().clone();
        self.limits.set(lock(&self.bandwidth).tightest(policy.bandwidth));
        self.slots.set_limits(self.concurrency());
    }

    /// Keeps the job on disk, when it can be found again and policy lets it be kept.
    fn keep_job(&self, job: &Job) {
        let keeping = lock(&self.keeping);
        self.keep_job_now(job, &keeping);
    }

    fn keep_job_now(&self, job: &Job, _keeping: &MutexGuard<'_, ()>) {
        let (Some(store), Some(spec)) = (self.store.get(), Self::spec(job)) else { return };
        if self.policy.borrow().check(Operation::Persist).is_err() {
            return;
        }
        let s = job.status();
        job.kept.store(true, Ordering::SeqCst);
        let (items, planned) = job.saved_items();
        store.put_job(persist::SavedJob {
            id: job.id,
            spec,
            state: s.state.name().into(),
            priority: s.priority,
            position: s.position,
            attempts: s.attempts,
            error: s.error,
            planned,
            bytes: s.bytes,
            total_bytes: s.total_bytes,
            files: s.files_done as u64,
            failed: s.files_failed as u64,
            created: self.now(),
            finished: None,
            items,
        });
    }

    /// What is kept of the choices made for a job; `None` when its places can't be found again.
    fn spec(job: &Job) -> Option<persist::Spec> {
        let o = &job.options;
        let (from, to) = o.endpoints.as_ref()?;
        Some(persist::Spec {
            from: from.clone(),
            to: to.clone(),
            from_path: job.request.from_path.clone(),
            to_path: job.request.to_path.clone(),
            policy: job.request.policy,
            preserve_dates: job.request.preserve_dates,
            verify: o.verify,
            retry: o.retry.map(Into::into),
            bandwidth: job.rate.get(),
            move_source: o.move_source,
            server_side_copy: o.server_side_copy,
            ask_before_restart: o.ask_before_restart,
            expected_destination: o.expected_destination.clone(),
            expected_source: o.expected_source.clone(),
            copy_links: o.copy_links,
            start: o.start.clone(),
            quiet: o.quiet.clone(),
            missed: o.missed,
            after: job.after.clone(),
        })
    }

    /// Writes down the list of files of a kept job.
    fn keep_items(&self, job: &Job) {
        let _keeping = lock(&self.keeping);
        if let Some(store) = self.store.get().filter(|_| job.kept.load(Ordering::SeqCst)) {
            let (items, planned) = job.saved_items();
            store.put_items(job.id, items, planned);
        }
    }

    /// Writes down the state a kept job is in now.
    fn keep_state(&self, job: &Job) {
        let _keeping = lock(&self.keeping);
        let Some(store) = self.store.get() else { return };
        if !job.kept.load(Ordering::SeqCst) {
            return;
        }
        let s = job.status();
        let days = self.policy.borrow().history_days;
        if s.state.is_over() && days == 0 {
            store.remove(job.id);
            return;
        }
        let counts = persist::Counts {
            bytes: s.bytes,
            total_bytes: s.total_bytes,
            files: s.files_done as u64,
            failed: s.files_failed as u64,
        };
        let finished = s.state.is_over().then(|| self.now());
        store.set_state(job.id, s.state.name(), s.attempts, s.error, counts, finished);
        if finished.is_some() {
            store.prune(self.now().saturating_sub(i64::from(days).saturating_mul(24 * 60 * 60)));
        }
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
                restored: Mutex::default(),
                last_id: AtomicU64::new(0),
                last_position: AtomicI64::new(0),
                slots: Slots::new(Concurrency { total: parallel, ..Concurrency::default() }),
                parallel: AtomicUsize::new(parallel),
                per_host: AtomicUsize::new(0),
                per_protocol: Mutex::default(),
                bandwidth: Mutex::default(),
                limits: limit::Limits::default(),
                policy: watch::channel(TransferPolicy::default()).0,
                retry: Mutex::default(),
                all_paused: AtomicBool::new(false),
                over: watch::channel(0).0,
                events: broadcast::channel(1024).0,
                changes: Mutex::default(),
                busy: Arc::default(),
                claims: OnceLock::new(),
                store: OnceLock::new(),
                resolver: OnceLock::new(),
                audit: OnceLock::new(),
                clock: OnceLock::new(),
                keeping: Mutex::default(),
                opening: Mutex::default(),
                opened: Condvar::new(),
                stopping: AtomicBool::new(false),
                moving: watch::channel(0).0,
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.inner.events.subscribe()
    }

    /// Changes how many files are copied at a time.
    pub fn set_parallel(&self, parallel: usize) {
        self.inner.parallel.store(parallel.clamp(1, MAX_PARALLEL), Ordering::SeqCst);
        self.inner.apply_limits();
    }

    /// Limits how many files are copied at once with each server, and over each protocol (`sftp`, `ftp`, `s3`);
    /// 0 and a protocol that isn't named have no limit of their own.
    pub fn set_concurrency(&self, per_host: usize, per_protocol: HashMap<String, usize>) {
        self.inner.per_host.store(per_host, Ordering::SeqCst);
        *lock(&self.inner.per_protocol) = per_protocol;
        self.inner.apply_limits();
    }

    /// Limits how fast everything may go, within what policy allows.
    pub fn set_bandwidth(&self, bandwidth: Bandwidth) {
        *lock(&self.inner.bandwidth) = bandwidth;
        self.inner.apply_limits();
    }

    /// The limits that apply now, policy's included.
    pub fn bandwidth(&self) -> Bandwidth {
        self.inner.limits.get()
    }

    /// Bytes per second for one job; 0 is no limit of its own.
    pub fn set_job_bandwidth(&self, id: JobId, bytes_per_second: u64) -> Result<()> {
        if restore::set_bandwidth(&self.inner, id, bytes_per_second) {
            return Ok(());
        }
        let job = self.job(id)?;
        let _keeping = lock(&self.inner.keeping);
        job.rate.set(bytes_per_second);
        if let Some(store) = self.inner.store.get().filter(|_| job.kept.load(Ordering::SeqCst))
            && let Some(spec) = Inner::spec(&job)
        {
            store.put_spec(id, spec);
        }
        Ok(())
    }

    /// What to do after a failure, for jobs that don't say.
    pub fn set_retry(&self, retry: RetryPolicy) {
        *lock(&self.inner.retry) = retry;
    }

    /// Applies policy to everything, what is queued, running or restored included: what it forbids now waits
    /// in [`JobState::AwaitingPolicyApproval`], and goes on by itself if it is allowed again.
    pub fn set_policy(&self, policy: TransferPolicy) {
        let keep = policy.check(Operation::Persist).is_ok();
        let days = policy.history_days;
        {
            // Nothing is being written down while this changes, so nothing slips past what it says.
            let keeping = lock(&self.inner.keeping);
            let kept = self.inner.policy.borrow().check(Operation::Persist).is_ok();
            self.inner.policy.send_replace(policy);
            if let Some(store) = self.inner.store.get() {
                if !keep {
                    store.remove_unfinished();
                    for job in lock(&self.inner.jobs).values() {
                        job.kept.store(false, Ordering::SeqCst);
                    }
                } else if !kept {
                    self.keep_all(&keeping);
                }
                store.prune(self.inner.now().saturating_sub(i64::from(days).saturating_mul(24 * 60 * 60)));
            }
        }
        self.inner.apply_limits();
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        for job in jobs.iter().filter(|j| !j.is_over()) {
            self.inner.tell(job, true);
        }
    }

    /// Writes down everything that is not over, once that is allowed, or there is somewhere to.
    fn keep_all(&self, keeping: &MutexGuard<'_, ()>) {
        if let Some(store) = self.inner.store.get() {
            restore::keep_all(&self.inner, store);
        }
        for job in lock(&self.inner.jobs).values().filter(|j| !j.is_over()) {
            self.inner.keep_job_now(job, keeping);
        }
    }

    /// The policy as it is now and whenever it changes.
    pub fn policy_changes(&self) -> watch::Receiver<TransferPolicy> {
        self.inner.policy.subscribe()
    }

    pub fn policy(&self) -> TransferPolicy {
        self.inner.policy.borrow().clone()
    }

    /// Tells `audit` about every job from now on. The first call counts.
    pub fn audit_to(&self, audit: Arc<dyn TransferAudit>) {
        let _ = self.inner.audit.set(audit);
    }

    /// Writes down a file read from a place or written to it whole without a job of the queue, as an editor
    /// does (ADR 0050), so the record misses nothing that left a server or reached one. `by` says what did it
    /// (`editor`); `error` why it failed, when it did. Never what the file holds. Nothing is recorded for this
    /// computer's own files, as nothing is transferred, nor when no record is kept.
    pub fn record_outside(
        &self,
        direction: Direction,
        place: &dyn FileSystem,
        path: &str,
        by: &str,
        bytes: u64,
        error: Option<String>,
    ) {
        let Some(audit) = self.inner.audit.get() else { return };
        if place.is_this_computer() {
            return;
        }
        let action = if error.is_some() { AuditAction::Failed } else { AuditAction::Completed };
        let (there, here) = ((place.label(), path.to_string()), ("Shellglow".to_string(), by.to_string()));
        let ((from_label, from), (to_label, to)) =
            if direction == Direction::Upload { (here, there) } else { (there, here) };
        audit.record(AuditRecord {
            at: self.inner.now(),
            job: self.inner.last_id.fetch_add(1, Ordering::SeqCst) + 1,
            action,
            direction,
            from_label,
            from,
            to_label,
            to,
            bytes,
            files: usize::from(error.is_none()),
            failed: usize::from(error.is_some()),
            error,
        });
    }

    /// The time used for schedules, the history and the audit. The first call counts.
    pub fn with_clock(&self, clock: Arc<dyn Clock>) {
        let _ = self.inner.clock.set(clock);
    }

    /// Holds destinations against other Shellglow processes too, through lock files in `folder`. The first
    /// call counts.
    pub fn claim_across(&self, folder: PathBuf) {
        let _ = self.inner.claims.set(folder);
    }

    /// Keeps `path` for one writer from outside the queue, as a queued file does; refused while something else
    /// is writing it.
    pub(crate) fn keep(&self, fs: &dyn FileSystem, path: &str) -> Result<work::Claim> {
        work::keep(&self.inner, fs, path)
    }

    /// Adds a job at the end of the queue.
    pub fn add(&self, request: TransferRequest) -> JobId {
        self.add_with(request, JobOptions::default())
    }

    /// Adds a job at the end of the queue, with what it needs said.
    pub fn add_with(&self, request: TransferRequest, mut options: JobOptions) -> JobId {
        if options.endpoints.is_none() {
            let name = |fs: &Arc<dyn FileSystem>| {
                fs.endpoint().map(|(kind, key)| EndpointRef::new(&kind, &key, fs.as_ref()))
            };
            options.endpoints = name(&request.from).zip(name(&request.to));
        }
        self.wait_opened();
        let id = self.inner.last_id.fetch_add(1, Ordering::SeqCst) + 1;
        let after = match &options.start {
            Start::After(id) => vec![*id],
            Start::AfterQueue => self.waiting_ids(),
            _ => Vec::new(),
        };
        let position = self.inner.last_position.fetch_add(1, Ordering::SeqCst) + 1;
        let job = self.make(id, request, options, after, position, false);
        self.inner.keep_job(&job);
        self.inner.audit(&job, AuditAction::Queued, None);
        self.begin(job);
        id
    }

    fn waiting_ids(&self) -> Vec<JobId> {
        // In this order: one that is handed over in between is then in both, never in neither.
        let mut ids: Vec<JobId> = lock(&self.inner.restored).keys().copied().collect();
        ids.extend(lock(&self.inner.jobs).values().filter(|j| !j.is_over()).map(|j| j.id));
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn make(
        &self,
        id: JobId,
        request: TransferRequest,
        options: JobOptions,
        after: Vec<JobId>,
        position: i64,
        restored: bool,
    ) -> Arc<Job> {
        let order = Arc::new(Order::default());
        order.priority.store(options.priority, Ordering::Relaxed);
        order.position.store(position, Ordering::Relaxed);
        let paused = self.inner.all_paused.load(Ordering::SeqCst);
        let control = if paused { Control::Pause } else { Control::Run };
        Arc::new(Job {
            id,
            request,
            rate: limit::Rate::new(options.bandwidth),
            options,
            order,
            after,
            restored,
            kept: AtomicBool::new(false),
            control: watch::channel(control).0,
            asking: tokio::sync::Mutex::default(),
            next: AtomicUsize::new(0),
            data: Mutex::default(),
        })
    }

    fn begin(&self, job: Arc<Job>) {
        lock(&self.inner.jobs).insert(job.id, job.clone());
        self.start(job);
    }

    fn start(&self, job: Arc<Job>) {
        self.inner.tell(&job, true);
        self.inner.runtime.spawn(work::run(self.inner.clone(), job));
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
        self.inner.keep_state(&job);
        self.inner.tell(&job, true);
        Ok(())
    }

    /// Stops after the piece being copied now. The place it reached is kept.
    pub fn pause(&self, id: JobId) -> Result<()> {
        if restore::pause(&self.inner, id) {
            return Ok(());
        }
        self.set_control(id, Control::Pause)
    }
    /// Goes on with a paused job, and with one a restart interrupted: its places are opened again, and checked
    /// to be the same ones, before anything is copied.
    pub fn resume(&self, id: JobId) -> Result<()> {
        if restore::go_on(self, id, false) {
            return Ok(());
        }
        self.set_control(id, Control::Run)
    }
    /// Stops now and removes the unfinished file.
    pub fn cancel(&self, id: JobId) -> Result<()> {
        if restore::cancel(&self.inner, id) {
            return Ok(());
        }
        self.set_control(id, Control::Cancel)
    }

    /// Pauses everything, and what is added until [`TransferQueue::resume_all`].
    pub fn pause_all(&self) {
        self.inner.all_paused.store(true, Ordering::SeqCst);
        self.each(|q, id| q.pause(id));
    }
    /// Goes on with everything that is paused.
    pub fn resume_all(&self) {
        self.inner.all_paused.store(false, Ordering::SeqCst);
        self.each(|q, id| match q.status(id)?.state {
            JobState::Paused => q.resume(id),
            _ => Ok(()),
        });
    }
    /// Cancels everything that is not over.
    pub fn cancel_all(&self) {
        self.each(|q, id| q.cancel(id));
    }
    pub fn is_paused(&self) -> bool {
        self.inner.all_paused.load(Ordering::SeqCst)
    }

    fn each(&self, f: impl Fn(&Self, JobId) -> Result<()>) {
        let over = |id: &JobId| lock(&self.inner.jobs).get(id).is_some_and(|j| j.is_over());
        for id in self.waiting_ids().into_iter().filter(|id| !over(id)) {
            // One that ended meanwhile is no problem.
            let _ = f(self, id);
        }
    }

    /// Higher goes first, also for what waits already.
    pub fn set_priority(&self, id: JobId, priority: i32) -> Result<()> {
        let job = self.job(id)?;
        job.order.priority.store(priority, Ordering::Relaxed);
        if let Some(store) = self.inner.store.get().filter(|_| job.kept.load(Ordering::SeqCst)) {
            store.set_order(id, priority, job.order.position.load(Ordering::Relaxed));
        }
        self.inner.slots.dispatch();
        self.inner.tell(&job, true);
        Ok(())
    }

    /// Moves a job to place `index` (from 0) among those that are not over.
    pub fn move_to(&self, id: JobId, index: usize) -> Result<()> {
        let mut waiting: Vec<Arc<Job>> =
            lock(&self.inner.jobs).values().filter(|j| !j.is_over()).cloned().collect();
        waiting.sort_by_key(|j| (j.order.position.load(Ordering::Relaxed), j.id));
        let at = waiting
            .iter()
            .position(|j| j.id == id)
            .ok_or_else(|| Error::NotFound(format!("transfer {id}")))?;
        let job = waiting.remove(at);
        waiting.insert(index.min(waiting.len()), job);
        for (n, job) in waiting.iter().enumerate() {
            let position = i64::try_from(n).unwrap_or(i64::MAX).saturating_add(1);
            if job.order.position.swap(position, Ordering::Relaxed) != position {
                if let Some(store) = self.inner.store.get().filter(|_| job.kept.load(Ordering::SeqCst)) {
                    store.set_order(job.id, job.order.priority.load(Ordering::Relaxed), position);
                }
                self.inner.tell(job, true);
            }
        }
        // New jobs still go last.
        let last = i64::try_from(waiting.len()).unwrap_or(i64::MAX);
        self.inner.last_position.fetch_max(last, Ordering::SeqCst);
        self.inner.slots.dispatch();
        Ok(())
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
            d.note = None;
            d.first_try = None;
            work::again(&mut d, |_| true);
        }
        job.next.store(0, Ordering::SeqCst);
        job.control.send_replace(Control::Run);
        self.inner.keep_job(&job);
        self.inner.tell(&job, true);
        self.inner.runtime.spawn(work::run(self.inner.clone(), job));
        Ok(())
    }

    /// Runs these jobs again, those that failed or were cancelled; how many there were.
    pub fn retry_selected(&self, ids: &[JobId]) -> usize {
        let retried = ids.iter().filter(|id| {
            let failed = self
                .job(**id)
                .is_ok_and(|j| matches!(j.data().over, Some(JobState::Failed | JobState::Cancelled)));
            failed && self.retry(**id).is_ok()
        });
        retried.count()
    }

    /// Runs every failed job again; how many there were.
    pub fn retry_failed(&self) -> usize {
        let failed: Vec<JobId> = lock(&self.inner.jobs)
            .values()
            .filter(|j| j.data().over == Some(JobState::Failed))
            .map(|j| j.id)
            .collect();
        self.retry_selected(&failed)
    }

    /// Answers the job's open conflict.
    pub fn answer(&self, id: JobId, answer: ConflictAnswer) -> Result<()> {
        if let Some(open) = self.job(id)?.data().answer.take() {
            let _ = open.send(answer);
        }
        Ok(())
    }

    /// Answers the job's open question about a half-copied file.
    pub fn answer_resume(&self, id: JobId, choice: ResumeChoice) -> Result<()> {
        if let Some(open) = self.job(id)?.data().resume_answer.take() {
            let _ = open.send(choice);
        }
        Ok(())
    }

    /// Answers the question `question` of a job with replacing the file or leaving it out, whichever kind it is:
    /// a half-copied file that can't go on is started over where one that is in the way would be replaced, and
    /// left out otherwise. False when that question is no longer open, and nothing is answered then: the next one
    /// was never seen.
    pub fn reply(&self, id: JobId, question: u64, answer: ConflictAnswer) -> Result<bool> {
        let job = self.job(id)?;
        let mut d = job.data();
        if !d.waiting || d.asked != question {
            return Ok(false);
        }
        if let Some(open) = d.answer.take() {
            return Ok(open.send(answer).is_ok());
        }
        let choice = match answer.policy {
            ConflictPolicy::Ask | ConflictPolicy::Skip => ResumeChoice::Skip,
            ConflictPolicy::Rename => ResumeChoice::Rename,
            _ => ResumeChoice::Restart,
        };
        Ok(d.resume_answer.take().is_some_and(|open| open.send(choice).is_ok()))
    }

    /// The conflicts waiting for an answer. Events can be missed (a slow listener loses the oldest), so a
    /// front end that lagged asks here.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        jobs.iter().filter_map(|j| j.data().question.clone()).collect()
    }

    /// The questions about half-copied files waiting for an answer, for the same reason.
    pub fn resume_questions(&self) -> Vec<ResumeQuestion> {
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        jobs.iter().filter_map(|j| j.data().resume_question.clone()).collect()
    }

    pub fn status(&self, id: JobId) -> Result<JobStatus> {
        if let Some(s) = restore::status(&self.inner, id) {
            return Ok(s);
        }
        Ok(self.job(id)?.status())
    }

    /// Every job, oldest first, those a restart interrupted included.
    pub fn jobs(&self) -> Vec<JobStatus> {
        // In this order: one that is handed over in between is then in both, never in neither.
        let mut all: BTreeMap<JobId, JobStatus> =
            restore::statuses(&self.inner).into_iter().map(|s| (s.id, s)).collect();
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        all.extend(jobs.iter().map(|j| (j.id, j.status())));
        all.into_values().collect()
    }

    /// What changed in the queue since `since` (0 for an initial full snapshot).
    pub fn changes_since(&self, since: u64) -> JobChanges {
        let (rev, delta) = {
            let log = lock(&self.inner.changes);
            if since == log.rev && since != 0 {
                return JobChanges::Delta { rev: since, changed: Vec::new(), removed: Vec::new() };
            }
            if since == 0 || since < log.floor {
                (log.rev, None)
            } else {
                let mut changed = std::collections::BTreeSet::new();
                let mut removed = std::collections::BTreeSet::new();
                for &(r, kind) in &log.entries {
                    if r <= since {
                        continue;
                    }
                    match kind {
                        ChangeKind::Changed(id) => {
                            removed.remove(&id);
                            changed.insert(id);
                        }
                        ChangeKind::Removed(id) => {
                            changed.remove(&id);
                            removed.insert(id);
                        }
                    }
                }
                (log.rev, Some((changed, removed)))
            }
        };
        let Some((changed_ids, removed_ids)) = delta else {
            return JobChanges::Full { rev, jobs: self.jobs() };
        };
        let mut changed = Vec::with_capacity(changed_ids.len());
        let mut removed: Vec<JobId> = removed_ids.into_iter().collect();
        for id in changed_ids {
            match self.status(id) {
                Ok(s) => changed.push(s),
                Err(_) => removed.push(id),
            }
        }
        JobChanges::Delta { rev, changed, removed }
    }

    /// The jobs a filter lets through, in queue order.
    pub fn jobs_matching(&self, filter: &JobFilter) -> Vec<JobStatus> {
        let mut found: Vec<JobStatus> = self.jobs().into_iter().filter(|s| filter.takes(s)).collect();
        found.sort_by_key(|s| (s.position, s.id));
        found
    }

    /// The whole queue at a glance, finished jobs that were not cleared included.
    pub fn statistics(&self) -> QueueStatistics {
        let mut out = QueueStatistics::default();
        for s in self.jobs() {
            *out.jobs.entry(s.state.name()).or_default() += 1;
            out.bytes = out.bytes.saturating_add(s.bytes);
            out.total_bytes = out.total_bytes.saturating_add(s.total_bytes);
            out.files_done += s.files_done;
            out.files_failed += s.files_failed;
            out.files_remaining += s.files_remaining();
            out.speed = out.speed.saturating_add(s.speed);
        }
        let left = out.total_bytes.saturating_sub(out.bytes);
        out.eta = left.checked_div(out.speed).filter(|_| out.speed > 0).map(Duration::from_secs);
        out
    }

    /// Finished transfers kept on disk, newest first, that have `text` in a path or a place's name.
    pub fn history(&self, text: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
        self.inner.store.get().map_or_else(|| Ok(Vec::new()), |s| s.history(text, limit))
    }

    /// Forgets every finished transfer kept on disk: their places, paths, sizes and results. Nothing that is not
    /// over is touched, neither on disk nor in the list, so what is going on, waiting or can still be continued
    /// after a restart stays; the files that were copied stay too. Waits until it is written.
    pub fn clear_history(&self) -> Result<()> {
        let Some(store) = self.inner.store.get() else { return Ok(()) };
        store.prune(i64::MAX);
        store.flush()
    }

    /// Whether the job would still be there after a restart: it is written down, and its places can be found
    /// again. A job on a place opened without a saved host, or while policy keeps nothing, ends with the app.
    pub fn is_kept(&self, id: JobId) -> bool {
        if lock(&self.inner.restored).contains_key(&id) {
            return true;
        }
        lock(&self.inner.jobs).get(&id).is_some_and(|j| j.kept.load(Ordering::SeqCst))
    }

    /// What happened to each file of a job, folders that could not be read included.
    pub fn results(&self, id: JobId) -> Result<Vec<FileResult>> {
        let job = self.job(id)?;
        let d = job.data();
        let problems = d.problems.iter().map(|(path, why, _)| FileResult {
            from: path.clone(),
            to: String::new(),
            outcome: Outcome::Failed(why.clone()),
            verification: None,
        });
        let items = d.items.iter().map(|i| FileResult {
            from: i.from.clone(),
            to: i.target.as_ref().map_or_else(|| i.to.clone(), |t| t.path.clone()),
            outcome: i.outcome.clone(),
            verification: i.verification.clone(),
        });
        Ok(problems.chain(items).collect())
    }

    /// Removes what a job that is over left half-written, and what could be continued with it. Only files this
    /// job can be shown to have written, and only while nobody else is writing them. Fails when any stays, and can
    /// be asked again.
    pub async fn remove_partial(&self, id: JobId) -> Result<()> {
        let job = self.job(id)?;
        if !job.is_over() {
            return Err(Error::Invalid("the transfer is still going on".into()));
        }
        let mut result = Ok(());
        for index in work::unfinished(&job) {
            result = result.and(work::clean_up(&self.inner, &job, index).await);
        }
        result
    }

    /// Takes jobs that are over off the list. What failed jobs left half-written can no longer be continued,
    /// so it is removed.
    pub fn clear_finished(&self) {
        self.clear_where(|_| true);
    }

    /// Takes the jobs that finished well (copied, or had nothing to copy) off the list. Failed and cancelled
    /// ones stay, with what they left half-written, so they can still be tried again.
    pub fn clear_done(&self) {
        self.clear_where(|s| matches!(s, JobState::Completed | JobState::Skipped));
    }

    /// Takes this one job off the list, when it is over, and what it left half-written with it. Nothing else
    /// changes. A job that is still going on is refused: it is stopped with [`TransferQueue::cancel`].
    pub fn remove(&self, id: JobId) -> Result<()> {
        let job = {
            let mut jobs = lock(&self.inner.jobs);
            let job = jobs.get(&id).cloned().ok_or_else(|| Error::NotFound(format!("transfer {id}")))?;
            if !job.is_over() {
                return Err(Error::Invalid("the transfer is still going on".into()));
            }
            jobs.remove(&id);
            job
        };
        self.forget(vec![job]);
        Ok(())
    }

    /// Takes the jobs that are over, and whose end `which` picks, off the list.
    fn clear_where(&self, which: impl Fn(JobState) -> bool) {
        let gone: Vec<Arc<Job>> = {
            let mut jobs = lock(&self.inner.jobs);
            let gone =
                jobs.values().filter(|j| j.data().over.is_some_and(&which)).cloned().collect::<Vec<_>>();
            for job in &gone {
                jobs.remove(&job.id);
            }
            gone
        };
        self.forget(gone);
    }

    /// Says that these jobs, already taken off the list, are gone, and removes what they left half-written.
    fn forget(&self, gone: Vec<Arc<Job>>) {
        for job in gone {
            self.inner.note_removed(job.id);
            let _ = self.inner.events.send(TransferEvent::Removed(job.id));
            let unfinished = work::unfinished(&job);
            if !unfinished.is_empty() {
                let inner = self.inner.clone();
                self.inner.runtime.spawn(async move {
                    for index in unfinished {
                        // One that can't be shown to be its own, or reached, stays where it is.
                        let _ = work::clean_up(&inner, &job, index).await;
                    }
                });
            }
        }
    }

    /// Keeps the queue in this file from now on, and puts back what it holds: jobs that were not over come
    /// back interrupted, and go on with [`TransferQueue::resume`] (or by themselves with `go_on`, when their
    /// places open without a person). `resolver` opens the places again. The first call counts.
    pub fn restore(
        &self,
        store: QueueStore,
        resolver: Arc<dyn EndpointResolver>,
        go_on: bool,
    ) -> Result<restore::Report> {
        restore::restore(self, store, resolver, go_on)
    }

    /// Says that another thread is about to open the queue's file, until what this gives is dropped. To be called
    /// before that thread starts.
    pub fn opening(&self) -> Opening {
        *lock(&self.inner.opening) = true;
        Opening(self.clone())
    }

    /// Waits until the queue's file is open, or can't be, when that is going on.
    pub fn wait_opened(&self) {
        let mut opening = lock(&self.inner.opening);
        while *opening {
            opening = self.inner.opened.wait(opening).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Whether there is a file the queue is kept in.
    pub fn has_store(&self) -> bool {
        self.inner.store.get().is_some()
    }

    /// Why some changes aren't in the queue's file yet, if any are waiting. They are tried again by themselves
    /// until [`TransferQueue::close`]; after it, this says what was lost.
    pub fn unsaved(&self) -> Option<String> {
        self.inner.store.get().and_then(|s| s.problem())
    }
    /// Follows [`TransferQueue::unsaved`]; `None` when the queue isn't kept in a file.
    pub fn watch_unsaved(&self) -> Option<watch::Receiver<Option<String>>> {
        self.inner.store.get().map(|s| s.watch_problem())
    }

    /// Goes on with an interrupted job although its places changed identity since: a person said so.
    pub fn resume_anyway(&self, id: JobId) -> Result<()> {
        if restore::go_on(self, id, true) {
            return Ok(());
        }
        Err(Error::NotFound(format!("transfer {id}")))
    }

    /// Brings everything to a point it can go on from, for the end of the app: pieces on their way arrive, a file
    /// being put in place is, nothing new begins, and where each job is is written down. To be called while the
    /// connections are still there; those that don't answer are not waited for long. Nothing goes on after this.
    pub async fn stop(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        let mut moving = self.inner.moving.subscribe();
        let _ = tokio::time::timeout(STOPPING, moving.wait_for(|n| *n == 0)).await;
        self.keep_where_it_is();
    }

    fn keep_where_it_is(&self) {
        let jobs: Vec<Arc<Job>> = lock(&self.inner.jobs).values().cloned().collect();
        for job in jobs.iter().filter(|j| !j.is_over()) {
            self.inner.keep_items(job);
            self.inner.keep_state(job);
        }
    }

    /// Stops like [`TransferQueue::stop`], for whoever can't wait for that, then writes down what is left to write
    /// and lets go of the queue's file. Nothing is kept after this.
    pub fn close(&self) {
        self.wait_opened();
        self.inner.stopping.store(true, Ordering::SeqCst);
        // On a runtime with a single thread nothing would move while this waits on it.
        let alone = Handle::try_current()
            .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::CurrentThread);
        let until = std::time::Instant::now() + STOPPING;
        while !alone && *self.inner.moving.borrow() > 0 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.keep_where_it_is();
        if let Some(store) = self.inner.store.get() {
            store.close();
        }
    }

    /// The limit on files copied at once that applies now.
    pub fn concurrency(&self) -> Concurrency {
        self.inner.concurrency()
    }
}
