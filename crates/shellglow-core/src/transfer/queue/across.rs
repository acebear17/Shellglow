// SPDX-License-Identifier: GPL-3.0-only
//! Destinations held against other Shellglow processes of this account: an OS lock on an empty file for each,
//! in one folder. The system lets a lock go when its process ends, however it ends. Nothing here waits, and
//! where files can't be made or locked the claim is left to this process alone. A lock file that is replaced
//! as it is taken is another process at work there, so the destination counts as held by it.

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
    hold_with(folder, identity, path, File::try_lock)
}

fn hold_with(
    folder: &Path,
    identity: &str,
    path: &str,
    lock: impl Fn(&File) -> Result<(), TryLockError>,
) -> Result<Option<Held>, Elsewhere> {
    // A zero byte is in neither part, so no two pairs give one name.
    let hash = Sha256::new().chain_update(identity).chain_update([0]).chain_update(path).finalize();
    let name: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let at = folder.join(name);
    if !prepared(folder) {
        return Ok(None);
    }
    // Whether another process was seen at this very name: it holds the lock, or a lock was taken here on a file
    // that no longer had the name, because someone let go of it or put another in its place in that moment.
    let mut elsewhere = false;
    for _ in 0..TRIES {
        // A file that can't be opened says nothing of anyone else.
        let Ok(file) = open(&at) else { continue };
        match lock(&file) {
            Ok(()) if still_named(&file, &at) => return Ok(Some(Held { file: Some(file), path: at })),
            Ok(()) => elsewhere = true,
            Err(TryLockError::WouldBlock) => {
                elsewhere = true;
                break;
            }
            // Not held, so nothing of whoever holds the name is removed, and trying again would say no more.
            Err(TryLockError::Error(_)) => break,
        }
    }
    // The one place that says how it went without the lock. Another process seen even once is busy with this
    // name, and going on alone here could have both write the file: refused, whatever the other tries came to,
    // a lock that then failed for another reason among them. Only with no sign of anyone else is the
    // destination left to this process alone.
    if elsewhere { Err(Elsewhere) } else { Ok(None) }
}

/// The folder exists and is this account's alone, so no other account can hold a lock there. One that is not,
/// or is a link, is not used.
pub(crate) fn prepared(folder: &Path) -> bool {
    use shellglow_osbind::Access;
    if std::fs::create_dir_all(folder).is_err() {
        return false;
    }
    match shellglow_osbind::access(folder) {
        Ok(Access::Private) => true,
        Ok(Access::Wider) => shellglow_osbind::make_private(folder, true).is_ok(),
        Ok(Access::NotMine) | Err(_) => false,
    }
}

pub(crate) fn open(path: &Path) -> io::Result<File> {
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
        // Unix: removed while still locked, so whoever opened it meanwhile sees the name is gone, and only
        // while the name is still this file's. Windows: removed once closed, which fails while anyone else has
        // it open.
        if cfg!(unix) && self.file.as_ref().is_some_and(|f| still_named(f, &self.path)) {
            let _ = std::fs::remove_file(&self.path);
        }
        drop(self.file.take());
        if cfg!(not(unix)) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_folder_of_claims_is_made_private_or_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::transfer::testing::TempDir::new();
        let folder = PathBuf::from(dir.path()).join("claims");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let held = hold(&folder, "place", "/f").ok().flatten();
        assert!(held.is_some());
        assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        // A link in its place is not followed to somewhere else's folder.
        let other = PathBuf::from(dir.path()).join("other");
        std::fs::create_dir(&other).unwrap();
        let link = PathBuf::from(dir.path()).join("link");
        std::os::unix::fs::symlink(&other, &link).unwrap();
        assert!(matches!(hold(&link, "place", "/f"), Ok(None)));
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
    }

    #[test]
    fn a_lock_that_fails_for_another_reason_leaves_what_another_process_holds() {
        let dir = crate::transfer::testing::TempDir::new();
        let folder = PathBuf::from(dir.path());
        let held = hold(&folder, "place", "/f").ok().flatten().unwrap();
        let broken = |_: &File| Err(TryLockError::Error(io::Error::other("no locks here")));
        // Not held by this one, so nothing of it is removed, and it goes on in this process alone.
        assert!(matches!(hold_with(&folder, "place", "/f", broken), Ok(None)));
        assert!(still_named(held.file.as_ref().unwrap(), &held.path) && held.path.exists());
        // And another that does lock finds it taken.
        assert!(hold(&folder, "place", "/f").is_err());
        drop(held);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    }

    /// Where the lock file of the destination these tests hold is, with nothing there.
    #[cfg(unix)]
    fn lock_file(folder: &Path) -> PathBuf {
        let held = hold(folder, "place", "/f").ok().flatten().unwrap();
        held.path.clone()
    }

    #[cfg(unix)]
    #[test]
    fn a_lock_file_replaced_at_every_try_is_another_process_at_work() {
        let dir = crate::transfer::testing::TempDir::new();
        let folder = PathBuf::from(dir.path());
        let at = lock_file(&folder);
        let tries = std::cell::Cell::new(0);
        // Each time the lock is taken, another file has the name already.
        let churn = |file: &File| {
            tries.set(tries.get() + 1);
            file.try_lock()?;
            std::fs::remove_file(&at).unwrap();
            File::create(&at).unwrap();
            Ok(())
        };
        assert!(matches!(hold_with(&folder, "place", "/f", churn), Err(Elsewhere)));
        assert_eq!(tries.get(), TRIES);
    }

    #[cfg(unix)]
    #[test]
    fn one_replaced_lock_file_among_tries_that_could_not_open_is_still_another_process() {
        let dir = crate::transfer::testing::TempDir::new();
        let folder = PathBuf::from(dir.path());
        let at = lock_file(&folder);
        let tries = std::cell::Cell::new(0);
        // Replaced once, by what can't be opened as a file: every later try fails to open.
        let once = |file: &File| {
            tries.set(tries.get() + 1);
            file.try_lock()?;
            std::fs::remove_file(&at).unwrap();
            std::fs::create_dir(&at).unwrap();
            Ok(())
        };
        assert!(matches!(hold_with(&folder, "place", "/f", once), Err(Elsewhere)));
        assert_eq!(tries.get(), 1);
        // Never opened at all, nothing says anyone else is there: this process goes on alone.
        let never = |_: &File| unreachable!("nothing could be opened");
        assert!(matches!(hold_with(&folder, "place", "/f", never), Ok(None)));
    }

    #[cfg(unix)]
    #[test]
    fn a_lock_that_fails_after_the_lock_file_was_seen_replaced_is_still_another_process() {
        let dir = crate::transfer::testing::TempDir::new();
        let folder = PathBuf::from(dir.path());
        let at = lock_file(&folder);
        let tries = std::cell::Cell::new(0);
        // Replaced as the lock is first taken; the next try can't lock at all, for a reason of its own.
        let then_broken = |file: &File| {
            tries.set(tries.get() + 1);
            if tries.get() > 1 {
                return Err(TryLockError::Error(io::Error::other("no locks here")));
            }
            file.try_lock()?;
            std::fs::remove_file(&at).unwrap();
            File::create(&at).unwrap();
            Ok(())
        };
        // Going on alone would have both write: the other process was seen, so the destination is refused.
        assert!(matches!(hold_with(&folder, "place", "/f", then_broken), Err(Elsewhere)));
        assert_eq!(tries.get(), 2);
    }
}
