// SPDX-License-Identifier: GPL-3.0-only
//! Destinations held against other Shellglow processes of this account: an OS lock on an empty file for each,
//! in one folder. The system lets a lock go when its process ends, however it ends. Nothing here waits, and
//! where files can't be made or locked the claim is left to this process alone.

use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// How often a lock file removed by its last holder, as it was opened, is opened again.
const TRIES: u32 = 16;

/// A destination held. Let go, and its file removed, when dropped.
pub(super) struct Held {
    file: Option<File>,
    path: PathBuf,
}

/// Another process is writing there.
pub(super) struct Elsewhere;

/// Holds `path` of the place `identity`; `None` when that can't be done here.
pub(super) fn hold(folder: &Path, identity: &str, path: &str) -> Result<Option<Held>, Elsewhere> {
    // A zero byte is in neither part, so no two pairs give one name.
    let hash = Sha256::new().chain_update(identity).chain_update([0]).chain_update(path).finalize();
    let name: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let at = folder.join(name);
    if std::fs::create_dir_all(folder).is_err() {
        return Ok(None);
    }
    for _ in 0..TRIES {
        let Ok(file) = open(&at) else { continue };
        match file.try_lock() {
            Ok(()) if still_named(&file, &at) => return Ok(Some(Held { file: Some(file), path: at })),
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Elsewhere),
            Err(TryLockError::Error(_)) => {
                drop(Held { file: Some(file), path: at });
                return Ok(None);
            }
        }
    }
    Ok(None)
}

fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    // Not shared for deleting, so the file can't be removed while anyone has it open.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0x1 | 0x2);
    options.open(path)
}

/// Whether the locked file is still the one under the name: its last holder may have removed it.
#[cfg(unix)]
fn still_named(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(open), Ok(named)) = (file.metadata(), std::fs::symlink_metadata(path)) else { return false };
    (open.dev(), open.ino()) == (named.dev(), named.ino())
}
#[cfg(not(unix))]
fn still_named(_: &File, _: &Path) -> bool {
    true
}

impl Drop for Held {
    fn drop(&mut self) {
        // Unix: removed while still locked, so whoever opened it meanwhile sees the name is gone. Windows:
        // removed once closed, which fails while anyone else has it open.
        if cfg!(unix) {
            let _ = std::fs::remove_file(&self.path);
        }
        drop(self.file.take());
        if cfg!(not(unix)) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
