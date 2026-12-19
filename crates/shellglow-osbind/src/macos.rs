// SPDX-License-Identifier: GPL-3.0-only
//! The vault's place and binding on macOS, and what this Mac is (ADR 0020 D1, D4, D5; ADR 0067). The account and
//! its home come from the C library, never from `$HOME` (`unix_group`); its folders are the ones macOS gives every
//! account; the computer is the hardware's own id; and the binding is an item in the account's login keychain.

use crate::binding::{BindingError, BindingKind, UserBinding};
use crate::linux::{NO_MACHINE_ID, QUICK, home, keyring_within, run, tool};
use std::io;
use std::path::PathBuf;
use std::time::Duration;
use zeroize::Zeroizing;

/// `~/Library/Application Support/Shellglow`: where macOS keeps an account's application data, and where
/// Shellglow's profile is too, as on Windows. The home folder is the user database's.
pub(crate) fn vault_folder() -> io::Result<PathBuf> {
    Ok(home()?.join("Library").join("Application Support").join("Shellglow"))
}

/// `~/Library/Caches/Shellglow/claims`, the home folder being the user database's, so every process of the
/// account finds the same one whatever its environment says.
pub(crate) fn claims_folder() -> io::Result<PathBuf> {
    Ok(home()?.join("Library").join("Caches").join("Shellglow").join("claims"))
}

/// This Mac's hardware id (`IOPlatformUUID`, as `ioreg` gives it), as 32 lowercase hexadecimal digits like
/// systemd's machine id. Where there is no `ioreg` at all, the same stand-in as a Linux container without an id.
/// An `ioreg` that is there but fails, runs out of time or says nothing usable only blocks for now: any other id
/// would make the person's own vault look like another account's (ADR 0020 D5).
pub(crate) fn machine() -> Result<String, BindingError> {
    let Some(ioreg) = tool("ioreg") else {
        return Ok(NO_MACHINE_ID.into());
    };
    let said = run(&ioreg, &["-rd1", "-c", "IOPlatformExpertDevice"], b"", QUICK)
        .map_err(|_| BindingError::System("ioreg didn't say which Mac this is".into()))?;
    platform_uuid(&String::from_utf8_lossy(&said))
        .ok_or_else(|| BindingError::System("ioreg gave no IOPlatformUUID".into()))
}

/// The hardware id in what `ioreg -rd1 -c IOPlatformExpertDevice` prints: `"IOPlatformUUID" = "…"`.
fn platform_uuid(said: &str) -> Option<String> {
    let line = said.lines().find(|l| l.trim_start().starts_with("\"IOPlatformUUID\""))?;
    let value = line.split_once('=')?.1.trim().trim_matches('"');
    let hex: String = value.chars().filter(|c| *c != '-').map(|c| c.to_ascii_lowercase()).collect();
    (hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

/// The Mac's memory in bytes, as the kernel says (`hw.memsize`).
pub(crate) fn memory() -> Option<u64> {
    let mut bytes: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: the name is a NUL-terminated literal. `bytes` and `size` are owned here and outlive the call;
    // `size` holds the length of `bytes`, which sysctlbyname never writes past, and it writes back how much it
    // wrote. No new value is given (null and 0).
    let said = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut bytes).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (said == 0 && size == std::mem::size_of::<u64>() && bytes > 0).then_some(bytes)
}

const SERVICE: &str = "Shellglow vault binding";
const KEYCHAIN_MARK: &[u8] = b"macos-keychain:";
/// The keychain may ask the person first (after an update, see ADR 0067): time enough to read and answer.
const ANSWER: Duration = Duration::from_secs(120);

/// A generic password in the account's login keychain. Sealed, it is only the item's name. macOS lets the app that
/// made it read it; another app, or this one after an update changed its signature, only once the person allows
/// it.
pub struct Keychain;

fn keychain_said(e: &keyring::Error) -> BindingError {
    match e {
        keyring::Error::NoEntry => BindingError::OtherAccount,
        keyring::Error::NoStorageAccess(_) => {
            BindingError::Keyring("the login keychain is locked or can't be reached".into())
        }
        // Refused when macOS asked, or any other answer: it blocks for now, it never means another account.
        _ => BindingError::Keyring(
            "the login keychain didn't let Shellglow read what ties the vault to you".into(),
        ),
    }
}

impl UserBinding for Keychain {
    fn kind(&self) -> BindingKind {
        BindingKind::Keychain
    }
    fn account(&self) -> Result<String, BindingError> {
        crate::linux::account().map_err(|e| BindingError::System(e.to_string()))
    }
    fn machine(&self) -> Result<String, BindingError> {
        machine()
    }
    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, BindingError> {
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|_| BindingError::System("no random numbers available".into()))?;
        let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let secret = Zeroizing::new(secret.to_vec());
        let item = name.clone();
        keyring_within(ANSWER, move || {
            let entry = keyring::Entry::new(SERVICE, &item).map_err(|e| keychain_said(&e))?;
            entry.set_secret(&secret).map_err(|e| keychain_said(&e))
        })?;
        let mut sealed = KEYCHAIN_MARK.to_vec();
        sealed.extend_from_slice(name.as_bytes());
        Ok(sealed)
    }
    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError> {
        let name = item_name(sealed)?;
        keyring_within(ANSWER, move || {
            let entry = keyring::Entry::new(SERVICE, &name).map_err(|e| keychain_said(&e))?;
            entry.get_secret().map(Zeroizing::new).map_err(|e| keychain_said(&e))
        })
    }
    fn forget(&self, sealed: &[u8]) -> Result<(), BindingError> {
        let name = item_name(sealed)?;
        keyring_within(ANSWER, move || {
            let entry = keyring::Entry::new(SERVICE, &name).map_err(|e| keychain_said(&e))?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(keychain_said(&e)),
            }
        })
    }
}

/// The keychain item a sealed binding names; anything else isn't one of ours.
fn item_name(sealed: &[u8]) -> Result<String, BindingError> {
    let name = sealed.strip_prefix(KEYCHAIN_MARK).ok_or(BindingError::OtherAccount)?;
    let name = std::str::from_utf8(name).map_err(|_| BindingError::OtherAccount)?;
    if name.len() != 32 || !name.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(BindingError::OtherAccount);
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // Tests: a failure is the finding.
    use super::*;

    #[test]
    fn the_hardware_id_is_read_from_what_ioreg_prints() {
        let said = r#"+-o J316sAP  <class IOPlatformExpertDevice, id 0x100000201, registered, matched, active, busy 0>
    {
      "IOPlatformSerialNumber" = "MADEUP0001"
      "IOPlatformUUID" = "0A1B2C3D-4E5F-6A7B-8C9D-0E1F2A3B4C5D"
    }"#;
        assert_eq!(platform_uuid(said).as_deref(), Some("0a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d"));
        assert_eq!(platform_uuid("\"IOPlatformUUID\" = \"not-an-id\""), None);
        assert_eq!(platform_uuid("nothing here"), None);
    }

    #[test]
    fn a_sealed_binding_names_only_an_item_of_ours() {
        assert_eq!(item_name(b"macos-keychain:00112233445566778899aabbccddeeff").unwrap().len(), 32);
        assert_eq!(
            item_name(b"secret-service:00112233445566778899aabbccddeeff"),
            Err(BindingError::OtherAccount)
        );
        assert_eq!(item_name(b"macos-keychain:../../other"), Err(BindingError::OtherAccount));
    }

    #[test]
    fn this_mac_says_what_it_is() {
        let id = machine().unwrap();
        assert_ne!(id, NO_MACHINE_ID, "ioreg gives every Mac's hardware id");
        assert_eq!(id, machine().unwrap());
        assert!(memory().is_some_and(|m| m >= 1 << 30), "a Mac has a gigabyte of memory or more");
    }

    #[test]
    fn the_vault_and_the_claims_are_in_the_account_s_library() {
        let home = home().unwrap();
        assert_eq!(vault_folder().unwrap(), home.join("Library/Application Support/Shellglow"));
        assert_eq!(claims_folder().unwrap(), home.join("Library/Caches/Shellglow/claims"));
    }

    /// The real login keychain, only when asked (`SHELLGLOW_TEST_BINDING=macos-keychain`, which CI sets on a
    /// throwaway Mac): an ordinary test run never writes to the keychain of whoever runs it.
    #[test]
    fn the_login_keychain_opens_what_it_sealed_until_it_is_forgotten() {
        if !std::env::var("SHELLGLOW_TEST_BINDING").is_ok_and(|b| b == "macos-keychain") {
            return;
        }
        let made_up = || {
            let mut secret = [0u8; 32];
            getrandom::fill(&mut secret).unwrap();
            secret
        };
        let secret = made_up();
        let sealed = Keychain.seal(&secret).unwrap();
        assert!(!sealed.windows(secret.len()).any(|w| w == secret), "only the item's name is kept");
        assert_eq!(Keychain.open(&sealed).unwrap().as_slice(), secret);
        let other = Keychain.seal(&made_up()).unwrap();
        assert_eq!(Keychain.open(&sealed).unwrap().as_slice(), secret, "each vault has its own");
        Keychain.forget(&sealed).unwrap();
        assert_eq!(Keychain.open(&sealed).unwrap_err(), BindingError::OtherAccount);
        Keychain.forget(&sealed).unwrap();
        Keychain.forget(&other).unwrap();
    }
}
