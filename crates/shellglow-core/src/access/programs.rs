// SPDX-License-Identifier: GPL-3.0-only
//! The AI programs a person connected, each known by a key of its own (ADR 0016). The key is written into that
//! program's settings; Shellglow keeps only its fingerprint. Other programs of the same person can read those
//! settings, so a key tells well-behaved programs apart, not hostile ones.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// The program that answers for assistants on the web.
pub const WEB: &str = "web";
/// How policy names a program that came in without a key: one set up by hand.
pub const KEYLESS: &str = "other";
/// Where a program finds its key: in its environment, set by its own settings.
pub const KEY_VARIABLE: &str = "SHELLGLOW_KEY";

/// One connected program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// Its id: `claude`, `codex`, `web`...
    pub id: String,
    /// The name people see.
    pub name: String,
    /// The fingerprint of its key.
    pub key_hash: String,
    /// Seconds since 1970.
    pub connected_at: i64,
}

impl Program {
    /// A new key for a program, and the entry that knows it. The key goes to the program and nowhere else.
    pub fn connect(id: &str, name: &str, now: i64) -> crate::Result<(Self, Zeroizing<String>)> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut_slice())
            .map_err(|_| crate::Error::Invalid("no random numbers available".into()))?;
        let key = Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes.as_slice()));
        let program =
            Self { id: id.into(), name: name.into(), key_hash: fingerprint(&key), connected_at: now };
        Ok((program, key))
    }

    fn opens(&self, key: &str) -> bool {
        same(&self.key_hash, &fingerprint(key))
    }

    /// Whether this is still the program a person connected: the same one, with the same key. A program that
    /// was disconnected, or given a new key, is a stranger.
    pub fn still_in(&self, connected: &[Program]) -> bool {
        connected.iter().any(|p| p.id == self.id && same(&p.key_hash, &self.key_hash))
    }
}

fn fingerprint(key: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(key.as_bytes()))
}

/// Whether two secrets (or their fingerprints) are equal. Takes the same time wherever the difference is.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// The program a key belongs to. Every entry is looked at, found or not.
pub fn identify<'a>(programs: &'a [Program], key: &str) -> Option<&'a Program> {
    programs.iter().fold(None, |found, p| if p.opens(key) && found.is_none() { Some(p) } else { found })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_opens_only_its_own_program() {
        let (a, ka) = Program::connect("claude", "Claude Desktop", 1).unwrap();
        let (b, kb) = Program::connect("codex", "Codex", 1).unwrap();
        assert_ne!(*ka, *kb);
        assert!(!a.key_hash.contains(ka.as_str()));
        let all = [a, b];
        assert_eq!(identify(&all, &ka).map(|p| p.id.as_str()), Some("claude"));
        assert_eq!(identify(&all, &kb).map(|p| p.id.as_str()), Some("codex"));
        assert!(identify(&all, "guess").is_none());
        assert!(identify(&all, "").is_none());
    }
}
