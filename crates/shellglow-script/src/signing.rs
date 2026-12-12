// SPDX-License-Identifier: GPL-3.0-only
//! Signed scripts: a detached Ed25519 signature (RFC 8032) over the script's exact bytes, in a small JSON file
//! next to it (`health.lua.sig`):
//!
//! ```json
//! { "algorithm": "ed25519", "key": "<public key, base64>", "signature": "<signature, base64>" }
//! ```
//!
//! A signature says who vouches for a script. It never grants a permission: with `scripts.require_signed`,
//! unsigned scripts don't run, and signed ones still ask. The public key in the file only says which key to
//! try; it counts only when policy lists it in `scripts.trusted_signers`.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signature {
    pub algorithm: String,
    pub key: String,
    pub signature: String,
}

/// The largest signature file: several times what one needs, spaces included.
pub const MAX_SIGNATURE: usize = 4096;

/// Checks a signature file against a script. Returns the trusted key that signed it.
pub fn verify(content: &[u8], signature_file: &str, trusted: &[String]) -> Result<String, String> {
    if signature_file.len() > MAX_SIGNATURE {
        return Err("its signature file is too large".into());
    }
    let s: Signature =
        serde_json::from_str(signature_file).map_err(|_| "its signature file can't be read".to_string())?;
    if s.algorithm != "ed25519" {
        return Err(format!("its signature uses '{}', not ed25519", s.algorithm));
    }
    let bytes =
        |t: &str| STANDARD.decode(t.trim()).map_err(|_| "its signature file can't be read".to_string());
    let key = bytes(&s.key)?;
    // Compared as bytes, so another way to write the same key in Base64 makes no difference.
    let known = trusted.iter().any(|t| STANDARD.decode(t.trim()).is_ok_and(|t| t.len() == 32 && t == key));
    if !known {
        return Err("it is signed by a key your organisation doesn't trust".into());
    }
    UnparsedPublicKey::new(&ED25519, &key)
        .verify(content, &bytes(&s.signature)?)
        .map_err(|_| "it was changed after it was signed, or the signature isn't its own".to_string())?;
    Ok(STANDARD.encode(key))
}

/// Signs a script with a PKCS#8 Ed25519 key, for release tooling. The app holds no signing key.
pub fn sign(content: &[u8], pkcs8: &[u8]) -> Result<String, String> {
    let pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(pkcs8)
        .map_err(|_| "that isn't an Ed25519 key".to_string())?;
    let s = Signature {
        algorithm: "ed25519".into(),
        key: STANDARD.encode(pair.public_key().as_ref()),
        signature: STANDARD.encode(pair.sign(content).as_ref()),
    };
    serde_json::to_string_pretty(&s).map_err(|e| e.to_string())
}
