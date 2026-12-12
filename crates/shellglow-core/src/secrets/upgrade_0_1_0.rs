// SPDX-License-Identifier: GPL-3.0-only
//! Opening a vault whose master password or PIN was chosen in Shellglow 0.1.0 (ADR 0039). Temporary: 0.2.x
//! only, removed in v0.3.0.
//!
//! 0.1.0 made keys from the bytes exactly as typed; from 0.2.0 they are made from the text's NFC form. A
//! credential that was already NFC (all ASCII, and nearly every accent a keyboard types) opens as it always
//! did, with nothing from this file. One typed in another form is tried as typed when its NFC form fails, and
//! once that opens the vault it is wrapped again under the NFC form, through the usual save. From then on this
//! file is never needed for that vault. The vault's place, files and format don't change.
//!
//! # Removing this in v0.3.0 (issue #36)
//!
//! 1. Delete this file, and `mod upgrade_0_1_0;` in `secrets/mod.rs`.
//! 2. In `secrets/vaultfile.rs`:
//!    - delete `use super::upgrade_0_1_0;`;
//!    - delete the three `#[cfg(test)]` lines in `credential`;
//!    - turn each `upgrade_0_1_0::either(typed, x, f)?` into `f(x)?`, and its `Some((value, as_typed))` into
//!      `Some(value)`: in `unlock`, `master_again`, `change_password`, `set_pin`, `unlock_wrapped` and
//!      `unlock_start_pin`. Their `typed` argument then goes too;
//!    - delete the three `if as_typed … { upgrade_0_1_0::rewrapped(…) }` blocks: in `unlock`,
//!      `unlock_wrapped` and `unlock_start_pin`.
//! 3. Tests: every one is in this file. Nothing else names 0.1.0.
//!
//! After that, someone who never opened their vault with 0.2.x and whose password was typed in a form that
//! isn't NFC needs their recovery code.

use crate::Result;
use crate::secret::Secret;

/// Tries the NFC form, then, when what was typed is spelt differently, the bytes exactly as typed. Gives what
/// `open` gave and whether it was the typed bytes that worked. Whoever calls counts both as one try.
pub(super) fn either<T>(
    typed: &Secret,
    nfc: &Secret,
    mut open: impl FnMut(&Secret) -> Result<Option<T>>,
) -> Result<Option<(T, bool)>> {
    if let Some(got) = open(nfc)? {
        return Ok(Some((got, false)));
    }
    if typed == nfc {
        return Ok(None);
    }
    Ok(open(typed)?.map(|got| (got, true)))
}

/// What became of wrapping a credential again under its NFC form. A failure changes nothing: the vault is
/// open and its file is as it was, so the next unlock tries again.
pub(super) fn rewrapped(_: Result<()>) {}

#[cfg(test)]
thread_local! {
    /// Tests only: credentials are used as typed, the way 0.1.0 wrote them.
    static AS_0_1_0: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn writing_as_0_1_0() -> bool {
    AS_0_1_0.get()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)] // Tests: a failure is the finding.
mod tests {
    use super::AS_0_1_0;
    use crate::access::clock::ManualClock;
    use crate::error::VaultError;
    use crate::secret::Secret;
    use crate::secrets::keychain::Keychain;
    use crate::secrets::vaultfile::{FILE, START_PIN, VaultFile, VaultPlace, VaultRules, VaultStatus};
    use crate::{Error, Result};
    use shellglow_osbind::{MemoryBinding, OneBinding};
    use std::path::PathBuf;
    use std::sync::Arc;

    /// "é" as one code point (NFC) and as "e" with a combining accent: the same text, other bytes.
    const COMPOSED: &str = "caf\u{e9} au lait chaud";
    const DECOMPOSED: &str = "cafe\u{301} au lait chaud";
    const PIN_COMPOSED: &str = "\u{e9}t\u{e9}2468";
    const PIN_DECOMPOSED: &str = "e\u{301}te\u{301}2468";

    struct World {
        folder: PathBuf,
        clock: Arc<ManualClock>,
        binding: Arc<MemoryBinding>,
    }

    impl World {
        fn new(name: &str) -> Self {
            let name = format!("shellglow-upgrade-{name}-{}", crate::model::new_id());
            Self {
                folder: std::env::temp_dir().join(name),
                clock: Arc::new(ManualClock::new(1_800_000_000)),
                binding: Arc::new(MemoryBinding::new("1000", "m1")),
            }
        }
        /// Shellglow starting (again) for this account.
        fn start(&self, rules: VaultRules) -> VaultFile {
            let place = VaultPlace::testing(&self.folder, Arc::new(OneBinding(self.binding.clone())));
            VaultFile::new(place, self.clock.clone(), rules)
        }
        fn file(&self, name: &str) -> Vec<u8> {
            std::fs::read(self.folder.join(name)).unwrap()
        }
        /// Wrong PINs counted in the PIN-at-start file.
        fn wrong_at_start(&self) -> u64 {
            let file: serde_json::Value = serde_json::from_slice(&self.file(START_PIN)).unwrap();
            file["wrong"].as_u64().unwrap()
        }
        /// Saving fails from now on (the lock file's name is taken by a folder), until `can_save`.
        fn cannot_save(&self) {
            let lock = self.folder.join("vault.lock");
            let _ = std::fs::remove_file(&lock);
            std::fs::create_dir(lock).unwrap();
        }
        fn can_save(&self) {
            std::fs::remove_dir(self.folder.join("vault.lock")).unwrap();
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn s(v: &str) -> Secret {
        Secret::new(v)
    }

    /// What 0.1.0 would have written: credentials used as typed.
    fn as_0_1_0<T>(make: impl FnOnce() -> T) -> T {
        AS_0_1_0.set(true);
        let made = make();
        AS_0_1_0.set(false);
        made
    }

    fn pin_at_start() -> VaultRules {
        VaultRules { pin_first_open: false, ..VaultRules::default() }
    }

    fn wrong_password(r: Result<()>) -> bool {
        matches!(r, Err(Error::Vault(VaultError::WrongPassword)))
    }

    #[test]
    fn a_password_typed_in_0_1_0_in_another_form_opens_and_is_wrapped_again_under_nfc() {
        let w = World::new("old-password");
        as_0_1_0(|| {
            let v = w.start(VaultRules::default());
            v.create(&s(DECOMPOSED), false).unwrap();
            v.set("vault/a", &s("alpha")).unwrap();
        });
        let old = w.file(FILE);
        let v = w.start(VaultRules::default());
        assert!(wrong_password(v.unlock(&s(COMPOSED))), "0.1.0 used the bytes as typed");
        assert_eq!(w.file(FILE), old);
        v.unlock(&s(DECOMPOSED)).unwrap();
        assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
        let upgraded = w.file(FILE);
        assert_ne!(upgraded, old, "wrapped again at once");
        // From then on it is a vault like any other: either spelling opens it and nothing is written.
        for typed in [COMPOSED, DECOMPOSED] {
            let again = w.start(VaultRules::default());
            again.unlock(&s(typed)).unwrap();
            assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
            assert_eq!(w.file(FILE), upgraded);
        }
    }

    #[test]
    fn a_pin_typed_in_0_1_0_in_another_form_opens_after_a_lock_and_is_kept_again_under_nfc() {
        let w = World::new("old-pin");
        as_0_1_0(|| {
            let v = w.start(VaultRules::default());
            v.create(&s(COMPOSED), false).unwrap();
            v.set_pin(&s(PIN_DECOMPOSED)).unwrap();
        });
        let v = w.start(VaultRules::default());
        v.unlock(&s(COMPOSED)).unwrap();
        v.lock();
        assert!(matches!(v.unlock_pin(&s(PIN_COMPOSED)), Err(Error::Vault(VaultError::WrongPin))));
        v.unlock_pin(&s(PIN_DECOMPOSED)).unwrap();
        v.lock();
        v.unlock_pin(&s(PIN_COMPOSED)).unwrap();
        // Kept in the vault that way too: a later run finds it.
        let later = w.start(VaultRules::default());
        later.unlock(&s(COMPOSED)).unwrap();
        later.lock();
        later.unlock_pin(&s(PIN_COMPOSED)).unwrap();
    }

    #[test]
    fn a_pin_at_start_typed_in_0_1_0_in_another_form_opens_and_its_file_is_written_again() {
        let w = World::new("old-start-pin");
        as_0_1_0(|| {
            let v = w.start(pin_at_start());
            v.create(&s(COMPOSED), false).unwrap();
            v.set("vault/a", &s("alpha")).unwrap();
            v.set_pin(&s(PIN_DECOMPOSED)).unwrap();
        });
        let (old_vault, old_pin) = (w.file(FILE), w.file(START_PIN));
        let v = w.start(pin_at_start());
        assert_eq!(v.check(), VaultStatus::PinReady);
        v.unlock_pin(&s(PIN_DECOMPOSED)).unwrap();
        assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
        assert_ne!(w.file(FILE), old_vault, "the PIN kept in the vault is under NFC now");
        assert_ne!(w.file(START_PIN), old_pin);
        assert_eq!(w.wrong_at_start(), 0);
        // The file beside the vault and the PIN kept inside it agree: at start, and after the master password.
        let again = w.start(pin_at_start());
        assert_eq!(again.check(), VaultStatus::PinReady);
        again.unlock_pin(&s(PIN_COMPOSED)).unwrap();
        let later = w.start(VaultRules::default());
        later.unlock(&s(COMPOSED)).unwrap();
        later.lock();
        later.unlock_pin(&s(PIN_COMPOSED)).unwrap();
    }

    #[test]
    fn a_wrong_pin_counts_once_though_both_forms_are_tried() {
        let two = VaultRules { pin_attempts: 2, ..pin_at_start() };
        let w = World::new("count");
        let v = w.start(two);
        v.create(&s(COMPOSED), false).unwrap();
        v.set_pin(&s(PIN_COMPOSED)).unwrap();
        v.lock();
        // "ê", not "é", typed in two parts: its NFC form and its bytes are both tried, and both are wrong.
        let wrong = s("e\u{302}te\u{302}2468");
        let at_start = w.start(two);
        assert_eq!(at_start.check(), VaultStatus::PinReady);
        assert!(matches!(at_start.unlock_pin(&wrong), Err(Error::Vault(VaultError::WrongPin))));
        assert_eq!(w.wrong_at_start(), 1);
        at_start.unlock_pin(&s(PIN_DECOMPOSED)).unwrap();
        // The same for the PIN held in memory after a lock: the second wrong one is the last, not the first.
        let w = World::new("count-memory");
        let v = w.start(VaultRules { pin_attempts: 2, ..VaultRules::default() });
        v.create(&s(COMPOSED), false).unwrap();
        v.set_pin(&s(PIN_COMPOSED)).unwrap();
        v.lock();
        assert!(matches!(v.unlock_pin(&wrong), Err(Error::Vault(VaultError::WrongPin))));
        assert!(matches!(v.unlock_pin(&wrong), Err(Error::Vault(VaultError::PinGone))));
    }

    #[test]
    fn a_vault_that_can_t_be_saved_still_opens_and_is_upgraded_the_next_time() {
        let w = World::new("no-save");
        as_0_1_0(|| {
            let v = w.start(VaultRules::default());
            v.create(&s(DECOMPOSED), false).unwrap();
            v.set("vault/a", &s("alpha")).unwrap();
            v.set_pin(&s(PIN_DECOMPOSED)).unwrap();
        });
        let old = w.file(FILE);
        w.cannot_save();
        let v = w.start(VaultRules::default());
        v.unlock(&s(DECOMPOSED)).unwrap();
        assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
        v.lock();
        v.unlock_pin(&s(PIN_DECOMPOSED)).unwrap();
        assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
        assert_eq!(w.file(FILE), old, "untouched");
        // The PIN held for the next lock is still the one that opens.
        v.lock();
        v.unlock_pin(&s(PIN_DECOMPOSED)).unwrap();
        v.lock();
        w.can_save();
        let again = w.start(VaultRules::default());
        assert!(wrong_password(again.unlock(&s(COMPOSED))));
        again.unlock(&s(DECOMPOSED)).unwrap();
        again.lock();
        again.unlock_pin(&s(PIN_DECOMPOSED)).unwrap();
        let upgraded = w.start(VaultRules::default());
        upgraded.unlock(&s(COMPOSED)).unwrap();
        upgraded.lock();
        upgraded.unlock_pin(&s(PIN_COMPOSED)).unwrap();
    }

    #[test]
    fn a_credential_not_upgraded_yet_still_can_t_be_chosen_as_the_other_one() {
        // A long PIN, so it could be a master password.
        let long_pin = "e\u{301}".repeat(12);
        let w = World::new("other");
        as_0_1_0(|| {
            let v = w.start(VaultRules::default());
            v.create(&s(DECOMPOSED), false).unwrap();
            v.set_pin(&s(&long_pin)).unwrap();
            v.enable_os_unlock().unwrap();
        });
        // Opened with the account: neither the password nor the PIN was typed, so neither is upgraded.
        let v = w.start(VaultRules::default());
        assert_eq!(v.check(), VaultStatus::Locked);
        v.unlock_with_account().unwrap();
        assert!(matches!(v.set_pin(&s(DECOMPOSED)), Err(Error::Vault(VaultError::PinIsMaster))));
        assert!(matches!(
            v.change_password(&s(DECOMPOSED), &s(&long_pin)),
            Err(Error::Vault(VaultError::MasterIsPin))
        ));
        // Asked again as it was typed in 0.1.0, the old password is believed; the new one is kept under NFC.
        v.change_password(&s(DECOMPOSED), &s("nai\u{308}ve e\u{301}te\u{301} long")).unwrap();
        let again = w.start(VaultRules::default());
        again.unlock(&s("na\u{ef}ve \u{e9}t\u{e9} long")).unwrap();
    }
}
