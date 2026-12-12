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

/// The folder of this account's vault (ADR 0020 D1): `%APPDATA%\Shellglow` on Windows; on Linux
/// `$XDG_DATA_HOME/shellglow` inside the home folder of the effective user, else `~/.local/share/shellglow`.
/// The home folder comes from the user database, never from `$HOME`.
///
/// # Errors
/// When the system can't say where that is.
pub fn vault_folder() -> io::Result<PathBuf> {
    #[cfg(windows)]
    return dirs::config_dir()
        .map(|d| d.join("Shellglow"))
        .ok_or_else(|| io::Error::other("Windows didn't say where application data goes"));
    #[cfg(not(windows))]
    return crate::linux::vault_folder();
}

/// Where this account's Shellglow processes hold the destinations they write to against each other. The same for
/// every process of the account whatever its environment says, or two of them would not see each other:
/// `~/.cache/shellglow/claims` on Linux, the home folder being the user database's; the local application data
/// folder on Windows.
///
/// # Errors
/// When the system can't say where that is.
pub fn claims_folder() -> io::Result<PathBuf> {
    #[cfg(windows)]
    return dirs::cache_dir()
        .map(|d| d.join("shellglow").join("claims"))
        .ok_or_else(|| io::Error::other("Windows didn't say where local application data goes"));
    #[cfg(not(windows))]
    return crate::linux::claims_folder();
}

/// How much memory this computer has, in bytes, when the system says.
#[must_use]
pub fn memory_bytes() -> Option<u64> {
    #[cfg(windows)]
    return crate::windows::memory();
    #[cfg(not(windows))]
    return crate::linux::memory();
}

/// The bindings this computer really has: DPAPI on Windows; `systemd-creds --user`, then the Secret Service, on
/// Linux.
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
        #[cfg(not(windows))]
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
            #[cfg(not(windows))]
            BindingKind::SystemdCreds => Ok(Arc::new(crate::linux::SystemdCreds)),
            #[cfg(not(windows))]
            BindingKind::SecretService => Ok(Arc::new(crate::linux::SecretService)),
            _ => Err(BindingError::Unavailable),
        }
    }
}
