// SPDX-License-Identifier: GPL-3.0-only
//! The vault file seen from the engine (ADR 0020): policy into its rules, making, opening and restoring it, and
//! moving what the build kept in the system keychain into it (D10).
//!
//! Everything here that hardens a password or a PIN takes seconds on purpose: the window calls it off its thread.

use super::Core;
use crate::secret::{Secret, SecretRef};
use crate::secrets::{KeychainVault, SecretProvider};
use crate::secrets::{PASSWORD_LEAST, VaultRules, VaultStatus};
use crate::settings::Settings;
use crate::{Error, Result};

/// The vault's rules from policy and settings (ADR 0020 D9, D12).
pub(crate) fn vault_rules(settings: &Settings) -> VaultRules {
    // The schema keeps them in range already; this only keeps a damaged settings file from weakening them.
    let int = |key: &str, least: u32, most: u32| {
        u32::try_from(settings.int(key).clamp(i64::from(least), i64::from(most))).unwrap_or(most)
    };
    let size =
        |key: &str, least: u32, most: u32| usize::try_from(int(key, least, most)).unwrap_or(usize::MAX);
    VaultRules {
        require_binding: settings.bool("vault.require_user_binding"),
        allow_os_unlock: settings.bool("vault.allow_os_unlock") && !master_first_fixed(settings),
        allow_recovery: settings.bool("vault.allow_recovery_code"),
        second_profile: settings.text("vault.kdf_profile") == "rfc9106-second",
        min_password: size("vault.min_password_length", PASSWORD_LEAST as u32, 128),
        allow_pin: settings.bool("vault.allow_pin"),
        pin_min: size("vault.pin_min_length", PIN_LEAST, PIN_MOST),
        pin_attempts: int("vault.pin_attempts", 1, 10),
        pin_max_hours: pin_hours(settings),
        pin_first_open: settings.bool("vault.pin_first_open"),
    }
}

/// Whether the organisation wants the master password at the start of every run. The account alone must not open
/// the vault there either, whatever `vault.allow_os_unlock` says (ADR 0064).
fn master_first_fixed(settings: &Settings) -> bool {
    let first = settings.get("vault.pin_first_open");
    first.locked && settings.bool("vault.pin_first_open")
}

/// The range an organisation may set the shortest PIN in (ADR 0027).
const PIN_LEAST: u32 = 4;
const PIN_MOST: u32 = 12;

/// How long the PIN works after the master password (ADR 0027): the hours, or None for "Never expire". Never is
/// the person's only while the organisation hasn't fixed the hours, unless it fixed Never itself; anything that
/// isn't a number of hours in range counts as the default.
pub(crate) fn pin_hours(settings: &Settings) -> Option<u32> {
    let hours = settings.get("vault.pin_max_hours");
    let never = settings.get("vault.pin_never_expires");
    if never.as_bool() && (never.locked || !hours.locked) {
        return None;
    }
    match hours.value.as_int().map(u32::try_from) {
        Some(Ok(n)) if (1..=720).contains(&n) => Some(n),
        _ => Some(12),
    }
}

/// A timer whose 0 means Never (ADR 0020 D12). Never is the person's choice only: a policy value of 0, managed or
/// recommended, counts as the default, and so does anything that isn't a number from 0 to `most` (a damaged settings file
/// must not turn the lock off).
pub(crate) fn never_or(settings: &Settings, key: &str, default: u32, most: u32) -> Option<u32> {
    let r = settings.get(key);
    match r.value.as_int().map(u32::try_from) {
        Some(Ok(0)) if !r.origin.is_policy() => None,
        Some(Ok(n)) if (1..=most).contains(&n) => Some(n),
        _ => Some(default),
    }
}

/// What the build kept for Shellglow itself in the keychain (repo ADR 0015): a password manager's sign-in.
const OWN: [&str; 5] = [
    "bitwarden/client-id",
    "bitwarden/client-secret",
    "bitwarden/password",
    "passbolt/key",
    "passbolt/passphrase",
];

/// The earlier PIN, kept in the keychain: removed in the move, never carried over (D12).
const OLD_PIN: [&str; 2] = ["lock/verifier", "lock/guesses"];

impl Core {
    /// How the vault is doing, without checking anything.
    pub fn vault_status(&self) -> VaultStatus {
        self.secrets.vault_status()
    }

    /// The checks before any prompt (ADR 0020 D5). Blocks: the binding may ask the system.
    pub fn check_vault(&self) -> VaultStatus {
        self.secrets.vault().check()
    }

    pub fn vault_rules(&self) -> VaultRules {
        self.secrets.vault().rules()
    }

    /// Makes the vault with this master password; gives the recovery code to show once, when policy allows one.
    /// Slow.
    pub fn create_vault(&self, password: &Secret) -> Result<Option<Secret>> {
        let code = self.secrets.vault().create(password, true)?;
        self.secrets.opened_now();
        Ok(code)
    }

    /// "Create a new vault" in place of one that can't be used here: the new one is ready before the old one is
    /// set aside (never deleted), and the old one stays where it was if the new one can't be written. Slow.
    pub fn replace_vault(&self, password: &Secret) -> Result<Option<Secret>> {
        let code = self.secrets.vault().replace(password, true)?;
        self.secrets.opened_now();
        Ok(code)
    }

    /// Whether the vault was open at some point in this run: from then on, a vault that can't be opened any more
    /// keeps the windows covered (someone may have changed its files to get past the lock).
    pub fn vault_opened_before(&self) -> bool {
        self.secrets.vault().opened_before()
    }

    /// At start, a vault that can't be checked just now: go on without saved passwords (nothing of it opens).
    pub fn go_without_vault(&self) {
        self.secrets.vault().go_without();
    }

    /// Whether the person went on without the vault at start.
    pub fn went_without_vault(&self) -> bool {
        self.secrets.vault().went_without()
    }

    /// Whether this recovery code opens the vault (nothing changes). Quick, but it touches the disk.
    pub fn check_recovery_code(&self, code: &Secret) -> Result<()> {
        self.secrets.vault().check_recovery_code(code)
    }

    /// Whether a vault can be made on this computer. It may ask the system's keyring: not on the window's thread.
    pub fn vault_can_be_made(&self) -> bool {
        self.secrets.vault().can_make()
    }

    /// A new master password for the open vault; the old one is asked again. Slow.
    pub fn change_vault_password(&self, old: &Secret, new: &Secret) -> Result<()> {
        self.secrets.vault().change_password(old, new)?;
        self.secrets.touch();
        Ok(())
    }

    /// A new recovery code in place of the old one, to show once; the master password is asked again. Slow.
    pub fn new_recovery_code(&self, password: &Secret) -> Result<Secret> {
        let code = self.secrets.vault().new_recovery_code(password)?;
        self.secrets.touch();
        Ok(code)
    }

    /// Opens the vault with the master password. Slow.
    pub fn unlock(&self, password: &Secret) -> Result<()> {
        self.secrets.unlock(password)?;
        self.locked_now();
        self.forget_left_over();
        Ok(())
    }

    /// Opens the vault with the PIN after an auto-lock. Slow.
    pub fn unlock_pin(&self, pin: &Secret) -> Result<()> {
        self.secrets.unlock_pin(pin)?;
        self.locked_now();
        self.forget_left_over();
        Ok(())
    }

    /// Whether the lock screen can offer the signed-in account instead of the master password.
    pub fn account_unlock_ready(&self) -> bool {
        self.secrets.vault().account_ready()
    }

    /// Whether the open vault also opens with the signed-in account.
    pub fn account_unlock_on(&self) -> bool {
        self.secrets.vault().has_os_unlock()
    }

    /// Opens the vault with the signed-in account, the first time in a run. It can take seconds.
    pub fn unlock_with_account(&self) -> Result<()> {
        self.secrets.unlock_with_account()?;
        self.locked_now();
        self.forget_left_over();
        Ok(())
    }

    /// Lets the signed-in account open the vault at the start; the master password is asked for it. Slow.
    pub fn turn_on_account_unlock(&self, password: &Secret) -> Result<()> {
        self.secrets.vault().enable_os_unlock(password)?;
        self.secrets.touch();
        Ok(())
    }

    /// Only the master password and the PIN open the vault again. It writes the vault.
    pub fn turn_off_account_unlock(&self) -> Result<()> {
        self.secrets.vault().disable_os_unlock()?;
        self.secrets.touch();
        Ok(())
    }

    /// Chooses or changes the PIN, with the vault open; kept in the vault for later runs (ADR 0027). Slow.
    pub fn set_pin(&self, pin: &Secret) -> Result<()> {
        self.secrets.set_pin(pin)
    }

    /// Opens a vault with its recovery code, tied to this account from now on, with a new master password. Slow.
    pub fn restore_vault(&self, code: &Secret, password: &Secret) -> Result<()> {
        self.secrets.vault().restore(code, password)?;
        self.secrets.opened_now();
        self.locked_now();
        self.forget_left_over();
        Ok(())
    }

    /// "Create a new vault" in place of another account's: that one is set aside, never deleted.
    pub fn set_vault_aside(&self) -> Result<()> {
        self.secrets.vault().set_aside()
    }

    /// Whether a vault set aside earlier is there for a recovery code to bring back.
    pub fn vault_set_aside(&self) -> bool {
        self.secrets.vault().has_set_aside()
    }

    /// Whether the open vault is tied to this account (ADR 0020 D4: one that isn't needs a warning).
    pub fn vault_bound(&self) -> bool {
        self.secrets.vault().is_bound()
    }

    // ---- moving the build's keychain vault in (ADR 0020 D10) ----

    /// Whether the system keychain still holds what the build kept there. Never changes anything. Blocks.
    pub fn keychain_has_secrets(&self) -> bool {
        let old = KeychainVault::new(self.legacy.clone());
        let listed = old.list().is_ok_and(|l| !l.is_empty());
        let own = OWN.iter().any(|n| matches!(old.own(n), Ok(Some(_))));
        let pin = OLD_PIN.iter().any(|n| matches!(self.legacy.get(n), Ok(Some(_))));
        listed || own || pin
    }

    /// Moves every secret the build kept in the system keychain into the open vault, reads every one back from
    /// the vault file, and only then removes them from the keychain. If anything fails, nothing is removed.
    /// A name the vault already holds keeps the vault's value: it is the newer one (a move that stopped halfway
    /// is carried on later). Returns how many were moved. Blocks.
    pub fn move_keychain_secrets(&self) -> Result<usize> {
        if !self.secrets.vault().is_open() {
            return Err(Error::Denied("open the vault first".into()));
        }
        let old = KeychainVault::new(self.legacy.clone());
        // The registered vault, so its list of names never has two writers.
        let new = &self.kept;
        // Everything is read first: a keychain that fails halfway changes nothing.
        let mut found: Vec<(SecretRef, Secret)> = Vec::new();
        for name in old.list()? {
            let value = old.get(&name.reference)?;
            found.push((name.reference, value));
        }
        let mut own: Vec<(&str, Secret)> = Vec::new();
        for n in OWN {
            if let Some(v) = old.own(n)? {
                own.push((n, v));
            }
        }
        let held: Vec<String> = new.list()?.into_iter().map(|n| n.label).collect();
        found.retain(|(r, _)| !matches!(r, SecretRef::Vault(id) if held.contains(id)));
        let mut kept_own = Vec::new();
        for (n, _) in &own {
            if new.own(n)?.is_some() {
                kept_own.push(*n);
            }
        }
        own.retain(|(n, _)| !kept_own.contains(n));
        for (r, v) in &found {
            new.put(r, v)?;
        }
        for (n, v) in &own {
            new.keep_own(n, v)?;
        }
        // Read back from the file itself, not from memory.
        self.secrets.vault().reload()?;
        for (r, v) in &found {
            if new.get(r)? != *v {
                return Err(Error::Store("a moved secret didn't read back the same".into()));
            }
        }
        for (n, v) in &own {
            if new.own(n)?.as_ref() != Some(v) {
                return Err(Error::Store("a moved sign-in didn't read back the same".into()));
            }
        }
        // Only now does the keychain lose them, and the copies the vault already had newer.
        for name in old.list()? {
            old.delete(&name.reference)?;
        }
        for n in OWN {
            old.forget_own(n)?;
        }
        self.legacy.delete("names")?;
        for n in OLD_PIN {
            self.legacy.delete(n)?;
        }
        Ok(found.len() + own.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests: a failure is the finding.
mod tests {
    use super::*;
    use crate::store::Store;
    use shellglow_policy::{Policy, Value};

    #[test]
    fn a_damaged_timer_keeps_its_default_and_only_0_means_never() {
        let store = Store::memory().unwrap();
        let cases = [
            (Value::Int(0), None),
            (Value::Int(30), Some(30)),
            (Value::Int(-5), Some(15)),
            (Value::Int(99_999), Some(15)),
            (Value::Str("never".into()), Some(15)),
        ];
        for (v, want) in cases {
            store.set_setting("vault.auto_lock_minutes", &v).unwrap();
            let settings = Settings::load(&store, Policy::default()).unwrap();
            assert_eq!(never_or(&settings, "vault.auto_lock_minutes", 15, 1440), want, "{v:?}");
        }
    }

    /// Policy values given as an organisation's (machine-managed, enforced).
    struct Managed(Vec<(&'static str, shellglow_policy::RawValue)>);
    impl shellglow_policy::Source for Managed {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            match layer {
                shellglow_policy::Layer::MachineManaged => {
                    self.0.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
                }
                _ => std::collections::BTreeMap::new(),
            }
        }
    }

    fn rules_with(
        policy: Vec<(&'static str, shellglow_policy::RawValue)>,
        own: &[(&str, Value)],
    ) -> VaultRules {
        let store = Store::memory().unwrap();
        for (k, v) in own {
            store.set_setting(k, v).unwrap();
        }
        vault_rules(&Settings::load(&store, Policy::load(&Managed(policy))).unwrap())
    }

    #[test]
    fn a_recommended_0_never_turns_the_lock_off() {
        struct Suggested;
        impl shellglow_policy::Source for Suggested {
            fn read(
                &self,
                layer: shellglow_policy::Layer,
            ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
                match layer {
                    shellglow_policy::Layer::MachineRecommended => {
                        [("vault.auto_lock_minutes".to_string(), shellglow_policy::RawValue::Int(0))].into()
                    }
                    _ => std::collections::BTreeMap::new(),
                }
            }
        }
        let s = Settings::load(&Store::memory().unwrap(), Policy::load(&Suggested)).unwrap();
        assert_eq!(s.policy().problems(), []);
        assert_eq!(never_or(&s, "vault.auto_lock_minutes", 15, 1440), Some(15));
        s.set("vault.auto_lock_minutes", Value::Int(0)).unwrap();
        assert_eq!(never_or(&s, "vault.auto_lock_minutes", 15, 1440), None, "the person's own Never");
    }

    #[test]
    fn the_pin_defaults_to_4_characters_12_hours_and_the_master_password_first() {
        let r = rules_with(vec![], &[]);
        assert_eq!((r.pin_min, r.pin_max_hours, r.pin_first_open), (4, Some(12), true));
    }

    #[test]
    fn the_master_password_needs_10_characters_and_an_organisation_may_only_ask_for_more() {
        use shellglow_policy::RawValue::Int;
        assert_eq!(rules_with(vec![], &[]).min_password, 10);
        assert_eq!(rules_with(vec![("vault.min_password_length", Int(16))], &[]).min_password, 16);
        // Below 10 is out of range: the default stays.
        assert_eq!(rules_with(vec![("vault.min_password_length", Int(8))], &[]).min_password, 10);
        // A damaged own setting can't lower it either.
        assert_eq!(rules_with(vec![], &[("vault.min_password_length", Value::Int(6))]).min_password, 10);
    }

    #[test]
    fn an_organisation_sets_the_shortest_pin_from_4_to_12() {
        use shellglow_policy::RawValue::Int;
        assert_eq!(rules_with(vec![("vault.pin_min_length", Int(8))], &[]).pin_min, 8);
        assert_eq!(rules_with(vec![("vault.pin_min_length", Int(12))], &[]).pin_min, 12);
        // Out of range is ignored: the default stays.
        assert_eq!(rules_with(vec![("vault.pin_min_length", Int(3))], &[]).pin_min, 4);
        assert_eq!(rules_with(vec![("vault.pin_min_length", Int(13))], &[]).pin_min, 4);
        // The person can't lower it below what the organisation asks.
        let own = [("vault.pin_min_length", Value::Int(4))];
        assert_eq!(rules_with(vec![("vault.pin_min_length", Int(10))], &own).pin_min, 10);
    }

    #[test]
    fn never_expire_is_the_person_s_unless_the_organisation_fixed_the_hours() {
        use shellglow_policy::RawValue::{Bool, Int};
        let never = [("vault.pin_never_expires", Value::Bool(true))];
        assert_eq!(rules_with(vec![], &never).pin_max_hours, None);
        let own_hours = [("vault.pin_max_hours", Value::Int(3))];
        assert_eq!(rules_with(vec![], &own_hours).pin_max_hours, Some(3));
        // Fixed hours: the person's Never doesn't set them aside.
        assert_eq!(rules_with(vec![("vault.pin_max_hours", Int(6))], &never).pin_max_hours, Some(6));
        // The organisation rules Never out, or fixes it.
        assert_eq!(
            rules_with(vec![("vault.pin_never_expires", Bool(false))], &never).pin_max_hours,
            Some(12)
        );
        let fixed_never = vec![("vault.pin_max_hours", Int(6)), ("vault.pin_never_expires", Bool(true))];
        assert_eq!(rules_with(fixed_never, &[]).pin_max_hours, None);
    }

    #[test]
    fn an_organisation_that_fixes_the_master_password_first_rules_the_account_alone_out() {
        use shellglow_policy::RawValue::Dword;
        assert!(rules_with(vec![], &[]).allow_os_unlock, "the person's own choice doesn't");
        assert!(rules_with(vec![], &[("vault.pin_first_open", Value::Bool(true))]).allow_os_unlock);
        assert!(!rules_with(vec![("vault.pin_first_open", Dword(1))], &[]).allow_os_unlock);
        assert!(rules_with(vec![("vault.pin_first_open", Dword(0))], &[]).allow_os_unlock);
        assert!(!rules_with(vec![("vault.allow_os_unlock", Dword(0))], &[]).allow_os_unlock);
    }

    #[test]
    fn an_organisation_can_fix_the_master_password_first() {
        use shellglow_policy::RawValue::Bool;
        let off = [("vault.pin_first_open", Value::Bool(false))];
        assert!(!rules_with(vec![], &off).pin_first_open);
        assert!(rules_with(vec![("vault.pin_first_open", Bool(true))], &off).pin_first_open);
    }
}
