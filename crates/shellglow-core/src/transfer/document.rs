// SPDX-License-Identifier: GPL-3.0-only
//! A file from any place, opened for an editor: read whole and bounded, saved back only over the version that
//! was read (ADR 0050). This is what an editor builds on; it is not an editor.
//!
//! Each document keeps the [`VersionToken`] of the version it holds. Saving looks at the version there now and
//! refuses ([`SaveOutcome::Conflict`]) when someone else changed or removed the file, unless the person decided to
//! write over it ([`SaveOptions::overwrite_changed`]). Nothing is ever written over a changed file by default.
//!
//! What the check can prove depends on the place, and [`RemoteDocument::detection`] says how much:
//! - S3 changes a file's ETag with every write, and this computer gives a fine date and the file's own number:
//!   [`ConflictDetection::Reliable`].
//! - SFTP and FTP give the size and a date to the second: an edit by someone else within the same second that
//!   keeps the size can't be seen. [`ConflictDetection::Limited`].
//! - A place with no dates: [`ConflictDetection::Unavailable`], and every save asks first.
//!
//! There is always a moment between the check and the replace in which another writer can still get in: no
//! supported place offers a conditional replace ([`Capability::ConditionalReplace`]). Holding the destination
//! with [`SaveOptions::claims`] keeps other Shellglow transfers and processes out of that moment; other programs
//! are not kept out.

use crate::fs::{Capability, FileSystem, Sameness, Strength, Support, VersionToken};
use crate::transfer::policy::Operation;
use crate::transfer::queue::{CHUNK, TransferQueue};
use crate::{Error, Result};
use std::fmt;
use std::sync::Arc;

/// How well changes made by others can be seen at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictDetection {
    /// Every write by someone else is seen (an ETag, or a fine date with the file's own number).
    Reliable { strength: Strength },
    /// Some writes by someone else can't be seen.
    Limited { strength: Strength, reason: LimitReason },
    /// The place gives nothing to compare: no change can be seen.
    Unavailable,
}

/// Why changes by others can be missed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitReason {
    /// Dates are to the second: a change within the same second that keeps the size is invisible.
    SecondGranularity,
}

impl ConflictDetection {
    fn of(strength: Strength) -> Self {
        match strength {
            Strength::Strong | Strength::Moderate => ConflictDetection::Reliable { strength },
            Strength::Weak => ConflictDetection::Limited { strength, reason: LimitReason::SecondGranularity },
            Strength::None => ConflictDetection::Unavailable,
        }
    }
}

/// Why a document could not be opened.
#[derive(Debug)]
pub enum OpenError {
    /// The file holds more than the limit; nothing was cut short.
    TooLarge {
        size: u64,
        limit: usize,
    },
    /// The file was written to while it was read, twice in a row.
    ChangedWhileReading,
    Failed(Error),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::TooLarge { size, limit } => {
                write!(f, "the file has {size} bytes, more than the {limit} that can be opened")
            }
            OpenError::ChangedWhileReading => f.write_str("the file kept changing while it was read"),
            OpenError::Failed(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<Error> for OpenError {
    fn from(e: Error) -> Self {
        OpenError::Failed(e)
    }
}

impl From<OpenError> for Error {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Failed(e) => e,
            e => Error::Invalid(e.to_string()),
        }
    }
}

/// How the file there now compares with the version a document holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeState {
    Unchanged,
    Changed {
        current: VersionToken,
    },
    Deleted,
    /// Nothing comparable: it may or may not have changed. Never taken for unchanged.
    Unknown {
        current: VersionToken,
    },
}

/// Why a save did not write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictState {
    /// Someone else wrote the file since it was read.
    ModifiedElsewhere { current: VersionToken },
    /// Someone else removed the file since it was read.
    Deleted,
    /// Save as: a file is already there and replacing it was not asked for.
    AlreadyExists { current: VersionToken },
    /// Whether it changed can't be told.
    Unverifiable { reason: String },
}

/// What a save did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Written, and now this version. `atomic` says whether the place replaced the old file in one step.
    Saved { version: VersionToken, atomic: Support },
    /// Written and in place, but which version it is now could not be learned (`why`), so whether someone else
    /// writes it next can't be told. Until [`RemoteDocument::reload`], a save is a conflict unless the person
    /// decides to write over what is there.
    SavedUnconfirmed { why: String, atomic: Support },
    /// Nothing was written.
    Conflict(ConflictState),
}

/// What a save as did.
pub enum SaveAsOutcome {
    Saved {
        document: RemoteDocument,
        atomic: Support,
    },
    /// As [`SaveOutcome::SavedUnconfirmed`]: the document holds what was written, and no version.
    SavedUnconfirmed {
        document: RemoteDocument,
        why: String,
        atomic: Support,
    },
    Conflict(ConflictState),
}

/// Choices for a save.
#[derive(Clone, Default)]
pub struct SaveOptions {
    /// The person decided to write over a file that changed, was removed, or can't be checked. Never set
    /// without asking them.
    pub overwrite_changed: bool,
    /// Holds the file against other transfers and Shellglow processes while it is checked and written.
    pub claims: Option<TransferQueue>,
}

/// Where a save as goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveAsTarget {
    /// A file that is not there yet.
    New,
    /// Replace the file there, which must still be this version.
    Replace { expected: VersionToken },
}

/// Whether two contents are the same, and where they first differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentComparison {
    Same,
    Different { first_difference: u64 },
}

/// Whether two versions of a file are the same, as far as their tokens can tell.
pub fn compare_versions(a: &VersionToken, b: &VersionToken) -> Sameness {
    a.compare(b)
}

/// One file opened for editing.
pub struct RemoteDocument {
    fs: Arc<dyn FileSystem>,
    path: String,
    bytes: Vec<u8>,
    version: VersionToken,
    /// Why `version` is not that of `bytes`: they were written, and then the place could not be asked.
    unconfirmed: Option<String>,
    /// Its Unix permissions when read, given back if it has to be made again.
    mode: Option<u32>,
    limit: usize,
}

impl RemoteDocument {
    /// Reads the whole file at `path`, refusing one larger than `limit` bytes.
    pub async fn open(
        fs: Arc<dyn FileSystem>,
        path: &str,
        limit: usize,
    ) -> std::result::Result<RemoteDocument, OpenError> {
        // Read once more if it changed while it was read; a file that keeps changing is not opened.
        for _ in 0..2 {
            let before = fs.version(path).await?;
            if before.size > limit as u64 {
                return Err(OpenError::TooLarge { size: before.size, limit });
            }
            let bytes = read_all(fs.as_ref(), path, limit).await?;
            let after = fs.version(path).await?;
            if before.compare(&after) == Sameness::Changed || after.size != bytes.len() as u64 {
                continue;
            }
            let mode = fs.stat(path).await?.mode;
            let path = path.to_string();
            return Ok(RemoteDocument { fs, path, bytes, version: after, unconfirmed: None, mode, limit });
        }
        Err(OpenError::ChangedWhileReading)
    }

    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn contents(&self) -> &[u8] {
        &self.bytes
    }
    /// The version held: the one read, or the one last saved. After a save whose version could not be learned it
    /// proves nothing (see [`RemoteDocument::is_confirmed`]).
    pub fn version(&self) -> &VersionToken {
        &self.version
    }
    /// Whether the version held is known to be that of the contents held.
    pub fn is_confirmed(&self) -> bool {
        self.unconfirmed.is_none()
    }
    /// How well changes by others can be seen at this place.
    pub fn detection(&self) -> ConflictDetection {
        ConflictDetection::of(self.version.strength)
    }
    /// Unix permissions when read.
    pub fn mode(&self) -> Option<u32> {
        self.mode
    }

    /// Goes on through another connection to the place the file was read from, once the first is closed.
    /// Only to that place: the version held was learned there, and says nothing of another place's file. It
    /// stays the version held, so the next save still asks whether the file is the one that was read.
    pub fn reconnect(&mut self, fs: Arc<dyn FileSystem>) -> Result<()> {
        if fs.identity() != self.fs.identity() {
            return Err(Error::Invalid("the file was read from another place".into()));
        }
        self.fs = fs;
        Ok(())
    }

    /// How the file there now compares with the version held.
    pub async fn changed(&self) -> Result<ChangeState> {
        let state = state(self.fs.as_ref(), &self.path, &self.version).await?;
        Ok(match state {
            ChangeState::Changed { .. } | ChangeState::Unchanged if !self.is_confirmed() => {
                ChangeState::Unknown { current: self.fs.version(&self.path).await? }
            }
            state => state,
        })
    }

    /// A document that could not be opened again is not written either.
    fn check_size(&self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > self.limit {
            let (size, limit) = (bytes.len() as u64, self.limit);
            return Err(Error::Invalid(format!(
                "the file would have {size} bytes, more than the {limit} that can be opened again"
            )));
        }
        Ok(())
    }

    /// Writes `bytes` over the file, only if it is still the version held (see the module's notes).
    pub async fn save(&mut self, bytes: &[u8], options: SaveOptions) -> Result<SaveOutcome> {
        self.check_size(bytes)?;
        self.fs.may_modify()?;
        let claim = match &options.claims {
            Some(queue) => {
                queue.policy().check_change(self.fs.as_ref(), Operation::Modify)?;
                Some(queue.keep(self.fs.as_ref(), &self.path)?)
            }
            None => None,
        };
        let existed = match (self.changed().await?, options.overwrite_changed) {
            (ChangeState::Unchanged, _) => true,
            (ChangeState::Deleted, true) => false,
            (_, true) => true,
            (ChangeState::Changed { current }, false) => {
                return Ok(SaveOutcome::Conflict(ConflictState::ModifiedElsewhere { current }));
            }
            (ChangeState::Deleted, false) => return Ok(SaveOutcome::Conflict(ConflictState::Deleted)),
            (ChangeState::Unknown { .. }, false) => {
                let reason = match &self.unconfirmed {
                    Some(why) => format!("what the last save left there could not be checked: {why}"),
                    None => "this place gives nothing that shows whether the file changed".into(),
                };
                return Ok(SaveOutcome::Conflict(ConflictState::Unverifiable { reason }));
            }
        };
        let written = write_whole(&self.fs, &self.path, bytes, existed, self.mode, claim).await?;
        let atomic = self.fs.capabilities().support(Capability::AtomicReplace);
        self.bytes = bytes.to_vec();
        match written {
            Ok(version) => {
                self.version = version.clone();
                self.unconfirmed = None;
                Ok(SaveOutcome::Saved { version, atomic })
            }
            Err(why) => {
                self.unconfirmed = Some(why.clone());
                Ok(SaveOutcome::SavedUnconfirmed { why, atomic })
            }
        }
    }

    /// Writes `bytes` as a file at `new_path` of `fs`. A file already there is replaced only when `target` says
    /// which version it must be.
    pub async fn save_as(
        &self,
        fs: Arc<dyn FileSystem>,
        new_path: &str,
        bytes: &[u8],
        target: SaveAsTarget,
        options: SaveOptions,
    ) -> Result<SaveAsOutcome> {
        self.check_size(bytes)?;
        fs.may_modify()?;
        let claim = match &options.claims {
            Some(queue) => {
                queue.policy().check_change(fs.as_ref(), Operation::Modify)?;
                Some(queue.keep(fs.as_ref(), new_path)?)
            }
            None => None,
        };
        let there = match fs.version(new_path).await {
            Ok(v) => Some(v),
            Err(Error::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        let existed = match (&target, there) {
            (SaveAsTarget::New, None) => false,
            (SaveAsTarget::New, Some(current)) => {
                return Ok(SaveAsOutcome::Conflict(ConflictState::AlreadyExists { current }));
            }
            (SaveAsTarget::Replace { .. }, None) if options.overwrite_changed => false,
            (SaveAsTarget::Replace { .. }, None) => {
                return Ok(SaveAsOutcome::Conflict(ConflictState::Deleted));
            }
            (SaveAsTarget::Replace { expected }, Some(current)) => match expected.compare(&current) {
                Sameness::Same => true,
                _ if options.overwrite_changed => true,
                Sameness::Changed => {
                    return Ok(SaveAsOutcome::Conflict(ConflictState::ModifiedElsewhere { current }));
                }
                Sameness::Unknown => {
                    return Ok(SaveAsOutcome::Conflict(ConflictState::Unverifiable {
                        reason: "this place gives nothing that shows whether the file changed".into(),
                    }));
                }
            },
        };
        let written = write_whole(&fs, new_path, bytes, existed, self.mode, claim).await?;
        let atomic = fs.capabilities().support(Capability::AtomicReplace);
        let mode = if existed { fs.stat(new_path).await.ok().and_then(|e| e.mode) } else { self.mode };
        let (version, unconfirmed) = match written {
            Ok(version) => (version, None),
            // Only what was written is known, which proves nothing about what is there.
            Err(why) => {
                let size = bytes.len() as u64;
                (VersionToken { size, modified: None, strength: Strength::None, ..self.bare() }, Some(why))
            }
        };
        let document = RemoteDocument {
            fs,
            path: new_path.to_string(),
            bytes: bytes.to_vec(),
            version,
            unconfirmed: unconfirmed.clone(),
            mode,
            limit: self.limit,
        };
        Ok(match unconfirmed {
            None => SaveAsOutcome::Saved { document, atomic },
            Some(why) => SaveAsOutcome::SavedUnconfirmed { document, why, atomic },
        })
    }

    /// The version held without what only this place gives.
    fn bare(&self) -> VersionToken {
        VersionToken { nanos: None, file_id: None, tag: None, ..self.version.clone() }
    }

    /// Reads the file again, dropping what is held.
    pub async fn reload(&mut self) -> Result<()> {
        *self = RemoteDocument::open(self.fs.clone(), &self.path, self.limit).await?;
        Ok(())
    }

    /// Whether `other` is the same as the contents held, and where it first differs.
    pub fn diff_summary(&self, other: &[u8]) -> ContentComparison {
        let first = self.bytes.iter().zip(other).position(|(a, b)| a != b);
        match first {
            Some(at) => ContentComparison::Different { first_difference: at as u64 },
            None if self.bytes.len() == other.len() => ContentComparison::Same,
            None => {
                ContentComparison::Different { first_difference: self.bytes.len().min(other.len()) as u64 }
            }
        }
    }
}

async fn state(fs: &dyn FileSystem, path: &str, held: &VersionToken) -> Result<ChangeState> {
    let current = match fs.version(path).await {
        Ok(v) => v,
        Err(Error::NotFound(_)) => return Ok(ChangeState::Deleted),
        Err(e) => return Err(e),
    };
    Ok(match held.compare(&current) {
        Sameness::Same => ChangeState::Unchanged,
        Sameness::Changed => ChangeState::Changed { current },
        Sameness::Unknown => ChangeState::Unknown { current },
    })
}

/// The whole file, never more than `limit` bytes.
async fn read_all(fs: &dyn FileSystem, path: &str, limit: usize) -> std::result::Result<Vec<u8>, OpenError> {
    let mut bytes = Vec::new();
    loop {
        let data = fs.read(path, bytes.len() as u64, CHUNK).await?;
        if data.is_empty() {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&data);
        if bytes.len() > limit {
            fs.done_reading(path).await;
            return Err(OpenError::TooLarge { size: bytes.len() as u64, limit });
        }
    }
}

/// Writes a whole file and puts it in place. An error means it is not in place; once it is, the answer is the
/// version written, or why that could not be learned. The place keeps the permissions of a file it replaces; one
/// made anew gets `mode`.
async fn write_whole<H: Send + 'static>(
    fs: &Arc<dyn FileSystem>,
    path: &str,
    bytes: &[u8],
    existed: bool,
    mode: Option<u32>,
    held: Option<H>,
) -> Result<std::result::Result<VersionToken, String>> {
    let mut at = 0usize;
    let written = async {
        loop {
            let piece = bytes.get(at..bytes.len().min(at.saturating_add(CHUNK))).unwrap_or_default();
            fs.write(path, at as u64, piece).await?;
            at += piece.len();
            if at >= bytes.len() {
                // Policy may have changed while a large file was sent.
                return fs.may_modify();
            }
        }
    }
    .await;
    if let Err(e) = written {
        // What was written beside it is this save's own only while the file is held.
        if held.is_some() {
            let _ = fs.discard_unfinished(path).await;
        }
        return Err(e);
    }
    // Once begun it goes on to the end whoever still waits, so the old file is never left aside. The file is held
    // until its version is known: let go of earlier, another transfer's version could be taken for this one's.
    let (fs, path, size) = (fs.clone(), path.to_owned(), bytes.len() as u64);
    let placing = tokio::spawn(async move {
        if existed {
            fs.finish(&path).await?;
        } else {
            fs.finish_new(&path, mode.map(|m| m & 0o777)).await?;
        }
        let version = match fs.version(&path).await {
            Ok(v) if v.size == size => Ok(v),
            Ok(v) => Err(format!("{path} has {} bytes, not the {size} that were written", v.size)),
            Err(e) => Err(e.to_string()),
        };
        drop(held);
        Ok(version)
    });
    placing.await.map_err(|e| Error::Store(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::EntryKind;
    use crate::transfer::testing::MemFs;
    use tokio::runtime::Handle;

    fn place() -> (Arc<MemFs>, Arc<dyn FileSystem>) {
        let memory = Arc::new(MemFs::new("server"));
        memory.stage_writes();
        let fs: Arc<dyn FileSystem> = memory.clone();
        (memory, fs)
    }

    fn saved(outcome: SaveOutcome) -> VersionToken {
        match outcome {
            SaveOutcome::Saved { version, .. } => version,
            other => panic!("not saved: {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_document_opens_and_saves_back() {
        let (memory, fs) = place();
        memory.put("/etc/app.conf", b"port = 22\n", 100);
        let mut doc = RemoteDocument::open(fs, "/etc/app.conf", 1024).await.unwrap();
        assert_eq!(doc.contents(), b"port = 22\n");
        assert_eq!(doc.version().kind, EntryKind::File);
        assert_eq!(
            doc.detection(),
            ConflictDetection::Limited { strength: Strength::Weak, reason: LimitReason::SecondGranularity }
        );
        assert_eq!(doc.changed().await.unwrap(), ChangeState::Unchanged);
        let version = saved(doc.save(b"port = 2222\n", SaveOptions::default()).await.unwrap());
        assert_eq!(memory.get("/etc/app.conf").unwrap(), b"port = 2222\n");
        assert_eq!(doc.version(), &version);
        assert_eq!(doc.contents(), b"port = 2222\n");
        assert!(!memory.has_partial("/etc/app.conf"));
        // Saved again from the version it wrote.
        saved(doc.save(b"x", SaveOptions::default()).await.unwrap());
        assert_eq!(doc.diff_summary(b"x"), ContentComparison::Same);
        assert_eq!(doc.diff_summary(b"xy"), ContentComparison::Different { first_difference: 1 });
        assert_eq!(doc.diff_summary(b"y"), ContentComparison::Different { first_difference: 0 });
    }

    #[tokio::test]
    async fn a_file_changed_or_removed_by_someone_else_is_not_written_over() {
        let (memory, fs) = place();
        memory.put("/a", b"mine", 100);
        let mut doc = RemoteDocument::open(fs, "/a", 1024).await.unwrap();
        memory.put("/a", b"theirs!", 160);
        assert!(matches!(doc.changed().await.unwrap(), ChangeState::Changed { .. }));
        let outcome = doc.save(b"mine, edited", SaveOptions::default()).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::Conflict(ConflictState::ModifiedElsewhere { .. })));
        assert_eq!(memory.get("/a").unwrap(), b"theirs!");
        // Only the person's own decision writes over it.
        let options = SaveOptions { overwrite_changed: true, claims: None };
        saved(doc.save(b"mine, edited", options).await.unwrap());
        assert_eq!(memory.get("/a").unwrap(), b"mine, edited");

        fs_remove(&memory, "/a").await;
        assert_eq!(doc.changed().await.unwrap(), ChangeState::Deleted);
        let outcome = doc.save(b"again", SaveOptions::default()).await.unwrap();
        assert_eq!(outcome, SaveOutcome::Conflict(ConflictState::Deleted));
        assert!(memory.get("/a").is_none());
        let options = SaveOptions { overwrite_changed: true, claims: None };
        saved(doc.save(b"again", options).await.unwrap());
        assert_eq!(memory.get("/a").unwrap(), b"again");
    }

    #[tokio::test]
    async fn a_document_goes_on_through_a_new_connection_to_the_place_it_was_read_from() {
        let (memory, fs) = place();
        memory.put("/a", b"mine", 100);
        let mut doc = RemoteDocument::open(fs, "/a", 1024).await.unwrap();
        // The same server, reached again: the version held is still the one a save is checked against.
        let again: Arc<dyn FileSystem> = Arc::new(memory.same_files_as("server, again"));
        doc.reconnect(again).unwrap();
        assert_eq!(doc.changed().await.unwrap(), ChangeState::Unchanged);
        memory.put("/a", b"theirs!", 160);
        let outcome = doc.save(b"mine, edited", SaveOptions::default()).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::Conflict(ConflictState::ModifiedElsewhere { .. })));
        assert_eq!(memory.get("/a").unwrap(), b"theirs!");
        let options = SaveOptions { overwrite_changed: true, claims: None };
        saved(doc.save(b"mine, edited", options).await.unwrap());
        assert_eq!(memory.get("/a").unwrap(), b"mine, edited");
        // Another place is refused, whatever it is called and however alike its files: what is held was
        // never read from it.
        let other = Arc::new(MemFs::new("server"));
        other.put("/a", b"mine, edited", 100);
        let rekeyed: Arc<dyn FileSystem> = Arc::new(other.rekeyed("another key", "the same way"));
        assert!(matches!(doc.reconnect(rekeyed), Err(Error::Invalid(_))));
        saved(doc.save(b"still the first place", SaveOptions::default()).await.unwrap());
        assert_eq!(memory.get("/a").unwrap(), b"still the first place");
        assert_eq!(other.get("/a").unwrap(), b"mine, edited");
    }

    async fn fs_remove(memory: &Arc<MemFs>, path: &str) {
        memory.remove(path, false).await.unwrap();
    }

    #[tokio::test]
    async fn an_edit_in_the_same_second_with_the_same_size_is_not_seen_and_that_is_said() {
        let (memory, fs) = place();
        memory.put("/a", b"aaaa", 100);
        let mut doc = RemoteDocument::open(fs, "/a", 1024).await.unwrap();
        // Someone else writes the same size within the same second: the place can't show it.
        memory.put("/a", b"bbbb", 100);
        assert_eq!(doc.changed().await.unwrap(), ChangeState::Unchanged);
        assert!(matches!(doc.detection(), ConflictDetection::Limited { .. }));
        // So the API never calls this place reliable.
        assert!(!matches!(doc.detection(), ConflictDetection::Reliable { .. }));
        saved(doc.save(b"cccc", SaveOptions::default()).await.unwrap());
    }

    #[test]
    fn detection_follows_the_strength_of_the_place() {
        assert_eq!(
            ConflictDetection::of(Strength::Strong),
            ConflictDetection::Reliable { strength: Strength::Strong }
        );
        assert_eq!(
            ConflictDetection::of(Strength::Moderate),
            ConflictDetection::Reliable { strength: Strength::Moderate }
        );
        assert_eq!(ConflictDetection::of(Strength::None), ConflictDetection::Unavailable);
    }

    #[tokio::test]
    async fn a_file_too_large_is_refused_whole_not_cut_short() {
        let (memory, fs) = place();
        memory.put("/big", &[7u8; 5000], 100);
        match RemoteDocument::open(fs.clone(), "/big", 4096).await {
            Err(OpenError::TooLarge { size, limit }) => assert_eq!((size, limit), (5000, 4096)),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("opened"),
        }
        // A file that says it is small but holds more is refused too.
        memory.set_listed_size(Some(10));
        assert!(matches!(RemoteDocument::open(fs, "/big", 4096).await, Err(OpenError::TooLarge { .. })));
        assert!(memory.open_readers().is_empty());
    }

    #[tokio::test]
    async fn a_file_that_changes_while_it_is_read_is_not_opened() {
        let (memory, fs) = place();
        memory.put("/a", b"short", 100);
        // Every listing says ten bytes while five are there: what is read never matches what is said.
        memory.set_listed_size(Some(10));
        assert!(matches!(RemoteDocument::open(fs, "/a", 1024).await, Err(OpenError::ChangedWhileReading)));
        let e: Error = OpenError::ChangedWhileReading.into();
        assert!(matches!(e, Error::Invalid(_)));
    }

    #[tokio::test]
    async fn save_as_makes_a_new_file_and_replaces_only_the_expected_version() {
        let (memory, fs) = place();
        memory.put("/a", b"one", 100);
        memory.put("/b", b"other", 120);
        let doc = RemoteDocument::open(fs.clone(), "/a", 1024).await.unwrap();
        let new =
            match doc.save_as(fs.clone(), "/c", b"copy", SaveAsTarget::New, SaveOptions::default()).await {
                Ok(SaveAsOutcome::Saved { document, .. }) => document,
                _ => panic!("not saved"),
            };
        assert_eq!((new.path(), new.contents()), ("/c", &b"copy"[..]));
        assert_eq!(memory.get("/c").unwrap(), b"copy");
        let refused = doc.save_as(fs.clone(), "/b", b"x", SaveAsTarget::New, SaveOptions::default()).await;
        assert!(matches!(refused, Ok(SaveAsOutcome::Conflict(ConflictState::AlreadyExists { .. }))));
        let expected = fs.version("/b").await.unwrap();
        memory.put("/b", b"changed", 130);
        let stale = SaveAsTarget::Replace { expected };
        let refused = doc.save_as(fs.clone(), "/b", b"x", stale, SaveOptions::default()).await;
        assert!(matches!(refused, Ok(SaveAsOutcome::Conflict(ConflictState::ModifiedElsewhere { .. }))));
        assert_eq!(memory.get("/b").unwrap(), b"changed");
        let expected = fs.version("/b").await.unwrap();
        let fresh = SaveAsTarget::Replace { expected };
        let done = doc.save_as(fs, "/b", b"x", fresh, SaveOptions::default()).await;
        assert!(matches!(done, Ok(SaveAsOutcome::Saved { atomic: Support::Yes, .. })));
        assert_eq!(memory.get("/b").unwrap(), b"x");
    }

    #[tokio::test]
    async fn permissions_are_kept_and_a_reload_reads_again() {
        let (memory, fs) = place();
        memory.put("/run.sh", b"echo", 100);
        memory.chmod("/run.sh", 0o750).await.unwrap();
        let mut doc = RemoteDocument::open(fs.clone(), "/run.sh", 1024).await.unwrap();
        assert_eq!(doc.mode(), Some(0o750));
        saved(doc.save(b"echo hi", SaveOptions::default()).await.unwrap());
        assert_eq!(fs.stat("/run.sh").await.unwrap().mode, Some(0o750));
        memory.put("/run.sh", b"echo bye", 200);
        doc.reload().await.unwrap();
        assert_eq!(doc.contents(), b"echo bye");
        assert_eq!(doc.changed().await.unwrap(), ChangeState::Unchanged);
    }

    #[tokio::test]
    async fn a_file_a_transfer_is_writing_is_not_saved_meanwhile() {
        let (memory, fs) = place();
        memory.put("/a", b"one", 100);
        let mut doc = RemoteDocument::open(fs.clone(), "/a", 1024).await.unwrap();
        let queue = TransferQueue::new(2, Handle::current());
        let held = queue.keep(fs.as_ref(), "/a").unwrap();
        let options = SaveOptions { overwrite_changed: false, claims: Some(queue.clone()) };
        assert!(doc.save(b"two", options.clone()).await.is_err());
        assert_eq!(memory.get("/a").unwrap(), b"one");
        drop(held);
        saved(doc.save(b"two", options).await.unwrap());
        // Let go again once saved.
        assert!(queue.keep(fs.as_ref(), "/a").is_ok());
    }

    #[tokio::test]
    async fn a_document_larger_than_its_limit_is_not_saved() {
        let (memory, fs) = place();
        memory.put("/a", b"one", 100);
        let mut doc = RemoteDocument::open(fs.clone(), "/a", 4).await.unwrap();
        assert!(doc.save(b"12345", SaveOptions::default()).await.is_err());
        let copy = doc.save_as(fs, "/b", b"12345", SaveAsTarget::New, SaveOptions::default()).await;
        assert!(copy.is_err());
        assert_eq!((memory.get("/a").unwrap(), memory.get("/b")), (b"one".to_vec(), None));
        saved(doc.save(b"1234", SaveOptions::default()).await.unwrap());
        assert_eq!(memory.get("/a").unwrap(), b"1234");
    }

    #[tokio::test]
    async fn a_save_in_place_whose_version_is_not_known_is_told_and_not_built_on() {
        let (memory, fs) = place();
        memory.put("/a", b"one", 100);
        let mut doc = RemoteDocument::open(fs.clone(), "/a", 1024).await.unwrap();
        memory.fail_looks_once_finished(true);
        let outcome = doc.save(b"two", SaveOptions::default()).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::SavedUnconfirmed { .. }), "{outcome:?}");
        assert_eq!(memory.get("/a").unwrap(), b"two");
        assert!(!doc.is_confirmed());
        assert_eq!(doc.contents(), b"two");
        let copy = doc.save_as(fs.clone(), "/b", b"copy", SaveAsTarget::New, SaveOptions::default()).await;
        assert!(copy.is_err(), "with the place still silent, whether /b is there isn't known");
        memory.fail_looks_once_finished(false);
        // Whatever is there now may be someone else's.
        assert!(matches!(doc.changed().await.unwrap(), ChangeState::Unknown { .. }));
        let outcome = doc.save(b"three", SaveOptions::default()).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::Conflict(ConflictState::Unverifiable { .. })), "{outcome:?}");
        memory.fail_looks_once_finished(true);
        let copy = doc.save_as(fs, "/b", b"copy", SaveAsTarget::New, SaveOptions::default()).await;
        let Ok(SaveAsOutcome::SavedUnconfirmed { document, .. }) = copy else { panic!("not told") };
        assert_eq!((document.contents(), document.is_confirmed()), (&b"copy"[..], false));
        memory.fail_looks_once_finished(false);
        doc.reload().await.unwrap();
        assert!(doc.is_confirmed());
        saved(doc.save(b"three", SaveOptions::default()).await.unwrap());
    }

    #[tokio::test]
    async fn a_file_is_held_until_the_saved_version_is_known() {
        for existed in [true, false] {
            let (memory, fs) = place();
            memory.put("/a", b"one", 100);
            let mut doc = RemoteDocument::open(fs.clone(), "/a", 1024).await.unwrap();
            if !existed {
                fs_remove(&memory, "/a").await;
            }
            let queue = TransferQueue::new(2, Handle::current());
            let options = SaveOptions { overwrite_changed: true, claims: Some(queue.clone()) };
            let (started, release) = memory.hold_look_once_finished();
            let saving = tokio::spawn(async move { doc.save(b"two", options).await });
            started.notified().await;
            assert!(queue.keep(fs.as_ref(), "/a").is_err(), "nobody else writes it yet");
            release.notify_one();
            saved(saving.await.unwrap().unwrap());
            assert!(queue.keep(fs.as_ref(), "/a").is_ok());
        }
    }

    #[tokio::test]
    async fn a_lost_connection_fails_the_open_and_atomic_is_told_as_the_place_says() {
        let (memory, fs) = place();
        memory.put("/a", &[1; 600_000], 100);
        memory.fail_reads_after(Some(300_000));
        let lost = RemoteDocument::open(fs.clone(), "/a", 1 << 20).await;
        assert!(matches!(lost, Err(OpenError::Failed(Error::Connect(_)))));
        memory.fail_reads_after(None);
        let mut doc = RemoteDocument::open(fs, "/a", 1 << 20).await.unwrap();
        assert_eq!(doc.contents().len(), 600_000);
        memory.set_capabilities(Some(crate::fs::Capabilities::basic().maybe([Capability::AtomicReplace])));
        let outcome = doc.save(b"x", SaveOptions::default()).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::Saved { atomic: Support::Unknown, .. }));
    }
}
