// SPDX-License-Identifier: GPL-3.0-only
//! Editing a file from somewhere else in a local program: download, watch, upload on every save.

use super::CHUNK;
use crate::fs::FileSystem;
use crate::model::new_id;
use crate::tools::Cancel;
use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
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

/// One file being edited. Its private folder is removed when the session ends, unless a save in it
/// was never uploaded.
pub struct EditSession {
    fs: Arc<dyn FileSystem>,
    remote: String,
    folder: PathBuf,
    file: PathBuf,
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
        let folder = temp.join(format!("shellglow-edit-{}", new_id()));
        private_folder(&folder).await?;
        let mut session = Self {
            fs,
            remote: remote.into(),
            file: folder.join(safe),
            folder,
            synced: (None, 0),
            seen: (None, 0),
            server: None,
            reported: None,
            cleaned: false,
        };
        if let Err(e) = session.download(cancel).await {
            let _ = tokio::fs::remove_dir_all(&session.folder).await;
            session.cleaned = true;
            return Err(e);
        }
        Ok(session)
    }

    /// The file to open in an editor.
    pub fn local_path(&self) -> &Path {
        &self.file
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
        Ok(())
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
        EditEvent::Failed(e.to_string())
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
        self.reported = None;
        self.server = self.on_server().await.ok();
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
            let _ = tokio::fs::remove_dir_all(&self.folder).await;
            self.cleaned = true;
        }
    }
}

impl Drop for EditSession {
    fn drop(&mut self) {
        if !self.cleaned && !self.has_unsent_changes() {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

#[cfg(unix)]
async fn private_folder(path: &Path) -> Result<()> {
    Ok(tokio::fs::DirBuilder::new().mode(0o700).create(path).await?)
}
#[cfg(not(unix))]
async fn private_folder(path: &Path) -> Result<()> {
    // The person's temp folder is already private to them on Windows.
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
