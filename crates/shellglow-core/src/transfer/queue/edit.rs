// SPDX-License-Identifier: GPL-3.0-only
//! Editing a file from somewhere else in a local program: download, watch, upload on every save.

use super::CHUNK;
use crate::fs::FileSystem;
use crate::model::new_id;
use crate::tools::Cancel;
use crate::{Error, Result};
use std::io::{Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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

/// The note beside a private folder: what the local file looked like when it last matched the server. It stays
/// locked while the file is edited, so that after a crash [`clear_left_edits`] can tell a copy nobody needs from
/// one that is in use or holds a save the server never got.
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
    fn write(&mut self, text: &str) -> std::io::Result<()> {
        self.file.rewind()?;
        self.file.set_len(0)?;
        self.file.write_all(text.as_bytes())?;
        self.file.sync_data()
    }
    /// The local file and the server's are the same now.
    fn synced(&mut self, stamp: Stamp) -> std::io::Result<()> {
        self.write(&stamp_text(stamp).unwrap_or_default())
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
    (&mut file).take(256).read_to_string(&mut text)?;
    if folder.is_dir() {
        if text != FETCHING && !only_unchanged(folder, &text)? {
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

/// How many files being edited elsewhere hold a save their server doesn't have yet: closing the program asks
/// first. Each [`EditSession`] that is [counted](EditSession::counted) keeps its own part up to date, and takes it
/// back when it ends.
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
    /// The local file at the last look.
    seen: Stamp,
    /// Size and date on the server when last synchronised.
    server: Option<(u64, Option<i64>)>,
    /// The save that was already reported as not uploaded.
    reported: Option<Stamp>,
    /// The private folder was already dealt with, so dropping has nothing left to do.
    cleaned: bool,
    /// Its part of the count of edits not sent yet, once it is counted.
    unsent: Option<UnsentMark>,
}

impl EditSession {
    /// Downloads the file into a new private folder inside `temp`, giving up as soon as `cancel` is pressed.
    pub async fn open(fs: Arc<dyn FileSystem>, remote: &str, temp: &Path, cancel: &Cancel) -> Result<Self> {
        let name = remote.rsplit('/').next().unwrap_or_default();
        let safe: String = name
            .chars()
            .map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
            .collect();
        let safe = safe.trim_end_matches(['.', ' ']);
        if safe.is_empty() {
            return Err(Error::Invalid(format!("{remote} is not a file")));
        }
        // On Windows `COM1` or `nul.txt` would open a device, whatever folder it is in.
        let safe = if crate::servers::is_device_name(safe) { format!("_{safe}") } else { safe.to_string() };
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
            seen: (None, 0),
            server: None,
            reported: None,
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

    async fn on_server(&self) -> Result<(u64, Option<i64>)> {
        let e = self.fs.stat(&self.remote).await?;
        Ok((e.size, e.modified))
    }

    async fn download(&mut self, cancel: &Cancel) -> Result<()> {
        cancel.check()?;
        let server = cancel.guard(self.on_server()).await??;
        // A file that grows while it is fetched is fine, one that never ends is not.
        let limit = server.0.saturating_add(GROWTH);
        let mut file = tokio::fs::File::create(&self.file).await?;
        let mut at = 0u64;
        loop {
            let data = cancel.guard(self.fs.read(&self.remote, at, CHUNK)).await??;
            if data.is_empty() {
                break;
            }
            at = at.saturating_add(data.len() as u64);
            if at > limit {
                return Err(Error::Invalid(format!("{} keeps growing while it is fetched", self.remote)));
            }
            file.write_all(&data).await?;
        }
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        // Before the first look, so that marking it is not taken for a save.
        crate::transfer::local::mark_from_elsewhere(self.file.clone()).await;
        self.server = Some(server);
        self.synced = self.look().await.unwrap_or((None, 0));
        self.seen = self.synced;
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
        let now = self.look().await?;
        let settled = now == self.seen;
        self.seen = now;
        if !settled || now == self.synced || self.reported == Some(now) {
            return None;
        }
        let changed = match self.on_server().await {
            Ok(state) => Some(state) != self.server,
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
        // Left as it was, the file only looks changed, and is kept.
        let _ = self.note.synced(stamp);
        self.reported = None;
        self.server = self.on_server().await.ok();
        self.note_unsent();
        Ok(())
    }
}

/// How long a file that was opened for editing is watched after its last change.
const WATCH: Duration = Duration::from_secs(8 * 60 * 60);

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
    /// Send each save back, and tell about it. Nothing says when the editor is done, so this ends a long while
    /// after the last change.
    pub async fn watch(mut self, tell: impl Fn(EditEvent) + Send) {
        let mut last = Instant::now();
        let mut seen = self.seen;
        while last.elapsed() < WATCH && tokio::fs::try_exists(&self.file).await.unwrap_or(false) {
            tokio::time::sleep(next_look(last.elapsed())).await;
            let event = self.check().await;
            if self.seen != seen {
                // Any change to the file, sent or not yet, keeps the looks frequent.
                seen = self.seen;
                last = Instant::now();
            }
            if let Some(e) = event {
                last = Instant::now();
                tell(e);
            }
        }
        if self.look().await.is_none_or(|s| s == self.synced) {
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

#[cfg(unix)]
async fn private_folder(path: &Path) -> Result<()> {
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
}
