// SPDX-License-Identifier: GPL-3.0-only
//! Where a document's bytes come from and go to.
//!
//! The editor knows nothing of SSH, SFTP, FTP, S3 or Lua: anything that can load and save bytes is a
//! [`DocumentProvider`]. A remote file browser implements it over its own transfer engine; the editor only calls
//! these methods. Methods may block (a remote provider waits on the network), so the embedding application calls
//! them away from the UI thread; providers are `Send + Sync` for that.
//!
//! Every provider deals in bytes. Decoding, encodings and line endings belong to the document.

mod local;
mod memory;

pub use local::{LocalFileProvider, atomic_write, atomic_write_private};
pub use memory::{MemoryProvider, MockRemoteProvider, ReadOnlyProvider, RemoteFault};

use std::sync::Arc;
use std::time::SystemTime;

/// Identifies one version of a document where it is kept (a size and hash, an ETag). Only its provider looks
/// inside: the editor hands back the one it was given.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VersionToken(pub String);

/// How careful to be with a document's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sensitivity {
    /// May be kept in a local recovery file.
    #[default]
    Ordinary,
    /// Never written anywhere by the editor (a remote server's configuration, anything with secrets).
    Sensitive,
}

/// What a provider knows about the document without reading it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Metadata {
    /// A short name for tabs and titles (the file name).
    pub name: String,
    /// Where it is, for people (a path, `host:/path`). Opaque to the editor.
    pub location: String,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    pub read_only: bool,
    pub sensitivity: Sensitivity,
}

/// What a provider can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub save: bool,
    pub save_as: bool,
    /// `check_external_changes` can tell whether the document changed elsewhere.
    pub detect_changes: bool,
    /// `read_range` reads part of the document (for the hex viewer and for sniffing large files).
    pub read_range: bool,
    /// `read_appended` gives what was added at the end (following a log).
    pub follow: bool,
}

/// Bytes read from a provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub bytes: Vec<u8>,
    pub version: Option<VersionToken>,
}

/// A document written to a new place.
pub struct SavedCopy {
    /// Reads and writes it from now on.
    pub provider: Arc<dyn DocumentProvider>,
    /// The version these very bytes are, never one looked up afterwards (it could be someone else's).
    pub version: Option<VersionToken>,
}

/// Bytes found after the ones already read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Appended {
    pub bytes: Vec<u8>,
    /// The version that ends where `bytes` end; `None` when there is more to read, or it can't be told.
    pub version: Option<VersionToken>,
}

/// What `check_external_changes` found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalChange {
    Unchanged,
    Modified(Option<VersionToken>),
    Deleted,
}

/// Why a provider call failed. Messages never contain document contents.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("not found")]
    NotFound,
    #[error("permission denied")]
    PermissionDenied,
    #[error("the document is read-only")]
    ReadOnly,
    #[error("the document changed since it was opened")]
    Conflict { current: Option<VersionToken> },
    #[error("this provider cannot do that")]
    Unsupported,
    #[error("the document is too large ({size} bytes)")]
    TooLarge { size: u64 },
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl ProviderError {
    /// Maps an I/O error to the most specific variant.
    pub fn from_io(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => ProviderError::NotFound,
            std::io::ErrorKind::PermissionDenied => ProviderError::PermissionDenied,
            _ => ProviderError::Io(e),
        }
    }
}

/// Where a document is loaded from and saved to.
pub trait DocumentProvider: Send + Sync {
    fn metadata(&self) -> Result<Metadata, ProviderError>;

    fn capabilities(&self) -> Capabilities;

    /// Reads the whole document.
    fn load(&self) -> Result<Loaded, ProviderError>;

    /// Writes the whole document, and returns the version these bytes are. With `expected`, refuses with
    /// [`ProviderError::Conflict`] when the stored version is no longer that one, or the document is gone;
    /// `None` writes regardless (after the person chose to overwrite). A provider that can, compares and replaces
    /// in one step; one that can't says how narrow the gap is.
    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError>;

    /// Writes the document somewhere new, named by a location this provider understands, and returns a provider
    /// for it.
    fn save_as(&self, location: &str, bytes: &[u8]) -> Result<SavedCopy, ProviderError> {
        let _ = (location, bytes);
        Err(ProviderError::Unsupported)
    }

    /// Whether the stored document is still the version `known`.
    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        let _ = known;
        Err(ProviderError::Unsupported)
    }

    /// Up to `len` bytes from `offset`.
    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        let _ = (offset, len);
        Err(ProviderError::Unsupported)
    }

    /// Bytes added after `from` (the length already read), at most `max`. Empty when nothing new.
    fn read_appended(&self, from: u64, max: usize) -> Result<Appended, ProviderError> {
        let _ = (from, max);
        Err(ProviderError::Unsupported)
    }
}
