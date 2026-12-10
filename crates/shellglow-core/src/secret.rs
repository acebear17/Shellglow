// SPDX-License-Identifier: GPL-3.0-only
//! Secret values (zeroised, never printed, never serialised) and references to them.

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A secret value. Wiped on drop, redacted in Debug, and deliberately not serialisable.
#[derive(Clone, Default, Zeroize, ZeroizeOnDrop, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    /// The plain value, for handing to a protocol. Never log or store the result.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// Where a secret lives. Hosts store these, never values.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum SecretRef {
    /// An entry of the built-in vault, kept by the operating system's keychain.
    Vault(String),
    /// A 1Password reference, `op://vault/item/field`.
    OnePassword(String),
    /// A Proton Pass reference, `pass://share/item/field`.
    ProtonPass(String),
    /// A Passbolt resource, `passbolt://resource-id/field`.
    Passbolt(String),
    /// A Bitwarden item, `bw://item-id/field`.
    Bitwarden(String),
    /// A KeePassXC entry and the address it was found for, `keepassxc://uuid/ssh://host` (ADR 0031).
    KeePassXc(String),
    /// Ask the person each time.
    Ask,
}

impl std::fmt::Display for SecretRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Vault(id) => write!(f, "vault:{id}"),
            Self::OnePassword(r)
            | Self::ProtonPass(r)
            | Self::Passbolt(r)
            | Self::Bitwarden(r)
            | Self::KeePassXc(r) => f.write_str(r),
            Self::Ask => f.write_str("ask"),
        }
    }
}

impl std::str::FromStr for SecretRef {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s == "ask" {
            return Ok(Self::Ask);
        }
        for (prefix, make) in [
            ("op://", Self::OnePassword as fn(String) -> Self),
            ("pass://", Self::ProtonPass),
            ("passbolt://", Self::Passbolt),
            ("bw://", Self::Bitwarden),
            ("keepassxc://", Self::KeePassXc),
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                return if rest.is_empty() { Err("empty reference".into()) } else { Ok(make(s.to_string())) };
            }
        }
        match s.strip_prefix("vault:") {
            Some(id) if !id.is_empty() => Ok(Self::Vault(id.to_string())),
            _ => Err("not a secret reference".into()),
        }
    }
}
impl TryFrom<String> for SecretRef {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}
impl From<SecretRef> for String {
    fn from(r: SecretRef) -> String {
        r.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secrets_never_print() {
        assert_eq!(format!("{:?}", Secret::new("hunter2")), "Secret(***)");
    }
    #[test]
    fn references_round_trip_and_reject_plain_values() {
        for r in [
            "vault:web",
            "op://v/i/f",
            "pass://s/i/f",
            "passbolt://id/password",
            "bw://id/password",
            "keepassxc://ab12/ssh://h",
            "ask",
        ] {
            assert_eq!(r.parse::<SecretRef>().unwrap().to_string(), r);
        }
        assert!("hunter2".parse::<SecretRef>().is_err());
        assert!("op://".parse::<SecretRef>().is_err());
        assert!("bw://".parse::<SecretRef>().is_err());
        assert_eq!(
            "bw://id/API key".parse::<SecretRef>(),
            Ok(SecretRef::Bitwarden("bw://id/API key".into()))
        );
    }
}
