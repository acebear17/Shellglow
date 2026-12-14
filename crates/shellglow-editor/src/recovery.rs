// SPDX-License-Identifier: GPL-3.0-only
//! Copies of unsaved work kept on this computer, for an application or system that stops unexpectedly.
//!
//! Only ordinary documents are kept: one marked [`Sensitivity::Sensitive`] (every remote document, unless its
//! provider says otherwise) is refused, since these files are plain text. An application with somewhere
//! protected to keep sensitive documents can use its own store instead of this one.
//!
//! Each copy is one file in the folder the application names, `<hash of the key>.recovery`: a first line of
//! JSON (`{"format":1,"key":…,"name":…,"location":…,"encoding":…,"bom":…,"saved_at":…}`, the time in seconds since
//! 1970-01-01 UTC), then the text in UTF-8. Files are written whole and swapped in, never half-written.
//!
//! The key is one editor's, not the document's: two untitled documents, or one file open twice, each keep a copy
//! of their own ([`new_key`]). Where the document is kept is in its first line.

use crate::document::Snapshot;
use crate::encoding::{Encoding, Format};
use crate::provider::{Sensitivity, atomic_write_private};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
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
    #[serde(default)]
    location: Option<String>,
    encoding: String,
    bom: bool,
    saved_at: u64,
}

/// What a recovery copy is of, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// What it was kept under.
    pub key: String,
    pub name: String,
    /// Where the document is kept; `None` for one never saved.
    pub location: Option<String>,
    pub format: Format,
    pub saved_at: SystemTime,
    path: PathBuf,
}

/// Recovery copies in one folder.
#[derive(Clone, Debug)]
pub struct RecoveryStore {
    dir: PathBuf,
    /// The newest thing asked for under each key, so an older copy that takes longer to write never ends on top.
    newest: Arc<Mutex<HashMap<String, u64>>>,
}

/// The place in line of one copy: taken where it is decided on, used where it is written.
#[derive(Clone, Debug)]
pub struct Ticket {
    key: String,
    number: u64,
}

/// A key no other editor has, in this run of the application or another.
pub fn new_key() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{}-{nanos}-{n}", std::process::id())
}

/// The longest first line read.
const MAX_HEADER: u64 = 64 * 1024;

impl RecoveryStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), newest: Arc::default() }
    }

    fn path_for(&self, key: &str) -> PathBuf {
        // FNV-1a: the same name for the same key in every version of the app.
        let hash = key
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        self.dir.join(format!("{hash:016x}.recovery"))
    }

    fn newest(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        self.newest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place in line for a copy about to be made. Doesn't block.
    pub fn ticket(&self, key: &str) -> Ticket {
        let mut newest = self.newest();
        let number = newest.entry(key.into()).or_insert(0);
        *number += 1;
        Ticket { key: key.into(), number: *number }
    }

    /// Keeps a copy of a document's unsaved text. Does nothing when a newer one was asked for since the ticket
    /// was taken, or the copy was discarded.
    pub fn keep(
        &self,
        ticket: &Ticket,
        location: Option<&str>,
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
            key: ticket.key.clone(),
            name: name.into(),
            location: location.map(str::to_string),
            encoding: snapshot.format.encoding.id().into(),
            bom: snapshot.format.bom,
            saved_at,
        };
        let mut out = serde_json::to_vec(&header).map_err(|e| RecoveryError::Io(io::Error::other(e)))?;
        out.push(b'\n');
        for chunk in snapshot.text.rope().chunks() {
            out.extend_from_slice(chunk.as_bytes());
        }
        let path = self.path_for(&ticket.key);
        let mut late = false;
        // What it holds lasts until the copy is in its place, so no newer one is asked for in between.
        let written = atomic_write_private(&path, &out, || {
            let newest = self.newest();
            late = newest.get(&ticket.key) != Some(&ticket.number);
            if late { Err(io::Error::other("a newer copy was asked for")) } else { Ok(newest) }
        });
        if late { Ok(()) } else { Ok(written?) }
    }

    /// The first line, and the file where the text starts.
    fn read_header(path: &Path) -> Result<(Header, BufReader<std::fs::File>), RecoveryError> {
        let mut file = BufReader::new(std::fs::File::open(path)?);
        let mut line = Vec::new();
        file.by_ref().take(MAX_HEADER).read_until(b'\n', &mut line)?;
        if line.last() != Some(&b'\n') {
            return Err(RecoveryError::Damaged);
        }
        let header: Header = serde_json::from_slice(&line).map_err(|_| RecoveryError::Damaged)?;
        if header.format != 1 {
            return Err(RecoveryError::Damaged);
        }
        Ok((header, file))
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
                    location: h.location,
                    format: Format { encoding: Encoding::from_id(&h.encoding)?, bom: h.bom },
                    // A damaged time says nothing about the text.
                    saved_at: UNIX_EPOCH
                        .checked_add(std::time::Duration::from_secs(h.saved_at))
                        .unwrap_or(UNIX_EPOCH),
                    path,
                })
            })
            .collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.saved_at));
        out
    }

    /// The text of a copy.
    pub fn read(&self, entry: &RecoveryEntry) -> Result<String, RecoveryError> {
        let (_, mut file) = Self::read_header(&entry.path)?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        String::from_utf8(text).map_err(|_| RecoveryError::Damaged)
    }

    /// Forgets a document's copy (after it is saved, or the person said no), and any still being written.
    pub fn discard(&self, key: &str) -> io::Result<()> {
        let mut newest = self.newest();
        *newest.entry(key.into()).or_insert(0) += 1;
        match std::fs::remove_file(self.path_for(key)) {
            // Without its folder there is no copy either.
            Err(e) if !matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Err(e),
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
            store.keep(
                &store.ticket("k"),
                Some("/n/notes.txt"),
                "notes.txt",
                &d.snapshot(),
                Sensitivity::Sensitive
            ),
            Err(RecoveryError::Sensitive)
        ));
        assert!(store.list().is_empty());
        store
            .keep(&store.ticket("k"), Some("/n/notes.txt"), "notes.txt", &d.snapshot(), Sensitivity::Ordinary)
            .expect("kept");
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "k");
        assert_eq!(list[0].location.as_deref(), Some("/n/notes.txt"));
        assert_eq!(store.read(&list[0]).expect("read"), "line one\nsecond ✓");
        store.discard("k").expect("discard");
        store.discard("k").expect("twice is fine");
        assert!(store.list().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Keeping a copy waits for a program that holds the last one, and never holds up who asks for a newer one.
    #[cfg(windows)]
    #[test]
    fn a_copy_held_for_a_moment_is_replaced_all_the_same() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("sg-recovery-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = RecoveryStore::new(&dir);
        let keep = |text: &str| {
            let d = Document::from_text("n", text);
            store.keep(&store.ticket("k"), None, "n", &d.snapshot(), Sensitivity::Ordinary)
        };
        keep("first").expect("kept");
        let held =
            std::fs::OpenOptions::new().read(true).share_mode(3).open(store.path_for("k")).expect("held");
        let let_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(held);
        });
        keep("second").expect("kept");
        let_go.join().expect("let go");
        assert_eq!(store.read(&store.list()[0]).expect("read"), "second");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_newest_wins_whichever_is_written_last() {
        let dir = std::env::temp_dir().join(format!("sg-recovery-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = RecoveryStore::new(&dir);
        let keep = |t: &Ticket, text: &str| {
            let d = Document::from_text("n", text);
            store.keep(t, None, "n", &d.snapshot(), Sensitivity::Ordinary).expect("no failure");
        };
        let (old, new) = (store.ticket("k"), store.ticket("k"));
        keep(&new, "new");
        keep(&old, "old");
        assert_eq!(store.read(&store.list()[0]).expect("read"), "new");
        let late = store.ticket("k");
        store.discard("k").expect("discard");
        keep(&late, "late");
        assert!(store.list().is_empty(), "discarded while it was being written");
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0);
        assert_ne!(new_key(), new_key());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_time_is_no_crash() {
        let dir = std::env::temp_dir().join(format!("sg-recovery-time-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let first = format!(
            r#"{{"format":1,"key":"k","name":"n","encoding":"utf-8","bom":false,"saved_at":{}}}"#,
            u64::MAX
        );
        std::fs::write(dir.join("0.recovery"), format!("{first}\ntext")).expect("write");
        std::fs::write(dir.join("1.recovery"), "not one").expect("write");
        let store = RecoveryStore::new(&dir);
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.read(&store.list()[0]).expect("read"), "text");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
