// SPDX-License-Identifier: GPL-3.0-only
//! Checking that a copy holds what was sent (ADR 0052).
//!
//! Two different things are kept apart. The *transfer digest* is SHA-256 of the bytes as they were read from the
//! source and sent; it says what was sent, not what arrived. *Independent verification* reads the committed
//! destination back and hashes it; only that proves the copy. A size comparison is reported as exactly that, never
//! as a cryptographic check. ETags are never taken for checksums, and no command is run on a server to hash a file.

use crate::fs::FileSystem;
use crate::tools::Cancel;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// How much is read at once to hash a file.
const PIECE: usize = 256 * 1024;

/// When to check a copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum VerifyPolicy {
    #[default]
    Never,
    /// Read the copy back and hash it where the destination can be read; otherwise compare sizes and say so.
    WhenSupported,
    /// Read the copy back and hash it; a copy that can't be checked that way counts as failed.
    Always,
}

impl VerifyPolicy {
    /// The stricter of the two: policy can only raise what is asked for.
    pub fn at_least(self, other: VerifyPolicy) -> VerifyPolicy {
        self.max(other)
    }
}

/// What was compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Algorithm {
    /// File sizes only. Not a check of the contents.
    Size,
    Sha256,
}

/// The result of checking one copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verification {
    /// The copy matches. `independent` is true when the committed destination itself was read back.
    Verified {
        algorithm: Algorithm,
        digest: Option<String>,
        independent: bool,
    },
    Failed {
        algorithm: Algorithm,
        expected: String,
        found: String,
    },
    /// This pair of places offers no way to check.
    Unsupported {
        reason: String,
    },
    /// Not asked for, or nothing was copied.
    Skipped,
    /// A check was started but could not finish (the copy could not be read back, it changed meanwhile…).
    Inconclusive {
        reason: String,
    },
}

impl Verification {
    /// Whether this is enough for `policy`: what a move needs before it removes the source.
    pub fn satisfies(&self, policy: VerifyPolicy) -> bool {
        match policy {
            VerifyPolicy::Never => !matches!(self, Verification::Failed { .. }),
            VerifyPolicy::WhenSupported => {
                matches!(self, Verification::Verified { .. } | Verification::Unsupported { .. })
            }
            VerifyPolicy::Always => {
                matches!(self, Verification::Verified { algorithm: Algorithm::Sha256, independent: true, .. })
            }
        }
    }
}

/// SHA-256 of bytes as they go by, from the start of a file.
#[derive(Clone, Default)]
pub struct Running {
    hash: Sha256,
    bytes: u64,
}

impl Running {
    pub fn update(&mut self, data: &[u8]) {
        self.hash.update(data);
        self.bytes = self.bytes.saturating_add(data.len() as u64);
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn finish(self) -> String {
        hex(&self.hash.finalize())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of `len` bytes of a file from its start (all of it when `None`), read in pieces, stopping as soon as
/// `cancel` is pressed. Fails if the file ends early.
pub async fn sha256_prefix(
    fs: &dyn FileSystem,
    path: &str,
    len: Option<u64>,
    cancel: &Cancel,
) -> Result<Running> {
    let mut running = Running::default();
    loop {
        cancel.check()?;
        let want = match len {
            Some(len) => usize::try_from(len.saturating_sub(running.bytes)).unwrap_or(PIECE).min(PIECE),
            None => PIECE,
        };
        if want == 0 {
            break;
        }
        let data = cancel.guard(fs.read(path, running.bytes, want)).await??;
        if data.is_empty() {
            if len.is_some() {
                fs.done_reading(path).await;
                return Err(Error::Invalid(format!("{path} ends before the part that was already sent")));
            }
            break;
        }
        running.update(&data);
    }
    // Let go of anything kept open for a next piece that won't be asked for.
    fs.done_reading(path).await;
    Ok(running)
}

/// SHA-256 of a whole file.
pub async fn sha256_file(fs: &dyn FileSystem, path: &str, cancel: &Cancel) -> Result<String> {
    Ok(sha256_prefix(fs, path, None, cancel).await?.finish())
}

/// Checks a committed copy against what was sent: `sent` is the transfer digest and `size` the bytes sent.
pub async fn check_copy(
    to: &dyn FileSystem,
    to_path: &str,
    sent: Option<String>,
    size: u64,
    policy: VerifyPolicy,
    cancel: &Cancel,
) -> Verification {
    if policy == VerifyPolicy::Never {
        return Verification::Skipped;
    }
    let readable = to.capabilities().has(crate::fs::Capability::Read);
    if let (true, Some(expected)) = (readable, sent) {
        return match sha256_file(to, to_path, cancel).await {
            Ok(found) if found == expected => Verification::Verified {
                algorithm: Algorithm::Sha256,
                digest: Some(found),
                independent: true,
            },
            Ok(found) => Verification::Failed { algorithm: Algorithm::Sha256, expected, found },
            Err(Error::Cancelled) => Verification::Inconclusive { reason: "cancelled".into() },
            Err(e) => Verification::Inconclusive { reason: format!("the copy could not be read back: {e}") },
        };
    }
    if policy == VerifyPolicy::Always {
        return Verification::Unsupported {
            reason: format!("{} can't be read back to hash the copy", to.label()),
        };
    }
    match to.stat(to_path).await {
        Ok(e) if e.size == size => {
            Verification::Verified { algorithm: Algorithm::Size, digest: None, independent: true }
        }
        Ok(e) => Verification::Failed {
            algorithm: Algorithm::Size,
            expected: size.to_string(),
            found: e.size.to_string(),
        },
        Err(e) => Verification::Inconclusive { reason: e.to_string() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::testing::MemFs;

    #[tokio::test]
    async fn a_copy_is_hashed_back_and_size_only_is_named_as_such() {
        let fs = MemFs::new("b");
        fs.put("/f", b"hello", 1);
        let mut sent = Running::default();
        sent.update(b"hel");
        sent.update(b"lo");
        let digest = sent.finish();
        assert_eq!(digest, "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        let cancel = Cancel::new();
        let ok = check_copy(&fs, "/f", Some(digest.clone()), 5, VerifyPolicy::Always, &cancel).await;
        assert!(ok.satisfies(VerifyPolicy::Always), "{ok:?}");
        fs.put("/f", b"hellO", 1);
        let bad = check_copy(&fs, "/f", Some(digest), 5, VerifyPolicy::WhenSupported, &cancel).await;
        assert!(matches!(bad, Verification::Failed { algorithm: Algorithm::Sha256, .. }));
        assert!(!bad.satisfies(VerifyPolicy::Never));
        // Without a transfer digest only the size can be compared, and it is called that.
        let size = check_copy(&fs, "/f", None, 5, VerifyPolicy::WhenSupported, &cancel).await;
        assert_eq!(
            size,
            Verification::Verified { algorithm: Algorithm::Size, digest: None, independent: true }
        );
        assert!(!size.satisfies(VerifyPolicy::Always));
        let refused = check_copy(&fs, "/f", None, 5, VerifyPolicy::Always, &cancel).await;
        assert!(matches!(refused, Verification::Unsupported { .. }));
        assert_eq!(check_copy(&fs, "/f", None, 5, VerifyPolicy::Never, &cancel).await, Verification::Skipped);
        assert!(fs.open_readers().is_empty(), "nothing left open");
    }

    #[tokio::test]
    async fn a_prefix_is_hashed_and_a_short_file_refused() {
        let fs = MemFs::new("a");
        fs.put("/f", b"abcdef", 1);
        let cancel = Cancel::new();
        let mut whole = sha256_prefix(&fs, "/f", Some(3), &cancel).await.unwrap();
        whole.update(b"def");
        assert_eq!(whole.finish(), sha256_file(&fs, "/f", &cancel).await.unwrap());
        assert!(sha256_prefix(&fs, "/f", Some(10), &cancel).await.is_err());
        cancel.cancel();
        assert!(matches!(sha256_file(&fs, "/f", &cancel).await, Err(Error::Cancelled)));
    }
}
