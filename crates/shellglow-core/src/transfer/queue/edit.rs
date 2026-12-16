// SPDX-License-Identifier: GPL-3.0-only
//! Editing a file from somewhere else in a local program: download, watch, upload through the transfer queue,
//! detect remote conflicts and recover unsent local copies after a restart.

use super::{
    CHUNK, ConflictPolicy, EndpointRef, EndpointResolver, JobId, JobOptions, JobState, TransferEvent,
    TransferQueue, TransferRequest,
};
use crate::access::clock::Clock;
use crate::fs::{EntryKind, FileSystem, Sameness, Strength, VersionToken};
use crate::model::new_id;
use crate::tools::Cancel;
use crate::transfer::document::{ConflictDetection, LimitReason};
use crate::transfer::local::with_slashes;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Handle;
use tokio::sync::{Notify, broadcast};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditEvent {
    /// A save was noticed and sent to the server.
    Uploaded,
    /// A save was noticed, but the file on the server changed meanwhile. Nothing was sent;
    /// [`EditSession::upload`] sends it anyway.
    ChangedOnServer,
    Failed(String),
}

type Stamp = (Option<SystemTime>, u64);

/// How much more than its size a file may turn out to hold while it is fetched for editing.
const GROWTH: u64 = 4 * CHUNK as u64;

/// What the private folders are called, and the note kept beside each.
const FOLDER: &str = "shellglow-edit-";
const NOTE: &str = ".state";
/// In the note while the file is still being fetched: nobody can have changed it yet.
const FETCHING: &str = "fetching";
/// How long a working file may vanish during an atomic rename save before being treated as deleted.
const MISSING_GRACE: Duration = Duration::from_secs(5);
/// Exact error substring returned by `work.rs` when `expected_destination` or `expected_source` fails.
const VERSION_MISMATCH_MSG: &str = "the file changed since it was compared, so nothing was replaced";

/// Metadata persisted in the `.state` file beside each working folder.
/// Never stores credentials, secrets, or file contents.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedEdit {
    version: u32,
    id: String,
    remote_path: String,
    host_label: String,
    endpoint: Option<EndpointRef>,
    file_name: String,
    synced_len: u64,
    synced_nanos: Option<u128>,
    synced_hash: Option<String>,
    remote_version: Option<VersionToken>,
    fetching: bool,
}

impl PersistedEdit {
    fn matches_local(&self, stamp: Stamp, hash: Option<&str>) -> bool {
        if let (Some(expected), Some(actual)) = (self.synced_hash.as_deref(), hash) {
            return expected == actual;
        }
        let nanos = stamp.0.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos());
        self.synced_len == stamp.1 && self.synced_nanos.is_some() && self.synced_nanos == nanos
    }
}

/// The note beside a private folder: what the local file looked like when it last matched the server. It stays
/// locked while the file is edited, so that after a crash [`clear_left_edits`] or [`EditManager::recover_leftovers`]
/// can tell a copy nobody needs from one that is in use or holds a save the server never got.
struct Note {
    path: PathBuf,
    file: std::fs::File,
}

impl Note {
    fn new(folder: &Path) -> std::io::Result<Self> {
        let path = beside(folder);
        let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        let mut note = Self { path, file };
        // Where a disk can't lock files, nothing is ever cleared there either.
        let _ = note.file.lock();
        note.write(FETCHING)?;
        Ok(note)
    }

    fn open_existing(path: PathBuf) -> std::io::Result<Option<Self>> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&path)?;
        if file.try_lock().is_err() {
            return Ok(None);
        }
        Ok(Some(Self { path, file }))
    }

    fn write(&mut self, text: &str) -> std::io::Result<()> {
        self.file.rewind()?;
        self.file.set_len(0)?;
        self.file.write_all(text.as_bytes())?;
        self.file.sync_data()
    }

    /// The local file and the server's are the same now (legacy format for standalone `EditSession`).
    fn synced(&mut self, stamp: Stamp) -> std::io::Result<()> {
        self.write(&stamp_text(stamp).unwrap_or_default())
    }

    /// Persists structured metadata for a managed session.
    fn write_meta(&mut self, meta: &PersistedEdit) -> std::io::Result<()> {
        let json = serde_json::to_string(meta)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        self.write(&json)
    }
}

fn beside(folder: &Path) -> PathBuf {
    let mut name = folder.as_os_str().to_owned();
    name.push(NOTE);
    name.into()
}

/// `None` when there is no date to compare: such a file is never taken for an unchanged one.
fn stamp_text((modified, len): Stamp) -> Option<String> {
    let since = modified?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{len} {}", since.as_nanos()))
}

fn stamp_nanos(modified: Option<SystemTime>) -> Option<u128> {
    modified?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_nanos())
}

fn system_time_unix(t: Option<SystemTime>) -> Option<i64> {
    let d = t?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(d.as_secs()).ok()
}

fn hash_file_sync(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if let Some(slice) = buf.get(..n) {
            hasher.update(slice);
        }
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

async fn hash_file(path: PathBuf) -> std::io::Result<String> {
    tokio::task::spawn_blocking(move || hash_file_sync(&path))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

fn conflict_detection(strength: Strength) -> ConflictDetection {
    match strength {
        Strength::Strong | Strength::Moderate => ConflictDetection::Reliable { strength },
        Strength::Weak => ConflictDetection::Limited { strength, reason: LimitReason::SecondGranularity },
        Strength::None => ConflictDetection::Unavailable,
    }
}

fn safe_local_name(remote: &str) -> Result<String> {
    let name = remote.rsplit('/').next().unwrap_or_default();
    let safe: String =
        name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let safe = safe.trim_end_matches(['.', ' ']);
    if safe.is_empty() {
        return Err(Error::Invalid(format!("{remote} is not a file")));
    }
    // On Windows `COM1` or `nul.txt` would open a device, whatever folder it is in.
    Ok(if crate::servers::is_device_name(safe) { format!("_{safe}") } else { safe.to_string() })
}

fn remote_parent(remote: &str) -> String {
    let trimmed = remote.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => trimmed.get(..i).unwrap_or("/").into(),
        None => String::new(),
    }
}

fn remote_name(remote: &str) -> String {
    remote.trim_end_matches('/').rsplit('/').next().unwrap_or(remote).into()
}

/// Removes the copies of remote files an earlier Shellglow left in `temp` because it ended without closing them.
/// One that is being edited now, that holds a save the server never got, or that can't be judged is kept.
pub fn clear_left_edits(temp: &Path) {
    let Ok(all) = std::fs::read_dir(temp) else { return };
    for entry in all.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(folder) = name.strip_suffix(NOTE).filter(|n| n.starts_with(FOLDER)) {
            let _ = clear_left_edit(&temp.join(folder), &entry.path());
        }
    }
}

fn clear_left_edit(folder: &Path, note: &Path) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().read(true).write(true).open(note)?;
    if file.try_lock().is_err() {
        return Ok(());
    }
    let mut text = String::new();
    (&mut file).take(64 * 1024).read_to_string(&mut text)?;
    if folder.is_dir() {
        if let Ok(meta) = serde_json::from_str::<PersistedEdit>(&text) {
            if !meta.fetching && !only_unchanged_meta(folder, &meta)? {
                return Ok(());
            }
        } else if text != FETCHING && !only_unchanged(folder, &text)? {
            return Ok(());
        }
        std::fs::remove_dir_all(folder)?;
    }
    std::fs::remove_file(note)
}

/// Whether the folder holds the one file as it was when it last matched the server. Anything beside it may be an
/// editor's own copy of changes that were never saved.
fn only_unchanged(folder: &Path, synced: &str) -> std::io::Result<bool> {
    let mut files = std::fs::read_dir(folder)?;
    let Some(first) = files.next() else { return Ok(true) };
    let m = first?.metadata()?;
    Ok(files.next().is_none()
        && m.is_file()
        && stamp_text((m.modified().ok(), m.len())).is_some_and(|now| now == synced))
}

fn only_unchanged_meta(folder: &Path, meta: &PersistedEdit) -> std::io::Result<bool> {
    let mut files = std::fs::read_dir(folder)?;
    let Some(first) = files.next() else { return Ok(true) };
    let entry = first?;
    if files.next().is_some() {
        return Ok(false);
    }
    let m = entry.metadata()?;
    if !m.is_file() {
        return Ok(false);
    }
    let hash = hash_file_sync(&entry.path()).ok();
    Ok(meta.matches_local((m.modified().ok(), m.len()), hash.as_deref()))
}

/// How many files being edited elsewhere hold a save their server doesn't have yet: closing the program asks
/// first. Each [`EditSession`] that is [counted](EditSession::counted) and each managed session keeps its own
/// part up to date, and takes it back when it ends.
#[derive(Clone, Debug, Default)]
pub struct UnsentEdits(Arc<AtomicUsize>);

impl UnsentEdits {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
    fn mark(&self) -> UnsentMark {
        UnsentMark { of: self.clone(), on: false }
    }
}

/// One session's part of [`UnsentEdits`].
#[derive(Debug)]
struct UnsentMark {
    of: UnsentEdits,
    on: bool,
}

impl UnsentMark {
    fn set(&mut self, on: bool) {
        if on != self.on {
            if on {
                self.of.0.fetch_add(1, Ordering::SeqCst);
            } else {
                self.of.0.fetch_sub(1, Ordering::SeqCst);
            }
            self.on = on;
        }
    }
}

impl Drop for UnsentMark {
    fn drop(&mut self) {
        self.set(false);
    }
}

// ============================================================================
// Standalone EditSession (preserved for direct callers and existing tests)
// ============================================================================

/// One file being edited. Its private folder is removed when the session ends, unless a save in it
/// was never uploaded.
pub struct EditSession {
    fs: Arc<dyn FileSystem>,
    remote: String,
    folder: PathBuf,
    file: PathBuf,
    note: Note,
    /// The local file as last downloaded or uploaded.
    synced: Stamp,
    /// Content hash as last downloaded or uploaded.
    synced_hash: Option<String>,
    /// The local file at the last look.
    seen: Stamp,
    /// Version on the server when last synchronised.
    server_version: Option<VersionToken>,
    /// The save that was already reported as not uploaded.
    reported: Option<Stamp>,
    /// When the working file was first noticed missing (grace window for atomic rename saves).
    missing_since: Option<Instant>,
    /// The private folder was already dealt with, so dropping has nothing left to do.
    cleaned: bool,
    /// Its part of the count of edits not sent yet, once it is counted.
    unsent: Option<UnsentMark>,
}

impl EditSession {
    /// Downloads the file into a new private folder inside `temp`, giving up as soon as `cancel` is pressed.
    pub async fn open(fs: Arc<dyn FileSystem>, remote: &str, temp: &Path, cancel: &Cancel) -> Result<Self> {
        let safe = safe_local_name(remote)?;
        let folder = temp.join(format!("{FOLDER}{}", new_id()));
        let note = Note::new(&folder)?;
        if let Err(e) = private_folder(&folder).await {
            let _ = std::fs::remove_file(&note.path);
            return Err(e);
        }
        let mut session = Self {
            fs,
            remote: remote.into(),
            file: folder.join(safe),
            folder,
            note,
            synced: (None, 0),
            synced_hash: None,
            seen: (None, 0),
            server_version: None,
            reported: None,
            missing_since: None,
            cleaned: false,
            unsent: None,
        };
        if let Err(e) = session.download(cancel).await {
            session.tidy().await;
            return Err(e);
        }
        Ok(session)
    }

    /// The file to open in an editor.
    pub fn local_path(&self) -> &Path {
        &self.file
    }

    /// Counts it in `all` while it holds a save the server doesn't have yet, as [`Self::watch`] finds.
    pub fn counted(mut self, all: &UnsentEdits) -> Self {
        self.unsent = Some(all.mark());
        self.note_unsent();
        self
    }

    /// Brings its part of the count up to date with what was seen at the last look.
    fn note_unsent(&mut self) {
        let unsent = self.seen != self.synced;
        if let Some(mark) = self.unsent.as_mut() {
            mark.set(unsent);
        }
    }

    async fn download(&mut self, cancel: &Cancel) -> Result<()> {
        let version = download_to_local(&self.fs, &self.remote, &self.file, cancel).await?;
        self.server_version = Some(version);
        self.synced = self.look().await.unwrap_or((None, 0));
        self.synced_hash = hash_file(self.file.clone()).await.ok();
        self.seen = self.synced;
        self.missing_since = None;
        // Not written, the note would still say that nobody can have changed the file.
        self.note.synced(self.synced)?;
        Ok(())
    }

    /// Removes the private folder and its note.
    async fn tidy(&mut self) {
        if tokio::fs::remove_dir_all(&self.folder).await.is_ok() {
            let _ = tokio::fs::remove_file(&self.note.path).await;
        }
        self.cleaned = true;
    }

    /// `None` while an editor has the file replaced half-way.
    fn stamp(&self) -> Option<Stamp> {
        let m = std::fs::metadata(&self.file).ok()?;
        Some((m.modified().ok(), m.len()))
    }

    /// [`Self::stamp`] without holding up the thread.
    async fn look(&self) -> Option<Stamp> {
        let m = tokio::fs::metadata(&self.file).await.ok()?;
        Some((m.modified().ok(), m.len()))
    }

    /// Whether the local file has a save that is not on the server.
    pub fn has_unsent_changes(&self) -> bool {
        self.stamp().is_some_and(|s| s != self.synced)
    }

    /// Looks once. A save is sent when it looked the same at two looks in a row, so that an editor
    /// is never interrupted half-way.
    pub async fn check(&mut self) -> Option<EditEvent> {
        let event = self.look_once().await;
        self.note_unsent();
        event
    }

    async fn look_once(&mut self) -> Option<EditEvent> {
        let Some(now) = self.look().await else {
            // Transient disappearance during an atomic rename save: do not end the session.
            if self.missing_since.is_none() {
                self.missing_since = Some(Instant::now());
            }
            return None;
        };
        self.missing_since = None;
        let settled = now == self.seen;
        self.seen = now;
        if !settled || now == self.synced || self.reported == Some(now) {
            return None;
        }
        // Skip duplicate / no-op saves whose contents still match what was last synced.
        if let (Some(synced_hash), Ok(current_hash)) =
            (self.synced_hash.as_deref(), hash_file(self.file.clone()).await)
            && current_hash == synced_hash
        {
            self.synced = now;
            let _ = self.note.synced(now);
            return None;
        }
        let changed = match self.fs.version(&self.remote).await {
            Ok(state) => self.server_version.as_ref().is_none_or(|v| v.compare(&state) != Sameness::Same),
            Err(Error::NotFound(_)) => true,
            Err(e) => return Some(self.failed(now, &e)),
        };
        if changed {
            self.reported = Some(now);
            return Some(EditEvent::ChangedOnServer);
        }
        match self.upload().await {
            Ok(()) => Some(EditEvent::Uploaded),
            Err(e) => Some(self.failed(now, &e)),
        }
    }

    fn failed(&mut self, save: Stamp, e: &Error) -> EditEvent {
        self.reported = Some(save);
        EditEvent::Failed(crate::words::plain(e))
    }

    /// Sends the local file to the server, whatever is there now.
    pub async fn upload(&mut self) -> Result<()> {
        let stamp = self.look().await.ok_or_else(|| Error::NotFound(self.file.display().to_string()))?;
        let hash = hash_file(self.file.clone()).await.ok();
        // A save changes a file that is there already, which being allowed to upload doesn't cover.
        self.fs.may_modify()?;
        let mut file = tokio::fs::File::open(&self.file).await?;
        let mut at = 0;
        loop {
            let mut data = Vec::with_capacity(CHUNK);
            (&mut file).take(CHUNK as u64).read_to_end(&mut data).await?;
            if data.is_empty() && at > 0 {
                break;
            }
            self.fs.write(&self.remote, at, &data).await?;
            at += data.len() as u64;
            if data.is_empty() {
                break;
            }
        }
        self.fs.may_modify()?;
        self.fs.finish(&self.remote).await?;
        self.synced = stamp;
        self.synced_hash = hash;
        // Left as it was, the file only looks changed, and is kept.
        let _ = self.note.synced(stamp);
        self.reported = None;
        self.server_version = self.fs.version(&self.remote).await.ok();
        self.note_unsent();
        Ok(())
    }
}

/// How long to wait before the next look: every second while the file is being worked on, less
/// often the longer it sits still. A save is sent at the second look that finds it unchanged.
fn next_look(idle: Duration) -> Duration {
    match idle.as_secs() {
        0..60 => Duration::from_secs(1),
        60..1800 => Duration::from_secs(2),
        _ => Duration::from_secs(5),
    }
}

impl EditSession {
    /// Send each save back, and tell about it. Tolerates transient disappearance during atomic rename saves.
    pub async fn watch(mut self, tell: impl Fn(EditEvent) + Send) {
        let mut last = Instant::now();
        let mut seen = self.seen;
        loop {
            tokio::time::sleep(next_look(last.elapsed())).await;
            let event = self.check().await;
            if self.seen != seen {
                seen = self.seen;
                last = Instant::now();
            }
            if let Some(e) = event {
                last = Instant::now();
                tell(e);
            }
            if let Some(since) = self.missing_since
                && since.elapsed() >= MISSING_GRACE
            {
                break;
            }
        }
        if self.look().await.is_some_and(|s| s == self.synced) {
            self.tidy().await;
        }
    }
}

impl Drop for EditSession {
    fn drop(&mut self) {
        if !self.cleaned && !self.has_unsent_changes() && std::fs::remove_dir_all(&self.folder).is_ok() {
            let _ = std::fs::remove_file(&self.note.path);
        }
    }
}

// ============================================================================
// Managed external editing lifecycle (EditManager)
// ============================================================================

/// Why an external edit upload was held back for conflict resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditConflictKind {
    /// The remote file changed independently since the working copy was last synchronised.
    ModifiedOnServer,
    /// The remote file was removed since the working copy was last synchronised.
    DeletedOnServer,
    /// The remote place provides no version metadata to verify whether the file changed.
    Unverifiable,
    /// The remote file changed again while the user was resolving an earlier conflict.
    ChangedDuringResolution,
}

/// Details of an active remote conflict for an external editing session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditConflict {
    pub kind: EditConflictKind,
    pub detection: ConflictDetection,
    pub expected_version: Option<VersionToken>,
    pub remote_version: Option<VersionToken>,
    pub local_size: u64,
    pub local_modified: Option<i64>,
    pub remote_size: Option<u64>,
    pub remote_modified: Option<i64>,
    /// True if the external editor saved again while this conflict was waiting for a decision.
    pub local_changed_since_conflict: bool,
}

/// Lifecycle state of a managed external editing session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditState {
    /// Downloading the remote file into a private working folder.
    Preparing,
    /// Working copy matches the server; watching for local saves.
    Watching,
    /// Local changes detected; settling before queuing an upload.
    LocalChanges,
    /// Upload queued in [`TransferQueue`].
    UploadQueued { job_id: JobId },
    /// Upload actively running in [`TransferQueue`].
    Uploading { job_id: JobId },
    /// Latest local save reached the server.
    Synced,
    /// Remote file changed or disappeared; waiting for an explicit user decision.
    Conflict(Box<EditConflict>),
    /// An upload, download, or recovery step failed.
    Failed { message: String, recoverable: bool, needs_reconnect: bool },
    /// Leftover unsent copy found at startup; never silently resumed.
    Recovered,
    /// Session finished and cleaned up.
    Closed,
}

impl EditState {
    /// Whether this session requires user attention or still has work not yet on the server.
    pub fn needs_attention(&self) -> bool {
        matches!(self, Self::Conflict(_) | Self::Failed { .. } | Self::Recovered)
    }
}

/// User decision for resolving an [`EditConflict`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditResolution {
    /// Replace the remote file with the local working copy (revalidating remote state first).
    OverwriteRemote,
    /// Discard local changes and reload the current remote version into the working copy.
    KeepRemoteReload,
    /// Upload the local version as a new non-colliding file on the server, preserving the original,
    /// and switch the session to track the new remote file so later saves continue working.
    SaveCopyRemote,
    /// Save a copy of the local working file to a chosen path on this computer, preserving both versions.
    SaveCopyLocal(PathBuf),
    /// Dismiss the prompt and resolve later; both versions remain untouched.
    Cancel,
}

/// Immutable snapshot of a managed external editing session for UI and transfer-management consumers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditInfo {
    pub id: String,
    pub file_name: String,
    pub remote_path: String,
    pub remote_dir: String,
    pub host_label: String,
    pub endpoint: Option<EndpointRef>,
    pub local_path: PathBuf,
    pub state: EditState,
    pub detection: ConflictDetection,
    pub active_job: Option<JobId>,
    pub has_unsent_changes: bool,
    pub revision: u64,
    pub uploaded_revision: u64,
    pub last_synced_at: Option<i64>,
    pub is_recovered: bool,
}

/// Events emitted by [`EditManager`] whenever a session is created, updated, or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditManagerEvent {
    Changed(Box<EditInfo>),
    Removed(String),
}

struct ActiveUpload {
    job_id: JobId,
    revision: u64,
    stamp: Stamp,
    hash: String,
    target_path: String,
    save_copy_remote: bool,
}

struct EditInner {
    fs: Option<Arc<dyn FileSystem>>,
    remote_path: String,
    file_name: String,
    host_label: String,
    endpoint: Option<EndpointRef>,
    folder: PathBuf,
    file: PathBuf,
    note: Option<Note>,
    synced: Stamp,
    synced_hash: Option<String>,
    seen: Stamp,
    server_version: Option<VersionToken>,
    detection: ConflictDetection,
    reported_stamp: Option<Stamp>,
    missing_since: Option<Instant>,
    state: EditState,
    revision: u64,
    uploaded_revision: u64,
    last_synced_at: Option<i64>,
    is_recovered: bool,
    active_upload: Option<ActiveUpload>,
    cleaned: bool,
    unsent: UnsentMark,
}

impl EditInner {
    fn has_unsent(&self) -> bool {
        matches!(
            self.state,
            EditState::LocalChanges
                | EditState::UploadQueued { .. }
                | EditState::Uploading { .. }
                | EditState::Conflict(_)
                | EditState::Recovered
        ) || (matches!(self.state, EditState::Failed { .. }) && self.revision > self.uploaded_revision)
            || (self.seen != self.synced && self.synced != (None, 0))
    }

    fn sync_unsent_mark(&mut self) {
        let on = self.has_unsent();
        self.unsent.set(on);
    }

    fn snapshot(&self, id: &str) -> EditInfo {
        EditInfo {
            id: id.to_string(),
            file_name: self.file_name.clone(),
            remote_path: self.remote_path.clone(),
            remote_dir: remote_parent(&self.remote_path),
            host_label: self.host_label.clone(),
            endpoint: self.endpoint.clone(),
            local_path: self.file.clone(),
            state: self.state.clone(),
            detection: self.detection,
            active_job: self.active_upload.as_ref().map(|u| u.job_id),
            has_unsent_changes: self.has_unsent(),
            revision: self.revision,
            uploaded_revision: self.uploaded_revision,
            last_synced_at: self.last_synced_at,
            is_recovered: self.is_recovered,
        }
    }

    fn persist_note(&mut self, id: &str, fetching: bool) {
        let meta = PersistedEdit {
            version: 1,
            id: id.to_string(),
            remote_path: self.remote_path.clone(),
            host_label: self.host_label.clone(),
            endpoint: self.endpoint.clone(),
            file_name: self.file_name.clone(),
            synced_len: self.synced.1,
            synced_nanos: stamp_nanos(self.synced.0),
            synced_hash: self.synced_hash.clone(),
            remote_version: self.server_version.clone(),
            fetching,
        };
        if let Some(note) = self.note.as_mut() {
            let _ = note.write_meta(&meta);
        }
    }
}

struct ManagedEdit {
    id: String,
    wake: Arc<Notify>,
    stop: AtomicBool,
    snapshot: Mutex<EditInfo>,
    inner: tokio::sync::Mutex<EditInner>,
}

impl ManagedEdit {
    fn info(&self) -> EditInfo {
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn publish(&self, inner: &mut EditInner, events: &broadcast::Sender<EditManagerEvent>) -> EditInfo {
        inner.sync_unsent_mark();
        let snap = inner.snapshot(&self.id);
        *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = snap.clone();
        let _ = events.send(EditManagerEvent::Changed(Box::new(snap.clone())));
        snap
    }
}

struct EditManagerInner {
    runtime: Handle,
    transfers: TransferQueue,
    local_fs: Arc<dyn FileSystem>,
    editing_folder: PathBuf,
    unsent: UnsentEdits,
    clock: Arc<dyn Clock>,
    resolver: Mutex<Option<Arc<dyn EndpointResolver>>>,
    locked: AtomicBool,
    sessions: Mutex<HashMap<String, Arc<ManagedEdit>>>,
    order: Mutex<Vec<String>>,
    events: broadcast::Sender<EditManagerEvent>,
    /// Optional fixed poll interval for deterministic tests.
    poll_override: Mutex<Option<Duration>>,
    /// Optional missing-file grace duration override for tests.
    missing_grace_override: Mutex<Option<Duration>>,
}

/// Coordinates all external remote file editing sessions, their upload queue jobs, conflict resolution,
/// vault-lock pausing, shutdown handling and startup recovery.
#[derive(Clone)]
pub struct EditManager(Arc<EditManagerInner>);

impl EditManager {
    pub fn new(
        runtime: Handle,
        transfers: TransferQueue,
        local_fs: Arc<dyn FileSystem>,
        editing_folder: PathBuf,
        unsent: UnsentEdits,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let (events, _) = broadcast::channel(256);
        Self(Arc::new(EditManagerInner {
            runtime,
            transfers,
            local_fs,
            editing_folder,
            unsent,
            clock,
            resolver: Mutex::new(None),
            locked: AtomicBool::new(false),
            sessions: Mutex::new(HashMap::new()),
            order: Mutex::new(Vec::new()),
            events,
            poll_override: Mutex::new(None),
            missing_grace_override: Mutex::new(None),
        }))
    }

    /// Sets the endpoint resolver used to reconnect recovered or disconnected sessions on explicit user action.
    pub fn set_resolver(&self, resolver: Arc<dyn EndpointResolver>) {
        *self.0.resolver.lock().unwrap_or_else(PoisonError::into_inner) = Some(resolver);
    }

    /// Overrides the watcher poll interval (intended for fast deterministic tests).
    pub fn set_poll_interval_for_test(&self, interval: Duration) {
        *self.0.poll_override.lock().unwrap_or_else(PoisonError::into_inner) = Some(interval);
    }

    /// Overrides the missing-file grace period (intended for fast deterministic tests).
    pub fn set_missing_grace_for_test(&self, grace: Duration) {
        *self.0.missing_grace_override.lock().unwrap_or_else(PoisonError::into_inner) = Some(grace);
    }

    /// Subscribe to session creation, state transitions and removals.
    pub fn subscribe(&self) -> broadcast::Receiver<EditManagerEvent> {
        self.0.events.subscribe()
    }

    /// All active and recovered editing sessions, newest first.
    pub fn list(&self) -> Vec<EditInfo> {
        let order = self.0.order.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let sessions = self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        order.iter().rev().filter_map(|id| sessions.get(id).map(|s| s.info())).collect()
    }

    /// Snapshot of one session by its stable ID.
    pub fn get(&self, id: &str) -> Option<EditInfo> {
        self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner).get(id).map(|s| s.info())
    }

    /// Number of sessions holding changes not yet on their server.
    pub fn unsent_count(&self) -> usize {
        self.0.unsent.count()
    }

    /// Updates vault-lock state. While locked, automatic uploads pause so credentials or prompts are never used.
    pub fn set_locked(&self, locked: bool) {
        let prev = self.0.locked.swap(locked, Ordering::SeqCst);
        if prev && !locked {
            // Wake watchers so any pending local changes can be re-evaluated after unlock.
            let list: Vec<Arc<ManagedEdit>> =
                self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner).values().cloned().collect();
            for s in list {
                s.wake.notify_one();
            }
        }
    }

    pub fn is_locked(&self) -> bool {
        self.0.locked.load(Ordering::SeqCst)
    }

    /// Scans the editing folder at startup: removes unchanged/interrupted-fetch leftovers, and registers
    /// copies with unsent local changes as [`EditState::Recovered`] without silently uploading them.
    pub fn recover_leftovers(&self) -> Vec<EditInfo> {
        let mut recovered = Vec::new();
        let Ok(all) = std::fs::read_dir(&self.0.editing_folder) else {
            return recovered;
        };
        for entry in all.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(folder_name) = name.strip_suffix(NOTE).filter(|n| n.starts_with(FOLDER)) else {
                continue;
            };
            let folder = self.0.editing_folder.join(folder_name);
            let note_path = entry.path();
            if let Some(info) = self.inspect_leftover(&folder, &note_path, folder_name) {
                recovered.push(info);
            }
        }
        recovered
    }

    fn inspect_leftover(&self, folder: &Path, note_path: &Path, folder_name: &str) -> Option<EditInfo> {
        let mut note = Note::open_existing(note_path.to_path_buf()).ok()??;
        let mut text = String::new();
        if (&mut note.file).take(64 * 1024).read_to_string(&mut text).is_err() {
            return None;
        }
        if !folder.is_dir() {
            drop(note);
            let _ = std::fs::remove_file(note_path);
            return None;
        }
        if let Ok(meta) = serde_json::from_str::<PersistedEdit>(&text) {
            if meta.fetching || only_unchanged_meta(folder, &meta).unwrap_or(false) {
                drop(note);
                if std::fs::remove_dir_all(folder).is_ok() {
                    let _ = std::fs::remove_file(note_path);
                }
                return None;
            }
            let local_file = find_working_file(folder, &meta.file_name)?;
            let m = std::fs::metadata(&local_file).ok()?;
            let seen = (m.modified().ok(), m.len());
            let detection = meta
                .remote_version
                .as_ref()
                .map_or(ConflictDetection::Unavailable, |v| conflict_detection(v.strength));
            let id = if meta.id.is_empty() {
                folder_name.strip_prefix(FOLDER).unwrap_or(folder_name).to_string()
            } else {
                meta.id.clone()
            };
            if self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&id) {
                return None;
            }
            let mut inner = EditInner {
                fs: None,
                remote_path: meta.remote_path,
                file_name: meta.file_name,
                host_label: meta.host_label,
                endpoint: meta.endpoint,
                folder: folder.to_path_buf(),
                file: local_file,
                note: Some(note),
                synced: (
                    meta.synced_nanos.and_then(|n| {
                        u64::try_from(n / 1_000_000_000)
                            .ok()
                            .map(|s| UNIX_EPOCH + Duration::new(s, (n % 1_000_000_000) as u32))
                    }),
                    meta.synced_len,
                ),
                synced_hash: meta.synced_hash,
                seen,
                server_version: meta.remote_version,
                detection,
                reported_stamp: None,
                missing_since: None,
                state: EditState::Recovered,
                revision: 1,
                uploaded_revision: 0,
                last_synced_at: None,
                is_recovered: true,
                active_upload: None,
                cleaned: false,
                unsent: self.0.unsent.mark(),
            };
            inner.sync_unsent_mark();
            let snap = inner.snapshot(&id);
            let managed = Arc::new(ManagedEdit {
                id: id.clone(),
                wake: Arc::new(Notify::new()),
                stop: AtomicBool::new(false),
                snapshot: Mutex::new(snap.clone()),
                inner: tokio::sync::Mutex::new(inner),
            });
            self.register_session(id, managed);
            let _ = self.0.events.send(EditManagerEvent::Changed(Box::new(snap.clone())));
            return Some(snap);
        }
        // Legacy plain-text note format.
        if text == FETCHING || only_unchanged(folder, &text).unwrap_or(false) {
            drop(note);
            if std::fs::remove_dir_all(folder).is_ok() {
                let _ = std::fs::remove_file(note_path);
            }
            return None;
        }
        let local_file = find_first_file(folder)?;
        let file_name =
            local_file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let m = std::fs::metadata(&local_file).ok()?;
        let seen = (m.modified().ok(), m.len());
        let id = folder_name.strip_prefix(FOLDER).unwrap_or(folder_name).to_string();
        if self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&id) {
            return None;
        }
        let mut inner = EditInner {
            fs: None,
            remote_path: file_name.clone(),
            file_name,
            host_label: String::new(),
            endpoint: None,
            folder: folder.to_path_buf(),
            file: local_file,
            note: Some(note),
            synced: (None, 0),
            synced_hash: None,
            seen,
            server_version: None,
            detection: ConflictDetection::Unavailable,
            reported_stamp: None,
            missing_since: None,
            state: EditState::Recovered,
            revision: 1,
            uploaded_revision: 0,
            last_synced_at: None,
            is_recovered: true,
            active_upload: None,
            cleaned: false,
            unsent: self.0.unsent.mark(),
        };
        inner.sync_unsent_mark();
        let snap = inner.snapshot(&id);
        let managed = Arc::new(ManagedEdit {
            id: id.clone(),
            wake: Arc::new(Notify::new()),
            stop: AtomicBool::new(false),
            snapshot: Mutex::new(snap.clone()),
            inner: tokio::sync::Mutex::new(inner),
        });
        self.register_session(id, managed);
        let _ = self.0.events.send(EditManagerEvent::Changed(Box::new(snap.clone())));
        Some(snap)
    }

    fn register_session(&self, id: String, managed: Arc<ManagedEdit>) {
        self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner).insert(id.clone(), managed);
        let mut order = self.0.order.lock().unwrap_or_else(PoisonError::into_inner);
        if !order.contains(&id) {
            order.push(id);
        }
    }

    /// Finds an existing non-closed session matching the same remote destination.
    fn find_existing(
        &self,
        remote: &str,
        host_label: &str,
        endpoint: Option<&EndpointRef>,
    ) -> Option<EditInfo> {
        let sessions = self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        sessions.values().find_map(|s| {
            let info = s.info();
            if info.state == EditState::Closed || info.remote_path != remote {
                return None;
            }
            let same_place = match (&info.endpoint, endpoint) {
                (Some(a), Some(b)) => a.kind == b.kind && a.key == b.key,
                _ => info.host_label == host_label,
            };
            same_place.then_some(info)
        })
    }

    /// Opens a remote file for external editing: downloads a private working copy, registers the session,
    /// and starts watching for saves. If the exact same remote file is already open, returns its session.
    pub async fn open(
        &self,
        fs: Arc<dyn FileSystem>,
        remote: &str,
        host_label: &str,
        endpoint: Option<EndpointRef>,
        cancel: &Cancel,
    ) -> Result<EditInfo> {
        let resolved_endpoint =
            endpoint.or_else(|| fs.endpoint().map(|(kind, key)| EndpointRef::new(&kind, &key, fs.as_ref())));
        if let Some(existing) = self.find_existing(remote, host_label, resolved_endpoint.as_ref()) {
            return Ok(existing);
        }
        let safe = safe_local_name(remote)?;
        tokio::fs::create_dir_all(&self.0.editing_folder).await?;
        let id = new_id();
        let folder = self.0.editing_folder.join(format!("{FOLDER}{id}"));
        let file = folder.join(&safe);
        let mut note = Note::new(&folder)?;
        if let Err(e) = private_folder(&folder).await {
            let _ = std::fs::remove_file(&note.path);
            return Err(e);
        }
        let file_name = remote_name(remote);
        let initial_meta = PersistedEdit {
            version: 1,
            id: id.clone(),
            remote_path: remote.to_string(),
            host_label: host_label.to_string(),
            endpoint: resolved_endpoint.clone(),
            file_name: file_name.clone(),
            synced_len: 0,
            synced_nanos: None,
            synced_hash: None,
            remote_version: None,
            fetching: true,
        };
        let _ = note.write_meta(&initial_meta);

        let initial_inner = EditInner {
            fs: Some(fs.clone()),
            remote_path: remote.to_string(),
            file_name: file_name.clone(),
            host_label: host_label.to_string(),
            endpoint: resolved_endpoint,
            folder: folder.clone(),
            file: file.clone(),
            note: Some(note),
            synced: (None, 0),
            synced_hash: None,
            seen: (None, 0),
            server_version: None,
            detection: ConflictDetection::Unavailable,
            reported_stamp: None,
            missing_since: None,
            state: EditState::Preparing,
            revision: 0,
            uploaded_revision: 0,
            last_synced_at: None,
            is_recovered: false,
            active_upload: None,
            cleaned: false,
            unsent: self.0.unsent.mark(),
        };
        let snap = initial_inner.snapshot(&id);
        let managed = Arc::new(ManagedEdit {
            id: id.clone(),
            wake: Arc::new(Notify::new()),
            stop: AtomicBool::new(false),
            snapshot: Mutex::new(snap.clone()),
            inner: tokio::sync::Mutex::new(initial_inner),
        });
        self.register_session(id.clone(), managed.clone());
        let _ = self.0.events.send(EditManagerEvent::Changed(Box::new(snap)));

        // Download into the private working folder.
        let version = match download_to_local(&fs, remote, &file, cancel).await {
            Ok(v) => v,
            Err(e) => {
                // Clean up failed initial download and remove session.
                self.remove_session_internal(&id, true).await;
                return Err(e);
            }
        };
        let stamp = look_async(&file).await.unwrap_or((None, 0));
        let hash = hash_file(file.clone()).await.ok();
        let now_unix = self.0.clock.unix();

        let info = {
            let mut inner = managed.inner.lock().await;
            inner.synced = stamp;
            inner.synced_hash = hash;
            inner.seen = stamp;
            inner.detection = conflict_detection(version.strength);
            inner.server_version = Some(version);
            inner.last_synced_at = Some(now_unix);
            inner.state = EditState::Watching;
            inner.persist_note(&id, false);
            managed.publish(&mut inner, &self.0.events)
        };

        self.spawn_watcher(managed);
        Ok(info)
    }

    fn spawn_watcher(&self, managed: Arc<ManagedEdit>) {
        let manager = self.clone();
        self.0.runtime.spawn(async move {
            let mut last_activity = Instant::now();
            loop {
                if managed.stop.load(Ordering::SeqCst) {
                    break;
                }
                let wait = manager
                    .0
                    .poll_override
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .unwrap_or_else(|| next_look(last_activity.elapsed()));
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = managed.wake.notified() => {}
                }
                if managed.stop.load(Ordering::SeqCst) {
                    break;
                }
                if manager.poll_session(&managed).await {
                    last_activity = Instant::now();
                }
            }
        });
    }

    /// Deterministically checks one session right now (useful for tests and manual refresh).
    pub async fn check_now(&self, id: &str) -> Result<EditInfo> {
        let managed = self.session(id)?;
        let _ = self.poll_session(&managed).await;
        Ok(managed.info())
    }

    /// Runs one watch cycle for `managed`. Returns `true` if any activity occurred.
    async fn poll_session(&self, managed: &Arc<ManagedEdit>) -> bool {
        let mut inner = managed.inner.lock().await;
        if matches!(inner.state, EditState::Preparing | EditState::Closed) {
            return false;
        }
        let Some(now) = look_async(&inner.file).await else {
            // File temporarily missing (e.g., atomic rename save in progress).
            let grace = self
                .0
                .missing_grace_override
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .unwrap_or(MISSING_GRACE);
            let since = *inner.missing_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= grace && !matches!(inner.state, EditState::Failed { .. }) {
                inner.state = EditState::Failed {
                    message: "The local working file was removed.".into(),
                    recoverable: false,
                    needs_reconnect: false,
                };
                managed.publish(&mut inner, &self.0.events);
                return true;
            }
            return false;
        };
        inner.missing_since = None;

        let settled = now == inner.seen;
        let changed_since_last_look = now != inner.seen;
        inner.seen = now;

        // If user saved again in the external editor while a conflict is open, note it without overwriting!
        if matches!(inner.state, EditState::Conflict(_)) {
            if changed_since_last_look && now != inner.synced {
                inner.revision = inner.revision.saturating_add(1);
                if let EditState::Conflict(ref mut conflict) = inner.state {
                    conflict.local_size = now.1;
                    conflict.local_modified = system_time_unix(now.0);
                    conflict.local_changed_since_conflict = true;
                }
                managed.publish(&mut inner, &self.0.events);
                return true;
            }
            return false;
        }

        // Recovered sessions never auto-upload until the user explicitly chooses to send.
        if inner.state == EditState::Recovered {
            if changed_since_last_look {
                inner.revision = inner.revision.saturating_add(1);
                managed.publish(&mut inner, &self.0.events);
                return true;
            }
            return false;
        }

        // If an upload is currently in flight, only record newer local edits so completion won't mark them synced.
        if inner.active_upload.is_some() {
            if changed_since_last_look && now != inner.synced {
                inner.revision = inner.revision.saturating_add(1);
                managed.publish(&mut inner, &self.0.events);
                return true;
            }
            return false;
        }

        if now == inner.synced {
            return false;
        }

        if !settled {
            // First look seeing this new stamp: mark LocalChanges and wait for the next look to settle.
            inner.revision = inner.revision.saturating_add(1);
            if !matches!(inner.state, EditState::LocalChanges) {
                inner.state = EditState::LocalChanges;
                managed.publish(&mut inner, &self.0.events);
            }
            return true;
        }

        // Already reported this exact stamp as failed/conflicted: wait for user action or a newer save.
        if inner.reported_stamp == Some(now) && matches!(inner.state, EditState::Failed { .. }) {
            return false;
        }

        // While vault is locked, keep local changes marked without attempting network/auth work.
        if self.is_locked() {
            if !matches!(inner.state, EditState::LocalChanges) {
                inner.state = EditState::LocalChanges;
                managed.publish(&mut inner, &self.0.events);
            }
            return false;
        }

        // Settled change: hash to deduplicate identical-content / no-op saves.
        let current_hash = match hash_file(inner.file.clone()).await {
            Ok(h) => h,
            Err(_) => return false,
        };
        if inner.synced_hash.as_deref() == Some(current_hash.as_str()) {
            inner.synced = now;
            inner.reported_stamp = None;
            inner.state = EditState::Watching;
            inner.persist_note(&managed.id, false);
            managed.publish(&mut inner, &self.0.events);
            return true;
        }

        // Ensure revision reflects unsent change even if settled on first check_now after external write.
        if inner.revision <= inner.uploaded_revision {
            inner.revision = inner.uploaded_revision.saturating_add(1);
        }

        self.start_checked_upload(managed, &mut inner, now, current_hash, None).await;
        true
    }

    /// Checks remote state and either enters `Conflict` or submits an upload job to `TransferQueue`.
    async fn start_checked_upload(
        &self,
        managed: &Arc<ManagedEdit>,
        inner: &mut EditInner,
        stamp: Stamp,
        hash: String,
        force_overwrite: Option<Option<VersionToken>>,
    ) {
        let Some(fs) = inner.fs.clone() else {
            inner.reported_stamp = Some(stamp);
            inner.state = EditState::Failed {
                message: "Not connected to the server.".into(),
                recoverable: true,
                needs_reconnect: true,
            };
            managed.publish(inner, &self.0.events);
            return;
        };

        let expected_dest = if let Some(forced_expected) = force_overwrite {
            forced_expected
        } else {
            match fs.version(&inner.remote_path).await {
                Ok(current) => {
                    inner.detection = conflict_detection(current.strength);
                    match inner.server_version.as_ref().map(|v| v.compare(&current)) {
                        Some(Sameness::Same) => {
                            if current.strength == Strength::None {
                                inner.reported_stamp = Some(stamp);
                                inner.state = EditState::Conflict(Box::new(EditConflict {
                                    kind: EditConflictKind::Unverifiable,
                                    detection: inner.detection,
                                    expected_version: inner.server_version.clone(),
                                    remote_version: Some(current.clone()),
                                    local_size: stamp.1,
                                    local_modified: system_time_unix(stamp.0),
                                    remote_size: Some(current.size),
                                    remote_modified: current.modified,
                                    local_changed_since_conflict: false,
                                }));
                                managed.publish(inner, &self.0.events);
                                return;
                            }
                            Some(current)
                        }
                        Some(Sameness::Changed) => {
                            inner.reported_stamp = Some(stamp);
                            inner.state = EditState::Conflict(Box::new(EditConflict {
                                kind: EditConflictKind::ModifiedOnServer,
                                detection: inner.detection,
                                expected_version: inner.server_version.clone(),
                                remote_version: Some(current.clone()),
                                local_size: stamp.1,
                                local_modified: system_time_unix(stamp.0),
                                remote_size: Some(current.size),
                                remote_modified: current.modified,
                                local_changed_since_conflict: false,
                            }));
                            managed.publish(inner, &self.0.events);
                            return;
                        }
                        Some(Sameness::Unknown) | None => {
                            inner.reported_stamp = Some(stamp);
                            inner.state = EditState::Conflict(Box::new(EditConflict {
                                kind: EditConflictKind::Unverifiable,
                                detection: inner.detection,
                                expected_version: inner.server_version.clone(),
                                remote_version: Some(current.clone()),
                                local_size: stamp.1,
                                local_modified: system_time_unix(stamp.0),
                                remote_size: Some(current.size),
                                remote_modified: current.modified,
                                local_changed_since_conflict: false,
                            }));
                            managed.publish(inner, &self.0.events);
                            return;
                        }
                    }
                }
                Err(Error::NotFound(_)) => {
                    inner.reported_stamp = Some(stamp);
                    inner.state = EditState::Conflict(Box::new(EditConflict {
                        kind: EditConflictKind::DeletedOnServer,
                        detection: inner.detection,
                        expected_version: inner.server_version.clone(),
                        remote_version: None,
                        local_size: stamp.1,
                        local_modified: system_time_unix(stamp.0),
                        remote_size: None,
                        remote_modified: None,
                        local_changed_since_conflict: false,
                    }));
                    managed.publish(inner, &self.0.events);
                    return;
                }
                Err(e) => {
                    inner.reported_stamp = Some(stamp);
                    inner.state = EditState::Failed {
                        message: crate::words::plain(&e),
                        recoverable: true,
                        needs_reconnect: matches!(e, Error::Connect(_) | Error::Auth(_)),
                    };
                    managed.publish(inner, &self.0.events);
                    return;
                }
            }
        };

        self.enqueue_upload(managed, inner, fs, inner.remote_path.clone(), stamp, hash, expected_dest, false)
            .await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn enqueue_upload(
        &self,
        managed: &Arc<ManagedEdit>,
        inner: &mut EditInner,
        fs: Arc<dyn FileSystem>,
        target_path: String,
        stamp: Stamp,
        hash: String,
        expected_destination: Option<VersionToken>,
        save_copy_remote: bool,
    ) {
        let local_from = with_slashes(&inner.file.to_string_lossy());
        let expected_source = self.0.local_fs.version(&local_from).await.ok();
        let req = TransferRequest {
            from: self.0.local_fs.clone(),
            from_path: local_from,
            to: fs,
            to_path: target_path.clone(),
            policy: ConflictPolicy::Overwrite,
            preserve_dates: false,
        };
        let opts = JobOptions {
            expected_destination,
            expected_source,
            endpoints: inner
                .endpoint
                .clone()
                .map(|ep| (EndpointRef::new("local", "", self.0.local_fs.as_ref()), ep)),
            ..JobOptions::default()
        };

        // Subscribe BEFORE adding so fast completions can never be missed.
        let rx = self.0.transfers.subscribe();
        let job_id = self.0.transfers.add_with(req, opts);
        let revision = inner.revision;
        inner.active_upload =
            Some(ActiveUpload { job_id, revision, stamp, hash, target_path, save_copy_remote });
        inner.reported_stamp = None;
        inner.state = EditState::UploadQueued { job_id };
        managed.publish(inner, &self.0.events);

        self.spawn_job_monitor(managed.clone(), job_id, rx);
    }

    fn spawn_job_monitor(
        &self,
        managed: Arc<ManagedEdit>,
        job_id: JobId,
        mut rx: broadcast::Receiver<TransferEvent>,
    ) {
        let manager = self.clone();
        self.0.runtime.spawn(async move {
            loop {
                if let Ok(status) = manager.0.transfers.status(job_id) {
                    if status.state.is_over() {
                        manager.finish_upload_job(&managed, job_id, status.state, status.error).await;
                        return;
                    }
                    if status.state == JobState::AwaitingPolicyApproval {
                        let mut inner = managed.inner.lock().await;
                        if inner.active_upload.as_ref().is_some_and(|u| u.job_id == job_id) {
                            let message = status
                                .error
                                .unwrap_or_else(|| "Upload is blocked by organisation policy.".into());
                            inner.state =
                                EditState::Failed { message, recoverable: true, needs_reconnect: false };
                            managed.publish(&mut inner, &manager.0.events);
                        }
                    } else if status.state.is_moving() {
                        let mut inner = managed.inner.lock().await;
                        if inner.active_upload.as_ref().is_some_and(|u| u.job_id == job_id)
                            && !matches!(inner.state, EditState::Uploading { .. })
                        {
                            inner.state = EditState::Uploading { job_id };
                            managed.publish(&mut inner, &manager.0.events);
                        }
                    }
                }
                match rx.recv().await {
                    Ok(TransferEvent::Changed(s)) if s.id == job_id => {
                        if s.state.is_over() {
                            manager.finish_upload_job(&managed, job_id, s.state, s.error).await;
                            return;
                        }
                        if s.state == JobState::AwaitingPolicyApproval {
                            let mut inner = managed.inner.lock().await;
                            if inner.active_upload.as_ref().is_some_and(|u| u.job_id == job_id) {
                                let message = s
                                    .error
                                    .unwrap_or_else(|| "Upload is blocked by organisation policy.".into());
                                inner.state =
                                    EditState::Failed { message, recoverable: true, needs_reconnect: false };
                                managed.publish(&mut inner, &manager.0.events);
                            }
                        } else if s.state.is_moving() {
                            let mut inner = managed.inner.lock().await;
                            if inner.active_upload.as_ref().is_some_and(|u| u.job_id == job_id)
                                && !matches!(inner.state, EditState::Uploading { .. })
                            {
                                inner.state = EditState::Uploading { job_id };
                                managed.publish(&mut inner, &manager.0.events);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        // Re-check status at top of loop.
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        if let Ok(status) = manager.0.transfers.status(job_id) {
                            manager.finish_upload_job(&managed, job_id, status.state, status.error).await;
                        }
                        return;
                    }
                }
            }
        });
    }

    async fn finish_upload_job(
        &self,
        managed: &Arc<ManagedEdit>,
        job_id: JobId,
        state: JobState,
        error: Option<String>,
    ) {
        let mut inner = managed.inner.lock().await;
        // Ignore stale completion events that no longer belong to the active upload.
        let Some(upload) = inner.active_upload.take().filter(|u| u.job_id == job_id) else {
            return;
        };

        match state {
            JobState::Completed => {
                let target_path = upload.target_path.clone();
                if upload.save_copy_remote {
                    // Switch this session to track the newly created remote copy so later saves work seamlessly.
                    inner.remote_path = target_path.clone();
                    inner.file_name = remote_name(&target_path);
                }
                let new_remote_version = match inner.fs.as_ref() {
                    Some(fs) => fs.version(&inner.remote_path).await.ok(),
                    None => None,
                };
                if let Some(v) = new_remote_version {
                    inner.detection = conflict_detection(v.strength);
                    inner.server_version = Some(v);
                }
                inner.last_synced_at = Some(self.0.clock.unix());
                inner.is_recovered = false;

                // Check whether a newer local save happened while this upload was running.
                let current_stamp = look_async(&inner.file).await;
                let current_hash = hash_file(inner.file.clone()).await.ok();
                let still_same = current_stamp == Some(upload.stamp)
                    || current_hash.as_deref() == Some(upload.hash.as_str());

                if still_same && inner.revision == upload.revision {
                    inner.synced = current_stamp.unwrap_or(upload.stamp);
                    inner.seen = inner.synced;
                    inner.synced_hash = Some(upload.hash);
                    inner.uploaded_revision = upload.revision;
                    inner.reported_stamp = None;
                    inner.state = EditState::Synced;
                    inner.persist_note(&managed.id, false);
                    managed.publish(&mut inner, &self.0.events);
                } else {
                    // Newer local edit arrived during upload: never mark it synced!
                    inner.synced = upload.stamp;
                    inner.synced_hash = Some(upload.hash);
                    inner.uploaded_revision = upload.revision;
                    inner.state = EditState::LocalChanges;
                    inner.persist_note(&managed.id, false);
                    managed.publish(&mut inner, &self.0.events);
                    managed.wake.notify_one();
                }
            }
            JobState::Cancelled => {
                inner.reported_stamp = Some(upload.stamp);
                inner.state = EditState::Failed {
                    message: "Upload was cancelled.".into(),
                    recoverable: true,
                    needs_reconnect: false,
                };
                managed.publish(&mut inner, &self.0.events);
            }
            _ => {
                let err_text = error.unwrap_or_else(|| "Upload failed.".into());
                if err_text.contains(VERSION_MISMATCH_MSG) {
                    // Check whether source or destination changed.
                    let current_hash = hash_file(inner.file.clone()).await.ok();
                    if current_hash.as_deref() != Some(upload.hash.as_str()) {
                        // Local file changed while upload was starting: retry with the newer save.
                        inner.state = EditState::LocalChanges;
                        managed.publish(&mut inner, &self.0.events);
                        managed.wake.notify_one();
                        return;
                    }
                    // Remote file changed between pre-check and final replace!
                    let current_remote = match inner.fs.as_ref() {
                        Some(fs) => fs.version(&inner.remote_path).await,
                        None => Err(Error::Connect("not connected".into())),
                    };
                    let (kind, remote_version, remote_size, remote_modified) = match current_remote {
                        Ok(v) => {
                            (EditConflictKind::ModifiedOnServer, Some(v.clone()), Some(v.size), v.modified)
                        }
                        Err(Error::NotFound(_)) => (EditConflictKind::DeletedOnServer, None, None, None),
                        Err(_) => (EditConflictKind::ModifiedOnServer, None, None, None),
                    };
                    inner.reported_stamp = Some(upload.stamp);
                    inner.state = EditState::Conflict(Box::new(EditConflict {
                        kind,
                        detection: inner.detection,
                        expected_version: inner.server_version.clone(),
                        remote_version,
                        local_size: upload.stamp.1,
                        local_modified: system_time_unix(upload.stamp.0),
                        remote_size,
                        remote_modified,
                        local_changed_since_conflict: false,
                    }));
                    managed.publish(&mut inner, &self.0.events);
                } else {
                    let needs_reconnect = err_text.to_lowercase().contains("connect")
                        || err_text.to_lowercase().contains("closed")
                        || err_text.to_lowercase().contains("sign in");
                    inner.reported_stamp = Some(upload.stamp);
                    inner.state = EditState::Failed { message: err_text, recoverable: true, needs_reconnect };
                    managed.publish(&mut inner, &self.0.events);
                }
            }
        }
    }

    /// Retries a failed upload or initiates upload for a recovered session (checking remote version first).
    pub async fn retry(&self, id: &str) -> Result<EditInfo> {
        if self.is_locked() {
            return Err(Error::Denied("Unlock Shellglow before sending changes.".into()));
        }
        let managed = self.session(id)?;
        let mut inner = managed.inner.lock().await;
        if inner.active_upload.is_some() {
            return Ok(managed.info());
        }

        // Reconnect if needed (e.g., recovered session or dropped connection).
        let needs_fs = inner.fs.as_ref().is_none_or(|fs| fs.is_closed());
        if needs_fs {
            let Some(ep) = inner.endpoint.clone() else {
                inner.state = EditState::Failed {
                    message:
                        "This copy cannot be reconnected automatically. Save a copy on this computer instead."
                            .into(),
                    recoverable: false,
                    needs_reconnect: false,
                };
                return Ok(managed.publish(&mut inner, &self.0.events));
            };
            let resolver = self.0.resolver.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let Some(resolver) = resolver else {
                return Err(Error::Unsupported("Reconnection is not available.".into()));
            };
            match resolver.resolve(&ep).await {
                Ok(fs) => {
                    inner.fs = Some(fs);
                    // Start watcher if this was a recovered session.
                    if inner.is_recovered {
                        self.spawn_watcher(managed.clone());
                    }
                }
                Err(e) => {
                    inner.state = EditState::Failed {
                        message: crate::words::plain(&e),
                        recoverable: true,
                        needs_reconnect: true,
                    };
                    return Ok(managed.publish(&mut inner, &self.0.events));
                }
            }
        }

        let stamp =
            look_async(&inner.file).await.ok_or_else(|| Error::NotFound(inner.file.display().to_string()))?;
        let hash = hash_file(inner.file.clone()).await?;
        inner.seen = stamp;
        if inner.revision <= inner.uploaded_revision {
            inner.revision = inner.uploaded_revision.saturating_add(1);
        }
        self.start_checked_upload(&managed, &mut inner, stamp, hash, None).await;
        Ok(managed.info())
    }

    /// Re-attaches a fresh filesystem handle to an existing session (e.g. after the user reconnects a host).
    pub async fn reattach(&self, id: &str, fs: Arc<dyn FileSystem>) -> Result<EditInfo> {
        let managed = self.session(id)?;
        let mut inner = managed.inner.lock().await;
        inner.fs = Some(fs);
        if matches!(inner.state, EditState::Failed { needs_reconnect: true, .. }) {
            inner.state = EditState::LocalChanges;
            inner.reported_stamp = None;
            managed.publish(&mut inner, &self.0.events);
            managed.wake.notify_one();
        }
        Ok(managed.info())
    }

    /// Resolves a conflict on session `id` according to the user's explicit choice.
    pub async fn resolve(&self, id: &str, resolution: EditResolution) -> Result<EditInfo> {
        let managed = self.session(id)?;
        match resolution {
            EditResolution::Cancel => Ok(managed.info()),
            EditResolution::SaveCopyLocal(dest) => {
                let src = {
                    let inner = managed.inner.lock().await;
                    inner.file.clone()
                };
                if !tokio::fs::try_exists(&src).await.unwrap_or(false) {
                    return Err(Error::NotFound(src.display().to_string()));
                }
                tokio::fs::copy(&src, &dest).await?;
                Ok(managed.info())
            }
            EditResolution::KeepRemoteReload => {
                if self.is_locked() {
                    return Err(Error::Denied("Unlock Shellglow before reloading from the server.".into()));
                }
                let mut inner = managed.inner.lock().await;
                let fs = inner.fs.clone().ok_or_else(|| Error::Connect("not connected".into()))?;
                let cancel = Cancel::new();
                let version = download_to_local(&fs, &inner.remote_path, &inner.file, &cancel).await?;
                let stamp = look_async(&inner.file).await.unwrap_or((None, 0));
                let hash = hash_file(inner.file.clone()).await.ok();
                inner.synced = stamp;
                inner.seen = stamp;
                inner.synced_hash = hash;
                inner.detection = conflict_detection(version.strength);
                inner.server_version = Some(version);
                inner.reported_stamp = None;
                inner.uploaded_revision = inner.revision;
                inner.last_synced_at = Some(self.0.clock.unix());
                inner.is_recovered = false;
                inner.state = EditState::Watching;
                inner.persist_note(&managed.id, false);
                Ok(managed.publish(&mut inner, &self.0.events))
            }
            EditResolution::OverwriteRemote => {
                if self.is_locked() {
                    return Err(Error::Denied("Unlock Shellglow before sending changes.".into()));
                }
                let mut inner = managed.inner.lock().await;
                let conflict = match &inner.state {
                    EditState::Conflict(c) => (**c).clone(),
                    _ => return Ok(managed.info()),
                };
                let fs = inner.fs.clone().ok_or_else(|| Error::Connect("not connected".into()))?;
                let stamp = look_async(&inner.file)
                    .await
                    .ok_or_else(|| Error::NotFound(inner.file.display().to_string()))?;
                let hash = hash_file(inner.file.clone()).await?;
                inner.seen = stamp;

                // Revalidate remote state before overwriting so a newer concurrent change is never silently lost.
                let expected_dest = match fs.version(&inner.remote_path).await {
                    Ok(now_remote) => {
                        if conflict.kind == EditConflictKind::DeletedOnServer {
                            // File was re-created while user was deciding!
                            inner.state = EditState::Conflict(Box::new(EditConflict {
                                kind: EditConflictKind::ChangedDuringResolution,
                                detection: conflict_detection(now_remote.strength),
                                expected_version: inner.server_version.clone(),
                                remote_version: Some(now_remote.clone()),
                                local_size: stamp.1,
                                local_modified: system_time_unix(stamp.0),
                                remote_size: Some(now_remote.size),
                                remote_modified: now_remote.modified,
                                local_changed_since_conflict: false,
                            }));
                            return Ok(managed.publish(&mut inner, &self.0.events));
                        }
                        if let Some(seen_remote) = &conflict.remote_version
                            && seen_remote.compare(&now_remote) == Sameness::Changed
                        {
                            // Remote changed AGAIN during resolution!
                            inner.state = EditState::Conflict(Box::new(EditConflict {
                                kind: EditConflictKind::ChangedDuringResolution,
                                detection: conflict_detection(now_remote.strength),
                                expected_version: inner.server_version.clone(),
                                remote_version: Some(now_remote.clone()),
                                local_size: stamp.1,
                                local_modified: system_time_unix(stamp.0),
                                remote_size: Some(now_remote.size),
                                remote_modified: now_remote.modified,
                                local_changed_since_conflict: false,
                            }));
                            return Ok(managed.publish(&mut inner, &self.0.events));
                        }
                        if now_remote.strength == Strength::None { None } else { Some(now_remote) }
                    }
                    Err(Error::NotFound(_)) => {
                        if conflict.kind != EditConflictKind::DeletedOnServer {
                            // Remote was deleted while user was deciding!
                            inner.state = EditState::Conflict(Box::new(EditConflict {
                                kind: EditConflictKind::DeletedOnServer,
                                detection: inner.detection,
                                expected_version: inner.server_version.clone(),
                                remote_version: None,
                                local_size: stamp.1,
                                local_modified: system_time_unix(stamp.0),
                                remote_size: None,
                                remote_modified: None,
                                local_changed_since_conflict: false,
                            }));
                            return Ok(managed.publish(&mut inner, &self.0.events));
                        }
                        None
                    }
                    Err(e) => {
                        inner.state = EditState::Failed {
                            message: crate::words::plain(&e),
                            recoverable: true,
                            needs_reconnect: matches!(e, Error::Connect(_) | Error::Auth(_)),
                        };
                        return Ok(managed.publish(&mut inner, &self.0.events));
                    }
                };

                self.start_checked_upload(&managed, &mut inner, stamp, hash, Some(expected_dest)).await;
                Ok(managed.info())
            }
            EditResolution::SaveCopyRemote => {
                if self.is_locked() {
                    return Err(Error::Denied("Unlock Shellglow before sending changes.".into()));
                }
                let mut inner = managed.inner.lock().await;
                let fs = inner.fs.clone().ok_or_else(|| Error::Connect("not connected".into()))?;
                let stamp = look_async(&inner.file)
                    .await
                    .ok_or_else(|| Error::NotFound(inner.file.display().to_string()))?;
                let hash = hash_file(inner.file.clone()).await?;
                inner.seen = stamp;

                let new_remote = find_free_remote_copy(fs.as_ref(), &inner.remote_path).await?;
                self.enqueue_upload(&managed, &mut inner, fs, new_remote, stamp, hash, None, true).await;
                Ok(managed.info())
            }
        }
    }

    /// Cancels an active upload for `id`, preserving local unsent changes so the user can retry later.
    pub async fn cancel_upload(&self, id: &str) -> Result<EditInfo> {
        let managed = self.session(id)?;
        let job_id = {
            let inner = managed.inner.lock().await;
            inner.active_upload.as_ref().map(|u| u.job_id)
        };
        if let Some(jid) = job_id {
            let _ = self.0.transfers.cancel(jid);
        }
        Ok(managed.info())
    }

    /// Finishes and cleans up an editing session. If the session still has unsent changes and
    /// `discard_unsent` is `false`, returns an error so the caller can ask for confirmation first.
    pub async fn finish(&self, id: &str, discard_unsent: bool) -> Result<()> {
        let managed = self.session(id)?;
        if !discard_unsent && managed.info().has_unsent_changes {
            return Err(Error::Invalid("This file has unsent changes.".into()));
        }
        self.remove_session_internal(id, true).await;
        Ok(())
    }

    /// Stops all watcher tasks for application shutdown.
    /// Synced sessions are tidied up; sessions with unsent changes keep their working copy and `.state` note
    /// on disk for startup recovery.
    pub async fn stop(&self) {
        let all: Vec<(String, Arc<ManagedEdit>)> = {
            let mut sessions = self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            self.0.order.lock().unwrap_or_else(PoisonError::into_inner).clear();
            sessions.drain().collect()
        };
        for (_, managed) in all {
            managed.stop.store(true, Ordering::SeqCst);
            managed.wake.notify_one();
            let mut inner = managed.inner.lock().await;
            if let Some(u) = inner.active_upload.take() {
                let _ = self.0.transfers.cancel(u.job_id);
            }
            if !inner.has_unsent() && !inner.cleaned {
                let note_path = inner.note.take().map(|n| n.path);
                if tokio::fs::remove_dir_all(&inner.folder).await.is_ok()
                    && let Some(np) = note_path
                {
                    let _ = tokio::fs::remove_file(np).await;
                }
                inner.cleaned = true;
            }
            // Drop lock on note so startup recovery can inspect unsent copies cleanly.
            inner.note = None;
            inner.state = EditState::Closed;
            inner.unsent.set(false);
        }
    }

    async fn remove_session_internal(&self, id: &str, tidy_files: bool) {
        let managed = {
            self.0.order.lock().unwrap_or_else(PoisonError::into_inner).retain(|x| x != id);
            self.0.sessions.lock().unwrap_or_else(PoisonError::into_inner).remove(id)
        };
        if let Some(managed) = managed {
            managed.stop.store(true, Ordering::SeqCst);
            managed.wake.notify_one();
            let mut inner = managed.inner.lock().await;
            if let Some(u) = inner.active_upload.take() {
                let _ = self.0.transfers.cancel(u.job_id);
            }
            if tidy_files && !inner.cleaned {
                let note_path = inner.note.take().map(|n| n.path);
                if tokio::fs::remove_dir_all(&inner.folder).await.is_ok()
                    && let Some(np) = note_path
                {
                    let _ = tokio::fs::remove_file(np).await;
                }
                inner.cleaned = true;
            } else {
                inner.note = None;
            }
            inner.state = EditState::Closed;
            inner.unsent.set(false);
            let _ = self.0.events.send(EditManagerEvent::Removed(id.to_string()));
        }
    }

    fn session(&self, id: &str) -> Result<Arc<ManagedEdit>> {
        self.0
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("editing session {id}")))
    }
}

async fn download_to_local(
    fs: &Arc<dyn FileSystem>,
    remote: &str,
    local: &Path,
    cancel: &Cancel,
) -> Result<VersionToken> {
    cancel.check()?;
    let before = cancel.guard(fs.version(remote)).await??;
    if before.kind == EntryKind::Folder {
        return Err(Error::Invalid(format!("{remote} is a folder")));
    }
    // A file that grows while it is fetched is fine, one that never ends is not.
    let limit = before.size.saturating_add(GROWTH);
    let mut file = tokio::fs::File::create(local).await?;
    let mut at = 0u64;
    loop {
        let data = cancel.guard(fs.read(remote, at, CHUNK)).await??;
        if data.is_empty() {
            break;
        }
        at = at.saturating_add(data.len() as u64);
        if at > limit {
            return Err(Error::Invalid(format!("{remote} keeps growing while it is fetched")));
        }
        file.write_all(&data).await?;
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    // Before the first look, so that marking it is not taken for a save.
    crate::transfer::local::mark_from_elsewhere(local.to_path_buf()).await;
    let after = cancel.guard(fs.version(remote)).await?.unwrap_or(before);
    Ok(after)
}

async fn look_async(path: &Path) -> Option<Stamp> {
    let m = tokio::fs::metadata(path).await.ok()?;
    Some((m.modified().ok(), m.len()))
}

fn find_working_file(folder: &Path, preferred_name: &str) -> Option<PathBuf> {
    if let Ok(safe) = safe_local_name(preferred_name) {
        let candidate = folder.join(safe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    find_first_file(folder)
}

fn find_first_file(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).find(|p| p.is_file())
}

/// Finds a non-colliding sibling name on the server: `name (1).ext`, `name (2).ext`, ...
async fn find_free_remote_copy(fs: &dyn FileSystem, remote: &str) -> Result<String> {
    let dir = remote_parent(remote);
    let name = remote_name(remote);
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (name.get(..i).unwrap_or(&name), name.get(i..).unwrap_or("")),
        _ => (name.as_str(), ""),
    };
    for n in 1..=999u32 {
        let candidate_name = format!("{stem} ({n}){ext}");
        let candidate = if dir.is_empty() || dir == "/" {
            format!("/{candidate_name}")
        } else {
            format!("{dir}/{candidate_name}")
        };
        match fs.stat(&candidate).await {
            Err(Error::NotFound(_)) => return Ok(candidate),
            Ok(_) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::Invalid("Could not find a free file name on the server.".into()))
}

#[cfg(unix)]
async fn private_folder(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    Ok(tokio::fs::DirBuilder::new().mode(0o700).create(path).await?)
}
#[cfg(not(unix))]
async fn private_folder(path: &Path) -> Result<()> {
    // The profile is already private to the person on Windows.
    Ok(tokio::fs::create_dir(path).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_slow_down_while_nothing_changes() {
        assert_eq!(next_look(Duration::ZERO), Duration::from_secs(1));
        assert_eq!(next_look(Duration::from_secs(59)), Duration::from_secs(1));
        assert_eq!(next_look(Duration::from_secs(5 * 60)), Duration::from_secs(2));
        assert_eq!(next_look(Duration::from_secs(60 * 60)), Duration::from_secs(5));
    }

    #[test]
    fn remote_path_helpers_split_cleanly() {
        assert_eq!(remote_parent("/etc/nginx/nginx.conf"), "/etc/nginx");
        assert_eq!(remote_name("/etc/nginx/nginx.conf"), "nginx.conf");
        assert_eq!(remote_parent("/root.txt"), "/");
        assert_eq!(remote_name("/root.txt"), "root.txt");
    }
}
