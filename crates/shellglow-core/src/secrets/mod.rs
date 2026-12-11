// SPDX-License-Identifier: GPL-3.0-only
//! Where passwords and keys come from: the system keychain or a password manager. Values only ever exist
//! in memory that is wiped after use.
//!
//! Everything here blocks. Call it from `tokio::task::spawn_blocking`.

pub mod bitwarden;
mod credtext;
pub(crate) mod crypto;
pub mod external;
pub mod installer;
pub mod json;
pub mod keepassxc;
pub mod keychain;
pub mod logins;
pub mod passbolt;
pub mod registry;
pub mod runner;
pub mod vault;
/// Shellglow 0.1.0's own vault code, for tests that run it beside this one (ADR 0036).
#[cfg(test)]
mod vault_0_1_0;
pub mod vaultfile;

pub use crate::access::clock::{Clock, ManualClock, SystemClock};
pub use bitwarden::{Bitwarden, BitwardenAccount, BitwardenState};
pub use external::{OnePassword, ProtonPass, https_address, key_block, key_file};
pub use keepassxc::{KeePassXc, KeePassXcConn, KeePassXcLink, LocalKeePassXc, NoKeePassXc};
pub use keychain::{Keychain, MemoryKeychain, OsKeychain};
pub use logins::Login;
pub use passbolt::{HttpsWeb, NoWeb, Passbolt, PassboltAccount, PassboltWeb, WebAnswer, WebRequest};
pub use registry::{AtHost, Secrets, SecretsOptions};
pub use runner::{CommandRunner, NoRunner, Output, SystemRunner};
pub use vault::KeychainVault;
pub use vaultfile::{PASSWORD_LEAST, VaultFile, VaultPlace, VaultRules, VaultStatus, new_credential};

use crate::Result;
use crate::secret::{Secret, SecretRef};

/// Whether a source of secrets can be used right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderStatus {
    Ready,
    NotInstalled,
    /// What the person should do.
    SignedOut(String),
    /// Nothing to sign in with was given yet.
    NotConnected,
    /// The account asks for a second step when signing in (MFA), which isn't supported yet.
    Mfa,
    /// The manager didn't accept what it was given to sign in with.
    Refused,
    /// Its server couldn't be reached.
    Unreachable,
    /// Its server's certificate isn't trusted by this computer.
    Untrusted,
}

/// A secret that can be picked, without its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretName {
    pub reference: SecretRef,
    pub label: String,
    /// Who it signs in as, when the manager lists that cheaply.
    pub username: Option<String>,
    /// The addresses (URIs) it is for, as the manager keeps them, so a host's sign-in can be matched to it
    /// (ADR 0025).
    pub addresses: Vec<String>,
}

impl SecretName {
    /// A name with no user name or address.
    pub fn new(reference: SecretRef, label: impl Into<String>) -> Self {
        Self { reference, label: label.into(), username: None, addresses: Vec::new() }
    }
}

/// What a manager asked one host at a time keeps for a host (ADR 0031): names only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostLogins {
    pub names: Vec<SecretName>,
    /// Its database is locked, so it couldn't say: the sign-in says so.
    pub locked: bool,
}

/// A source of secrets. Methods block.
pub trait SecretProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn get(&self, reference: &SecretRef) -> Result<Secret>;
    fn put(&self, reference: &SecretRef, value: &Secret) -> Result<()>;
    fn delete(&self, reference: &SecretRef) -> Result<()>;
    /// Names only, never values.
    fn list(&self) -> Result<Vec<SecretName>>;
    /// Read a value as [`Self::get`] does, giving up as soon as `cancelled` says so, for a manager that may wait
    /// for the person (KeePassXC, ADR 0031). Most never wait that long and ignore it.
    fn get_until(&self, reference: &SecretRef, _cancelled: &dyn Fn() -> bool) -> Result<Secret> {
        self.get(reference)
    }
    /// The logins kept for one host, for a manager that can't list them all and is asked one host at a time
    /// (KeePassXC, ADR 0031). Names only, never values. Most list them all instead and give nothing here. It may
    /// wait for the person, until `cancelled` says so.
    fn logins_at(&self, _address: &str, _port: u16, _cancelled: &dyn Fn() -> bool) -> Result<HostLogins> {
        Ok(HostLogins::default())
    }
    fn status(&self) -> ProviderStatus;
    /// Wipe what is held in memory, when the app locks. Most hold nothing.
    fn lock(&self) {}
}

/// The id of the provider a reference belongs to. None when the person is asked each time.
pub fn provider_of(reference: &SecretRef) -> Option<&'static str> {
    match reference {
        SecretRef::Vault(_) => Some("vault"),
        SecretRef::OnePassword(_) => Some("1password"),
        SecretRef::ProtonPass(_) => Some("proton_pass"),
        SecretRef::Passbolt(_) => Some("passbolt"),
        SecretRef::Bitwarden(_) => Some("bitwarden"),
        SecretRef::KeePassXc(_) => Some("keepassxc"),
        SecretRef::Ask => None,
    }
}

#[cfg(test)]
mod tests;
