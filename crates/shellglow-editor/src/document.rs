// SPDX-License-Identifier: GPL-3.0-only
//! A document: its text, how it is stored (encoding, byte order mark, line endings), where it came from, its
//! undo history and whether it has unsaved changes.
//!
//! Provider calls can block, so every operation that talks to a provider comes in two halves: one that prepares
//! the work without blocking (`prepare_save`, `Document::from_loaded`) and one that runs it (on a worker
//! thread in the window). The blocking one-call versions (`save`, `open`, `reload`) are for tests and tools.

use crate::change::{ChangeSet, LineEdit};
use crate::config::LargeFileLimits;
use crate::encoding::{
    self, DecodeError, EncodeError, Encoding, Format, LineEnding, LineEndings, convert_line_endings,
};
use crate::history::{EditKind, History, HistoryLimits};
use crate::provider::{
    Appended, DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, Sensitivity, VersionToken,
};
use crate::selection::Selection;
use crate::text::Text;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use zeroize::Zeroize;

/// Why a document can't be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnlyReason {
    /// The provider or the file says so.
    Provider,
    /// Too large to edit safely (see [`LargeFileLimits::read_only_bytes`]).
    TooLarge,
    /// The bytes were not valid in any chosen encoding: this is a preview with replacement characters.
    DecodePreview,
    /// The application opened it for viewing.
    Viewer,
}

/// How much the editor does for a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Full,
    /// Large: no highlighting, wrapping, folding or word completion.
    Reduced,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
#[error("the document is read-only")]
pub struct ReadOnlyError(pub ReadOnlyReason);

/// Why opening failed, or what to do instead.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Probably binary: show it in the hex viewer.
    #[error("the document looks like binary data")]
    Binary { size: Option<u64> },
    /// Larger than the editor opens as text.
    #[error("the document is too large to open as text ({size} bytes)")]
    TooLarge { size: u64 },
    /// Not valid in the encoding: ask which encoding to use, or show `preview` (read-only).
    #[error("{error}")]
    Decode { error: DecodeError, preview: Box<Document> },
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

/// Why saving failed.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("the document has no place to be saved; choose one")]
    NeedsLocation,
    #[error(transparent)]
    ReadOnly(#[from] ReadOnlyError),
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// Changed where it is kept since it was opened: ask before overwriting.
    #[error("the document was changed elsewhere since it was opened")]
    Conflict,
    #[error(transparent)]
    Provider(ProviderError),
    /// The document was read again or replaced while this ran: what was written is no longer what is shown.
    #[error("the document was replaced while it was being saved")]
    Superseded,
}

impl From<ProviderError> for SaveError {
    fn from(e: ProviderError) -> Self {
        match e {
            ProviderError::Conflict { .. } => SaveError::Conflict,
            ProviderError::ReadOnly => SaveError::ReadOnly(ReadOnlyError(ReadOnlyReason::Provider)),
            e => SaveError::Provider(e),
        }
    }
}

/// What an external check found, in terms of what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalStatus {
    Unchanged,
    /// Changed elsewhere and there are no unsaved changes here: it can be reloaded without asking.
    ChangedClean,
    /// Changed elsewhere while there are unsaved changes here: ask.
    ChangedWhileDirty,
    Deleted,
}

/// What closing needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseCheck {
    /// Nothing to lose.
    Clean,
    /// Unsaved changes: ask to save, discard or cancel.
    Unsaved,
}

/// Options for opening.
#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    /// Read as this encoding instead of detecting one.
    pub encoding: Option<Encoding>,
    pub limits: LargeFileLimits,
    /// Open read-only regardless.
    pub read_only: bool,
    /// Open as text even if it looks binary.
    pub force_text: bool,
    pub history: HistoryLimits,
}

/// A copy of the text at one moment: cheap (the rope's nodes are shared), and unaffected by later edits.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub text: Text,
    pub state: u64,
    pub format: Format,
}

/// What to write, and where. Built without blocking; `run` it on a worker thread, then hand the result to
/// [`Document::finish_save`].
pub struct SaveJob {
    snapshot: Snapshot,
    provider: Arc<dyn DocumentProvider>,
    expected: Option<VersionToken>,
    epoch: u64,
    /// Wipe the bytes when the save is over.
    sensitive: bool,
}

/// What a save wrote.
#[derive(Clone, Debug)]
pub struct Written {
    version: Option<VersionToken>,
    len: u64,
}

/// Encodes a snapshot for `write`, and wipes the bytes after if they are sensitive.
fn encoded<T>(
    snapshot: &Snapshot,
    sensitive: bool,
    write: impl FnOnce(&[u8]) -> Result<T, ProviderError>,
) -> Result<(T, u64), SaveError> {
    let mut bytes = encoding::encode(&snapshot.text, snapshot.format)?;
    let written = write(&bytes);
    let len = bytes.len() as u64;
    wipe(&mut bytes, sensitive);
    Ok((written?, len))
}

/// Wipes a buffer that held a sensitive document, before its memory is let go.
fn wipe(buffer: &mut impl Zeroize, sensitive: bool) {
    if sensitive {
        buffer.zeroize();
    }
}

/// The text just read, wiping the buffer it came in if it is sensitive.
fn taken_in(mut text: String, sensitive: bool) -> Text {
    let t = Text::from(text.as_str());
    wipe(&mut text, sensitive);
    t
}

impl SaveJob {
    /// Encodes and writes; blocks.
    pub fn run(&self) -> Result<Written, SaveError> {
        let write = |bytes: &[u8]| self.provider.save(bytes, self.expected.as_ref());
        let (version, len) = encoded(&self.snapshot, self.sensitive, write)?;
        Ok(Written { version, len })
    }
}

/// What to write to a new place; like [`SaveJob`], for [`Document::finish_save_as`].
pub struct SaveAsJob {
    snapshot: Snapshot,
    via: Arc<dyn DocumentProvider>,
    location: String,
    epoch: u64,
    sensitive: bool,
}

/// Where a document now is.
pub struct SavedAs {
    provider: Arc<dyn DocumentProvider>,
    meta: Option<Metadata>,
    written: Written,
}

impl SaveAsJob {
    /// Encodes and writes; blocks.
    pub fn run(&self) -> Result<SavedAs, SaveError> {
        let write = |bytes: &[u8]| self.via.save_as(&self.location, bytes);
        let (copy, len) = encoded(&self.snapshot, self.sensitive, write)?;
        let meta = copy.provider.metadata().ok();
        Ok(SavedAs { provider: copy.provider, meta, written: Written { version: copy.version, len } })
    }
}

/// Numbers the texts documents hold, so work started for one is never taken for another's.
static EPOCHS: AtomicU64 = AtomicU64::new(1);

fn new_epoch() -> u64 {
    EPOCHS.fetch_add(1, Ordering::Relaxed)
}

pub struct Document {
    text: Text,
    /// Which text this is: another number after the document is read again or replaced, the same through edits.
    epoch: u64,
    format: Format,
    /// What a new line break is (the most common ending in the file, or the system's for a new document).
    line_ending: LineEnding,
    /// Whether lines ended in more than one way when the text was read, counted once, off the window's thread.
    read_mixed: bool,
    history: History,
    /// The history state that matches what is stored; `None` when nothing is stored yet.
    saved_state: Option<u64>,
    /// The encoding what is stored was written in.
    saved_format: Format,
    version: u64,
    read_only: Option<ReadOnlyReason>,
    mode: Mode,
    /// Its place can't be written to, whatever else keeps it read-only.
    unwritable: bool,
    /// How it was opened: reading it again keeps to the same limits.
    options: OpenOptions,
    provider: Option<Arc<dyn DocumentProvider>>,
    /// The stored version this text came from or was written as. `None` when the provider didn't say.
    token: Option<VersionToken>,
    name: String,
    location: Option<String>,
    sensitivity: Sensitivity,
    /// Bytes read from the provider, for following appended content.
    loaded_len: u64,
    language: Option<String>,
}

impl std::fmt::Debug for Document {
    // The text is never printed: it may be sensitive.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("name", &self.name)
            .field("chars", &self.text.len_chars())
            .field("format", &self.format)
            .field("dirty", &self.is_dirty())
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

impl Document {
    /// A new, empty document that has never been saved.
    pub fn untitled(name: impl Into<String>) -> Self {
        Self::from_text(name, "")
    }

    /// A document with this text, kept only in memory until saved somewhere.
    pub fn from_text(name: impl Into<String>, text: &str) -> Self {
        Self::unsaved(name.into(), Text::from(text))
    }

    fn unsaved(name: String, text: Text) -> Self {
        let endings = LineEndings::count(&text);
        let line_ending = endings.dominant(LineEnding::native());
        Self {
            text,
            epoch: new_epoch(),
            format: Format::default(),
            line_ending,
            read_mixed: endings.mixed(),
            history: History::default(),
            saved_state: None,
            saved_format: Format::default(),
            version: 0,
            read_only: None,
            mode: Mode::Full,
            unwritable: false,
            options: OpenOptions::default(),
            provider: None,
            token: None,
            name,
            location: None,
            sensitivity: Sensitivity::Ordinary,
            loaded_len: 0,
            language: None,
        }
    }

    /// Opens a document from a provider, blocking while it reads.
    pub fn open(provider: Arc<dyn DocumentProvider>, options: &OpenOptions) -> Result<Self, OpenError> {
        let meta = provider.metadata()?;
        let size = meta.size.unwrap_or(0);
        if size > options.limits.max_text_bytes {
            return Err(OpenError::TooLarge { size });
        }
        if !options.force_text && provider.capabilities().read_range {
            let mut prefix = provider.read_range(0, encoding::SNIFF_LEN)?;
            let binary = options.encoding.is_none() && encoding::looks_binary(&prefix);
            wipe(&mut prefix, meta.sensitivity == Sensitivity::Sensitive);
            if binary {
                return Err(OpenError::Binary { size: meta.size });
            }
        }
        let loaded = provider.load()?;
        Self::from_loaded(provider, meta, loaded, options)
    }

    /// Builds a document from bytes already read.
    pub fn from_loaded(
        provider: Arc<dyn DocumentProvider>,
        meta: Metadata,
        mut loaded: Loaded,
        options: &OpenOptions,
    ) -> Result<Self, OpenError> {
        let sensitive = meta.sensitivity == Sensitivity::Sensitive;
        let document = Self::read(provider, meta, &loaded, options);
        wipe(&mut loaded.bytes, sensitive);
        document
    }

    fn read(
        provider: Arc<dyn DocumentProvider>,
        meta: Metadata,
        loaded: &Loaded,
        options: &OpenOptions,
    ) -> Result<Self, OpenError> {
        let size = loaded.bytes.len() as u64;
        if size > options.limits.max_text_bytes {
            return Err(OpenError::TooLarge { size });
        }
        let mut lossy = false;
        let decoded = match encoding::decode(&loaded.bytes, options.encoding) {
            Ok(d) => d,
            Err(DecodeError::Binary) if options.force_text => {
                lossy = true;
                encoding::Decoded {
                    text: encoding::decode_lossy_preview(&loaded.bytes),
                    format: Format::default(),
                }
            }
            Err(DecodeError::Binary) => return Err(OpenError::Binary { size: Some(size) }),
            Err(error) => {
                let text = encoding::decode_lossy_preview(&loaded.bytes);
                let text = taken_in(text, meta.sensitivity == Sensitivity::Sensitive);
                let mut preview = Self::unsaved(meta.name.clone(), text);
                preview.read_only = Some(ReadOnlyReason::DecodePreview);
                preview.location = Some(meta.location.clone());
                preview.sensitivity = meta.sensitivity;
                return Err(OpenError::Decode { error, preview: Box::new(preview) });
            }
        };
        let text = taken_in(decoded.text, meta.sensitivity == Sensitivity::Sensitive);
        let endings = LineEndings::count(&text);
        let line_ending = endings.dominant(LineEnding::native());
        let mut history = History::new(options.history);
        let state = history.reset_to_new_state();
        let unwritable = meta.read_only || !provider.capabilities().save;
        let read_only = if lossy {
            // Replacement characters stand in for bytes: saving this would damage the file.
            Some(ReadOnlyReason::DecodePreview)
        } else if options.read_only {
            Some(ReadOnlyReason::Viewer)
        } else if unwritable {
            Some(ReadOnlyReason::Provider)
        } else if size > options.limits.read_only_bytes {
            Some(ReadOnlyReason::TooLarge)
        } else {
            None
        };
        Ok(Self {
            text,
            epoch: new_epoch(),
            format: decoded.format,
            line_ending,
            read_mixed: endings.mixed(),
            history,
            saved_state: Some(state),
            saved_format: decoded.format,
            version: 0,
            read_only,
            mode: mode_for(size, &options.limits),
            unwritable,
            options: options.clone(),
            provider: Some(provider),
            token: loaded.version.clone(),
            name: meta.name,
            location: Some(meta.location),
            sensitivity: meta.sensitivity,
            loaded_len: size,
            language: None,
        })
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Whether lines end in more than one way.
    pub fn mixed_line_endings(&self) -> bool {
        LineEndings::count(&self.text).mixed()
    }

    /// Whether they did when the text was read, without counting again.
    pub fn read_with_mixed_line_endings(&self) -> bool {
        self.read_mixed
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    pub fn sensitivity(&self) -> Sensitivity {
        self.sensitivity
    }

    pub fn provider(&self) -> Option<&Arc<dyn DocumentProvider>> {
        self.provider.as_ref()
    }

    /// Which text this is. It changes when the document is read again or replaced, not when it is edited: what was
    /// started for one number and ends under another is about something no longer here.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The limits and choices it was opened with.
    pub fn options(&self) -> &OpenOptions {
        &self.options
    }

    /// How much undo is kept from now on.
    pub fn set_history_limits(&mut self, limits: HistoryLimits) {
        self.options.history = limits;
        self.history.set_limits(limits);
    }

    /// Where the cursors go when the last change is made again, if that isn't where it was told.
    pub fn set_undo_after(&mut self, after: Selection) {
        self.history.set_after(after);
    }

    pub fn version_token(&self) -> Option<&VersionToken> {
        self.token.as_ref()
    }

    /// The language chosen by hand, if any (otherwise it is detected).
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn set_language(&mut self, id: Option<String>) {
        self.language = id;
    }

    /// Counts every change to the text, undo and redo included.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The id of the text's current state: equal ids mean equal text.
    pub fn state(&self) -> u64 {
        self.history.state()
    }

    pub fn is_untitled(&self) -> bool {
        self.provider.is_none()
    }

    /// Has changes that are not stored. A never-saved document is dirty once it has any text.
    pub fn is_dirty(&self) -> bool {
        // Replacement characters stand for what couldn't be read: none of it is the person's, and none of it
        // could be saved. Nothing asks about saving it, and nothing calls it unsaved.
        if self.read_only == Some(ReadOnlyReason::DecodePreview) {
            return false;
        }
        match self.saved_state {
            Some(s) => s != self.history.state() || self.saved_format != self.format,
            None => !self.text.is_empty() || self.history.can_undo(),
        }
    }

    pub fn read_only(&self) -> Option<ReadOnlyReason> {
        self.read_only
    }

    /// Makes the document editable or read-only by hand. A decode preview always stays read-only.
    pub fn set_read_only(&mut self, read_only: bool) {
        if self.read_only == Some(ReadOnlyReason::DecodePreview) {
            return;
        }
        self.read_only = if read_only { Some(ReadOnlyReason::Viewer) } else { None };
    }

    pub fn can_undo(&self) -> bool {
        self.read_only.is_none() && self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.read_only.is_none() && self.history.can_redo()
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot { text: self.text.clone(), state: self.state(), format: self.format }
    }

    fn writable(&self) -> Result<(), ReadOnlyError> {
        match self.read_only {
            Some(r) => Err(ReadOnlyError(r)),
            None => Ok(()),
        }
    }

    /// Applies a change and records it for undo. `after` is where the cursors go (in the new text).
    pub fn apply(
        &mut self,
        changes: &ChangeSet,
        before: Selection,
        after: Selection,
        kind: EditKind,
    ) -> Result<Vec<LineEdit>, ReadOnlyError> {
        self.writable()?;
        if changes.is_empty() {
            return Ok(Vec::new());
        }
        let (inverse, lines) = changes.apply(&mut self.text);
        self.history.record(changes.clone(), inverse, before, after, kind);
        self.version += 1;
        Ok(lines)
    }

    /// Ends the current undo entry (the next edit starts a new one).
    pub fn seal_undo(&mut self) {
        self.history.seal();
    }

    /// Undoes the last entry: the cursors to restore and the lines that changed.
    pub fn undo(&mut self) -> Option<(Selection, Vec<LineEdit>)> {
        self.writable().ok()?;
        let replay = self.history.undo()?;
        Some(self.replay(replay))
    }

    pub fn redo(&mut self) -> Option<(Selection, Vec<LineEdit>)> {
        self.writable().ok()?;
        let replay = self.history.redo()?;
        Some(self.replay(replay))
    }

    fn replay(&mut self, replay: crate::history::Replay) -> (Selection, Vec<LineEdit>) {
        let mut lines = Vec::new();
        for cs in &replay.changes {
            let (_, l) = cs.apply(&mut self.text);
            lines.extend(l);
        }
        self.version += 1;
        (replay.selection.clamp(self.text.len_chars()), lines)
    }

    /// Replaces the whole text as one undoable edit (a formatter's output, a reloaded file kept undoable).
    pub fn replace_all_text(&mut self, new: &str, before: Selection) -> Result<Vec<LineEdit>, ReadOnlyError> {
        let cs = ChangeSet::single(crate::change::Edit::new(0..self.text.len_chars(), new));
        let after = Selection::point(0);
        self.apply(&cs, before, after, EditKind::Other)
    }

    /// Changes the encoding the document is saved in. Refuses, naming the first character, when the text has
    /// characters the encoding can't hold: nothing is replaced.
    pub fn set_encoding(&mut self, encoding: Encoding, bom: bool) -> Result<(), EncodeError> {
        encoding::can_encode(&self.text, encoding)?;
        let format = Format { encoding, bom: bom && encoding.can_have_bom() };
        if format != self.format {
            self.format = format;
            self.version += 1;
        }
        Ok(())
    }

    /// Reads the stored bytes again in another encoding, dropping unsaved changes (after the person agreed).
    pub fn reopen_with_encoding(&mut self, encoding: Encoding) -> Result<(), OpenError> {
        let provider = self.provider.clone().ok_or(OpenError::Provider(ProviderError::Unsupported))?;
        let loaded = provider.load()?;
        self.take_stored(loaded, encoding)
    }

    /// What new line breaks are, and with `convert`, rewrites every existing one (one undoable edit).
    pub fn set_line_ending(
        &mut self,
        ending: LineEnding,
        convert: bool,
        selection: Selection,
    ) -> Result<Vec<LineEdit>, ReadOnlyError> {
        self.writable()?;
        if !convert {
            self.line_ending = ending;
            return Ok(Vec::new());
        }
        let converted = convert_line_endings(&self.text, ending);
        let lines = if self.text.to_string() == converted {
            Vec::new()
        } else {
            self.replace_all_text(&converted, selection)?
        };
        self.line_ending = ending;
        Ok(lines)
    }

    /// The bytes to store.
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        encoding::encode(&self.text, self.format)
    }

    /// Whether the provider can tell that the stored document changed, but couldn't say which version this is.
    fn unverified(&self) -> bool {
        self.token.is_none() && self.provider.as_ref().is_some_and(|p| p.capabilities().detect_changes)
    }

    /// Prepares a save to the document's own place. `overwrite` saves even if it was changed elsewhere; without
    /// it, a document whose stored version isn't known is a conflict too, not a quiet overwrite.
    pub fn prepare_save(&self, overwrite: bool) -> Result<SaveJob, SaveError> {
        self.writable()?;
        let provider = self.provider.clone().ok_or(SaveError::NeedsLocation)?;
        if !provider.capabilities().save {
            return Err(SaveError::ReadOnly(ReadOnlyError(ReadOnlyReason::Provider)));
        }
        if !overwrite && self.unverified() {
            return Err(SaveError::Conflict);
        }
        let expected = if overwrite { None } else { self.token.clone() };
        let sensitive = self.sensitivity == Sensitivity::Sensitive;
        Ok(SaveJob { snapshot: self.snapshot(), provider, expected, epoch: self.epoch, sensitive })
    }

    /// Takes the result of a save job run elsewhere. Edits made while it ran stay unsaved.
    pub fn finish_save(
        &mut self,
        job: &SaveJob,
        result: Result<Written, SaveError>,
    ) -> Result<(), SaveError> {
        if job.epoch != self.epoch {
            return Err(SaveError::Superseded);
        }
        self.stored(&job.snapshot, result?);
        Ok(())
    }

    /// What is stored is now `snapshot`.
    fn stored(&mut self, snapshot: &Snapshot, written: Written) {
        self.token = written.version;
        self.loaded_len = written.len;
        self.saved_state = Some(snapshot.state);
        self.saved_format = snapshot.format;
        self.history.seal();
    }

    /// Saves, blocking.
    pub fn save(&mut self, overwrite: bool) -> Result<(), SaveError> {
        let job = self.prepare_save(overwrite)?;
        let result = job.run();
        self.finish_save(&job, result)
    }

    /// Prepares a save to a new place, named by a location `via` understands.
    pub fn prepare_save_as(
        &self,
        via: Arc<dyn DocumentProvider>,
        location: &str,
    ) -> Result<SaveAsJob, SaveError> {
        if self.read_only == Some(ReadOnlyReason::DecodePreview) {
            return Err(SaveError::ReadOnly(ReadOnlyError(ReadOnlyReason::DecodePreview)));
        }
        Ok(SaveAsJob {
            snapshot: self.snapshot(),
            via,
            location: location.into(),
            epoch: self.epoch,
            sensitive: self.sensitivity == Sensitivity::Sensitive,
        })
    }

    /// Takes the result of a [`SaveAsJob`] run elsewhere: the new place becomes the document's own.
    pub fn finish_save_as(
        &mut self,
        job: &SaveAsJob,
        result: Result<SavedAs, SaveError>,
    ) -> Result<(), SaveError> {
        if job.epoch != self.epoch {
            return Err(SaveError::Superseded);
        }
        let saved = result?;
        let writable = saved.provider.capabilities().save;
        match saved.meta {
            Some(m) => {
                self.name = m.name;
                self.location = Some(m.location);
                self.sensitivity = m.sensitivity;
                self.unwritable = m.read_only || !writable;
            }
            // It is stored there, but nothing could be learnt about it: the place asked for is its own from now
            // on, and it is taken to be sensitive until it is read again, so no copy of it is left in the clear.
            None => {
                let name = job.location.rsplit(['/', '\\']).find(|part| !part.is_empty());
                self.name = name.unwrap_or(&job.location).to_string();
                self.location = Some(job.location.clone());
                self.sensitivity = Sensitivity::Sensitive;
                self.unwritable = !writable;
            }
        }
        self.provider = Some(saved.provider);
        self.stored(&job.snapshot, saved.written);
        if self.read_only == Some(ReadOnlyReason::Provider) {
            self.read_only = None;
        }
        Ok(())
    }

    /// Saves to a new place through a provider (blocking), which then becomes the document's provider.
    pub fn save_as(&mut self, via: Arc<dyn DocumentProvider>, location: &str) -> Result<(), SaveError> {
        let job = self.prepare_save_as(via, location)?;
        let result = job.run();
        self.finish_save_as(&job, result)
    }

    /// Asks the provider whether the stored document changed (blocking).
    pub fn check_external(&self) -> Result<ExternalStatus, ProviderError> {
        let Some(p) = &self.provider else { return Ok(ExternalStatus::Unchanged) };
        Ok(match p.check_external_changes(self.token.as_ref())? {
            ExternalChange::Unchanged => ExternalStatus::Unchanged,
            ExternalChange::Deleted => ExternalStatus::Deleted,
            // Nothing to compare with.
            ExternalChange::Modified(_) if self.token.is_none() => ExternalStatus::Unchanged,
            ExternalChange::Modified(_) if self.is_dirty() => ExternalStatus::ChangedWhileDirty,
            ExternalChange::Modified(_) => ExternalStatus::ChangedClean,
        })
    }

    /// Reads the stored document again (blocking), dropping unsaved changes and the undo history. The encoding
    /// stays the one in use.
    pub fn reload(&mut self) -> Result<(), OpenError> {
        let provider = self.provider.clone().ok_or(OpenError::Provider(ProviderError::Unsupported))?;
        let loaded = provider.load()?;
        self.reload_from(loaded)
    }

    /// Takes freshly loaded bytes as the document's text (the second half of a reload run on a worker thread).
    pub fn reload_from(&mut self, loaded: Loaded) -> Result<(), OpenError> {
        self.take_stored(loaded, self.format.encoding)
    }

    /// Makes what was read the document's text, under the limits it was opened with. On failure nothing changes.
    fn take_stored(&mut self, mut loaded: Loaded, encoding: Encoding) -> Result<(), OpenError> {
        let size = loaded.bytes.len() as u64;
        let sensitive = self.sensitivity == Sensitivity::Sensitive;
        if size > self.options.limits.max_text_bytes {
            wipe(&mut loaded.bytes, sensitive);
            return Err(OpenError::TooLarge { size });
        }
        let decoded = encoding::decode(&loaded.bytes, Some(encoding));
        wipe(&mut loaded.bytes, sensitive);
        let decoded = decoded.map_err(|error| OpenError::Decode {
            error,
            preview: Box::new(Document::untitled(self.name.clone())),
        })?;
        self.text = taken_in(decoded.text, sensitive);
        self.epoch = new_epoch();
        let endings = LineEndings::count(&self.text);
        self.line_ending = endings.dominant(self.line_ending);
        self.read_mixed = endings.mixed();
        self.saved_state = Some(self.history.reset_to_new_state());
        self.format = decoded.format;
        self.saved_format = decoded.format;
        self.token = loaded.version.take();
        self.loaded_len = size;
        self.version += 1;
        self.mode = mode_for(size, &self.options.limits);
        self.read_only = match self.read_only {
            // Chosen by the application or the provider: still so.
            r @ Some(ReadOnlyReason::Viewer | ReadOnlyReason::Provider) => r,
            // Now that it could be read, what it would have been.
            Some(ReadOnlyReason::DecodePreview) if self.options.read_only => Some(ReadOnlyReason::Viewer),
            Some(ReadOnlyReason::DecodePreview) if self.unwritable => Some(ReadOnlyReason::Provider),
            _ if size > self.options.limits.read_only_bytes => Some(ReadOnlyReason::TooLarge),
            _ => None,
        };
        Ok(())
    }

    /// Drops unsaved changes by reading the stored document again.
    pub fn revert(&mut self) -> Result<(), OpenError> {
        self.reload()
    }

    /// Adds what was appended to the stored document since it was read (following a log). Only for documents
    /// without unsaved changes; returns the lines added.
    pub fn follow(&mut self, max: usize) -> Result<usize, ProviderError> {
        let Some(p) = self.provider.clone() else { return Ok(0) };
        if self.is_dirty() {
            return Ok(0);
        }
        let more = p.read_appended(self.loaded_len, max)?;
        Ok(self.take_appended(self.loaded_len, more))
    }

    /// How many of the stored document's bytes were read, where following goes on from.
    pub fn loaded_len(&self) -> u64 {
        self.loaded_len
    }

    /// Adds what a provider read past `from`, the [`loaded_len`](Self::loaded_len) it was asked for (the second
    /// half of following, so the read can run on a worker thread). A character cut off at the end waits for the
    /// next call. Bytes that aren't valid are shown replaced, and the document can't be saved from then on.
    /// Returns the lines added.
    pub fn take_appended(&mut self, from: u64, mut more: Appended) -> usize {
        if self.is_dirty() || from != self.loaded_len {
            return 0;
        }
        let sensitive = self.sensitivity == Sensitivity::Sensitive;
        let (mut text, used, lossy) = encoding::decode_appended(&more.bytes, self.format.encoding);
        let whole = used == more.bytes.len();
        wipe(&mut more.bytes, sensitive);
        // The version this text now is; while more is to come it stays the old one, which no longer matches.
        // Nothing new with another version is another text of the same length or less: that one wasn't read.
        if whole && used > 0 && more.version.is_some() {
            self.token = more.version;
        }
        if text.is_empty() {
            return 0;
        }
        let before = self.text.len_lines();
        self.text.insert(self.text.len_chars(), &text);
        wipe(&mut text, sensitive);
        self.loaded_len += used as u64;
        if lossy {
            self.read_only = Some(ReadOnlyReason::DecodePreview);
        }
        // The text matches storage again: a new clean state.
        let state = self.history.reset_to_new_state();
        self.saved_state = Some(state);
        self.version += 1;
        self.text.len_lines().saturating_sub(before)
    }

    /// Whether closing would lose anything.
    pub fn close_check(&self) -> CloseCheck {
        let edited =
            || self.history.can_undo() || self.history.can_redo() || self.saved_format != self.format;
        let lost = match self.read_only {
            None => self.is_dirty(),
            // Replacement characters: there is nothing here that could be saved.
            Some(ReadOnlyReason::DecodePreview) => false,
            // Edited before it was made read-only.
            Some(_) => self.is_dirty() && edited(),
        };
        if lost { CloseCheck::Unsaved } else { CloseCheck::Clean }
    }

    /// Empties the document and wipes the text its undo history held. The text itself is let go but not wiped:
    /// the rope that holds it gives no way to overwrite its memory. The buffers a sensitive document is read
    /// from and written out of are wiped as soon as they have been used.
    pub fn clear_sensitive(&mut self) {
        self.history.clear();
        self.text = Text::new();
        self.epoch = new_epoch();
        self.version += 1;
    }
}

fn mode_for(size: u64, limits: &LargeFileLimits) -> Mode {
    if size > limits.reduced_bytes { Mode::Reduced } else { Mode::Full }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::Edit;
    use crate::provider::{MemoryProvider, MockRemoteProvider, ReadOnlyProvider, RemoteFault};

    fn open(p: impl DocumentProvider + 'static) -> Document {
        Document::open(Arc::new(p), &OpenOptions::default()).expect("opens")
    }

    fn type_at(d: &mut Document, at: usize, s: &str) {
        let cs = ChangeSet::single(Edit::insert(at, s));
        let after = Selection::point(at + s.chars().count());
        d.apply(&cs, Selection::point(at), after, EditKind::Typing).expect("writable");
    }

    /// Stores what it is given, then can't say anything about it.
    struct Silent(MemoryProvider);

    impl DocumentProvider for Silent {
        fn metadata(&self) -> Result<Metadata, ProviderError> {
            Err(ProviderError::Unsupported)
        }
        fn capabilities(&self) -> crate::provider::Capabilities {
            self.0.capabilities()
        }
        fn load(&self) -> Result<Loaded, ProviderError> {
            self.0.load()
        }
        fn save(
            &self,
            bytes: &[u8],
            at: Option<&VersionToken>,
        ) -> Result<Option<VersionToken>, ProviderError> {
            self.0.save(bytes, at)
        }
        fn save_as(&self, _: &str, bytes: &[u8]) -> Result<crate::provider::SavedCopy, ProviderError> {
            let version = self.0.save(bytes, None)?;
            Ok(crate::provider::SavedCopy { provider: Arc::new(Silent(self.0.clone())), version })
        }
    }

    #[test]
    fn a_new_place_nothing_is_known_of_is_taken_to_be_sensitive() {
        let mut d = Document::from_text("notes.txt", "a");
        assert_eq!(d.sensitivity(), Sensitivity::Ordinary);
        d.save_as(Arc::new(Silent(MemoryProvider::new("x", ""))), "/etc/keys/secret.conf").expect("saved");
        assert_eq!((d.name(), d.location()), ("secret.conf", Some("/etc/keys/secret.conf")));
        assert_eq!(d.sensitivity(), Sensitivity::Sensitive);
        assert!(!d.is_dirty());
    }

    #[test]
    fn a_preview_read_again_is_still_kept_from_writing_where_its_place_is() {
        let store = MemoryProvider::new("a", vec![0u8, 1, 2, 0, 0, 0]);
        let options = OpenOptions { force_text: true, ..OpenOptions::default() };
        let mut d = Document::open(Arc::new(ReadOnlyProvider(store.clone())), &options).expect("a preview");
        assert_eq!(d.read_only(), Some(ReadOnlyReason::DecodePreview));
        store.replace_externally("text now\n");
        d.reload().expect("reads");
        assert_eq!(d.read_only(), Some(ReadOnlyReason::Provider));
    }

    #[test]
    fn following_never_takes_another_text_of_the_same_length_for_this_one() {
        let log = MemoryProvider::new("a.log", "one\n");
        let mut d = open(log.clone());
        log.replace_externally("two\n");
        assert_eq!(d.follow(100).expect("reads"), 0);
        assert_eq!(d.check_external().expect("asks"), ExternalStatus::ChangedClean);
    }

    #[test]
    fn dirty_follows_undo_back_to_saved() {
        let mut d = open(MemoryProvider::new("a.txt", "hello"));
        assert!(!d.is_dirty());
        type_at(&mut d, 5, "!");
        assert!(d.is_dirty());
        d.undo().expect("undo");
        assert!(!d.is_dirty());
        d.redo().expect("redo");
        assert!(d.is_dirty());
        d.save(false).expect("save");
        assert!(!d.is_dirty());
    }

    #[test]
    fn encoding_and_line_endings_are_kept_on_save() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "a\r\nb\nc".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let p = MemoryProvider::new("w.txt", bytes.clone());
        let mut d = open(p.clone());
        assert_eq!(d.format(), Format { encoding: Encoding::Utf16Le, bom: true });
        assert!(d.mixed_line_endings());
        type_at(&mut d, 0, "");
        d.save(false).expect("save");
        assert_eq!(p.bytes(), bytes);
    }

    #[test]
    fn conflicts_are_reported_and_can_be_overwritten() {
        let p = MemoryProvider::new("c.txt", "one");
        let mut d = open(p.clone());
        type_at(&mut d, 3, " two");
        p.replace_externally("other");
        assert_eq!(d.check_external().expect("check"), ExternalStatus::ChangedWhileDirty);
        assert!(matches!(d.save(false), Err(SaveError::Conflict)));
        d.save(true).expect("overwrite");
        assert_eq!(p.bytes(), b"one two");
    }

    #[test]
    fn external_change_on_clean_document_reloads() {
        let p = MemoryProvider::new("r.txt", "one");
        let mut d = open(p.clone());
        p.replace_externally("two");
        assert_eq!(d.check_external().expect("check"), ExternalStatus::ChangedClean);
        d.reload().expect("reload");
        assert_eq!(d.text().to_string(), "two");
        assert!(!d.is_dirty());
        assert!(!d.can_undo());
    }

    #[test]
    fn read_only_documents_refuse_edits() {
        let mut d = open(ReadOnlyProvider(MemoryProvider::new("ro.txt", "x")));
        assert_eq!(d.read_only(), Some(ReadOnlyReason::Provider));
        let cs = ChangeSet::single(Edit::insert(0, "y"));
        assert!(d.apply(&cs, Selection::point(0), Selection::point(1), EditKind::Typing).is_err());
        assert!(matches!(d.save(false), Err(SaveError::ReadOnly(_))));
    }

    #[test]
    fn invalid_bytes_give_a_read_only_preview() {
        let p = MemoryProvider::new("l.txt", b"caf\xe9".to_vec());
        match Document::open(Arc::new(p), &OpenOptions::default()) {
            Err(OpenError::Decode { preview, .. }) => {
                assert_eq!(preview.read_only(), Some(ReadOnlyReason::DecodePreview));
                assert_eq!(preview.text().to_string(), "caf\u{FFFD}");
                assert!(!preview.is_dirty(), "nothing in it was changed, and nothing of it can be saved");
                assert_eq!(preview.close_check(), CloseCheck::Clean);
            }
            other => panic!("expected a decode error, got {other:?}"),
        }
        let p = MemoryProvider::new("l.txt", b"caf\xe9".to_vec());
        let o = OpenOptions { encoding: Some(Encoding::Latin1), ..OpenOptions::default() };
        let d = Document::open(Arc::new(p), &o).expect("latin-1");
        assert_eq!(d.text().to_string(), "café");
    }

    #[test]
    fn binary_is_refused_as_text() {
        let p = MemoryProvider::new("b.bin", vec![0u8, 1, 2, 3, 0, 0, 7]);
        assert!(matches!(
            Document::open(Arc::new(p), &OpenOptions::default()),
            Err(OpenError::Binary { .. })
        ));
    }

    #[test]
    fn encoding_conversion_never_replaces() {
        let mut d = Document::from_text("x", "€ 漢");
        assert!(d.set_encoding(Encoding::Latin1, false).is_err());
        assert_eq!(d.format().encoding, Encoding::Utf8);
        d.set_encoding(Encoding::Utf16Be, true).expect("utf-16");
        assert_eq!(d.encode().expect("bytes").get(..2), Some(&[0xFE, 0xFF][..]));
    }

    #[test]
    fn remote_failures_leave_the_document_dirty() {
        let remote = MockRemoteProvider::new("srv", "/etc/app.conf", "a=1\n");
        let mut d = open(remote.clone());
        assert_eq!(d.sensitivity(), Sensitivity::Sensitive);
        type_at(&mut d, 4, "b=2\n");
        remote.set_fault(Some(RemoteFault::DropOnSave));
        assert!(matches!(d.save(false), Err(SaveError::Provider(_))));
        assert!(d.is_dirty());
        assert_eq!(remote.server().bytes(), b"a=1\n");
        remote.set_fault(None);
        d.save(false).expect("save");
        assert_eq!(remote.server().bytes(), b"a=1\nb=2\n");
    }

    #[test]
    fn edits_during_a_save_stay_unsaved() {
        let p = MemoryProvider::new("s.txt", "a");
        let mut d = open(p);
        type_at(&mut d, 1, "b");
        let job = d.prepare_save(false).expect("job");
        d.seal_undo();
        type_at(&mut d, 2, "c");
        let r = job.run();
        d.finish_save(&job, r).expect("saved");
        assert!(d.is_dirty());
    }

    #[test]
    fn follows_appended_content() {
        let p = MemoryProvider::new("log", "one\n");
        let mut d = open(p.clone());
        p.append_externally(b"two\nthr");
        assert_eq!(d.follow(1 << 20).expect("follow"), 1);
        p.append_externally(b"ee\n");
        d.follow(1 << 20).expect("follow");
        assert_eq!(d.text().to_string(), "one\ntwo\nthree\n");
        assert!(!d.is_dirty());
    }

    #[test]
    fn what_was_started_for_another_text_is_refused() {
        let p = MemoryProvider::new("s.txt", "a");
        let mut d = open(p.clone());
        type_at(&mut d, 1, "b");
        let job = d.prepare_save(false).expect("job");
        d.reload().expect("reload");
        type_at(&mut d, 0, "x");
        let r = job.run();
        assert!(matches!(d.finish_save(&job, r), Err(SaveError::Superseded)));
        assert!(d.is_dirty(), "x was never saved");
        assert!(matches!(d.save(false), Err(SaveError::Conflict)), "nor may it replace what was");
    }

    #[test]
    fn a_deleted_document_is_not_brought_back_unasked() {
        let p = MemoryProvider::new("s.txt", "a");
        let mut d = open(p.clone());
        type_at(&mut d, 1, "b");
        p.delete_externally();
        assert!(matches!(d.save(false), Err(SaveError::Conflict)));
        d.save(true).expect("asked");
        assert_eq!(p.bytes(), b"ab");
    }

    #[test]
    fn reading_again_keeps_to_the_same_limits() {
        let limits = LargeFileLimits {
            reduced_bytes: 4,
            read_only_bytes: 8,
            max_text_bytes: 16,
            ..LargeFileLimits::default()
        };
        let o = OpenOptions { limits, ..OpenOptions::default() };
        let p = MemoryProvider::new("l.txt", "a");
        let mut d = Document::open(Arc::new(p.clone()), &o).expect("opens");
        p.replace_externally("123456");
        d.reload().expect("reload");
        assert_eq!((d.mode(), d.read_only()), (Mode::Reduced, None));
        p.replace_externally("1234567890");
        d.reload().expect("reload");
        assert_eq!(d.read_only(), Some(ReadOnlyReason::TooLarge));
        p.replace_externally("12345678901234567");
        assert!(matches!(d.reload(), Err(OpenError::TooLarge { size: 17 })));
        assert_eq!(d.text().to_string(), "1234567890");
        p.replace_externally("ab");
        d.reload().expect("reload");
        assert_eq!((d.mode(), d.read_only()), (Mode::Full, None));
    }

    #[test]
    fn following_never_cuts_or_guesses() {
        let mut bytes = vec![0xFF, 0xFE, b'a', 0];
        let p = MemoryProvider::new("log", bytes.clone());
        let mut d = open(p.clone());
        // Half of a character, then the other half.
        p.append_externally(&[0x3D, 0xD8]);
        d.follow(1 << 20).expect("follow");
        assert_eq!(d.text().to_string(), "a");
        p.append_externally(&[0x00, 0xDE]);
        d.follow(1 << 20).expect("follow");
        assert_eq!(d.text().to_string(), "a\u{1F600}");
        bytes.extend([0x3D, 0xD8, 0x00, 0xDE]);
        assert_eq!(d.encode().expect("encodes"), bytes);
        assert_eq!(d.check_external().expect("check"), ExternalStatus::Unchanged);
        // Something invalid: shown, never saved.
        p.append_externally(&[0x00, 0xDC, b'b', 0]);
        d.follow(1 << 20).expect("follow");
        assert_eq!(d.text().to_string(), "a\u{1F600}\u{FFFD}b");
        assert_eq!(d.read_only(), Some(ReadOnlyReason::DecodePreview));
    }

    #[test]
    fn a_refused_change_changes_nothing() {
        let mut d = Document::from_text("a", "a\nb");
        d.set_read_only(true);
        assert!(d.set_line_ending(LineEnding::CrLf, true, Selection::point(0)).is_err());
        assert_eq!(d.line_ending(), LineEnding::Lf);
    }

    #[test]
    fn edits_count_after_it_is_made_read_only() {
        let mut d = open(MemoryProvider::new("r.txt", "a"));
        type_at(&mut d, 1, "b");
        d.set_read_only(true);
        assert_eq!(d.close_check(), CloseCheck::Unsaved);
    }

    #[test]
    fn close_check_and_clearing() {
        let mut d = Document::untitled("u");
        assert_eq!(d.close_check(), CloseCheck::Clean);
        type_at(&mut d, 0, "secret");
        assert_eq!(d.close_check(), CloseCheck::Unsaved);
        d.clear_sensitive();
        assert!(d.text().is_empty());
        assert!(!d.can_undo());
    }
}
