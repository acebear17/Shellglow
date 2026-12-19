// SPDX-License-Identifier: GPL-3.0-only
//! Binding a small secret to the signed-in account (ADR 0020 D4).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

/// Which kind of protection a binding uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    /// Windows DPAPI, user scope.
    Dpapi,
    /// `systemd-creds --user` (systemd 256 or later).
    SystemdCreds,
    /// An item in the user's login keyring (Secret Service).
    SecretService,
    /// An item in the user's login keychain on macOS (ADR 0067).
    Keychain,
    /// Memory only, for tests.
    Memory,
}

impl BindingKind {
    /// The name a vault file records.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Dpapi => "dpapi",
            Self::SystemdCreds => "systemd-creds",
            Self::SecretService => "secret-service",
            Self::Keychain => "macos-keychain",
            Self::Memory => "memory",
        }
    }
    /// The kind a vault file names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Dpapi, Self::SystemdCreds, Self::SecretService, Self::Keychain, Self::Memory]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

/// Why a binding couldn't do its job.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BindingError {
    /// Nothing on this computer can bind a secret to the account.
    #[error("this computer has no way to tie the vault to your account")]
    Unavailable,
    /// What was sealed belongs to another account or computer, or was changed.
    #[error("this was sealed for a different account")]
    OtherAccount,
    /// The operating system refused, with its own words.
    #[error("{0}")]
    System(String),
    /// The login keyring is locked or not answering: for now, like `System`.
    #[error("{0}")]
    Keyring(String),
}

/// Keeps a small secret so that only the signed-in account can read it back.
///
/// `seal` returns bytes that are safe to write to disk: on their own, or for another account, they reveal
/// nothing. `open` gives the secret back, for this account only.
pub trait UserBinding: Send + Sync {
    /// The protection in use.
    fn kind(&self) -> BindingKind;
    /// This account's id: its SID on Windows, its UID on Linux.
    fn account(&self) -> Result<String, BindingError>;
    /// This computer's id.
    fn machine(&self) -> Result<String, BindingError>;
    /// Seals `secret` for this account.
    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, BindingError>;
    /// Opens what `seal` gave, for this account only.
    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError>;
    /// Drops what `seal` kept outside the sealed bytes (a login-keyring item), once nothing needs it. Most
    /// bindings keep nothing else.
    fn forget(&self, sealed: &[u8]) -> Result<(), BindingError> {
        let _ = sealed;
        Ok(())
    }
}

/// Where bindings come from: the best one this computer has for a new vault, and the one an existing vault
/// was made with.
pub trait BindingSource: Send + Sync {
    /// This account's id: its SID on Windows, its UID on Linux.
    fn account(&self) -> Result<String, BindingError>;
    /// This computer's id.
    fn machine(&self) -> Result<String, BindingError>;
    /// The best binding this computer has. `Unavailable` when it has none.
    fn best(&self) -> Result<Arc<dyn UserBinding>, BindingError>;
    /// The binding of this kind, to open a vault made with it.
    fn of(&self, kind: BindingKind) -> Result<Arc<dyn UserBinding>, BindingError>;
}

/// One binding and nothing else: a pretend account in tests, or one kind chosen by hand.
pub struct OneBinding(pub Arc<dyn UserBinding>);

impl BindingSource for OneBinding {
    fn account(&self) -> Result<String, BindingError> {
        self.0.account()
    }
    fn machine(&self) -> Result<String, BindingError> {
        self.0.machine()
    }
    fn best(&self) -> Result<Arc<dyn UserBinding>, BindingError> {
        Ok(self.0.clone())
    }
    fn of(&self, kind: BindingKind) -> Result<Arc<dyn UserBinding>, BindingError> {
        if kind == self.0.kind() { Ok(self.0.clone()) } else { Err(BindingError::Unavailable) }
    }
}

/// A computer with no way to bind a secret to the account, for tests: an account and a computer, nothing more.
pub struct NoBinding {
    /// The pretend account.
    pub account: String,
    /// The pretend computer.
    pub machine: String,
}

impl BindingSource for NoBinding {
    fn account(&self) -> Result<String, BindingError> {
        Ok(self.account.clone())
    }
    fn machine(&self) -> Result<String, BindingError> {
        Ok(self.machine.clone())
    }
    fn best(&self) -> Result<Arc<dyn UserBinding>, BindingError> {
        Err(BindingError::Unavailable)
    }
    fn of(&self, _: BindingKind) -> Result<Arc<dyn UserBinding>, BindingError> {
        Err(BindingError::Unavailable)
    }
}

/// A binding that lives in memory: one per pretend account, for tests (ADR 0020 D11).
pub struct MemoryBinding {
    account: String,
    machine: String,
    kept: Mutex<HashMap<u64, Zeroizing<Vec<u8>>>>,
    next: AtomicU64,
}

impl MemoryBinding {
    /// A pretend account on a pretend computer.
    #[must_use]
    pub fn new(account: &str, machine: &str) -> Self {
        Self {
            account: account.to_string(),
            machine: machine.to_string(),
            kept: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
        }
    }

    /// Loses everything it sealed, as a binding that can't be asked any more.
    pub fn forget_all(&self) {
        if let Ok(mut kept) = self.kept.lock() {
            kept.clear();
        }
    }
}

const MEMORY_MARK: &[u8] = b"memory-binding:";

impl UserBinding for MemoryBinding {
    fn kind(&self) -> BindingKind {
        BindingKind::Memory
    }

    fn account(&self) -> Result<String, BindingError> {
        Ok(self.account.clone())
    }

    fn machine(&self) -> Result<String, BindingError> {
        Ok(self.machine.clone())
    }

    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, BindingError> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.kept
            .lock()
            .map_err(|_| BindingError::System("binding store poisoned".into()))?
            .insert(id, Zeroizing::new(secret.to_vec()));
        let mut sealed = MEMORY_MARK.to_vec();
        sealed.extend_from_slice(self.account.as_bytes());
        sealed.push(b'/');
        sealed.extend_from_slice(id.to_string().as_bytes());
        Ok(sealed)
    }

    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError> {
        let rest = sealed.strip_prefix(MEMORY_MARK).ok_or(BindingError::OtherAccount)?;
        let text = std::str::from_utf8(rest).map_err(|_| BindingError::OtherAccount)?;
        let (account, id) = text.rsplit_once('/').ok_or(BindingError::OtherAccount)?;
        if account != self.account {
            return Err(BindingError::OtherAccount);
        }
        let id: u64 = id.parse().map_err(|_| BindingError::OtherAccount)?;
        let kept = self.kept.lock().map_err(|_| BindingError::System("binding store poisoned".into()))?;
        kept.get(&id).cloned().ok_or(BindingError::OtherAccount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_pretend_account_opens_what_it_sealed() -> Result<(), BindingError> {
        let a = MemoryBinding::new("1000", "m");
        let b = MemoryBinding::new("1001", "m");
        let sealed = a.seal(b"binding secret")?;
        assert_eq!(a.open(&sealed)?.as_slice(), b"binding secret");
        assert_eq!(b.open(&sealed), Err(BindingError::OtherAccount));
        assert_eq!(a.open(b"something else"), Err(BindingError::OtherAccount));
        assert!(!sealed.windows(6).any(|w| w == b"secret"), "the sealed form never holds the secret");
        Ok(())
    }
}
