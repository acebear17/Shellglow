// SPDX-License-Identifier: GPL-3.0-only
//! The vault's binding on Windows: DPAPI in user scope (ADR 0020 D4). What it seals only the same account,
//! signed in with its own credential, can open again; never `CRYPTPROTECT_LOCAL_MACHINE`, which would let every
//! account on this computer open it.

use crate::binding::{BindingError, BindingKind, UserBinding};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

/// Mixed into every seal, so a blob another program sealed for this account isn't taken for Shellglow's.
const ENTROPY: &[u8] = b"shellglow/vault/v1/binding";

/// What `CryptUnprotectData` says when the blob isn't this account's to open: `ERROR_INVALID_DATA`,
/// `NTE_BAD_DATA` and `NTE_BAD_KEY_STATE` (the password was reset, so the old keys are gone).
const REFUSED: [i32; 3] = [13, 0x8009_0005_u32.cast_signed(), 0x8009_000B_u32.cast_signed()];

/// DPAPI for the account this process runs as.
pub struct Dpapi;

/// A blob Windows allocated, given back with `LocalFree` (wiped first) when it goes.
struct Allocated(CRYPT_INTEGER_BLOB);

impl Allocated {
    fn bytes(&self) -> &[u8] {
        if self.0.pbData.is_null() {
            return &[];
        }
        // SAFETY: on success Windows wrote a buffer of `cbData` bytes at `pbData`, which stays valid until `drop`.
        unsafe { std::slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) }
    }
}

impl Drop for Allocated {
    fn drop(&mut self) {
        if self.0.pbData.is_null() {
            return;
        }
        // SAFETY: the buffer is `cbData` bytes Windows allocated for this blob and nothing else refers to it.
        unsafe { std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize) }.zeroize();
        // SAFETY: DPAPI allocates its output with LocalAlloc; it is freed once, here.
        unsafe { LocalFree(self.0.pbData.cast()) };
    }
}

/// A blob that points at bytes Rust owns, for Windows to read.
fn borrowed(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, BindingError> {
    let len = u32::try_from(bytes.len()).map_err(|_| BindingError::System("too much to seal".into()))?;
    // Windows only reads input blobs, so the pointer being made mutable is never written through.
    Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: bytes.as_ptr().cast_mut() })
}

fn empty() -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() }
}

impl UserBinding for Dpapi {
    fn kind(&self) -> BindingKind {
        BindingKind::Dpapi
    }

    fn account(&self) -> Result<String, BindingError> {
        super::pipe_acl::account().map_err(|e| BindingError::System(e.to_string()))
    }

    fn machine(&self) -> Result<String, BindingError> {
        super::machine()
    }

    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, BindingError> {
        let input = borrowed(secret)?;
        let entropy = borrowed(ENTROPY)?;
        let mut out = Allocated(empty());
        // SAFETY: both input blobs point at live slices of their stated length, which Windows only reads; the
        // description, reserved word and prompt are null as allowed; Windows writes the output blob, which
        // `Allocated` frees.
        let done = unsafe {
            CryptProtectData(
                &raw const input,
                std::ptr::null(),
                &raw const entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out.0,
            )
        };
        if done == 0 {
            return Err(BindingError::System(std::io::Error::last_os_error().to_string()));
        }
        Ok(out.bytes().to_vec())
    }

    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError> {
        let input = borrowed(sealed)?;
        let entropy = borrowed(ENTROPY)?;
        let mut out = Allocated(empty());
        // SAFETY: as in `seal`; the description pointer is null, so Windows allocates none.
        let done = unsafe {
            CryptUnprotectData(
                &raw const input,
                std::ptr::null_mut(),
                &raw const entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out.0,
            )
        };
        if done == 0 {
            let e = std::io::Error::last_os_error();
            // Another account's blob, a changed one, or a credential reset by an administrator: all the same
            // to the person, who needs the recovery code. Anything else (a profile still loading, a domain
            // controller out of reach) only blocks for now.
            return Err(if e.raw_os_error().is_some_and(|c| REFUSED.contains(&c)) {
                BindingError::OtherAccount
            } else {
                BindingError::System(e.to_string())
            });
        }
        Ok(Zeroizing::new(out.bytes().to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)] // A test: a failure is the finding.
    fn dpapi_opens_what_it_sealed_for_this_account_only() {
        // ADR 0020 D11: the real DPAPI round trip.
        let sealed = Dpapi.seal(b"binding secret").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(Dpapi.open(&sealed).unwrap().as_slice(), b"binding secret");
        let mut changed = sealed.clone();
        if let Some(last) = changed.last_mut() {
            *last ^= 1;
        }
        assert_eq!(Dpapi.open(&changed), Err(BindingError::OtherAccount));
        assert!(Dpapi.account().unwrap().starts_with("S-1-"));
        assert!(!Dpapi.machine().unwrap().is_empty());
    }
}
