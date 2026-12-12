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
    DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, Sensitivity, VersionToken,
};
use crate::selection::Selection;
use crate::text::Text;
use std::sync::Arc;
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

/// Bytes ready to be written, and where. Built without blocking; `run` it on a worker thread, then hand the
/// result to [`Document::finish_save`].
pub struct SaveJob {
    pub bytes: Vec<u8>,
    provider: Arc<dyn DocumentProvider>,
    expected: Option<VersionToken>,
    state: u64,
    format: Format,
    /// Wipe the bytes when the save is over.
    sensitive: bool,
}

impl Drop for SaveJob {
    fn drop(&mut self) {
        wipe(&mut self.bytes, self.sensitive);
    }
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
    pub fn run(&self) -> Result<Option<VersionToken>, ProviderError> {
        self.provider.save(&self.bytes, self.expected.as_ref())
    }
}

/// Bytes ready to be written to a new place; like [`SaveJob`], for [`Document::finish_save_as`].
pub struct SaveAsJob {
    pub bytes: Vec<u8>,
    via: Arc<dyn DocumentProvider>,
    location: String,
    state: u64,
    format: Format,
    sensitive: bool,
}

impl Drop for SaveAsJob {
    fn drop(&mut self) {
        wipe(&mut self.bytes, self.sensitive);
    }
}

/// Where a document now is.
pub struct SavedAs {
    provider: Arc<dyn DocumentProvider>,
    meta: Option<Metadata>,
    token: Option<VersionToken>,
}

impl SaveAsJob {
    pub fn run(&self) -> Result<SavedAs, ProviderError> {
        let provider = self.via.save_as(&self.location, &self.bytes)?;
        let meta = provider.metadata().ok();
        let token = provider.version_token().ok().flatten();
        Ok(SavedAs { provider, meta, token })
    }
}

/// The result of a finished [`SaveJob`].
pub struct SaveOutcome {
    state: u64,
    format: Format,
    result: Result<Option<VersionToken>, ProviderError>,
}

pub struct Document {
    text: Text,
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
    provider: Option<Arc<dyn DocumentProvider>>,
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
        let text = Text::from(text);
        let endings = LineEndings::count(&text);
        let line_ending = endings.dominant(LineEnding::native());
        Self {
            text,
            format: Format::default(),
            line_ending,
            read_mixed: endings.mixed(),
            history: History::default(),
            saved_state: None,
            saved_format: Format::default(),
            version: 0,
            read_only: None,
            mode: Mode::Full,
            provider: None,
            token: None,
            name: name.into(),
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
            let prefix = provider.read_range(0, encoding::SNIFF_LEN)?;
            if options.encoding.is_none() && encoding::looks_binary(&prefix) {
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
                let mut preview =
                    Self::from_text(meta.name.clone(), &encoding::decode_lossy_preview(&loaded.bytes));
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
        let read_only = if lossy {
            // Replacement characters stand in for bytes: saving this would damage the file.
            Some(ReadOnlyReason::DecodePreview)
        } else if options.read_only {
            Some(ReadOnlyReason::Viewer)
        } else if meta.read_only || !provider.capabilities().save {
            Some(ReadOnlyReason::Provider)
        } else if size > options.limits.read_only_bytes {
            Some(ReadOnlyReason::TooLarge)
        } else {
            None
        };
        let mode = if size > options.limits.reduced_bytes { Mode::Reduced } else { Mode::Full };
        Ok(Self {
            text,
            format: decoded.format,
            line_ending,
            read_mixed: endings.mixed(),
            history,
            saved_state: Some(state),
            saved_format: decoded.format,
            version: 0,
            read_only,
            mode,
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
        let mut loaded = provider.load()?;
        let len = loaded.bytes.len() as u64;
        let decoded = encoding::decode(&loaded.bytes, Some(encoding));
        wipe(&mut loaded.bytes, self.sensitivity == Sensitivity::Sensitive);
        let decoded = decoded
            .map_err(|error| OpenError::Decode { error, preview: Box::new(Document::untitled("")) })?;
        self.replace_from_storage(decoded.text, loaded.version, len);
        self.format = decoded.format;
        self.saved_format = decoded.format;
        if self.read_only == Some(ReadOnlyReason::DecodePreview) {
            self.read_only = None;
        }
        Ok(())
    }

    /// What new line breaks are, and with `convert`, rewrites every existing one (one undoable edit).
    pub fn set_line_ending(
        &mut self,
        ending: LineEnding,
        convert: bool,
        selection: Selection,
    ) -> Result<Vec<LineEdit>, ReadOnlyError> {
        self.line_ending = ending;
        if !convert {
            return Ok(Vec::new());
        }
        let converted = convert_line_endings(&self.text, ending);
        if converted == self.text.to_string() {
            return Ok(Vec::new());
        }
        self.replace_all_text(&converted, selection)
    }

    /// The bytes to store.
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        encoding::encode(&self.text, self.format)
    }

    /// Prepares a save to the document's own place. `overwrite` saves even if it was changed elsewhere.
    pub fn prepare_save(&self, overwrite: bool) -> Result<SaveJob, SaveError> {
        self.writable()?;
        let provider = self.provider.clone().ok_or(SaveError::NeedsLocation)?;
        if !provider.capabilities().save {
            return Err(SaveError::ReadOnly(ReadOnlyError(ReadOnlyReason::Provider)));
        }
        let bytes = self.encode()?;
        let expected = if overwrite { None } else { self.token.clone() };
        let sensitive = self.sensitivity == Sensitivity::Sensitive;
        Ok(SaveJob { bytes, provider, expected, state: self.state(), format: self.format, sensitive })
    }

    /// Takes the result of a save job run elsewhere. Edits made while it ran stay unsaved.
    pub fn finish_save(
        &mut self,
        job: &SaveJob,
        result: Result<Option<VersionToken>, ProviderError>,
    ) -> Result<(), SaveError> {
        self.finish(SaveOutcome { state: job.state, format: job.format, result }, job.bytes.len() as u64)
    }

    fn finish(&mut self, outcome: SaveOutcome, len: u64) -> Result<(), SaveError> {
        match outcome.result {
            Ok(token) => {
                self.token = token;
                self.saved_state = Some(outcome.state);
                self.saved_format = outcome.format;
                self.loaded_len = len;
                self.history.seal();
                Ok(())
            }
            Err(ProviderError::Conflict { .. }) => Err(SaveError::Conflict),
            Err(ProviderError::ReadOnly) => Err(SaveError::ReadOnly(ReadOnlyError(ReadOnlyReason::Provider))),
            Err(e) => Err(SaveError::Provider(e)),
        }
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
            bytes: self.encode()?,
            via,
            location: location.into(),
            state: self.state(),
            format: self.format,
            sensitive: self.sensitivity == Sensitivity::Sensitive,
        })
    }

    /// Takes the result of a [`SaveAsJob`] run elsewhere: the new place becomes the document's own.
    pub fn finish_save_as(
        &mut self,
        job: &SaveAsJob,
        result: Result<SavedAs, ProviderError>,
    ) -> Result<(), SaveError> {
        let saved = result.map_err(SaveError::Provider)?;
        self.token = saved.token;
        if let Some(m) = saved.meta {
            self.name = m.name;
            self.location = Some(m.location);
            self.sensitivity = m.sensitivity;
        }
        self.provider = Some(saved.provider);
        self.saved_state = Some(job.state);
        self.saved_format = job.format;
        self.loaded_len = job.bytes.len() as u64;
        self.history.seal();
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
    pub fn reload_from(&mut self, mut loaded: Loaded) -> Result<(), OpenError> {
        let len = loaded.bytes.len() as u64;
        let decoded = encoding::decode(&loaded.bytes, Some(self.format.encoding));
        wipe(&mut loaded.bytes, self.sensitivity == Sensitivity::Sensitive);
        let decoded = decoded.map_err(|error| OpenError::Decode {
            error,
            preview: Box::new(Document::untitled(self.name.clone())),
        })?;
        self.replace_from_storage(decoded.text, loaded.version, len);
        self.format = decoded.format;
        self.saved_format = decoded.format;
        Ok(())
    }

    /// Drops unsaved changes by reading the stored document again.
    pub fn revert(&mut self) -> Result<(), OpenError> {
        self.reload()
    }

    fn replace_from_storage(&mut self, text: String, token: Option<VersionToken>, len: u64) {
        self.text = taken_in(text, self.sensitivity == Sensitivity::Sensitive);
        let endings = LineEndings::count(&self.text);
        self.line_ending = endings.dominant(self.line_ending);
        self.read_mixed = endings.mixed();
        let state = self.history.reset_to_new_state();
        self.saved_state = Some(state);
        self.token = token;
        self.loaded_len = len;
        self.version += 1;
    }

    /// Adds what was appended to the stored document since it was read (following a log). Only for documents
    /// without unsaved changes; returns the lines added. The appended bytes must be UTF-8 (or the document's
    /// single-byte encoding); a UTF-8 sequence cut at the end is kept for the next call.
    pub fn follow(&mut self, max: usize) -> Result<usize, ProviderError> {
        let Some(p) = self.provider.clone() else { return Ok(0) };
        if self.is_dirty() {
            return Ok(0);
        }
        let bytes = p.read_appended(self.loaded_len, max)?;
        let token = p.version_token().ok().flatten();
        Ok(self.take_appended(&bytes, token))
    }

    /// How many of the stored document's bytes were read, where following goes on from.
    pub fn loaded_len(&self) -> u64 {
        self.loaded_len
    }

    /// Adds bytes a provider read past [`loaded_len`](Self::loaded_len) (the second half of following, so the
    /// read can run on a worker thread). Returns the lines added.
    pub fn take_appended(&mut self, bytes: &[u8], token: Option<VersionToken>) -> usize {
        if self.is_dirty() {
            return 0;
        }
        if bytes.is_empty() {
            return 0;
        }
        let (text, used) = match self.format.encoding {
            Encoding::Utf8 => match std::str::from_utf8(bytes) {
                Ok(s) => (s.to_owned(), bytes.len()),
                Err(e) if e.error_len().is_none() => {
                    let ok = bytes.get(..e.valid_up_to()).unwrap_or_default();
                    (String::from_utf8_lossy(ok).into_owned(), e.valid_up_to())
                }
                Err(_) => (String::from_utf8_lossy(bytes).into_owned(), bytes.len()),
            },
            enc => match encoding::decode(bytes, Some(enc)) {
                Ok(d) => (d.text, bytes.len()),
                Err(_) => return 0,
            },
        };
        let before = self.text.len_lines();
        self.text.insert(self.text.len_chars(), &text);
        self.loaded_len += used as u64;
        // The text matches storage again: a new clean state.
        let state = self.history.reset_to_new_state();
        self.saved_state = Some(state);
        self.token = token;
        self.version += 1;
        self.text.len_lines() - before
    }

    /// Whether closing would lose anything.
    pub fn close_check(&self) -> CloseCheck {
        if self.is_dirty() && self.read_only.is_none() { CloseCheck::Unsaved } else { CloseCheck::Clean }
    }

    /// Empties the document and wipes the text its undo history held. The text itself is let go but not wiped:
    /// the rope that holds it gives no way to overwrite its memory. The buffers a sensitive document is read
    /// from and written out of are wiped as soon as they have been used.
    pub fn clear_sensitive(&mut self) {
        self.history.clear();
        self.text = Text::new();
        self.version += 1;
    }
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
