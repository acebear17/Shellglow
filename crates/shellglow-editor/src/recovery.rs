// SPDX-License-Identifier: GPL-3.0-only
//! Copies of unsaved work kept on this computer, for an application or system that stops unexpectedly.
//!
//! Only ordinary documents are kept: one marked [`Sensitivity::Sensitive`] (every remote document, unless its
//! provider says otherwise) is refused, since these files are plain text. An application with somewhere
//! protected to keep sensitive documents can use its own store instead of this one.
//!
//! Each copy is one file in the folder the application names, `<hash of the key>.recovery`: a first line of
//! JSON (`{"format":1,"key":…,"name":…,"encoding":…,"bom":…,"saved_at":…}`, the time in seconds since
//! 1970-01-01 UTC), then the text in UTF-8. Files are written whole and swapped in, never half-written.

use crate::document::Snapshot;
use crate::encoding::{Encoding, Format};
use crate::provider::{Sensitivity, atomic_write};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    #[error("sensitive documents are not kept for recovery")]
    Sensitive,
    #[error("the recovery copy is damaged")]
    Damaged,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Header {
    format: u32,
    key: String,
    name: String,
    encoding: String,
    bom: bool,
    saved_at: u64,
}

/// What a recovery copy is of, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// The document's key (its location, or an id the application gives an untitled document).
    pub key: String,
    pub name: String,
    pub format: Format,
    pub saved_at: SystemTime,
    path: PathBuf,
}

/// Recovery copies in one folder.
#[derive(Clone, Debug)]
pub struct RecoveryStore {
    dir: PathBuf,
}

impl RecoveryStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path_for(&self, key: &str) -> PathBuf {
        // FNV-1a: the same name for the same key in every version of the app.
        let hash = key
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        self.dir.join(format!("{hash:016x}.recovery"))
    }

    /// Keeps a copy of a document's unsaved text.
    pub fn keep(
        &self,
        key: &str,
        name: &str,
        snapshot: &Snapshot,
        sensitivity: Sensitivity,
    ) -> Result<(), RecoveryError> {
        if sensitivity == Sensitivity::Sensitive {
            return Err(RecoveryError::Sensitive);
        }
        std::fs::create_dir_all(&self.dir)?;
        let saved_at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let header = Header {
            format: 1,
            key: key.into(),
            name: name.into(),
            encoding: snapshot.format.encoding.id().into(),
            bom: snapshot.format.bom,
            saved_at,
        };
        let mut out = serde_json::to_vec(&header).map_err(|e| RecoveryError::Io(io::Error::other(e)))?;
        out.push(b'\n');
        for chunk in snapshot.text.rope().chunks() {
            out.extend_from_slice(chunk.as_bytes());
        }
        let path = self.path_for(key);
        #[cfg(unix)]
        let existed = path.exists();
        atomic_write(&path, &out, || Ok(()))?;
        #[cfg(unix)]
        if !existed {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn read_header(path: &Path) -> Result<(Header, Vec<u8>), RecoveryError> {
        let bytes = std::fs::read(path)?;
        let end = bytes.iter().position(|&b| b == b'\n').ok_or(RecoveryError::Damaged)?;
        let header: Header = serde_json::from_slice(bytes.get(..end).unwrap_or_default())
            .map_err(|_| RecoveryError::Damaged)?;
        if header.format != 1 {
            return Err(RecoveryError::Damaged);
        }
        Ok((header, bytes.get(end + 1..).unwrap_or_default().to_vec()))
    }

    /// Every copy, newest first. Damaged files are skipped.
    pub fn list(&self) -> Vec<RecoveryEntry> {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<RecoveryEntry> = dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "recovery"))
            .filter_map(|path| {
                let (h, _) = Self::read_header(&path).ok()?;
                Some(RecoveryEntry {
                    key: h.key,
                    name: h.name,
                    format: Format { encoding: Encoding::from_id(&h.encoding)?, bom: h.bom },
                    saved_at: UNIX_EPOCH + std::time::Duration::from_secs(h.saved_at),
                    path,
                })
            })
            .collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.saved_at));
        out
    }

    /// The text of a copy.
    pub fn read(&self, entry: &RecoveryEntry) -> Result<String, RecoveryError> {
        let (_, text) = Self::read_header(&entry.path)?;
        String::from_utf8(text).map_err(|_| RecoveryError::Damaged)
    }

    /// Forgets a document's copy (after it is saved, or the person said no).
    pub fn discard(&self, key: &str) -> io::Result<()> {
        match std::fs::remove_file(self.path_for(key)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    #[test]
    fn keeps_ordinary_documents_and_refuses_sensitive_ones() {
        let dir = std::env::temp_dir().join(format!("sg-recovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = RecoveryStore::new(&dir);
        let d = Document::from_text("notes.txt", "line one\nsecond ✓");
        assert!(matches!(
            store.keep("k", "notes.txt", &d.snapshot(), Sensitivity::Sensitive),
            Err(RecoveryError::Sensitive)
        ));
        assert!(store.list().is_empty());
        store.keep("k", "notes.txt", &d.snapshot(), Sensitivity::Ordinary).expect("kept");
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "k");
        assert_eq!(store.read(&list[0]).expect("read"), "line one\nsecond ✓");
        store.discard("k").expect("discard");
        store.discard("k").expect("twice is fine");
        assert!(store.list().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
