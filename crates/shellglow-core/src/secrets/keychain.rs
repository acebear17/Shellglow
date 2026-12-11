// SPDX-License-Identifier: GPL-3.0-only
//! The operating system's own store for secrets, injected so tests never touch the real one.

use crate::secret::Secret;
use crate::{Error, Result};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use zeroize::Zeroize;

/// `Error::Unsupported` means the system has no keychain at all (no Secret Service on Linux), as opposed
/// to one that is there and failed or said no.
pub trait Keychain: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Secret>>;
    fn set(&self, name: &str, value: &Secret) -> Result<()>;
    /// Removing what isn't there is fine.
    fn delete(&self, name: &str) -> Result<()>;
    /// Set (`Some`) and remove (`None`) several at once. A store that writes them together keeps all of them
    /// or none; this one sets them in turn.
    fn change_all(&self, changes: &[(&str, Option<&Secret>)]) -> Result<()> {
        for (name, value) in changes {
            match value {
                Some(v) => self.set(name, v)?,
                None => self.delete(name)?,
            }
        }
        Ok(())
    }
    /// The most bytes one entry can hold.
    fn max_len(&self) -> usize {
        usize::MAX
    }
}

/// Windows Credential Manager, or the Secret Service on Linux.
pub struct OsKeychain {
    service: String,
    /// Where entries were kept under an earlier name, to be moved over when first asked for.
    old: Option<String>,
}

impl OsKeychain {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into(), old: None }
    }
    /// Move entries kept under an earlier name over to this one, each the first time it is read.
    #[must_use]
    pub fn carrying_over(mut self, old: impl Into<String>) -> Self {
        self.old = Some(old.into());
        self
    }
    fn read(entry: &keyring::Entry) -> Result<Option<Secret>> {
        match entry.get_secret() {
            Ok(bytes) => String::from_utf8(bytes).map(|s| Some(Secret::new(s))).map_err(|e| {
                e.into_bytes().zeroize();
                Error::Store("the stored secret is not text".into())
            }),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(said(&e)),
        }
    }
    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, name).map_err(|e| said(&e))
    }
}

/// Never the store's own words, which may quote the value.
fn said(e: &keyring::Error) -> Error {
    // Linux without a Secret Service: no D-Bus session, or nothing answering for the keychain on it.
    if cfg!(not(windows))
        && let keyring::Error::PlatformFailure(inner) = e
        && no_service(&inner.to_string())
    {
        return Error::Unsupported("this system has no keychain service".into());
    }
    if let keyring::Error::NoStorageAccess(_) = e {
        let said = "the system keychain is locked or not available";
        return Error::Vault(crate::error::VaultError::KeyringLocked(said.into()));
    }
    let text = match e {
        keyring::Error::TooLong(..) => "the secret is too long for the system keychain",
        keyring::Error::BadEncoding(_) => "the stored secret is not text",
        keyring::Error::Ambiguous(_) => "the system keychain has two entries with the same name",
        _ => "the system keychain didn't answer as expected",
    };
    Error::Store(text.into())
}

/// Whether what the Secret Service library said means there is no keychain service at all: no D-Bus
/// session (`Unavailable`), or no program owning the keychain's name on it. Only these words are looked at,
/// and they are never repeated.
fn no_service(said: &str) -> bool {
    ["no secret service provider", "ServiceUnknown", "NameHasNoOwner"].iter().any(|w| said.contains(w))
}

impl Keychain for OsKeychain {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        if let Some(found) = Self::read(&self.entry(name)?)? {
            return Ok(Some(found));
        }
        let Some(old) = &self.old else { return Ok(None) };
        let old = keyring::Entry::new(old, name).map_err(|e| said(&e))?;
        let Some(found) = Self::read(&old)? else { return Ok(None) };
        // Moved: written under the new name first, then taken away from the old one.
        self.set(name, &found)?;
        // Best effort, and nowhere to log it (Shellglow logs nothing): the value is safe under its new name, and
        // failing the read over a copy left under the old one would only hide a value that is there.
        let _ = old.delete_credential();
        Ok(Some(found))
    }
    fn set(&self, name: &str, value: &Secret) -> Result<()> {
        self.entry(name)?.set_secret(value.expose().as_bytes()).map_err(|e| said(&e))
    }
    fn delete(&self, name: &str) -> Result<()> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(said(&e)),
        }
    }
    fn max_len(&self) -> usize {
        // Windows allows 2560 bytes.
        2400
    }
}

/// A keychain in wiped memory, for tests and for systems without one.
#[derive(Default)]
pub struct MemoryKeychain {
    entries: Mutex<BTreeMap<String, Secret>>,
    max: Option<usize>,
}

impl MemoryKeychain {
    pub fn new() -> Self {
        Self::default()
    }
    /// Refuse longer entries, as a real one would.
    pub fn with_limit(max: usize) -> Self {
        Self { max: Some(max), ..Self::default() }
    }
    pub fn names(&self) -> Vec<String> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).keys().cloned().collect()
    }
}

impl Keychain for MemoryKeychain {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        Ok(self.entries.lock().unwrap_or_else(PoisonError::into_inner).get(name).cloned())
    }
    fn set(&self, name: &str, value: &Secret) -> Result<()> {
        if value.expose().len() > self.max_len() {
            return Err(Error::Store("the secret is too long for the system keychain".into()));
        }
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).insert(name.into(), value.clone());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).remove(name);
        Ok(())
    }
    fn max_len(&self) -> usize {
        self.max.unwrap_or(usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(text: &str) -> keyring::Error {
        keyring::Error::PlatformFailure(Box::new(std::io::Error::other(text.to_string())))
    }

    #[test]
    fn no_keychain_service_is_told_apart_from_one_that_failed() {
        for text in [
            "no secret service provider or dbus session found",
            "org.freedesktop.DBus.Error.ServiceUnknown: The name org.freedesktop.secrets was not provided",
        ] {
            let e = said(&failure(text));
            if cfg!(windows) {
                assert!(matches!(e, Error::Store(_)), "{e}");
            } else {
                assert!(matches!(e, Error::Unsupported(_)), "{e}");
            }
            assert!(!e.to_string().contains("dbus"), "{e}");
        }
        assert!(matches!(said(&failure("zbus error: timed out")), Error::Store(_)));
        let locked = keyring::Error::NoStorageAccess(Box::new(std::io::Error::other("locked")));
        assert!(matches!(said(&locked), Error::Vault(crate::error::VaultError::KeyringLocked(_))));
    }
}
