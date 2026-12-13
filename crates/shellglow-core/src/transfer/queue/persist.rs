// SPDX-License-Identifier: GPL-3.0-only
//! The queue on disk, so transfers outlive a restart or a crash (ADR 0050).
//!
//! An SQLite file of its own, in write-ahead mode: every change is a transaction that is there whole or not at
//! all after a crash. Each change writes only the row it is about (a job, or one file of it), never the whole
//! queue; changes made close together go in one transaction, on a thread of their own, so the queue never waits
//! for the disk. How far a file got is not kept: what is really at the destination is looked at, and checked
//! against the source, when a transfer goes on.
//!
//! What is kept: places by a name the app can find them again by ([`EndpointRef`]), paths, the choices made,
//! what happened to each file. Never a password, key or token, and never what a file holds.

use super::{ConflictPolicy, JobId, RetryPolicy};
use crate::fs::{BoxFuture, Entry, FileSystem, VersionToken};
use crate::transfer::queue::schedule::{Missed, QuietPeriod, Start};
use crate::transfer::verify::{Verification, VerifyPolicy};
use crate::words::say;
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::watch;

/// The newest layout of the file this build writes.
const VERSION: i32 = 1;

/// Steps from each layout to the next, in order. The first makes an empty file's tables.
const STEPS: [&str; 1] = ["
CREATE TABLE job (
    id INTEGER PRIMARY KEY, spec TEXT NOT NULL, state TEXT NOT NULL, priority INTEGER NOT NULL,
    position INTEGER NOT NULL, attempts INTEGER NOT NULL, error TEXT, planned INTEGER NOT NULL,
    bytes INTEGER NOT NULL, total_bytes INTEGER NOT NULL, files INTEGER NOT NULL, failed INTEGER NOT NULL,
    created INTEGER NOT NULL, finished INTEGER);
CREATE INDEX job_finished ON job (finished);
CREATE TABLE item (
    job INTEGER NOT NULL, n INTEGER NOT NULL, src TEXT NOT NULL, dst TEXT NOT NULL, source TEXT NOT NULL,
    outcome TEXT NOT NULL, target TEXT, verification TEXT, PRIMARY KEY (job, n)) WITHOUT ROWID;
"];

/// A place, by a name the app finds it again by after a restart. Nothing secret is in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointRef {
    /// `local`, `sftp`, `ftp`, `s3`… as the app names it.
    pub kind: String,
    /// What the app looks it up by: a saved host's id, say.
    pub key: String,
    /// [`FileSystem::identity`] when the job was made: a server reached again must still be the same one.
    pub identity: String,
    pub label: String,
}

impl EndpointRef {
    pub fn new(kind: &str, key: &str, fs: &dyn FileSystem) -> Self {
        Self { kind: kind.into(), key: key.into(), identity: fs.identity(), label: fs.label() }
    }
}

/// Opens a place again after a restart. Failing with [`Error::Auth`] means a person has to sign in first.
pub trait EndpointResolver: Send + Sync {
    fn resolve<'a>(&'a self, place: &'a EndpointRef) -> BoxFuture<'a, Result<Arc<dyn FileSystem>>>;
}

/// Everything about a job that is needed to go on with it after a restart, less the places themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Spec {
    pub from: EndpointRef,
    pub to: EndpointRef,
    pub from_path: String,
    pub to_path: String,
    pub policy: ConflictPolicy,
    pub preserve_dates: bool,
    pub verify: VerifyPolicy,
    pub retry: Option<SavedRetry>,
    pub bandwidth: u64,
    pub move_source: bool,
    pub server_side_copy: bool,
    pub ask_before_restart: u64,
    pub expected_destination: Option<VersionToken>,
    pub expected_source: Option<VersionToken>,
    pub copy_links: bool,
    pub start: Start,
    pub quiet: Vec<QuietPeriod>,
    pub missed: Missed,
    /// The very jobs it starts after, which were there when it was added.
    pub after: Vec<JobId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SavedRetry {
    pub attempts: u32,
    pub base_ms: u64,
    pub longest_ms: u64,
    pub window_s: Option<u64>,
}

impl From<RetryPolicy> for SavedRetry {
    fn from(r: RetryPolicy) -> Self {
        let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
        Self {
            attempts: r.attempts,
            base_ms: ms(r.base),
            longest_ms: ms(r.longest),
            window_s: r.window.map(|w| w.as_secs()),
        }
    }
}

impl From<SavedRetry> for RetryPolicy {
    fn from(r: SavedRetry) -> Self {
        Self {
            attempts: r.attempts,
            base: Duration::from_millis(r.base_ms),
            longest: Duration::from_millis(r.longest_ms),
            window: r.window_s.map(Duration::from_secs),
        }
    }
}

/// What is known of one file of a kept job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SavedItem {
    pub from: String,
    pub to: String,
    pub source: Entry,
    pub outcome: SavedOutcome,
    pub target: Option<SavedTarget>,
    pub verification: Option<Verification>,
}

/// Where a file was being written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SavedTarget {
    pub path: String,
    /// Something was there before, and which version of it.
    pub existed: bool,
    pub seen: Option<VersionToken>,
    /// The unfinished file as this job let go of it, where that could be told.
    pub left: Option<VersionToken>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum SavedOutcome {
    Waiting,
    Copied,
    Skipped,
    Failed {
        why: String,
        /// Another try may get past it, so it goes on with the job after a restart.
        again: bool,
    },
}

/// One kept job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SavedJob {
    pub id: JobId,
    pub spec: Spec,
    pub state: String,
    pub priority: i32,
    pub position: i64,
    pub attempts: u32,
    pub error: Option<String>,
    /// Whether what there is to copy was listed; only then are the items the whole job.
    pub planned: bool,
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub failed: u64,
    pub created: i64,
    pub finished: Option<i64>,
    pub items: Vec<SavedItem>,
}

/// A transfer that is over, as the history keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: JobId,
    pub from: String,
    pub from_label: String,
    pub to: String,
    pub to_label: String,
    /// `completed`, `skipped`, `failed` or `cancelled`.
    pub state: String,
    pub error: Option<String>,
    pub bytes: u64,
    pub files: u64,
    pub failed: u64,
    pub created: i64,
    pub finished: i64,
}

/// How far a job's counts are, for its row.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Counts {
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub failed: u64,
}

enum Op {
    Job(Box<SavedJob>),
    /// The choices alone, leaving how far the job is.
    Spec(JobId, Box<Spec>),
    /// The files, and whether they are the whole job.
    Items(JobId, Vec<SavedItem>, bool),
    Item(JobId, usize, Box<SavedItem>),
    State {
        id: JobId,
        state: String,
        attempts: u32,
        error: Option<String>,
        counts: Counts,
        finished: Option<i64>,
    },
    Order {
        id: JobId,
        priority: i32,
        position: i64,
    },
    Remove(JobId),
    RemoveUnfinished,
    Prune(i64),
    Flush(Sender<()>),
}

impl Op {
    /// The job it is about; `None` for one about all of them.
    fn job(&self) -> Option<JobId> {
        match self {
            Op::Job(j) => Some(j.id),
            Op::Spec(id, _) | Op::Items(id, ..) | Op::Item(id, ..) | Op::Remove(id) => Some(*id),
            Op::State { id, .. } | Op::Order { id, .. } => Some(*id),
            Op::RemoveUnfinished | Op::Prune(_) | Op::Flush(_) => None,
        }
    }

    /// Whether writing this one too makes the older `other` needless, so what waits for a full disk never grows
    /// past one change of each kind.
    fn replaces(&self, other: &Op) -> bool {
        match (self, other) {
            (Op::RemoveUnfinished, _) => !matches!(other, Op::Flush(_)),
            (Op::Prune(_), Op::Prune(_)) => true,
            _ if self.job().is_none() || self.job() != other.job() => false,
            (Op::Job(_) | Op::Remove(_), _)
            | (Op::Items(..), Op::Items(..) | Op::Item(..))
            | (Op::State { .. }, Op::State { .. })
            | (Op::Order { .. }, Op::Order { .. })
            | (Op::Spec(..), Op::Spec(..)) => true,
            (Op::Item(_, n, _), Op::Item(_, m, _)) => n == m,
            _ => false,
        }
    }
}

/// How long a change that could not be written waits before it is tried again by itself.
const AGAIN: Duration = Duration::from_secs(5);

/// The queue's file. Changes are written by a thread of its own; reading waits for what was written before.
pub struct QueueStore {
    tx: Mutex<Option<Sender<Op>>>,
    /// For reading, beside the writing thread's own connection.
    db: Mutex<Connection>,
    /// Why changes are waiting to be written, if any are.
    problem: Arc<watch::Sender<Option<String>>>,
    /// Says when the writing thread has written everything and let go of the file.
    done: Mutex<Option<Receiver<()>>>,
}

impl QueueStore {
    /// Opens the file, making it (readable by this account only) when it isn't there, and brings an older
    /// layout up to date. One made by a newer Shellglow is refused, never changed.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            crate::store::make_private(folder)?;
        }
        match crate::store::create_private(path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        // Held by the writing thread: another Shellglow on this profile would put back, and run a second time,
        // what this one is running.
        let only = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        match only.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(Error::Store(say("another copy of Shellglow is keeping the transfer queue")));
            }
            // Without the lock nothing keeps another Shellglow off the file, so it is not used at all.
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let mut reader = connect(path)?;
        migrate(&mut reader)?;
        let writer = Writer { path: path.to_path_buf(), db: None };
        let (tx, rx) = channel();
        let problem = Arc::new(watch::Sender::new(None));
        let told = problem.clone();
        let (finished, done) = channel();
        std::thread::Builder::new().name("transfer-queue-store".into()).spawn(move || {
            write_changes(writer, &rx, &told);
            drop(only);
            let _ = finished.send(());
        })?;
        Ok(Self { tx: Mutex::new(Some(tx)), db: Mutex::new(reader), problem, done: Mutex::new(Some(done)) })
    }

    fn send(&self, op: Op) {
        // Once closed, nothing is kept any more.
        if let Some(tx) = self.tx.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            let _ = tx.send(op);
        }
    }

    /// Writes what is left and lets go of the file; [`QueueStore::problem`] then says what couldn't be. Waited for
    /// a moment only, and never by joining the thread: when a process ends, Windows stops its other threads first,
    /// and this may run after that.
    pub(super) fn close(&self) {
        drop(self.tx.lock().unwrap_or_else(PoisonError::into_inner).take());
        if let Some(done) = self.done.lock().unwrap_or_else(PoisonError::into_inner).take() {
            // Once written, or given up, the writing thread has said how it went.
            if matches!(done.recv_timeout(Duration::from_secs(2)), Err(RecvTimeoutError::Timeout)) {
                self.problem.send_if_modified(|p| {
                    let fresh = p.is_none();
                    p.get_or_insert_with(|| "writing the last changes took too long".into());
                    fresh
                });
            }
        }
    }

    /// Why changes are waiting to be written, if any are. The queue itself goes on meanwhile, and they are tried
    /// again until they are on disk.
    pub fn problem(&self) -> Option<String> {
        self.problem.borrow().clone()
    }
    /// Follows [`QueueStore::problem`].
    pub(super) fn watch_problem(&self) -> watch::Receiver<Option<String>> {
        self.problem.subscribe()
    }

    /// Waits until everything asked for so far was written, or tried.
    ///
    /// # Errors
    /// When some of it is still waiting to be written. It is tried again by itself.
    pub fn flush(&self) -> Result<()> {
        let (tx, rx) = channel();
        self.send(Op::Flush(tx));
        let _ = rx.recv();
        self.problem().map_or(Ok(()), |why| Err(Error::Store(why)))
    }

    pub(super) fn put_job(&self, job: SavedJob) {
        self.send(Op::Job(Box::new(job)));
    }
    /// Writes a job's choices down again, leaving how far it is.
    pub(super) fn put_spec(&self, id: JobId, spec: Spec) {
        self.send(Op::Spec(id, Box::new(spec)));
    }
    /// Replaces the list of files of a job; `whole` says whether they are all there is to copy.
    pub(super) fn put_items(&self, id: JobId, items: Vec<SavedItem>, whole: bool) {
        self.send(Op::Items(id, items, whole));
    }
    pub(super) fn put_item(&self, id: JobId, n: usize, item: SavedItem) {
        self.send(Op::Item(id, n, Box::new(item)));
    }
    pub(super) fn set_state(
        &self,
        id: JobId,
        state: &str,
        attempts: u32,
        error: Option<String>,
        counts: Counts,
        finished: Option<i64>,
    ) {
        self.send(Op::State { id, state: state.into(), attempts, error, counts, finished });
    }
    pub(super) fn set_order(&self, id: JobId, priority: i32, position: i64) {
        self.send(Op::Order { id, priority, position });
    }
    pub(super) fn remove(&self, id: JobId) {
        self.send(Op::Remove(id));
    }
    /// Forgets every job that is not over.
    pub(super) fn remove_unfinished(&self) {
        self.send(Op::RemoveUnfinished);
    }
    /// Drops finished jobs that ended before this moment.
    pub(super) fn prune(&self, before: i64) {
        self.send(Op::Prune(before));
    }

    fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        // What couldn't be written yet doesn't hide the rest: that it waits is told by `problem`.
        let _ = self.flush();
        let db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
        f(&db)
    }

    /// The jobs that were not over, with their files, in the order they were in. One that can't be read (a
    /// damaged row) is left out and named, never guessed at.
    pub(super) fn unfinished(&self) -> Result<(Vec<SavedJob>, Vec<String>)> {
        self.read(|db| {
            let mut problems = Vec::new();
            let mut list = db.prepare(
                "SELECT id, spec, state, priority, position, attempts, error, planned, bytes, total_bytes, files, \
                 failed, created, finished FROM job WHERE finished IS NULL ORDER BY position, id",
            )?;
            let rows = list.query_map([], row)?;
            let mut jobs = Vec::new();
            for found in rows {
                let (id, spec, rest) = found?;
                match serde_json::from_str::<Spec>(&spec) {
                    Ok(spec) => jobs.push(SavedJob { spec, ..rest }),
                    Err(e) => problems.push(format!("transfer {id}: {e}")),
                }
            }
            let mut items = db.prepare(
                "SELECT n, src, dst, source, outcome, target, verification FROM item WHERE job = ?1 ORDER BY n",
            )?;
            for job in &mut jobs {
                let found = items.query_map([to_i64(job.id)], item)?;
                for i in found {
                    match i? {
                        Ok(i) => job.items.push(i),
                        Err(e) => {
                            // Its list of files is not whole, so it is listed again when it goes on.
                            problems.push(format!("transfer {}: {e}", job.id));
                            job.planned = false;
                            job.items.clear();
                            break;
                        }
                    }
                }
            }
            Ok((jobs, problems))
        })
    }

    /// The highest job number ever used here.
    pub(super) fn last_id(&self) -> Result<JobId> {
        self.read(|db| {
            let top: Option<i64> =
                db.query_row("SELECT MAX(id) FROM job", [], |r| r.get(0)).optional()?.flatten();
            Ok(top.and_then(|t| JobId::try_from(t).ok()).unwrap_or(0))
        })
    }

    /// Finished transfers, newest first, that have `text` in a path or a place's name.
    pub fn history(&self, text: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
        self.read(|db| {
            let mut list = db.prepare(
                "SELECT id, spec, state, error, bytes, files, failed, created, finished FROM job \
                 WHERE finished IS NOT NULL ORDER BY finished DESC, id DESC",
            )?;
            let text = text.to_lowercase();
            let mut out = Vec::new();
            let rows = list.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            })?;
            for found in rows {
                let (id, spec, state, error, bytes, files, failed, created, finished) = found?;
                let Ok(spec) = serde_json::from_str::<Spec>(&spec) else { continue };
                let entry = HistoryEntry {
                    id: from_i64(id),
                    from: spec.from_path,
                    from_label: spec.from.label,
                    to: spec.to_path,
                    to_label: spec.to.label,
                    state,
                    error,
                    bytes: from_i64(bytes),
                    files: from_i64(files),
                    failed: from_i64(failed),
                    created,
                    finished,
                };
                let holds = |s: &str| s.to_lowercase().contains(&text);
                if text.is_empty()
                    || [&entry.from, &entry.to, &entry.from_label, &entry.to_label]
                        .into_iter()
                        .any(|s| holds(s))
                {
                    out.push(entry);
                    if out.len() >= limit {
                        break;
                    }
                }
            }
            Ok(out)
        })
    }
}

impl Drop for QueueStore {
    fn drop(&mut self) {
        self.close();
    }
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}
fn from_i64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

type JobRow = (JobId, String, SavedJob);

/// Reads a job's row; its spec is read apart, so one that can't be read spoils only itself.
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<JobRow> {
    let id = from_i64(r.get(0)?);
    let placeholder = EndpointRef {
        kind: String::new(),
        key: String::new(),
        identity: String::new(),
        label: String::new(),
    };
    let spec = Spec {
        from: placeholder.clone(),
        to: placeholder,
        from_path: String::new(),
        to_path: String::new(),
        policy: ConflictPolicy::Ask,
        preserve_dates: true,
        verify: VerifyPolicy::Never,
        retry: None,
        bandwidth: 0,
        move_source: false,
        server_side_copy: true,
        ask_before_restart: 0,
        expected_destination: None,
        expected_source: None,
        copy_links: true,
        start: Start::Now,
        quiet: Vec::new(),
        missed: Missed::RunLate,
        after: Vec::new(),
    };
    Ok((
        id,
        r.get(1)?,
        SavedJob {
            id,
            spec,
            state: r.get(2)?,
            priority: r.get(3)?,
            position: r.get(4)?,
            attempts: r.get(5)?,
            error: r.get(6)?,
            planned: r.get(7)?,
            bytes: from_i64(r.get(8)?),
            total_bytes: from_i64(r.get(9)?),
            files: from_i64(r.get(10)?),
            failed: from_i64(r.get(11)?),
            created: r.get(12)?,
            finished: r.get(13)?,
            items: Vec::new(),
        },
    ))
}

/// Reads an item's row; the outer result is the database's, the inner whether what it held could be read.
fn item(r: &rusqlite::Row<'_>) -> rusqlite::Result<std::result::Result<SavedItem, String>> {
    let (src, dst): (String, String) = (r.get(1)?, r.get(2)?);
    let (source, outcome): (String, String) = (r.get(3)?, r.get(4)?);
    let (target, verification): (Option<String>, Option<String>) = (r.get(5)?, r.get(6)?);
    let read = || -> std::result::Result<SavedItem, serde_json::Error> {
        Ok(SavedItem {
            from: src,
            to: dst,
            source: serde_json::from_str(&source)?,
            outcome: serde_json::from_str(&outcome)?,
            target: target.map(|t| serde_json::from_str(&t)).transpose()?,
            verification: verification.map(|v| serde_json::from_str(&v)).transpose()?,
        })
    };
    Ok(read().map_err(|e| e.to_string()))
}

fn connect(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    // In write-ahead mode NORMAL keeps every transaction whole after a crash; at worst the newest few are lost,
    // which recovery makes good by looking at what is really at the destination.
    db.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(db)
}

fn migrate(db: &mut Connection) -> Result<()> {
    let have: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if have > VERSION {
        return Err(Error::Store(say("the transfer queue was made by a newer Shellglow")));
    }
    let from = usize::try_from(have).unwrap_or(0);
    for (n, step) in STEPS.iter().enumerate().skip(from) {
        let tx = db.transaction()?;
        tx.execute_batch(step)?;
        tx.pragma_update(None, "user_version", i32::try_from(n + 1).unwrap_or(VERSION))?;
        tx.commit()?;
    }
    Ok(())
}

/// Writes changes as they come, those waiting together in one transaction. One that can't be written (a full
/// disk) stays, and so does everything after it about the same job: a later change to a job that isn't there would
/// be lost without a word. They are tried again with the next change, and by themselves after a while.
fn write_changes(mut writer: Writer, rx: &Receiver<Op>, problem: &watch::Sender<Option<String>>) {
    let mut owed: Vec<Op> = Vec::new();
    loop {
        let next = if owed.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(AGAIN)
        };
        let mut flushed = Vec::new();
        let ended = matches!(next, Err(RecvTimeoutError::Disconnected));
        let mut batch = std::mem::take(&mut owed);
        for op in next.into_iter().chain(std::iter::from_fn(|| rx.try_recv().ok()).take(1000)) {
            if let Op::Flush(done) = op {
                flushed.push(done);
            } else {
                batch.push(op);
            }
        }
        let mut failed = None;
        if writer.write(&batch).is_err() {
            // One change that can't be written must not take the others with it: each on its own.
            let mut held: HashSet<JobId> = HashSet::new();
            let mut all_held = false;
            for op in batch {
                let waits = all_held || op.job().is_some_and(|id| held.contains(&id));
                let written = if waits { Ok(()) } else { writer.write(std::slice::from_ref(&op)) };
                if waits || written.is_err() {
                    held.extend(op.job());
                    // Nothing that comes after may be written first and then forgotten with the rest.
                    all_held |= matches!(op, Op::RemoveUnfinished);
                    owed.retain(|old| !op.replaces(old));
                    owed.push(op);
                } else if matches!(op, Op::RemoveUnfinished) {
                    // What was to be kept before that may not be kept any more.
                    owed.retain(|old| !op.replaces(old));
                    held.clear();
                }
                if let Err(e) = written {
                    failed = Some(e.to_string());
                }
            }
        }
        if owed.is_empty() {
            // What failed was replaced or dropped since: nothing waits any more.
            failed = None;
        }
        problem.send_if_modified(|p| {
            let changed = *p != failed;
            *p = failed;
            changed
        });
        for done in flushed {
            let _ = done.send(());
        }
        if ended {
            return;
        }
    }
}

/// The connection changes are written over, opened with the first one: most starts of the app write none, and
/// opening it would only make them slower.
struct Writer {
    path: PathBuf,
    db: Option<Connection>,
}

impl Writer {
    /// All of them, or none.
    fn write(&mut self, batch: &[Op]) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let db = match &mut self.db {
            Some(db) => db,
            none => none.insert(connect(&self.path)?),
        };
        let tx = db.transaction()?;
        for op in batch {
            apply(&tx, op)?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn apply(tx: &rusqlite::Transaction<'_>, op: &Op) -> Result<()> {
    match op {
        Op::Job(j) => {
            let spec = serde_json::to_string(&j.spec)?;
            tx.execute(
                "INSERT OR REPLACE INTO job (id, spec, state, priority, position, attempts, error, planned, bytes, \
                 total_bytes, files, failed, created, finished) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    to_i64(j.id),
                    spec,
                    j.state,
                    j.priority,
                    j.position,
                    j.attempts,
                    j.error,
                    j.planned,
                    to_i64(j.bytes),
                    to_i64(j.total_bytes),
                    to_i64(j.files),
                    to_i64(j.failed),
                    j.created,
                    j.finished,
                ],
            )?;
            items(tx, j.id, &j.items)?;
        }
        Op::Spec(id, spec) => {
            let spec = serde_json::to_string(spec)?;
            tx.execute("UPDATE job SET spec = ?2 WHERE id = ?1", params![to_i64(*id), spec])?;
        }
        Op::Items(id, list, whole) => {
            items(tx, *id, list)?;
            tx.execute("UPDATE job SET planned = ?2 WHERE id = ?1", params![to_i64(*id), whole])?;
        }
        Op::Item(id, n, i) => item_row(tx, *id, *n, i)?,
        Op::State { id, state, attempts, error, counts, finished } => {
            tx.execute(
                "UPDATE job SET state = ?2, attempts = ?3, error = ?4, bytes = ?5, total_bytes = ?6, files = ?7, \
                 failed = ?8, finished = ?9 WHERE id = ?1",
                params![
                    to_i64(*id),
                    state,
                    attempts,
                    error,
                    to_i64(counts.bytes),
                    to_i64(counts.total_bytes),
                    to_i64(counts.files),
                    to_i64(counts.failed),
                    finished,
                ],
            )?;
            if finished.is_some() {
                // The history keeps the job, not each of its files.
                tx.execute("DELETE FROM item WHERE job = ?1", [to_i64(*id)])?;
            }
        }
        Op::Order { id, priority, position } => {
            tx.execute(
                "UPDATE job SET priority = ?2, position = ?3 WHERE id = ?1",
                params![to_i64(*id), priority, position],
            )?;
        }
        Op::Remove(id) => {
            tx.execute("DELETE FROM item WHERE job = ?1", [to_i64(*id)])?;
            tx.execute("DELETE FROM job WHERE id = ?1", [to_i64(*id)])?;
        }
        Op::Prune(before) => {
            tx.execute("DELETE FROM job WHERE finished IS NOT NULL AND finished < ?1", [before])?;
        }
        Op::RemoveUnfinished => {
            tx.execute("DELETE FROM item", [])?;
            tx.execute("DELETE FROM job WHERE finished IS NULL", [])?;
        }
        Op::Flush(_) => {}
    }
    Ok(())
}

fn items(tx: &rusqlite::Transaction<'_>, id: JobId, list: &[SavedItem]) -> Result<()> {
    tx.execute("DELETE FROM item WHERE job = ?1", [to_i64(id)])?;
    for (n, i) in list.iter().enumerate() {
        item_row(tx, id, n, i)?;
    }
    Ok(())
}

fn item_row(tx: &rusqlite::Transaction<'_>, id: JobId, n: usize, i: &SavedItem) -> Result<()> {
    let text = |v: std::result::Result<String, serde_json::Error>| v.map_err(Error::from);
    let target = i.target.as_ref().map(serde_json::to_string).transpose()?;
    let verification = i.verification.as_ref().map(serde_json::to_string).transpose()?;
    tx.prepare_cached(
        "INSERT OR REPLACE INTO item (job, n, src, dst, source, outcome, target, verification) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        to_i64(id),
        i64::try_from(n).unwrap_or(i64::MAX),
        i.from,
        i.to,
        text(serde_json::to_string(&i.source))?,
        text(serde_json::to_string(&i.outcome))?,
        target,
        verification,
    ])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::EntryKind;
    use crate::transfer::testing::TempDir;

    fn spec(path: &str) -> Spec {
        let place = |key: &str| EndpointRef {
            kind: "sftp".into(),
            key: key.into(),
            identity: format!("sftp {key}"),
            label: key.into(),
        };
        Spec {
            from: place("a"),
            to: place("b"),
            from_path: path.into(),
            to_path: path.into(),
            policy: ConflictPolicy::Ask,
            preserve_dates: true,
            verify: VerifyPolicy::WhenSupported,
            retry: Some(RetryPolicy::default().into()),
            bandwidth: 5,
            move_source: true,
            server_side_copy: true,
            ask_before_restart: 10,
            expected_destination: None,
            expected_source: None,
            copy_links: false,
            start: Start::At(99),
            quiet: Vec::new(),
            missed: Missed::Skip,
            after: vec![1],
        }
    }

    fn file(n: usize) -> SavedItem {
        SavedItem {
            from: format!("/a/{n}"),
            to: format!("/b/ünï {n}"),
            source: Entry {
                name: n.to_string(),
                kind: EntryKind::File,
                size: 5_000_000_000,
                modified: Some(1),
                mode: None,
                owner: None,
            },
            outcome: SavedOutcome::Waiting,
            target: None,
            verification: None,
        }
    }

    fn job(id: JobId, position: i64) -> SavedJob {
        SavedJob {
            id,
            spec: spec("/x"),
            state: "queued".into(),
            priority: 0,
            position,
            attempts: 0,
            error: None,
            planned: false,
            bytes: 0,
            total_bytes: 0,
            files: 0,
            failed: 0,
            created: 1,
            finished: None,
            items: Vec::new(),
        }
    }

    fn path(dir: &TempDir) -> std::path::PathBuf {
        std::path::Path::new(&dir.path()).join("queue").join("transfers.db")
    }

    #[test]
    fn a_queue_comes_back_as_it_was_in_order() {
        let dir = TempDir::new();
        let store = QueueStore::open(&path(&dir)).unwrap();
        store.put_job(job(1, 5));
        store.put_job(job(2, 1));
        store.put_items(2, vec![file(0), file(1)], true);
        let target = SavedTarget { path: "/b/1".into(), existed: true, seen: None, left: None };
        let done = SavedItem { outcome: SavedOutcome::Copied, target: Some(target), ..file(1) };
        store.put_item(2, 1, done.clone());
        store.set_order(1, 7, 0);
        drop(store);
        let store = QueueStore::open(&path(&dir)).unwrap();
        let (jobs, problems) = store.unfinished().unwrap();
        assert!(problems.is_empty());
        assert_eq!(jobs.iter().map(|j| j.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(jobs[0].priority, 7);
        assert!(jobs[1].planned && !jobs[0].planned);
        assert_eq!(jobs[1].items, [file(0), done]);
        assert_eq!(jobs[1].spec, spec("/x"));
        assert_eq!(store.last_id().unwrap(), 2);
        assert_eq!(store.problem(), None);
    }

    #[test]
    fn only_one_shellglow_keeps_a_queue() {
        let dir = TempDir::new();
        let first = QueueStore::open(&path(&dir)).unwrap();
        assert!(matches!(QueueStore::open(&path(&dir)), Err(Error::Store(_))));
        drop(first);
        assert!(QueueStore::open(&path(&dir)).is_ok());
    }

    #[test]
    fn finished_jobs_go_to_the_history_until_pruned() {
        let dir = TempDir::new();
        let store = QueueStore::open(&path(&dir)).unwrap();
        for id in 1..=3 {
            store.put_job(job(id, 0));
            store.put_items(id, vec![file(0)], true);
        }
        let counts = Counts { bytes: 10, total_bytes: 10, files: 1, failed: 0 };
        store.set_state(1, "completed", 1, None, counts, Some(1_000));
        store.set_state(2, "failed", 3, Some("no space".into()), counts, Some(2_000));
        let history = store.history("", 10).unwrap();
        assert_eq!(history.iter().map(|h| h.id).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(history[0].error.as_deref(), Some("no space"));
        assert_eq!(store.history("nothing like it", 10).unwrap(), []);
        assert_eq!(store.history("b", 1).unwrap().len(), 1);
        store.prune(1_500);
        assert_eq!(store.history("", 10).unwrap().len(), 1);
        assert_eq!(store.unfinished().unwrap().0.len(), 1);
        store.remove(3);
        assert!(store.unfinished().unwrap().0.is_empty());
    }

    #[test]
    fn a_newer_file_is_refused_and_a_damaged_job_spoils_only_itself() {
        let dir = TempDir::new();
        {
            let store = QueueStore::open(&path(&dir)).unwrap();
            store.put_job(job(1, 0));
            store.put_job(job(2, 0));
        }
        {
            let db = Connection::open(path(&dir)).unwrap();
            db.execute("UPDATE job SET spec = '{' WHERE id = 1", []).unwrap();
        }
        let store = QueueStore::open(&path(&dir)).unwrap();
        let (jobs, problems) = store.unfinished().unwrap();
        assert_eq!((jobs.len(), problems.len()), (1, 1));
        drop(store);
        Connection::open(path(&dir)).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(QueueStore::open(&path(&dir)), Err(Error::Store(_))));
    }

    #[test]
    fn what_can_not_be_written_waits_and_is_not_lost() {
        let dir = TempDir::new();
        let store = QueueStore::open(&path(&dir)).unwrap();
        let other = Connection::open(path(&dir)).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER full BEFORE INSERT ON job WHEN NEW.id = 1 BEGIN SELECT RAISE(ABORT, 'full'); END;",
            )
            .unwrap();
        store.put_job(job(1, 1));
        store.put_job(job(2, 2));
        store.put_items(1, vec![file(0)], true);
        store.set_order(1, 9, 1);
        let (jobs, _) = store.unfinished().unwrap();
        assert_eq!(
            jobs.iter().map(|j| j.id).collect::<Vec<_>>(),
            [2],
            "one does not take the others with it"
        );
        assert!(store.problem().unwrap().contains("full"));
        other.execute_batch("DROP TRIGGER full").unwrap();
        let (jobs, _) = store.unfinished().unwrap();
        assert_eq!(jobs.iter().map(|j| j.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!((jobs[0].priority, jobs[0].items.len(), jobs[0].planned), (9, 1, true));
        assert_eq!(store.problem(), None);
    }

    #[test]
    fn whoever_waits_for_the_file_is_told_what_is_not_in_it() {
        let dir = TempDir::new();
        let other = {
            let store = QueueStore::open(&path(&dir)).unwrap();
            let other = Connection::open(path(&dir)).unwrap();
            other
                .execute_batch(
                    "CREATE TRIGGER full BEFORE INSERT ON job WHEN NEW.id = 1 BEGIN SELECT RAISE(ABORT, 'full'); END;",
                )
                .unwrap();
            store.put_job(job(1, 1));
            store.put_job(job(2, 2));
            assert!(matches!(store.flush(), Err(Error::Store(why)) if why.contains("full")));
            // The file is let go of all the same, and what is missing from it is still known.
            store.close();
            assert!(store.problem().unwrap().contains("full"));
            other
        };
        let store = QueueStore::open(&path(&dir)).unwrap();
        assert_eq!(store.unfinished().unwrap().0.iter().map(|j| j.id).collect::<Vec<_>>(), [2]);
        // Written with the last try, at the end: nothing is missing.
        store.put_job(job(1, 1));
        assert!(store.flush().is_err());
        other.execute_batch("DROP TRIGGER full").unwrap();
        store.close();
        assert_eq!(store.problem(), None);
        drop(store);
        let store = QueueStore::open(&path(&dir)).unwrap();
        assert_eq!(store.unfinished().unwrap().0.iter().map(|j| j.id).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn what_waits_to_be_written_is_forgotten_when_nothing_may_be_kept() {
        let dir = TempDir::new();
        let store = QueueStore::open(&path(&dir)).unwrap();
        let other = Connection::open(path(&dir)).unwrap();
        other
            .execute_batch("CREATE TRIGGER full BEFORE INSERT ON job BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        store.put_job(job(1, 1));
        assert!(store.flush().is_err());
        store.remove_unfinished();
        store.flush().unwrap();
        other.execute_batch("DROP TRIGGER full").unwrap();
        assert!(store.unfinished().unwrap().0.is_empty());
    }

    #[test]
    fn a_lock_that_can_not_be_had_is_a_refusal() {
        let dir = TempDir::new();
        // A folder where the lock file goes: it can't even be opened.
        std::fs::create_dir_all(path(&dir).with_extension("lock")).unwrap();
        assert!(QueueStore::open(&path(&dir)).is_err());
    }

    #[test]
    fn nothing_secret_can_be_in_a_kept_job() {
        // The kept job holds only these fields: a new one has to be thought about here.
        let json = serde_json::to_value(spec("/x")).unwrap();
        let mut names: Vec<&String> = json.as_object().unwrap().keys().collect();
        names.sort();
        assert_eq!(
            names,
            [
                "after",
                "ask_before_restart",
                "bandwidth",
                "copy_links",
                "expected_destination",
                "expected_source",
                "from",
                "from_path",
                "missed",
                "move_source",
                "policy",
                "preserve_dates",
                "quiet",
                "retry",
                "server_side_copy",
                "start",
                "to",
                "to_path",
                "verify",
            ]
        );
        let mut place: Vec<&String> = json["from"].as_object().unwrap().keys().collect();
        place.sort();
        assert_eq!(place, ["identity", "key", "kind", "label"]);
    }

    #[test]
    fn flushed_progress_above_four_gib_survives_reopen_and_history() {
        let dir = TempDir::new();
        let db = path(&dir);
        let total = 5_000_000_000;
        let offset = (1_u64 << 32) + 17;
        {
            let store = QueueStore::open(&db).unwrap();
            store.put_job(job(9, 0));
            store.put_items(9, vec![file(0)], true);
            store.flush().unwrap();
            let other = Connection::open(&db).unwrap();
            other
                .execute_batch(
                    "CREATE TRIGGER blocked BEFORE UPDATE ON job BEGIN SELECT RAISE(ABORT,'full'); END;",
                )
                .unwrap();
            for bytes in [1, 1 << 31, offset] {
                store.set_state(
                    9,
                    "paused",
                    2,
                    None,
                    Counts { bytes, total_bytes: total, files: 0, failed: 0 },
                    None,
                );
            }
            assert!(matches!(store.flush(), Err(Error::Store(why)) if why.contains("full")));
            other.execute_batch("DROP TRIGGER blocked").unwrap();
            store.flush().unwrap();
            assert_eq!(store.problem(), None);
        }
        let store = QueueStore::open(&db).unwrap();
        let (jobs, problems) = store.unfinished().unwrap();
        assert!(problems.is_empty());
        assert_eq!(jobs.len(), 1);
        let saved = jobs.first().unwrap();
        assert_eq!((saved.bytes, saved.total_bytes, saved.attempts), (offset, total, 2));
        assert_eq!(saved.items, [file(0)]);
        store.set_state(
            9,
            "completed",
            3,
            None,
            Counts { bytes: total, total_bytes: total, files: 1, failed: 0 },
            Some(42),
        );
        store.flush().unwrap();
        drop(store);
        let store = QueueStore::open(&db).unwrap();
        assert!(store.unfinished().unwrap().0.is_empty());
        let history = store.history("", 1).unwrap();
        assert_eq!(history.first().unwrap().bytes, total);
    }
}
