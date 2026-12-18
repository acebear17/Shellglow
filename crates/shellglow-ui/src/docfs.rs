// SPDX-License-Identifier: GPL-3.0-only
//! A server's file as the editor reads and writes it (ADR 0055 on ADR 0050).
//!
//! The editor asks a [`DocumentProvider`] for bytes and knows nothing of servers. This one answers from the
//! files the Files page reaches, through [`RemoteDocument`], so opening a file in a tab is held to what any
//! other use of those files is held to: reading is a download and saving an upload under the organisation's
//! rules, nothing is read or written while Shellglow is locked, a save goes only over the version that was
//! read, the file is held against other transfers while it is written, and the record of transfers says what
//! was read and written. Nothing is ever kept on this computer's disk.
//!
//! Every method waits for the server, so the editor calls them on threads of its own, never the window's.

use shellglow_core::engine::Core;
use shellglow_core::fs::{FileSystem, VersionToken as Version};
use shellglow_core::model::Id;
use shellglow_core::transfer::document::{
    ChangeState, ConflictState, OpenError, RemoteDocument, SaveAsOutcome, SaveAsTarget, SaveOptions,
    SaveOutcome,
};
use shellglow_core::transfer::policy::Operation;
use shellglow_core::transfer::queue::Direction;
use shellglow_core::{Error, Result};
use shellglow_editor::provider::{
    Capabilities, DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, SavedCopy, Sensitivity,
    VersionToken,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What the record of transfers names as having read or written the file.
const BY: &str = "editor";

/// One file of a server, for one document.
pub struct FsProvider {
    core: Arc<Core>,
    /// The saved host the files are a host's own: they are found again by it once their connection is gone.
    host: Option<Id>,
    /// What the place is called, for people.
    label: String,
    path: String,
    /// The most that is read or written as one document.
    limit: usize,
    /// It is asked for the file's text: the editor's look at how the file starts ([`LOOK`]) is a part which the
    /// reading of the whole file follows. When not, parts are all that is ever read of the file.
    text: bool,
    held: Mutex<Held>,
}

/// How much the editor reads of a file's start to see whether it is text, before it reads the file.
const LOOK: usize = shellglow_editor::encoding::SNIFF_LEN;

/// What the record of transfers has of the parts read of the file.
#[derive(Default)]
enum Parts {
    /// Nothing was read in parts.
    #[default]
    None,
    /// The file's start was looked at, this many bytes of it, where the whole file is expected to follow. It
    /// is not written down yet: the whole file's reading is the one download the person made, and says it.
    /// Nothing of a look is shown to anyone.
    Looked(u64),
    /// Reading parts of the file was written down, once.
    Recorded,
}

#[derive(Default)]
struct Held {
    files: Option<Arc<dyn FileSystem>>,
    /// The file as it was read or last written: what a save is checked against.
    document: Option<RemoteDocument>,
    /// The version the editor was last given. A save that names another is not of what is held here.
    given: Option<VersionToken>,
    /// How many saves could not learn which version they left: each has a name no other version has.
    unconfirmed: u64,
    parts: Parts,
}

impl Held {
    /// Goes on through a new connection, once the first is gone. What was read goes on with it. Where the
    /// new connection is to another place (the server answers with another key now), what was read says
    /// nothing of that place's file: it is let go, so a save names a version nobody holds and is refused
    /// until the person reads the file again or says to write over it.
    fn go_on(&mut self, files: Arc<dyn FileSystem>) {
        if let Some(document) = self.document.as_mut()
            && document.reconnect(files.clone()).is_err()
        {
            self.document = None;
            self.given = None;
        }
        self.files = Some(files);
    }
}

/// The editor's name for a version: everything the place said of it. Only this provider reads it.
fn token(v: &Version) -> VersionToken {
    VersionToken(format!("{v:?}"))
}

/// An engine error as the editor shows it: what it is when the editor has words for it, else why, in the
/// plain words every other failure is said in. Never anything of the file's contents.
fn told(e: &Error) -> ProviderError {
    match e {
        Error::NotFound(_) => ProviderError::NotFound,
        e => ProviderError::Other(shellglow_core::words::plain(e)),
    }
}

impl FsProvider {
    pub fn new(
        core: Arc<Core>,
        host: Option<Id>,
        files: Option<Arc<dyn FileSystem>>,
        label: &str,
        path: &str,
        limit: usize,
    ) -> Self {
        Self {
            core,
            host,
            label: label.into(),
            path: path.into(),
            limit,
            text: true,
            held: Mutex::new(Held { files, ..Held::default() }),
        }
    }

    /// For a view of the file's bytes: parts are all that is read through it.
    pub fn for_bytes(mut self) -> Self {
        self.text = false;
        self
    }

    /// The server was reached again, as a saved host is when its files are asked for after their connection
    /// closed.
    #[cfg(test)]
    pub fn reached_again(&self, files: Arc<dyn FileSystem>) {
        self.held().go_on(files);
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where the file is, for people: `server:/path`.
    pub fn location(label: &str, path: &str) -> String {
        format!("{label}:{path}")
    }

    /// What a tab and the document itself call the file: its name and whose it is. Two files of one name on
    /// two servers are told apart by it wherever either is named, also when a tab is too narrow for it all.
    pub fn title(label: &str, path: &str) -> String {
        format!("{} · {label}", name_of(path))
    }

    /// Nothing of a server is read or written while Shellglow is locked.
    fn unlocked(&self) -> Result<()> {
        if self.core.secrets.is_locked() {
            return Err(Error::Denied("Shellglow is locked".into()));
        }
        Ok(())
    }

    /// The server's files: the ones the document was opened from while their connection lasts, then the
    /// saved host's, opened as the Files page opens them.
    async fn files(&self, held: &mut Held) -> Result<Arc<dyn FileSystem>> {
        if let Some(files) = held.files.as_ref().filter(|f| !f.is_closed()) {
            return Ok(files.clone());
        }
        let host =
            self.host.as_deref().ok_or_else(|| Error::NotFound("the connection to that server".into()))?;
        let files = self.core.files(host).await?;
        held.go_on(files.clone());
        Ok(files)
    }

    /// Whether the organisation lets files there be changed now.
    fn may_write(&self, files: &dyn FileSystem) -> Result<()> {
        files.may_modify()?;
        let policy = self.core.transfers.policy();
        if !files.is_this_computer() {
            policy.check(Operation::Transfer(Direction::Upload))?;
        }
        Ok(policy.check_change(files, Operation::Modify)?)
    }

    fn record(
        &self,
        direction: Direction,
        files: &dyn FileSystem,
        path: &str,
        bytes: u64,
        e: Option<&Error>,
    ) {
        let error = e.map(shellglow_core::words::error);
        self.core.transfers.record_outside(direction, files, path, BY, bytes, error);
    }

    async fn read_whole(&self, held: &mut Held) -> std::result::Result<Loaded, ProviderError> {
        self.unlocked().map_err(|e| told(&e))?;
        let files = self.files(held).await.map_err(|e| told(&e))?;
        if !files.is_this_computer() {
            self.core.may_download().map_err(|e| told(&e))?;
        }
        let read = RemoteDocument::open(files.clone(), &self.path, self.limit).await;
        // The look at how the file starts was part of this reading, which is written down now, however it went.
        let looked = match held.parts {
            Parts::Looked(bytes) => {
                held.parts = Parts::None;
                bytes
            }
            Parts::None | Parts::Recorded => 0,
        };
        match read {
            Ok(document) => {
                self.record(
                    Direction::Download,
                    files.as_ref(),
                    &self.path,
                    document.contents().len() as u64,
                    None,
                );
                let version = token(document.version());
                let bytes = document.contents().to_vec();
                held.given = Some(version.clone());
                held.document = Some(document);
                Ok(Loaded { bytes, version: Some(version) })
            }
            Err(e) => Err(self.not_read(files.as_ref(), e, looked)),
        }
    }

    /// A whole file could not be read: written down, as some of it may have left the server before it failed
    /// (a file that grew past what a document may be while it was read), and said in the editor's words.
    /// `looked` is how much of its start was read before, and not written down yet.
    fn not_read(&self, files: &dyn FileSystem, e: OpenError, looked: u64) -> ProviderError {
        let too_large = match &e {
            OpenError::TooLarge { size, .. } => Some(*size),
            _ => None,
        };
        let e = Error::from(e);
        self.record(Direction::Download, files, &self.path, looked, Some(&e));
        match too_large {
            Some(size) => ProviderError::TooLarge { size },
            None => told(&e),
        }
    }

    async fn write_whole(
        &self,
        held: &mut Held,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> std::result::Result<Option<VersionToken>, ProviderError> {
        self.unlocked().map_err(|e| told(&e))?;
        let files = self.files(held).await.map_err(|e| told(&e))?;
        self.may_write(files.as_ref()).map_err(|e| told(&e))?;
        // What the editor holds must be what is held here: anything else is another reading of the file, and
        // writing over it would not be over the version the person saw.
        if let Some(expected) = expected
            && held.given.as_ref() != Some(expected)
        {
            return Err(ProviderError::Conflict { current: held.given.clone() });
        }
        if held.document.is_none() {
            // Nothing of the file is held: the place it was read from isn't this one any more. No version is
            // named here (one would have been refused above), which is the person saying to write over what
            // is there. It is read first, as any file is before it is replaced.
            if !files.is_this_computer() {
                self.core.may_download().map_err(|e| told(&e))?;
            }
            match RemoteDocument::open(files.clone(), &self.path, self.limit).await {
                Ok(there) => {
                    let size = there.contents().len() as u64;
                    self.record(Direction::Download, files.as_ref(), &self.path, size, None);
                    held.document = Some(there);
                }
                Err(e) => return Err(self.not_read(files.as_ref(), e, 0)),
            }
        }
        let Some(document) = held.document.as_mut() else { return Err(ProviderError::Unsupported) };
        let options =
            SaveOptions { overwrite_changed: expected.is_none(), claims: Some(self.core.transfers.clone()) };
        let size = bytes.len() as u64;
        match document.save(bytes, options).await {
            Ok(SaveOutcome::Saved { version, .. }) => {
                self.record(Direction::Upload, files.as_ref(), &self.path, size, None);
                held.given = Some(token(&version));
                Ok(held.given.clone())
            }
            Ok(SaveOutcome::SavedUnconfirmed { .. }) => {
                // Written, but which version it is now could not be learned: the next save asks first.
                self.record(Direction::Upload, files.as_ref(), &self.path, size, None);
                held.unconfirmed += 1;
                held.given = Some(VersionToken(format!("unconfirmed {}", held.unconfirmed)));
                Ok(held.given.clone())
            }
            Ok(SaveOutcome::Conflict(state)) => Err(ProviderError::Conflict { current: current(&state) }),
            Err(e) => {
                self.record(Direction::Upload, files.as_ref(), &self.path, 0, Some(&e));
                Err(told(&e))
            }
        }
    }

    async fn write_copy(
        &self,
        held: &mut Held,
        to: &str,
        bytes: &[u8],
    ) -> std::result::Result<SavedCopy, ProviderError> {
        self.unlocked().map_err(|e| told(&e))?;
        let files = self.files(held).await.map_err(|e| told(&e))?;
        self.may_write(files.as_ref()).map_err(|e| told(&e))?;
        let Some(document) = held.document.as_ref() else { return Err(ProviderError::Unsupported) };
        let options = SaveOptions { overwrite_changed: false, claims: Some(self.core.transfers.clone()) };
        // Only a name nothing has: a file already there is never replaced without being read first.
        let saved = document.save_as(files.clone(), to, bytes, SaveAsTarget::New, options).await;
        let size = bytes.len() as u64;
        let document = match saved {
            Ok(SaveAsOutcome::Saved { document, .. } | SaveAsOutcome::SavedUnconfirmed { document, .. }) => {
                document
            }
            Ok(SaveAsOutcome::Conflict(state)) => {
                return Err(ProviderError::Conflict { current: current(&state) });
            }
            Err(e) => {
                self.record(Direction::Upload, files.as_ref(), to, 0, Some(&e));
                return Err(told(&e));
            }
        };
        self.record(Direction::Upload, files.as_ref(), to, size, None);
        let version = document.is_confirmed().then(|| token(document.version()));
        let given = version.clone().or_else(|| Some(VersionToken("unconfirmed 1".into())));
        let copy = FsProvider {
            core: self.core.clone(),
            host: self.host.clone(),
            label: self.label.clone(),
            path: to.into(),
            limit: self.limit,
            held: Mutex::new(Held {
                files: Some(files),
                document: Some(document),
                given: given.clone(),
                unconfirmed: u64::from(version.is_none()),
                parts: Parts::None,
            }),
            text: true,
        };
        Ok(SavedCopy { provider: Arc::new(copy), version: given })
    }

    async fn look(
        &self,
        held: &mut Held,
        known: Option<&VersionToken>,
    ) -> std::result::Result<ExternalChange, ProviderError> {
        self.unlocked().map_err(|e| told(&e))?;
        // The editor shows another version than the one held here (it was read again while something was
        // typed, and the person hasn't said yet which to keep): whatever the server has now, it isn't what
        // the editor shows.
        if let (Some(known), Some(given)) = (known, held.given.as_ref())
            && known != given
        {
            return Ok(ExternalChange::Modified(Some(given.clone())));
        }
        // Nobody asked for this look: it never connects again by itself, which could ask for a password. The
        // save does, and asks the place before it writes.
        if held.files.as_ref().is_none_or(|f| f.is_closed()) {
            return Ok(ExternalChange::Unchanged);
        }
        let Some(document) = held.document.as_ref() else { return Ok(ExternalChange::Unchanged) };
        Ok(match document.changed().await.map_err(|e| told(&e))? {
            ChangeState::Changed { current } => ExternalChange::Modified(Some(token(&current))),
            ChangeState::Deleted => ExternalChange::Deleted,
            // Where nothing can be compared nothing is said: the save itself asks before it writes.
            ChangeState::Unchanged | ChangeState::Unknown { .. } => ExternalChange::Unchanged,
        })
    }

    async fn describe(&self, held: &mut Held) -> std::result::Result<Metadata, ProviderError> {
        self.unlocked().map_err(|e| told(&e))?;
        let files = self.files(held).await.map_err(|e| told(&e))?;
        let entry = files.stat(&self.path).await.map_err(|e| told(&e))?;
        let modified = entry
            .modified
            .and_then(|s| u64::try_from(s).ok())
            .map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
        Ok(Metadata {
            name: Self::title(&self.label, &self.path),
            location: Self::location(&self.label, &self.path),
            size: Some(entry.size),
            modified,
            read_only: self.may_write(files.as_ref()).is_err(),
            sensitivity: Sensitivity::Sensitive,
        })
    }

    async fn read_part(
        &self,
        held: &mut Held,
        offset: u64,
        len: usize,
    ) -> std::result::Result<Vec<u8>, ProviderError> {
        self.unlocked().map_err(|e| told(&e))?;
        let files = self.files(held).await.map_err(|e| told(&e))?;
        if !files.is_this_computer() {
            self.core.may_download().map_err(|e| told(&e))?;
        }
        let mut read = Vec::new();
        let mut failed = None;
        while read.len() < len {
            // Locked meanwhile: no more of it is asked for.
            if let Err(e) = self.unlocked() {
                failed = Some(e);
                break;
            }
            match files.read(&self.path, offset + read.len() as u64, len - read.len()).await {
                Ok(more) if more.is_empty() => break,
                Ok(more) => read.extend(more),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        // The server keeps nothing open for a next part that may never be asked for.
        files.done_reading(&self.path).await;
        let bytes = read.len() as u64;
        match (&failed, std::mem::take(&mut held.parts)) {
            (Some(e), parts) => {
                held.parts = parts;
                self.record(Direction::Download, files.as_ref(), &self.path, bytes, Some(e));
            }
            (None, Parts::None) if self.text && offset == 0 && len == LOOK => {
                held.parts = Parts::Looked(bytes);
            }
            (None, Parts::None) => {
                held.parts = Parts::Recorded;
                self.record(Direction::Download, files.as_ref(), &self.path, bytes, None);
            }
            // No whole file followed the look at its start: parts are what is read of it after all.
            (None, Parts::Looked(before)) => {
                held.parts = Parts::Recorded;
                self.record(Direction::Download, files.as_ref(), &self.path, before + bytes, None);
            }
            (None, Parts::Recorded) => held.parts = Parts::Recorded,
        }
        match failed {
            Some(e) => Err(told(&e)),
            None => Ok(read),
        }
    }
}

impl Drop for FsProvider {
    /// A look at how the file starts that nothing followed (it wasn't text, and its tab was closed) is a part
    /// that was read, and is written down before it is forgotten.
    fn drop(&mut self) {
        let held = self.held.get_mut().unwrap_or_else(PoisonError::into_inner);
        if let (Parts::Looked(bytes), Some(files)) = (std::mem::take(&mut held.parts), held.files.clone()) {
            self.record(Direction::Download, files.as_ref(), &self.path, bytes, None);
        }
    }
}

/// The version a refused save found there, when it found one.
fn current(state: &ConflictState) -> Option<VersionToken> {
    match state {
        ConflictState::ModifiedElsewhere { current } | ConflictState::AlreadyExists { current } => {
            Some(token(current))
        }
        ConflictState::Deleted | ConflictState::Unverifiable { .. } => None,
    }
}

/// A path's last part.
pub fn name_of(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string()
}

impl DocumentProvider for FsProvider {
    fn metadata(&self) -> std::result::Result<Metadata, ProviderError> {
        let mut held = self.held();
        self.core.runtime.block_on(self.describe(&mut held))
    }

    // Asked on the window's thread: what the place could do, never whether it may just now. A save that may
    // not be made is refused when it is tried, with the reason.
    fn capabilities(&self) -> Capabilities {
        Capabilities { save: true, save_as: true, detect_changes: true, read_range: true, follow: false }
    }

    fn load(&self) -> std::result::Result<Loaded, ProviderError> {
        let mut held = self.held();
        self.core.runtime.block_on(self.read_whole(&mut held))
    }

    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> std::result::Result<Option<VersionToken>, ProviderError> {
        let mut held = self.held();
        self.core.runtime.block_on(self.write_whole(&mut held, bytes, expected))
    }

    fn save_as(&self, location: &str, bytes: &[u8]) -> std::result::Result<SavedCopy, ProviderError> {
        let mut held = self.held();
        self.core.runtime.block_on(self.write_copy(&mut held, location, bytes))
    }

    fn check_external_changes(
        &self,
        known: Option<&VersionToken>,
    ) -> std::result::Result<ExternalChange, ProviderError> {
        let mut held = self.held();
        self.core.runtime.block_on(self.look(&mut held, known))
    }

    fn read_range(&self, offset: u64, len: usize) -> std::result::Result<Vec<u8>, ProviderError> {
        let mut held = self.held();
        self.core.runtime.block_on(self.read_part(&mut held, offset, len))
    }
}
