// SPDX-License-Identifier: GPL-3.0-only
//! Documents kept in memory, a read-only wrapper, and a stand-in for a remote server used by tests and the
//! demonstration (the real remote providers are built on the transfer engine, outside this crate).

use super::{
    Appended, Capabilities, DocumentProvider, ExternalChange, Loaded, Metadata, ProviderError, SavedCopy,
    Sensitivity, VersionToken,
};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Debug, Default)]
struct Stored {
    bytes: Vec<u8>,
    version: u64,
    deleted: bool,
}

/// A document held in memory, shared between clones: changing it through one clone ("elsewhere") is seen as an
/// external change by the others.
#[derive(Clone, Debug)]
pub struct MemoryProvider {
    name: String,
    stored: Arc<Mutex<Stored>>,
    sensitivity: Sensitivity,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl MemoryProvider {
    pub fn new(name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            stored: Arc::new(Mutex::new(Stored { bytes: bytes.into(), version: 1, deleted: false })),
            sensitivity: Sensitivity::Ordinary,
        }
    }

    pub fn sensitive(mut self) -> Self {
        self.sensitivity = Sensitivity::Sensitive;
        self
    }

    /// What is stored now.
    pub fn bytes(&self) -> Vec<u8> {
        lock(&self.stored).bytes.clone()
    }

    /// Changes the stored bytes as if someone else saved them.
    pub fn replace_externally(&self, bytes: impl Into<Vec<u8>>) {
        let mut s = lock(&self.stored);
        s.bytes = bytes.into();
        s.version += 1;
        s.deleted = false;
    }

    /// Adds bytes at the end, as a growing log does.
    pub fn append_externally(&self, bytes: &[u8]) {
        let mut s = lock(&self.stored);
        s.bytes.extend_from_slice(bytes);
        s.version += 1;
    }

    pub fn delete_externally(&self) {
        let mut s = lock(&self.stored);
        s.deleted = true;
        s.version += 1;
    }

    fn token(v: u64) -> VersionToken {
        VersionToken(format!("v{v}"))
    }
}

impl DocumentProvider for MemoryProvider {
    fn metadata(&self) -> Result<Metadata, ProviderError> {
        let s = lock(&self.stored);
        if s.deleted {
            return Err(ProviderError::NotFound);
        }
        Ok(Metadata {
            name: self.name.clone(),
            location: format!("memory:{}", self.name),
            size: Some(s.bytes.len() as u64),
            modified: None,
            read_only: false,
            sensitivity: self.sensitivity,
        })
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { save: true, save_as: true, detect_changes: true, read_range: true, follow: true }
    }

    fn load(&self) -> Result<Loaded, ProviderError> {
        let s = lock(&self.stored);
        if s.deleted {
            return Err(ProviderError::NotFound);
        }
        Ok(Loaded { bytes: s.bytes.clone(), version: Some(Self::token(s.version)) })
    }

    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError> {
        let mut s = lock(&self.stored);
        let current = Self::token(s.version);
        if expected.is_some_and(|e| *e != current || s.deleted) {
            return Err(ProviderError::Conflict { current: (!s.deleted).then_some(current) });
        }
        s.bytes = bytes.to_vec();
        s.version += 1;
        s.deleted = false;
        Ok(Some(Self::token(s.version)))
    }

    fn save_as(&self, location: &str, bytes: &[u8]) -> Result<SavedCopy, ProviderError> {
        let name = location.strip_prefix("memory:").unwrap_or(location);
        let copy =
            MemoryProvider { sensitivity: self.sensitivity, ..MemoryProvider::new(name, bytes.to_vec()) };
        Ok(SavedCopy { provider: Arc::new(copy), version: Some(Self::token(1)) })
    }

    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        let s = lock(&self.stored);
        if s.deleted {
            return Ok(ExternalChange::Deleted);
        }
        let now = Self::token(s.version);
        Ok(if known == Some(&now) { ExternalChange::Unchanged } else { ExternalChange::Modified(Some(now)) })
    }

    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        let s = lock(&self.stored);
        if s.deleted {
            return Err(ProviderError::NotFound);
        }
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(s.bytes.len());
        let end = start.saturating_add(len).min(s.bytes.len());
        Ok(s.bytes.get(start..end).unwrap_or_default().to_vec())
    }

    fn read_appended(&self, from: u64, max: usize) -> Result<Appended, ProviderError> {
        let s = lock(&self.stored);
        if s.deleted {
            return Err(ProviderError::NotFound);
        }
        let start = usize::try_from(from).unwrap_or(usize::MAX).min(s.bytes.len());
        let end = start.saturating_add(max).min(s.bytes.len());
        Ok(Appended {
            bytes: s.bytes.get(start..end).unwrap_or_default().to_vec(),
            version: (end == s.bytes.len()).then(|| Self::token(s.version)),
        })
    }
}

/// Any provider, made read-only: it can be read, compared and followed, never saved.
pub struct ReadOnlyProvider<P: DocumentProvider>(pub P);

impl<P: DocumentProvider> DocumentProvider for ReadOnlyProvider<P> {
    fn metadata(&self) -> Result<Metadata, ProviderError> {
        self.0.metadata().map(|m| Metadata { read_only: true, ..m })
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { save: false, save_as: false, ..self.0.capabilities() }
    }

    fn load(&self) -> Result<Loaded, ProviderError> {
        self.0.load()
    }

    fn save(&self, _: &[u8], _: Option<&VersionToken>) -> Result<Option<VersionToken>, ProviderError> {
        Err(ProviderError::ReadOnly)
    }

    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        self.0.check_external_changes(known)
    }

    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        self.0.read_range(offset, len)
    }

    fn read_appended(&self, from: u64, max: usize) -> Result<Appended, ProviderError> {
        self.0.read_appended(from, max)
    }
}

/// A failure the mock remote provider is told to give on its next calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteFault {
    /// The connection drops during a save: nothing is written.
    DropOnSave,
    /// The server refuses: permission denied.
    Denied,
    /// Every call fails as if the server cannot be reached.
    Unreachable,
}

/// A stand-in for a file on a remote server: a memory document behind a delay, with failures that can be
/// switched on, and marked sensitive (no recovery copies) as remote documents are by default.
#[derive(Clone)]
pub struct MockRemoteProvider {
    inner: MemoryProvider,
    host: String,
    path: String,
    latency: Duration,
    fault: Arc<Mutex<Option<RemoteFault>>>,
}

impl MockRemoteProvider {
    pub fn new(host: impl Into<String>, path: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        let path = path.into();
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        Self {
            inner: MemoryProvider::new(name, bytes).sensitive(),
            host: host.into(),
            path,
            latency: Duration::ZERO,
            fault: Arc::new(Mutex::new(None)),
        }
    }

    pub fn with_latency(mut self, latency: Duration) -> Self {
        self.latency = latency;
        self
    }

    pub fn set_fault(&self, fault: Option<RemoteFault>) {
        *lock(&self.fault) = fault;
    }

    /// The memory document behind it, to change "on the server".
    pub fn server(&self) -> &MemoryProvider {
        &self.inner
    }

    fn wait(&self) -> Result<(), ProviderError> {
        if !self.latency.is_zero() {
            std::thread::sleep(self.latency);
        }
        match *lock(&self.fault) {
            Some(RemoteFault::Unreachable) => {
                Err(ProviderError::Other("the server cannot be reached".into()))
            }
            Some(RemoteFault::Denied) => Err(ProviderError::PermissionDenied),
            _ => Ok(()),
        }
    }

    fn wait_to_save(&self) -> Result<(), ProviderError> {
        self.wait()?;
        if *lock(&self.fault) == Some(RemoteFault::DropOnSave) {
            return Err(ProviderError::Other("the connection dropped while saving".into()));
        }
        Ok(())
    }
}

impl DocumentProvider for MockRemoteProvider {
    fn metadata(&self) -> Result<Metadata, ProviderError> {
        self.wait()?;
        let m = self.inner.metadata()?;
        Ok(Metadata { location: format!("{}:{}", self.host, self.path), ..m })
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { save: true, save_as: true, detect_changes: true, read_range: true, follow: false }
    }

    fn load(&self) -> Result<Loaded, ProviderError> {
        self.wait()?;
        self.inner.load()
    }

    fn save(
        &self,
        bytes: &[u8],
        expected: Option<&VersionToken>,
    ) -> Result<Option<VersionToken>, ProviderError> {
        self.wait_to_save()?;
        self.inner.save(bytes, expected)
    }

    fn save_as(&self, location: &str, bytes: &[u8]) -> Result<SavedCopy, ProviderError> {
        self.wait_to_save()?;
        let copy =
            MockRemoteProvider::new(self.host.clone(), location, bytes.to_vec()).with_latency(self.latency);
        Ok(SavedCopy { provider: Arc::new(copy), version: Some(MemoryProvider::token(1)) })
    }

    fn check_external_changes(&self, known: Option<&VersionToken>) -> Result<ExternalChange, ProviderError> {
        self.wait()?;
        self.inner.check_external_changes(known)
    }

    fn read_range(&self, offset: u64, len: usize) -> Result<Vec<u8>, ProviderError> {
        self.wait()?;
        self.inner.read_range(offset, len)
    }
}
