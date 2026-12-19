// SPDX-License-Identifier: GPL-3.0-only
//! The vault's place and its files' owner and access (ADR 0020 D1, D5), and the best binding this computer has.

use crate::binding::{BindingError, BindingKind, BindingSource, UserBinding};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Who may open a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// This account's, and no one else may open it but the system and administrators.
    Private,
    /// This account's, but others may open it too: it can be put right.
    Wider,
    /// Another account's.
    NotMine,
}

/// Whether `path` is this account's, and who else may open it.
///
/// # Errors
/// When the system can't say.
pub fn access(path: &Path) -> io::Result<Access> {
    #[cfg(windows)]
    return crate::windows::files::access(path);
    #[cfg(not(windows))]
    return crate::linux::access(path);
}

/// Makes `path` this account's alone (the system and administrators aside): on Linux mode 0600, or 0700 for a
/// folder; on Windows an access list of this account, the system and administrators, inheriting nothing.
///
/// # Errors
/// When the system refuses.
pub fn make_private(path: &Path, folder: bool) -> io::Result<()> {
    #[cfg(windows)]
    return crate::windows::files::make_private(path, folder);
    #[cfg(not(windows))]
    return crate::linux::make_private(path, folder);
}

/// Gives the file `to` the access list of the file `from`, so a file that takes another's place lets in the same
/// people.
///
/// # Errors
/// When the system refuses.
#[cfg(windows)]
pub fn copy_access(from: &Path, to: &Path) -> io::Result<()> {
    crate::windows::files::copy_access(from, to)
}

/// Renames the file `from` over the file `to`, which is whole all along: the old one until the new one has its name.
///
/// On Windows a virus scanner, the search indexer or a backup tool may hold either file open for a moment, which
/// Windows calls a sharing violation or access denied. That is tried again for about 250 ms, on the calling thread;
/// any other error is given at once. Elsewhere this is a plain rename (ADR 0060).
///
/// # Errors
/// When the system refuses. Both files are as they were then, and `from` is the caller's to remove.
pub fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    rename_over_while(from, to, || Ok(()))
}

/// [`rename_over`] that asks `still` right before every try, for a file that others write too: whoever held it may
/// have changed it, and that must not be replaced unseen. What `still` gives (a lock, say) is kept for that try
/// only, not while waiting for the next.
///
/// # Errors
/// What `still` says, or when the system refuses. Both files are as they were then.
pub fn rename_over_while<T, E: From<io::Error>>(
    from: &Path,
    to: &Path,
    mut still: impl FnMut() -> Result<T, E>,
) -> Result<(), E> {
    let mut once = || -> Result<io::Result<()>, E> {
        let _held = still()?;
        Ok(std::fs::rename(from, to))
    };
    #[cfg(windows)]
    for _ in 0..5 {
        const ACCESS_DENIED: i32 = 5;
        const SHARING_VIOLATION: i32 = 32;
        match once()? {
            Err(e) if matches!(e.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION)) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            done => return Ok(done?),
        }
    }
    Ok(once()??)
}

/// The folder of this account's vault (ADR 0020 D1): `%APPDATA%\Shellglow` on Windows;
/// `~/Library/Application Support/Shellglow` on macOS (ADR 0067); on Linux `$XDG_DATA_HOME/shellglow` inside the
/// home folder of the effective user, else `~/.local/share/shellglow`. The home folder comes from the user
/// database, never from `$HOME`.
///
/// # Errors
/// When the system can't say where that is.
pub fn vault_folder() -> io::Result<PathBuf> {
    #[cfg(windows)]
    return dirs::config_dir()
        .map(|d| d.join("Shellglow"))
        .ok_or_else(|| io::Error::other("Windows didn't say where application data goes"));
    #[cfg(target_os = "macos")]
    return crate::macos::vault_folder();
    #[cfg(not(any(windows, target_os = "macos")))]
    return crate::linux::vault_folder();
}

/// Where this account's Shellglow processes hold the destinations they write to against each other. The same for
/// every process of the account whatever its environment says, or two of them would not see each other:
/// `~/.cache/shellglow/claims` on Linux and `~/Library/Caches/Shellglow/claims` on macOS, the home folder being
/// the user database's; the local application data folder on Windows.
///
/// # Errors
/// When the system can't say where that is.
pub fn claims_folder() -> io::Result<PathBuf> {
    #[cfg(windows)]
    return dirs::cache_dir()
        .map(|d| d.join("shellglow").join("claims"))
        .ok_or_else(|| io::Error::other("Windows didn't say where local application data goes"));
    #[cfg(target_os = "macos")]
    return crate::macos::claims_folder();
    #[cfg(not(any(windows, target_os = "macos")))]
    return crate::linux::claims_folder();
}

/// How much memory this computer has, in bytes, when the system says.
#[must_use]
pub fn memory_bytes() -> Option<u64> {
    #[cfg(windows)]
    return crate::windows::memory();
    #[cfg(target_os = "macos")]
    return crate::macos::memory();
    #[cfg(not(any(windows, target_os = "macos")))]
    return crate::linux::memory();
}

/// The bindings this computer really has: DPAPI on Windows; the login keychain on macOS; `systemd-creds --user`,
/// then the Secret Service, on Linux.
pub struct SystemBindings;

impl BindingSource for SystemBindings {
    fn account(&self) -> Result<String, BindingError> {
        #[cfg(windows)]
        return crate::windows::pipe_acl::account().map_err(|e| BindingError::System(e.to_string()));
        #[cfg(not(windows))]
        return crate::linux::account().map_err(|e| BindingError::System(e.to_string()));
    }

    fn machine(&self) -> Result<String, BindingError> {
        #[cfg(windows)]
        return crate::windows::machine();
        #[cfg(not(windows))]
        return crate::linux::machine();
    }

    fn best(&self) -> Result<Arc<dyn UserBinding>, BindingError> {
        #[cfg(windows)]
        return Ok(Arc::new(crate::windows::dpapi::Dpapi));
        #[cfg(target_os = "macos")]
        return Ok(Arc::new(crate::macos::Keychain));
        #[cfg(not(any(windows, target_os = "macos")))]
        return Ok(if crate::linux::SystemdCreds::works() {
            Arc::new(crate::linux::SystemdCreds)
        } else {
            Arc::new(crate::linux::SecretService)
        });
    }

    fn of(&self, kind: BindingKind) -> Result<Arc<dyn UserBinding>, BindingError> {
        match kind {
            #[cfg(windows)]
            BindingKind::Dpapi => Ok(Arc::new(crate::windows::dpapi::Dpapi)),
            #[cfg(target_os = "macos")]
            BindingKind::Keychain => Ok(Arc::new(crate::macos::Keychain)),
            #[cfg(not(any(windows, target_os = "macos")))]
            BindingKind::SystemdCreds => Ok(Arc::new(crate::linux::SystemdCreds)),
            #[cfg(not(any(windows, target_os = "macos")))]
            BindingKind::SecretService => Ok(Arc::new(crate::linux::SecretService)),
            _ => Err(BindingError::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shellglow-rename-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_takes_another_s_place_or_a_free_name() {
        let dir = folder("plain");
        let (new, old) = (dir.join("new"), dir.join("old"));
        for text in ["first", "second"] {
            fs::write(&new, text).unwrap();
            rename_over(&new, &old).unwrap();
            assert_eq!(fs::read_to_string(&old).unwrap(), text);
            assert!(!new.exists());
        }
        assert_eq!(rename_over(&new, &old).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(fs::read_to_string(&old).unwrap(), "second");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_waited_for_and_one_held_on_to_is_left_whole() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held");
        let (new, old) = (dir.join("new"), dir.join("old"));
        fs::write(&new, "new").unwrap();
        fs::write(&old, "old").unwrap();
        // Others may read and write it, as a scanner lets them, but not take its name away.
        let hold = || fs::OpenOptions::new().read(true).share_mode(3).open(&old).unwrap();
        let held = hold();
        assert!(rename_over(&new, &old).is_err());
        assert_eq!(fs::read_to_string(&old).unwrap(), "old");
        assert_eq!(fs::read_to_string(&new).unwrap(), "new");
        drop(held);
        let held = hold();
        let let_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(held);
        });
        rename_over(&new, &old).unwrap();
        let_go.join().unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), "new");
        // Whoever held it has written to it: seen before the next try, and kept.
        fs::write(&new, "mine").unwrap();
        let mut held = Some(hold());
        let mut asked = 0;
        let kept = rename_over_while(&new, &old, || {
            asked += 1;
            if asked == 2 {
                drop(held.take());
                fs::write(&old, "theirs")?;
            }
            if fs::read_to_string(&old)? == "new" { Ok(()) } else { Err(io::Error::other("changed")) }
        });
        assert_eq!((kept.unwrap_err().to_string().as_str(), asked), ("changed", 2));
        assert_eq!(fs::read_to_string(&old).unwrap(), "theirs");
        let _ = fs::remove_dir_all(&dir);
    }
}
