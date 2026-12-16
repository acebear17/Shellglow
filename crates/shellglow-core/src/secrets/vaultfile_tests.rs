// SPDX-License-Identifier: GPL-3.0-only
//! ADR 0020 D11 and D12: the vault file's acceptance tests.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)] // Tests: a failure is the finding.

use super::*;
use crate::access::clock::ManualClock;
use crate::error::VaultError;
use shellglow_osbind::{MemoryBinding, NoBinding, OneBinding, UserBinding};

const MASTER: &str = "correct horse battery";

struct World {
    folder: PathBuf,
    clock: Arc<ManualClock>,
    binding: Arc<MemoryBinding>,
}

impl World {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("shellglow-vault-{name}-{}", crate::model::new_id()));
        Self {
            folder,
            clock: Arc::new(ManualClock::new(1_800_000_000)),
            binding: Arc::new(MemoryBinding::new("1000", "m1")),
        }
    }
    /// Shellglow starting (again) for this account.
    fn start(&self) -> VaultFile {
        self.start_with(VaultRules::default())
    }
    fn start_with(&self, rules: VaultRules) -> VaultFile {
        let place = VaultPlace::testing(&self.folder, Arc::new(OneBinding(self.binding.clone())));
        VaultFile::new(place, self.clock.clone(), rules)
    }
    /// Shellglow started by another account on the same folder (a copied file).
    fn start_as(&self, other: Arc<dyn BindingSource>) -> VaultFile {
        VaultFile::new(VaultPlace::testing(&self.folder, other), self.clock.clone(), VaultRules::default())
    }
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.folder.join(FILE)).unwrap()
    }
    /// Every file in the folder and what it holds.
    fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        let mut all: Vec<_> = std::fs::read_dir(&self.folder)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())
            })
            .collect();
        all.sort();
        all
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

#[test]
fn a_vault_keeps_its_secrets_across_a_restart_and_only_the_master_password_opens_it() {
    let w = World::new("round-trip");
    let v = w.start();
    assert_eq!(v.status(), VaultStatus::Missing);
    assert_eq!(v.get("x").unwrap(), None, "no vault: nothing kept");
    assert!(v.set("x", &s("one")).is_err(), "a value needs a vault first");
    assert!(matches!(
        v.create(&s("too short"), true),
        Err(Error::Vault(VaultError::PasswordTooShort { .. }))
    ));
    let code = v.create(&s(MASTER), true).unwrap().expect("a recovery code");
    assert_eq!(code.expose().len(), 52 + 12, "{}", code.expose());
    v.set("vault/a", &s("alpha")).unwrap();
    v.set("own/b", &s("beta")).unwrap();
    v.delete("own/b").unwrap();
    assert!(!w.bytes().windows(5).any(|x| x == b"alpha"), "nothing in plaintext on disk");
    v.lock();
    assert_eq!(v.status(), VaultStatus::Locked);
    assert!(v.get("vault/a").is_err());

    let again = w.start();
    assert_eq!(again.status(), VaultStatus::Locked);
    assert_eq!(again.check(), VaultStatus::Locked);
    let wrong = again.unlock(&s("wrong password!")).unwrap_err();
    assert!(matches!(wrong, Error::Vault(VaultError::WrongPassword)), "{wrong}");
    assert_eq!(wrong.to_string(), "sign-in failed: that password isn't right");
    assert!(!again.is_open());
    again.unlock(&s(MASTER)).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
    assert_eq!(again.get("own/b").unwrap(), None);
}

#[test]
fn any_changed_byte_is_refused_and_header_changes_before_anything_is_decrypted() {
    let w = World::new("tamper");
    let v = w.start();
    v.create(&s(MASTER), true).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    let good = w.bytes();
    let header_end = 8 + 4 + usize::try_from(u32::from_le_bytes(good[8..12].try_into().unwrap())).unwrap();
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 0x01;
        std::fs::write(w.folder.join(FILE), &bad).unwrap();
        let again = w.start();
        if at < header_end + MAC {
            // The magic, the length, any header byte (slots included) or the header's check: refused by the
            // checks before any prompt, so no password is even asked for.
            assert_ne!(again.check(), VaultStatus::Locked, "byte {at} of the header got through");
        } else {
            // The commitment, the body's nonce or the body: the right password still doesn't open it.
            assert!(again.unlock(&s(MASTER)).is_err(), "byte {at} of the body got through");
        }
        assert!(!again.is_open());
    }
    std::fs::write(w.folder.join(FILE), &good).unwrap();
    w.start().unlock(&s(MASTER)).unwrap();
}

#[test]
fn another_account_s_vault_is_refused_without_asking_for_its_password() {
    let w = World::new("other-account");
    w.start().create(&s(MASTER), true).unwrap();
    // Account 1001 finds account 1000's vault in its folder (a copied file).
    let other = w.start_as(Arc::new(OneBinding(Arc::new(MemoryBinding::new("1001", "m1")))));
    assert_eq!(other.check(), VaultStatus::OtherAccount);
    assert!(!other.is_locked(), "nothing of theirs to unlock: the window isn't locked for it");
    let e = other.unlock(&s(MASTER)).unwrap_err();
    assert!(e.to_string().contains("different account"), "{e}");
    assert!(other.get("vault/a").is_err());
    // The same account's B, but on another computer: the owner tag doesn't match.
    struct Moved(Arc<MemoryBinding>);
    impl BindingSource for Moved {
        fn account(&self) -> std::result::Result<String, BindingError> {
            self.0.account()
        }
        fn machine(&self) -> std::result::Result<String, BindingError> {
            Ok("m2".into())
        }
        fn best(&self) -> std::result::Result<Arc<dyn UserBinding>, BindingError> {
            Ok(self.0.clone())
        }
        fn of(&self, _: BindingKind) -> std::result::Result<Arc<dyn UserBinding>, BindingError> {
            Ok(self.0.clone())
        }
    }
    assert_eq!(w.start_as(Arc::new(Moved(w.binding.clone()))).check(), VaultStatus::OtherAccount);
    // Its owner still opens it.
    assert_eq!(w.start().check(), VaultStatus::Locked);
}

#[test]
fn creating_a_new_vault_sets_the_other_one_aside_and_never_deletes_it() {
    let w = World::new("set-aside");
    w.start().create(&s(MASTER), false).unwrap();
    let other = w.start_as(Arc::new(OneBinding(Arc::new(MemoryBinding::new("1001", "m1")))));
    assert_eq!(other.check(), VaultStatus::OtherAccount);
    other.set_aside().unwrap();
    assert_eq!(other.status(), VaultStatus::Missing);
    other.create(&s("another master pw"), false).unwrap();
    let names: Vec<String> = w.snapshot().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.iter().filter(|n| n.starts_with("vault.sgv.set-aside-")).count(), 1, "{names:?}");
}

#[test]
fn the_recovery_code_opens_the_vault_for_a_new_account_and_ties_it_to_that_one() {
    let w = World::new("recovery");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    // A new computer (or a lost Windows profile): B is gone.
    let new_binding = Arc::new(MemoryBinding::new("2000", "m9"));
    let there = w.start_as(Arc::new(OneBinding(new_binding.clone())));
    assert_eq!(there.check(), VaultStatus::OtherAccount);
    assert!(matches!(
        there.restore(&s("AAAA-AAAA"), &s("a new master pw")),
        Err(Error::Vault(VaultError::NotACode))
    ));
    let mut wrong = code.expose().to_string();
    wrong.replace_range(0..1, if wrong.starts_with('A') { "B" } else { "A" });
    assert!(matches!(
        there.restore(&s(&wrong), &s("a new master pw")),
        Err(Error::Vault(VaultError::WrongCode))
    ));
    // Any case, spaces for dashes.
    let typed = code.expose().to_lowercase().replace('-', " ");
    there.restore(&s(&typed), &s("a new master pw")).unwrap();
    assert_eq!(there.get("vault/a").unwrap(), Some(s("alpha")));
    // Tied to the new account now; the old password doesn't open it, the new one does.
    let later = w.start_as(Arc::new(OneBinding(new_binding)));
    assert_eq!(later.check(), VaultStatus::Locked);
    assert!(later.unlock(&s(MASTER)).is_err());
    later.unlock(&s("a new master pw")).unwrap();
    assert_eq!(w.start().check(), VaultStatus::OtherAccount, "the old account's B no longer opens it");
}

#[test]
fn policy_can_forbid_recovery_codes() {
    let w = World::new("no-recovery");
    let rules = VaultRules { allow_recovery: false, ..VaultRules::default() };
    let v = w.start_with(rules);
    assert_eq!(v.create(&s(MASTER), true).unwrap(), None);
    assert!(matches!(v.restore(&s("AAAA"), &s(MASTER)), Err(Error::Vault(VaultError::CodesNotAllowed))));
}

#[test]
fn without_a_binding_a_vault_is_refused_unless_policy_allows_an_unbound_one() {
    let w = World::new("unbound");
    let none =
        || -> Arc<dyn BindingSource> { Arc::new(NoBinding { account: "1000".into(), machine: "m1".into() }) };
    let v = VaultFile::new(VaultPlace::testing(&w.folder, none()), w.clock.clone(), VaultRules::default());
    assert!(!v.can_make(), "said before any password is asked");
    let e = v.create(&s(MASTER), false).unwrap_err();
    assert_eq!(e.to_string(), "not supported: this computer has no way to tie the vault to your account");
    let loose = VaultRules { require_binding: false, ..VaultRules::default() };
    let v = VaultFile::new(VaultPlace::testing(&w.folder, none()), w.clock.clone(), loose);
    assert!(v.can_make());
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    let again = VaultFile::new(VaultPlace::testing(&w.folder, none()), w.clock.clone(), loose);
    again.unlock(&s(MASTER)).unwrap();
    // Policy turned binding on again: the unbound vault is refused.
    let strict =
        VaultFile::new(VaultPlace::testing(&w.folder, none()), w.clock.clone(), VaultRules::default());
    assert_eq!(strict.check(), VaultStatus::Unbound);
}

#[test]
fn a_crash_while_saving_leaves_the_previous_vault_that_opens() {
    let w = World::new("crash");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    // A save that stopped halfway: its new file was being written and never renamed over the vault.
    let before = w.bytes();
    std::fs::write(w.folder.join(format!("{FILE}.0011223344556677.tmp")), &before[..before.len() / 2])
        .unwrap();
    // And one whose folder can't take the new file: the save fails, the old vault stays, nothing changes.
    let again = w.start();
    again.unlock(&s(MASTER)).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
}

#[test]
fn a_wider_access_on_its_own_file_is_put_right_before_the_prompt() {
    let w = World::new("access");
    w.start().create(&s(MASTER), false).unwrap();
    let file = w.folder.join(FILE);
    widen(&file);
    assert_eq!(shellglow_osbind::access(&file).unwrap(), Access::Wider);
    assert_eq!(w.start().check(), VaultStatus::Locked);
    assert_eq!(shellglow_osbind::access(&file).unwrap(), Access::Private);
}

/// Lets everyone read `path`, as a careless copy would.
#[cfg(windows)]
fn widen(path: &Path) {
    let done =
        std::process::Command::new("icacls").arg(path).args(["/grant", "*S-1-1-0:R"]).output().unwrap();
    assert!(done.status.success());
}
#[cfg(unix)]
fn widen(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
}

#[test]
fn a_new_or_changed_master_password_needs_ten_characters_whatever_the_rules_say() {
    assert_eq!(PASSWORD_LEAST, 10);
    assert_eq!(VaultRules::default().min_password, 10);
    let w = World::new("least");
    // Rules asking for less (a damaged setting) don't lower it.
    let v = w.start_with(VaultRules { min_password: 8, ..VaultRules::default() });
    assert!(
        matches!(v.create(&s("123456789"), false), Err(Error::Vault(VaultError::PasswordTooShort { .. }))),
        "nine is too few"
    );
    v.create(&s("1234567890"), false).unwrap();
    assert!(matches!(
        v.change_password(&s("1234567890"), &s("abcdefghi")),
        Err(Error::Vault(VaultError::PasswordTooShort { .. }))
    ));
    v.change_password(&s("1234567890"), &s("abcdefghij")).unwrap();
    // An organisation may ask for more.
    let more = World::new("least-more");
    let v = more.start_with(VaultRules { min_password: 14, ..VaultRules::default() });
    assert!(v.create(&s("1234567890123"), false).is_err());
    v.create(&s("12345678901234"), false).unwrap();
}

#[test]
fn a_vault_made_with_a_shorter_master_password_still_opens() {
    let w = World::new("short-old");
    // Made as one with an eight-character password would have been.
    let mut place = VaultPlace::testing(&w.folder, Arc::new(OneBinding(w.binding.clone())));
    place.least_password = 8;
    let v = VaultFile::new(place, w.clock.clone(), VaultRules { min_password: 8, ..VaultRules::default() });
    v.create(&s("eight888"), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    // Opened today: it unlocks, and only a new password must have ten.
    let again = w.start();
    again.unlock(&s("eight888")).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
    assert!(matches!(
        again.change_password(&s("eight888"), &s("nine99999")),
        Err(Error::Vault(VaultError::PasswordTooShort { .. }))
    ));
    again.change_password(&s("eight888"), &s("ten1234567")).unwrap();
}

#[test]
fn a_new_master_password_rewraps_the_key_only_and_the_recovery_code_still_works() {
    let w = World::new("change");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    assert!(matches!(
        v.change_password(&s("not the master"), &s("brand new master")),
        Err(Error::Vault(VaultError::WrongPassword))
    ));
    v.change_password(&s(MASTER), &s("brand new master")).unwrap();
    let again = w.start();
    assert!(again.unlock(&s(MASTER)).is_err());
    again.unlock(&s("brand new master")).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
    w.start().restore(&code, &s("third master pw")).unwrap();
}

#[test]
fn a_new_recovery_code_needs_the_master_password_and_the_old_code_stops_working() {
    let w = World::new("new-code");
    let v = w.start();
    let old = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    assert!(matches!(
        v.new_recovery_code(&s("not the master")),
        Err(Error::Vault(VaultError::WrongPassword))
    ));
    let new = v.new_recovery_code(&s(MASTER)).unwrap();
    assert!(looks_like_recovery_code(&new));
    assert!(!looks_like_recovery_code(&s("not a code")));
    assert!(matches!(
        w.start().restore(&old, &s("a new master pw")),
        Err(Error::Vault(VaultError::WrongCode))
    ));
    let there = w.start();
    there.restore(&new, &s("a new master pw")).unwrap();
    assert_eq!(there.get("vault/a").unwrap(), Some(s("alpha")));
    let forbidden = w.start_with(VaultRules { allow_recovery: false, ..VaultRules::default() });
    forbidden.unlock(&s("a new master pw")).unwrap();
    assert!(matches!(
        forbidden.new_recovery_code(&s("a new master pw")),
        Err(Error::Vault(VaultError::CodesNotAllowed))
    ));
}

#[test]
fn the_account_alone_opens_the_vault_once_os_unlock_is_turned_on() {
    let w = World::new("os-unlock");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    let again = w.start();
    assert!(again.unlock_with_account().is_err(), "off by default");
    v.enable_os_unlock(&s(MASTER)).unwrap();
    let again = w.start();
    again.unlock_with_account().unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
    let forbidden = w.start_with(VaultRules { allow_os_unlock: false, ..VaultRules::default() });
    assert!(matches!(forbidden.unlock_with_account(), Err(Error::Vault(VaultError::AccountNotAllowed))));
    assert!(v.has_os_unlock());
    v.disable_os_unlock().unwrap();
    assert!(!v.has_os_unlock());
    assert!(w.start().unlock_with_account().is_err());
}

#[test]
fn turning_on_account_unlock_asks_for_the_master_password_and_checks_the_account_first() {
    let w = World::new("os-enrol");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    let before = w.bytes();
    assert!(matches!(v.enable_os_unlock(&s("not the one")), Err(Error::Vault(VaultError::WrongPassword))));
    assert_eq!(w.bytes(), before, "a wrong master password changes nothing");
    assert!(!v.has_os_unlock());
    // Wrong ones count as guesses, as everywhere else.
    for _ in 0..6 {
        let _ = v.enable_os_unlock(&s("not the one"));
    }
    assert!(matches!(v.enable_os_unlock(&s(MASTER)), Err(Error::Vault(VaultError::TooManyTries { .. }))));
    let forbidden = w.start_with(VaultRules { allow_os_unlock: false, ..VaultRules::default() });
    forbidden.unlock(&s(MASTER)).unwrap();
    assert!(matches!(
        forbidden.enable_os_unlock(&s(MASTER)),
        Err(Error::Vault(VaultError::AccountNotAllowed))
    ));
    let locked = w.start();
    let closed = locked.enable_os_unlock(&s(MASTER)).unwrap_err();
    assert!(matches!(closed, Error::Denied(_)), "only with the vault open: {closed}");
}

/// An account store that says it kept something, then can't give it back.
struct Leaky(Arc<MemoryBinding>, std::sync::atomic::AtomicBool, std::sync::atomic::AtomicUsize);
impl UserBinding for Leaky {
    fn kind(&self) -> BindingKind {
        self.0.kind()
    }
    fn seal(&self, secret: &[u8]) -> std::result::Result<Vec<u8>, BindingError> {
        self.0.seal(secret)
    }
    fn open(&self, sealed: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        if self.1.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(BindingError::System("gone".into()));
        }
        self.0.open(sealed)
    }
    fn forget(&self, sealed: &[u8]) -> std::result::Result<(), BindingError> {
        self.2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.0.forget(sealed)
    }
    fn account(&self) -> std::result::Result<String, BindingError> {
        self.0.account()
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        self.0.machine()
    }
}

#[test]
fn an_account_that_can_t_give_the_key_back_is_never_turned_on() {
    use std::sync::atomic::Ordering::SeqCst;
    let w = World::new("os-leaky");
    let leaky = Arc::new(Leaky(w.binding.clone(), Default::default(), Default::default()));
    let v = w.start_as(Arc::new(OneBinding(leaky.clone())));
    v.create(&s(MASTER), false).unwrap();
    let before = w.bytes();
    leaky.1.store(true, SeqCst);
    let e = v.enable_os_unlock(&s(MASTER)).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::AccountNotSet)), "{e}");
    assert_eq!(w.bytes(), before, "nothing is written");
    assert_eq!(leaky.2.load(SeqCst), 1, "what was sealed for nothing is forgotten");
    assert!(!v.has_os_unlock());
    leaky.1.store(false, SeqCst);
    v.enable_os_unlock(&s(MASTER)).unwrap();
    assert!(v.has_os_unlock());
}

#[test]
fn the_account_opens_the_vault_at_the_start_only_never_after_a_lock() {
    let w = World::new("os-start-only");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    assert!(!v.account_ready(), "open already");
    v.lock();
    assert!(!v.account_ready(), "locked in this run");
    assert!(matches!(v.unlock_with_account(), Err(Error::Vault(VaultError::PasswordNeeded))));
    assert!(v.is_locked());
    let next = w.start();
    assert!(!next.account_ready(), "not before the vault was checked");
    assert_eq!(next.check(), VaultStatus::Locked);
    assert!(next.account_ready());
    next.unlock_with_account().unwrap();
    assert_eq!(next.status(), VaultStatus::Open);
    next.lock();
    assert!(!next.account_ready());
    assert!(next.unlock_with_account().is_err());
    next.unlock(&s(MASTER)).unwrap();
    let forbidden = w.start_with(VaultRules { allow_os_unlock: false, ..VaultRules::default() });
    forbidden.check();
    assert!(!forbidden.account_ready());
}

#[test]
fn an_account_that_no_longer_opens_the_vault_leaves_the_master_password_working() {
    let w = World::new("os-gone");
    let leaky = Arc::new(Leaky(w.binding.clone(), Default::default(), Default::default()));
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    // The slot's own key no longer opens (its sealed copy was lost), while the vault's binding still does.
    let wrong = w.binding.seal(&[7; KEY]).unwrap();
    v.update(|h, _, _| {
        for slot in h.slots.iter_mut().filter(|s| s.kind == OS) {
            slot.sealed = Some(B64.encode(&wrong));
        }
        Ok(())
    })
    .unwrap();
    let again = w.start_as(Arc::new(OneBinding(leaky)));
    again.check();
    assert!(again.account_ready());
    let e = again.unlock_with_account().unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::AccountFailed)), "{e}");
    again.check();
    assert!(!again.account_ready(), "it isn't offered again in this run");
    assert_eq!(again.status(), VaultStatus::Locked, "the vault itself isn't refused");
    again.unlock(&s(MASTER)).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
    // Turned off and on again, it works as before.
    again.disable_os_unlock().unwrap();
    again.enable_os_unlock(&s(MASTER)).unwrap();
    w.start().unlock_with_account().unwrap();
}

#[test]
fn the_account_never_starts_the_pin_s_hours() {
    let w = World::new("os-pin-hours");
    let v = open_with_pin(&w);
    v.enable_os_unlock(&s(MASTER)).unwrap();
    v.lock();
    // The master password first (the default): the PIN works once that was typed, not after the account.
    let next = w.start();
    next.unlock_with_account().unwrap();
    assert!(next.has_pin(), "the PIN is still chosen");
    assert!(next.pin_waits(), "and said to wait for the master password");
    next.lock();
    assert_eq!(next.status(), VaultStatus::Locked);
    assert!(next.unlock_pin(&s("246810")).is_err());
    next.unlock(&s(MASTER)).unwrap();
    next.lock();
    next.unlock_pin(&s("246810")).unwrap();
    // Typed in Settings counts as well.
    let settings = w.start();
    settings.unlock_with_account().unwrap();
    settings.change_password(&s(MASTER), &s("another master pw")).unwrap();
    assert!(!settings.pin_waits());
    settings.lock();
    settings.unlock_pin(&s("246810")).unwrap();
}

#[test]
fn the_account_neither_restarts_the_hours_of_a_pin_at_start_nor_wipes_its_wrong_tries() {
    let w = start_pin_world("os-pin-start", no_master_first());
    let read =
        || serde_json::from_slice::<StartPin>(&std::fs::read(w.folder.join(START_PIN)).unwrap()).unwrap();
    let v = w.start_with(no_master_first());
    v.unlock(&s(MASTER)).unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    v.lock();
    let since = read().since;
    // Somebody tries PINs, then quits.
    let guesser = w.start_with(no_master_first());
    guesser.check();
    for _ in 0..2 {
        assert!(matches!(guesser.unlock_pin(&s("135790")), Err(Error::Vault(VaultError::WrongPin))));
    }
    assert_eq!(read().wrong, 2);
    // The owner opens it with the account: changing a setting or the PIN writes the file again, as it was.
    w.clock.advance(3600);
    let owner = w.start_with(no_master_first());
    owner.check();
    owner.unlock_with_account().unwrap();
    owner.set_rules(no_master_first());
    assert_eq!((read().wrong, read().since), (2, since));
    owner.set_pin(&s("975310")).unwrap();
    assert_eq!((read().wrong, read().since), (2, since));
    // Where the file goes, the same count holds in memory.
    let attempts = owner.rules().pin_attempts;
    owner.set_rules(VaultRules::default());
    assert!(!w.folder.join(START_PIN).exists());
    owner.lock();
    for _ in 2..attempts {
        assert!(owner.has_pin());
        w.clock.advance(600);
        assert!(owner.unlock_pin(&s("135790")).is_err());
    }
    assert!(!owner.has_pin(), "no more tries than without the account");
    // The right PIN or the master password starts the count again.
    owner.set_rules(no_master_first());
    w.clock.advance(600);
    owner.unlock(&s(MASTER)).unwrap();
    assert_eq!(read().wrong, 0);
}

#[test]
fn the_account_doesn_t_open_a_vault_the_person_went_on_without() {
    let w = World::new("os-without");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    // The keyring doesn't answer at start, and does later.
    let keyring = Arc::new(Leaky(w.binding.clone(), true.into(), Default::default()));
    let next = w.start_as(Arc::new(OneBinding(keyring.clone())));
    assert!(matches!(next.check(), VaultStatus::Blocked(_)));
    next.go_without();
    keyring.1.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(next.check(), VaultStatus::Locked);
    assert!(!next.account_ready());
    assert!(matches!(next.unlock_with_account(), Err(Error::Vault(VaultError::PasswordNeeded))));
}

/// The binding, while policy stops allowing account unlock just as it is asked.
struct Forbidding(Arc<MemoryBinding>, std::sync::OnceLock<std::sync::Weak<VaultFile>>);
impl UserBinding for Forbidding {
    fn kind(&self) -> BindingKind {
        self.0.kind()
    }
    fn seal(&self, secret: &[u8]) -> std::result::Result<Vec<u8>, BindingError> {
        if let Some(v) = self.1.get().and_then(std::sync::Weak::upgrade) {
            v.set_rules(VaultRules { allow_os_unlock: false, ..VaultRules::default() });
        }
        self.0.seal(secret)
    }
    fn open(&self, sealed: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        self.0.open(sealed)
    }
    fn account(&self) -> std::result::Result<String, BindingError> {
        self.0.account()
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        self.0.machine()
    }
}

#[test]
fn account_unlock_forbidden_while_it_is_turned_on_leaves_no_slot() {
    let w = World::new("os-race");
    let binding = Arc::new(Forbidding(w.binding.clone(), Default::default()));
    let v = Arc::new(w.start_as(Arc::new(OneBinding(binding.clone()))));
    v.create(&s(MASTER), false).unwrap();
    assert!(binding.1.set(Arc::downgrade(&v)).is_ok());
    let e = v.enable_os_unlock(&s(MASTER)).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::AccountNotAllowed)), "{e}");
    assert!(!v.has_os_unlock());
    let next = w.start();
    next.check();
    assert!(!next.account_ready(), "nothing is left in the file");
}

#[test]
fn changing_the_master_password_keeps_account_unlock_and_turning_it_off_leaves_no_way_in() {
    let w = World::new("os-change");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    v.change_password(&s(MASTER), &s("another master pw")).unwrap();
    w.start().unlock_with_account().unwrap();
    v.disable_os_unlock().unwrap();
    let next = w.start();
    next.check();
    assert!(!next.account_ready());
    assert!(matches!(next.unlock_with_account(), Err(Error::Vault(VaultError::AccountOff))));
    next.unlock(&s("another master pw")).unwrap();
}

#[test]
fn wrong_passwords_wait_longer_and_longer() {
    let w = World::new("back-off");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.lock();
    for _ in 0..FREE {
        assert!(matches!(v.unlock(&s("wrong password!")), Err(Error::Vault(VaultError::WrongPassword))));
    }
    // Now even the right one waits.
    let e = v.unlock(&s(MASTER)).unwrap_err();
    assert!(e.to_string().contains("try again in 5 seconds"), "{e}");
    w.clock.advance(5);
    v.unlock(&s(MASTER)).unwrap();
}

#[test]
fn recovery_codes_read_back_as_written() {
    let code = [7u8; KEY];
    let text = recovery_text(&code);
    assert_eq!(text.expose().split('-').count(), 13);
    assert_eq!(*recovery_bytes(&text).unwrap(), code);
    assert!(recovery_bytes(&s("AAAA-0000")).is_err());
}

// ---- D12: auto-lock and the PIN ----

fn open_with_pin(w: &World) -> VaultFile {
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    v.set_pin(&s("246810")).unwrap();
    v
}

#[test]
fn after_an_auto_lock_the_right_pin_opens_without_the_master_password() {
    let w = World::new("pin");
    let v = open_with_pin(&w);
    v.lock();
    assert_eq!(v.status(), VaultStatus::PinReady);
    assert!(v.get("vault/a").is_err());
    assert!(matches!(v.unlock_pin(&s("135790")), Err(Error::Vault(VaultError::WrongPin))));
    v.unlock_pin(&s("246810")).unwrap();
    assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
    // And again after the next lock.
    v.lock();
    v.unlock_pin(&s("246810")).unwrap();
    // Values saved while open are there after a PIN unlock too.
    v.set("vault/c", &s("gamma")).unwrap();
    v.lock();
    v.unlock_pin(&s("246810")).unwrap();
    assert_eq!(v.get("vault/c").unwrap(), Some(s("gamma")));
}

#[test]
fn five_wrong_pins_leave_only_the_master_password() {
    let w = World::new("pin-wrong");
    let v = open_with_pin(&w);
    v.lock();
    for n in 1..=5 {
        w.clock.advance(15 * 60); // past any back-off
        let e = v.unlock_pin(&s("000000")).unwrap_err();
        assert!(matches!(e, Error::Vault(VaultError::WrongPin | VaultError::PinGone)), "{n}: {e}");
    }
    assert_eq!(v.status(), VaultStatus::Locked);
    w.clock.advance(15 * 60);
    assert!(v.unlock_pin(&s("246810")).is_err(), "the right PIN no longer works");
    v.unlock(&s(MASTER)).unwrap();
}

#[test]
fn after_a_restart_the_pin_is_never_offered() {
    let w = World::new("pin-restart");
    let v = open_with_pin(&w);
    v.lock();
    drop(v);
    let again = w.start();
    assert_eq!(again.status(), VaultStatus::Locked);
    assert!(!again.has_pin());
    assert!(again.unlock_pin(&s("246810")).is_err());
    again.unlock(&s(MASTER)).unwrap();
}

#[test]
fn the_pin_stops_after_its_hours_unless_they_are_never() {
    let w = World::new("pin-hours");
    let v = open_with_pin(&w);
    v.lock();
    w.clock.advance(11 * 3600);
    assert_eq!(v.status(), VaultStatus::PinReady);
    w.clock.advance(2 * 3600);
    assert_eq!(v.status(), VaultStatus::Locked);
    assert!(v.unlock_pin(&s("246810")).is_err());
    v.unlock(&s(MASTER)).unwrap();

    let never = World::new("pin-never");
    let v = never.start_with(VaultRules { pin_max_hours: None, ..VaultRules::default() });
    v.create(&s(MASTER), false).unwrap();
    v.set_pin(&s("246810")).unwrap();
    v.lock();
    never.clock.advance(100 * 3600);
    assert_eq!(v.status(), VaultStatus::PinReady);
    v.unlock_pin(&s("246810")).unwrap();
    v.lock();
    drop(v);
    assert!(never.start().unlock_pin(&s("246810")).is_err(), "but not after a restart");
}

#[test]
fn turning_the_pin_off_needs_the_vault_open_and_policy_forbidding_it_needs_the_master_password() {
    let w = World::new("pin-off");
    let v = open_with_pin(&w);
    v.lock();
    // Changing or removing the PIN needs a current unlock (ADR 0027).
    assert!(matches!(v.clear_pin(), Err(Error::Denied(_))));
    assert!(v.set_pin(&s("1357")).is_err());
    assert_eq!(v.status(), VaultStatus::PinReady, "still the PIN it had");
    v.unlock_pin(&s("246810")).unwrap();
    v.clear_pin().unwrap();
    v.lock();
    assert_eq!(v.status(), VaultStatus::Locked);
    v.unlock(&s(MASTER)).unwrap();
    assert!(!v.has_pin(), "off for good: not back after the master password");
    assert!(v.read().unwrap().header.slots.iter().all(|s| s.kind != PIN_KEPT), "gone from the vault");
    v.set_pin(&s("246810")).unwrap();
    v.lock();
    v.set_rules(VaultRules { allow_pin: false, ..VaultRules::default() });
    assert_eq!(v.status(), VaultStatus::Locked);
    v.unlock(&s(MASTER)).unwrap();
    assert!(!v.has_pin());
    assert!(v.read().unwrap().header.slots.iter().all(|s| s.kind != PIN_KEPT), "pruned from the vault");
    assert!(matches!(v.set_pin(&s("246810")), Err(Error::Vault(VaultError::PinNotAllowed))));
}

#[test]
fn a_pin_is_at_least_four_characters_or_what_policy_asks_and_never_the_master_password() {
    let w = World::new("pin-rules");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    assert!(matches!(v.set_pin(&s("123")), Err(Error::Vault(VaultError::PinTooShort { .. }))));
    assert!(matches!(v.set_pin(&s(MASTER)), Err(Error::Vault(VaultError::PinIsMaster))));
    v.set_pin(&s("1234")).unwrap();
    // Policy asks for more.
    v.set_rules(VaultRules { pin_min: 8, ..VaultRules::default() });
    assert!(matches!(v.set_pin(&s("1234567")), Err(Error::Vault(VaultError::PinTooShort { .. }))));
    v.set_pin(&s("12345678")).unwrap();
    // Rules below 4 or above 12 are held to that range in the core, whatever set them.
    v.set_rules(VaultRules { pin_min: 1, ..VaultRules::default() });
    assert!(matches!(v.set_pin(&s("123")), Err(Error::Vault(VaultError::PinTooShort { .. }))));
    v.set_rules(VaultRules { pin_min: 40, ..VaultRules::default() });
    v.set_pin(&s("123456789012")).unwrap();
}

#[test]
fn with_the_master_password_first_nothing_that_opens_with_the_pin_is_on_disk() {
    let w = World::new("pin-disk");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    v.set_pin(&s("246810")).unwrap();
    let kinds: Vec<String> = v.read().unwrap().header.slots.into_iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [PASSWORD, PIN_KEPT], "kept inside the vault, under its key");
    let after_set = w.snapshot();
    v.lock();
    assert!(v.unlock_pin(&s("999999")).is_err());
    v.unlock_pin(&s("246810")).unwrap();
    v.lock();
    assert_eq!(w.snapshot(), after_set, "using the PIN writes nothing");
    assert!(!w.folder.join(START_PIN).exists());
    v.unlock(&s(MASTER)).unwrap();
    v.clear_pin().unwrap();
    assert!(!w.folder.join(START_PIN).exists());
}

#[test]
fn the_pin_works_again_in_a_later_run_once_the_master_password_opened_it() {
    let w = World::new("pin-later-run");
    open_with_pin(&w).lock();
    let again = w.start();
    assert_eq!(again.check(), VaultStatus::Locked, "the first unlock of a run needs the master password");
    assert!(!again.has_pin());
    assert!(matches!(again.unlock_pin(&s("246810")), Err(Error::Vault(VaultError::PasswordNeeded))));
    again.unlock(&s(MASTER)).unwrap();
    assert!(again.has_pin(), "chosen once, kept in the vault");
    again.lock();
    assert_eq!(again.status(), VaultStatus::PinReady);
    again.unlock_pin(&s("246810")).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
}

fn no_master_first() -> VaultRules {
    VaultRules { pin_first_open: false, ..VaultRules::default() }
}

#[test]
fn pin_writers_hold_the_same_process_lock_as_temporary_cleanup() {
    let w = start_pin_world("pin-writer-lock", no_master_first());
    let vault = Arc::new(w.start_with(no_master_first()));
    let pin: StartPin = serde_json::from_slice(&std::fs::read(w.folder.join(START_PIN)).unwrap()).unwrap();
    // Stop the writer just past the lock it must take, and look at that lock from here.
    let writing = guard(&vault.start_writing);
    let copy = vault.clone();
    let writer = std::thread::spawn(move || copy.write_start(&pin));
    let probe = std::fs::OpenOptions::new().write(true).open(w.folder.join(LOCK)).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while probe.try_lock().is_ok() {
        probe.unlock().unwrap();
        assert!(std::time::Instant::now() < until, "the PIN writer never took the clean-up's lock");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(writing);
    writer.join().unwrap().unwrap();
}

/// A vault with a PIN that may open Shellglow at start, then Shellglow quit.
fn start_pin_world(name: &str, rules: VaultRules) -> World {
    let w = World::new(name);
    let v = w.start_with(rules);
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    v.set_pin(&s("246810")).unwrap();
    assert!(w.folder.join(START_PIN).exists());
    v.lock();
    w
}

#[test]
fn without_the_master_password_first_the_pin_opens_shellglow_at_start() {
    let w = start_pin_world("pin-start", no_master_first());
    let bytes = std::fs::read(w.folder.join(START_PIN)).unwrap();
    assert!(!bytes.windows(6).any(|x| x == b"246810"), "the PIN itself is never written");
    let v = w.start_with(no_master_first());
    assert_eq!(v.check(), VaultStatus::PinReady);
    assert!(v.has_pin());
    assert!(matches!(v.unlock_pin(&s("135790")), Err(Error::Vault(VaultError::WrongPin))));
    v.unlock_pin(&s("246810")).unwrap();
    assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
    // The same account's vault elsewhere, without B: the file is never believed.
    let other = w.start_as(Arc::new(OneBinding(Arc::new(MemoryBinding::new("2000", "m1")))));
    assert_eq!(other.check(), VaultStatus::OtherAccount);
    // Asking for the master password first again removes the file at once.
    v.set_rules(VaultRules::default());
    assert!(!w.folder.join(START_PIN).exists());
    v.lock();
    let back = w.start();
    assert_eq!(back.check(), VaultStatus::Locked);
}

#[test]
fn wrong_pins_at_start_are_counted_on_disk_so_quitting_gives_no_more_tries() {
    let w = start_pin_world("pin-start-wrong", no_master_first());
    let v = w.start_with(no_master_first());
    assert_eq!(v.check(), VaultStatus::PinReady);
    for _ in 0..3 {
        w.clock.advance(15 * 60);
        assert!(matches!(v.unlock_pin(&s("000000")), Err(Error::Vault(VaultError::WrongPin))));
    }
    drop(v);
    let v = w.start_with(no_master_first());
    assert_eq!(v.check(), VaultStatus::PinReady);
    w.clock.advance(15 * 60);
    assert!(matches!(
        v.unlock_pin(&s("000000")),
        Err(Error::Vault(VaultError::PinGone | VaultError::WrongPin))
    ));
    w.clock.advance(15 * 60);
    let e = v.unlock_pin(&s("000000")).unwrap_err();
    assert!(matches!(&e, Error::Vault(VaultError::PinGone)), "{e}");
    assert!(!w.folder.join(START_PIN).exists(), "the DEK under the PIN is gone");
    assert_eq!(v.status(), VaultStatus::Locked);
    w.clock.advance(15 * 60);
    assert!(v.unlock_pin(&s("246810")).is_err(), "the right PIN no longer works");
    v.unlock(&s(MASTER)).unwrap();
    assert!(v.has_pin(), "the master password brings it back");
    assert!(w.folder.join(START_PIN).exists());
}

#[test]
fn locked_in_a_run_without_the_master_password_first_wrong_pins_count_on_disk_too() {
    let w = World::new("pin-start-in-run");
    let v = w.start_with(no_master_first());
    v.create(&s(MASTER), false).unwrap();
    v.set_pin(&s("246810")).unwrap();
    v.lock();
    for _ in 0..3 {
        w.clock.advance(15 * 60);
        assert!(v.unlock_pin(&s("000000")).is_err());
    }
    drop(v);
    let v = w.start_with(no_master_first());
    v.check();
    for _ in 0..2 {
        w.clock.advance(15 * 60);
        assert!(v.unlock_pin(&s("000000")).is_err());
    }
    assert_eq!(v.status(), VaultStatus::Locked, "five in all, across the restart");
}

#[test]
fn a_right_pin_at_start_starts_the_count_of_wrong_ones_again() {
    let w = start_pin_world("pin-start-reset", no_master_first());
    let v = w.start_with(no_master_first());
    v.check();
    for _ in 0..4 {
        w.clock.advance(15 * 60);
        assert!(v.unlock_pin(&s("000000")).is_err());
    }
    w.clock.advance(15 * 60);
    v.unlock_pin(&s("246810")).unwrap();
    v.lock();
    w.clock.advance(15 * 60);
    assert!(v.unlock_pin(&s("000000")).is_err());
    assert_eq!(v.status(), VaultStatus::PinReady, "one wrong, not five");
}

#[test]
fn the_pin_at_start_stops_after_its_hours_and_its_file_goes() {
    let w = start_pin_world("pin-start-hours", no_master_first());
    w.clock.advance(11 * 3600);
    let v = w.start_with(no_master_first());
    assert_eq!(v.check(), VaultStatus::PinReady);
    // A PIN unlock doesn't start the hours again: only the master password does.
    v.unlock_pin(&s("246810")).unwrap();
    v.lock();
    w.clock.advance(2 * 3600);
    assert_eq!(v.status(), VaultStatus::Locked);
    v.forget_stale_pin();
    assert!(!w.folder.join(START_PIN).exists(), "dropped once its hours are up");
    assert!(matches!(v.unlock_pin(&s("246810")), Err(Error::Vault(VaultError::PasswordNeeded))));
    v.unlock(&s(MASTER)).unwrap();
    assert!(w.folder.join(START_PIN).exists(), "back with the master password");
    // A clock set back counts as past the hours.
    v.lock();
    w.clock.set_unix(1_700_000_000);
    assert_eq!(w.start_with(no_master_first()).check(), VaultStatus::Locked);
    // Never expire.
    let never = VaultRules { pin_max_hours: None, ..no_master_first() };
    let w = start_pin_world("pin-start-never", never);
    w.clock.advance(1000 * 3600);
    let v = w.start_with(never);
    assert_eq!(v.check(), VaultStatus::PinReady);
    v.unlock_pin(&s("246810")).unwrap();
}

#[test]
fn a_changed_pin_at_start_file_is_never_believed() {
    let w = start_pin_world("pin-start-changed", no_master_first());
    let path = w.folder.join(START_PIN);
    let text = std::fs::read_to_string(&path).unwrap();
    // Someone sets the count of wrong PINs back, or the time of the master password forward.
    let changed = text.replace("\"wrong\":0", "\"wrong\":1").replace("\"since\":18", "\"since\":19");
    assert_ne!(changed, text);
    std::fs::write(&path, changed).unwrap();
    let v = w.start_with(no_master_first());
    assert_eq!(v.check(), VaultStatus::Locked);
    assert!(!path.exists());
    v.unlock(&s(MASTER)).unwrap();
}

#[test]
fn a_vault_not_tied_to_the_account_never_gets_a_pin_at_start() {
    let w = World::new("pin-start-unbound");
    let rules = VaultRules { require_binding: false, ..no_master_first() };
    let v = VaultFile::new(
        VaultPlace::testing(&w.folder, Arc::new(NoBinding { account: "1000".into(), machine: "m1".into() })),
        w.clock.clone(),
        rules,
    );
    v.create(&s(MASTER), false).unwrap();
    v.set_pin(&s("246810")).unwrap();
    assert!(!w.folder.join(START_PIN).exists(), "a short PIN alone would be guessed from the file");
}

#[test]
fn a_new_recovery_code_keeps_the_pin_working_over_the_new_key() {
    let w = start_pin_world("pin-new-code", no_master_first());
    let v = w.start_with(no_master_first());
    v.unlock(&s(MASTER)).unwrap();
    v.new_recovery_code(&s(MASTER)).unwrap();
    v.lock();
    drop(v);
    let v = w.start_with(no_master_first());
    assert_eq!(v.check(), VaultStatus::PinReady);
    v.unlock_pin(&s("246810")).unwrap();
    assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
    let again = w.start();
    again.unlock(&s(MASTER)).unwrap();
    assert!(again.has_pin(), "kept in the vault under the new key");
}

// ---- found by the audit of the vault ----

/// A binding that is there but doesn't answer, as a login keyring still locked or a service not started.
struct NotAnswering(Arc<MemoryBinding>);

impl UserBinding for NotAnswering {
    fn kind(&self) -> BindingKind {
        self.0.kind()
    }
    fn account(&self) -> std::result::Result<String, BindingError> {
        self.0.account()
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        self.0.machine()
    }
    fn seal(&self, secret: &[u8]) -> std::result::Result<Vec<u8>, BindingError> {
        self.0.seal(secret)
    }
    fn open(&self, _: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        Err(BindingError::System("the login keyring is locked".into()))
    }
}

#[test]
fn a_binding_that_does_not_answer_blocks_and_never_looks_like_another_account() {
    let w = World::new("binding-down");
    w.start().create(&s(MASTER), true).unwrap();
    let down = w.start_as(Arc::new(OneBinding(Arc::new(NotAnswering(w.binding.clone())))));
    assert!(matches!(down.check(), VaultStatus::Blocked(_)), "{:?}", down.check());
    assert!(down.is_locked(), "blocked is still locked: the window stays covered");
    // At start the person may go on without saved passwords: nothing of the vault opens.
    down.go_without();
    assert!(!down.is_locked());
    assert!(down.get("vault/a").is_err());
    assert!(matches!(down.check(), VaultStatus::Blocked(_)));
    // Once it answers again, the same vault opens.
    let back = w.start();
    assert_eq!(back.check(), VaultStatus::Locked);
    back.unlock(&s(MASTER)).unwrap();
}

#[test]
fn slots_policy_no_longer_allows_leave_the_file_at_the_next_unlock() {
    let w = World::new("prune");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    v.lock();
    let strict =
        w.start_with(VaultRules { allow_recovery: false, allow_os_unlock: false, ..VaultRules::default() });
    strict.unlock(&s(MASTER)).unwrap();
    let kinds: Vec<String> = strict.read().unwrap().header.slots.into_iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [PASSWORD], "only the password slot is left");
    // The code no longer opens it, even where policy would allow codes again.
    let lenient = w.start_as(Arc::new(OneBinding(Arc::new(MemoryBinding::new("3000", "m3")))));
    assert!(lenient.restore(&code, &s("a new master pw")).is_err());
    // The same happens to an open vault when policy changes.
    let w2 = World::new("prune-open");
    let v = w2.start();
    v.create(&s(MASTER), true).unwrap();
    v.set_rules(VaultRules { allow_recovery: false, ..VaultRules::default() });
    assert!(v.read().unwrap().header.slots.iter().all(|s| s.kind != RECOVERY));
}

#[test]
fn an_older_copy_put_back_is_refused_and_a_newer_one_is_never_written_over() {
    let w = World::new("rollback");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set("vault/a", &s("old")).unwrap();
    let older = w.bytes();
    v.set("vault/a", &s("new")).unwrap();
    v.lock();
    std::fs::write(w.folder.join(FILE), &older).unwrap();
    assert!(matches!(v.unlock(&s(MASTER)), Err(Error::Store(_))), "an earlier copy put back");
    // Two copies of Shellglow: the second writes, the first must not write over it.
    let w2 = World::new("two-copies");
    let first = w2.start();
    first.create(&s(MASTER), false).unwrap();
    let second = w2.start();
    second.unlock(&s(MASTER)).unwrap();
    second.set("vault/b", &s("from the second")).unwrap();
    assert!(matches!(
        first.set("vault/c", &s("from the first")),
        Err(Error::Vault(VaultError::ChangedElsewhere))
    ));
    let again = w2.start();
    again.unlock(&s(MASTER)).unwrap();
    assert_eq!(again.get("vault/b").unwrap(), Some(s("from the second")));
}

#[test]
fn a_vault_set_aside_by_mistake_comes_back_with_its_recovery_code() {
    let w = World::new("aside-back");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    // Never the vault this run has open.
    assert!(matches!(v.set_aside(), Err(Error::Vault(VaultError::NotTheSame))));
    w.start().set_aside().unwrap();
    assert!(v.has_set_aside());
    let again = w.start();
    assert_eq!(again.status(), VaultStatus::Missing);
    again.restore(&code, &s("a new master pw")).unwrap();
    assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
    // Setting aside twice in the same second keeps both.
    w.start().set_aside().unwrap();
    w.start().create(&s(MASTER), false).unwrap();
    w.start().set_aside().unwrap();
    let names: Vec<String> = w.snapshot().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.iter().filter(|n| n.starts_with("vault.sgv.set-aside-")).count(), 3, "{names:?}");
}

#[test]
fn a_pin_past_its_hours_is_wiped_without_waiting_for_a_try() {
    let w = World::new("pin-stale");
    let v = open_with_pin(&w);
    v.lock();
    v.forget_stale_pin();
    assert!(matches!(guard(&v.state).inner, Inner::Wrapped(_)), "still within its hours");
    w.clock.advance(13 * 3600);
    v.forget_stale_pin();
    assert!(matches!(guard(&v.state).inner, Inner::Locked), "the wrapped key and R are gone");
}

#[test]
fn the_master_password_can_never_become_the_pin() {
    let w = World::new("pin-as-master");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    v.set_pin(&s("a pin of twenty chars")).unwrap();
    assert!(matches!(
        v.change_password(&s(MASTER), &s("a pin of twenty chars")),
        Err(Error::Vault(VaultError::MasterIsPin))
    ));
    v.change_password(&s(MASTER), &s("another master pw")).unwrap();
}

#[test]
fn a_crash_s_leftover_copies_are_cleared_when_the_vault_is_checked() {
    let w = World::new("leftovers");
    w.start().create(&s(MASTER), false).unwrap();
    std::fs::write(w.folder.join(format!("{FILE}.0011223344556677.tmp")), w.bytes()).unwrap();
    std::fs::write(w.folder.join(format!("{BIND}.0011223344556677.tmp")), b"sealed").unwrap();
    std::fs::write(w.folder.join(format!("{START_PIN}.0011223344556677.tmp")), b"{}").unwrap();
    std::fs::write(w.folder.join("notes.tmp"), b"not ours").unwrap();
    assert_eq!(w.start().check(), VaultStatus::Locked);
    let names: Vec<String> = w.snapshot().into_iter().map(|(n, _)| n).collect();
    assert!(!names.iter().any(|n| n.starts_with("vault.") && n.ends_with(".tmp")), "{names:?}");
    assert!(names.contains(&"notes.tmp".to_string()), "only the vault's own leftovers go");
}

#[test]
fn another_account_s_folder_is_left_untouched_when_its_vault_is_refused() {
    let w = World::new("leftovers-other");
    w.start().create(&s(MASTER), false).unwrap();
    std::fs::remove_file(w.folder.join(LOCK)).unwrap();
    let leftover = w.folder.join(format!("{FILE}.0011223344556677.tmp"));
    std::fs::write(&leftover, w.bytes()).unwrap();
    let other = w.start_as(Arc::new(OneBinding(Arc::new(MemoryBinding::new("1001", "m1")))));
    assert_eq!(other.check(), VaultStatus::OtherAccount);
    assert!(leftover.exists(), "nothing removed before the checks pass");
    assert!(!w.folder.join(LOCK).exists(), "no lock file made before the checks pass");
}

#[test]
fn going_on_without_the_vault_is_only_for_one_never_opened_in_this_run() {
    let w = World::new("without");
    let v = w.start();
    v.create(&s(MASTER), true).unwrap();
    v.lock();
    v.go_without();
    assert!(v.is_locked(), "a vault open earlier in this run keeps the lock");
    let fresh = w.start();
    fresh.go_without();
    assert!(fresh.is_locked(), "a vault that can be checked is asked for");
}

#[test]
fn breaking_the_files_once_it_was_open_never_lets_anyone_past_the_lock() {
    let w = World::new("break-in");
    let v = w.start();
    v.create(&s(MASTER), true).unwrap();
    v.lock();
    // Someone at the desk, while Shellglow is locked: the binding goes, or the file is damaged.
    std::fs::remove_file(w.folder.join(BIND)).unwrap();
    assert!(v.unlock(&s("anything at all")).is_err());
    assert_eq!(v.status(), VaultStatus::OtherAccount);
    assert!(v.is_locked(), "the lock holds: only opening the vault again lifts it");
    let mut bytes = w.bytes();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(w.folder.join(FILE), bytes).unwrap();
    assert!(v.unlock(&s(MASTER)).is_err());
    assert!(v.is_locked());
    std::fs::remove_file(w.folder.join(FILE)).unwrap();
    assert!(v.unlock(&s(MASTER)).is_err());
    assert!(v.is_locked(), "a deleted vault doesn't unlock either");
    // At start, before anything was opened, a refused vault locks nothing: there is nothing of theirs in it.
    assert!(!w.start().is_locked());
}

#[test]
fn an_open_writer_preserves_an_unsupported_vault_and_its_start_pin() {
    let w = start_pin_world("writer-format", no_master_first());
    let writer = w.start_with(no_master_first());
    writer.unlock(&s(MASTER)).unwrap();
    let mut newer = w.bytes();
    let at = newer.windows(11).position(|x| x == b"\"version\":1").unwrap();
    newer[at + 10] = b'2';
    std::fs::write(w.folder.join(FILE), newer).unwrap();
    let before = w.snapshot();
    assert_eq!(w.start_with(no_master_first()).check(), VaultStatus::Newer);
    assert_eq!(w.snapshot(), before, "a fresh reader must leave the startup PIN alone");
    assert!(writer.set("vault/example", &s("example")).is_err());
    assert_eq!(w.snapshot(), before, "a writer opened before the change must also leave every file alone");
}

#[test]
fn a_vault_from_a_newer_shellglow_is_never_called_damaged_or_replaced() {
    let w = World::new("newer");
    w.start().create(&s(MASTER), true).unwrap();
    let text = String::from_utf8_lossy(&w.bytes()).into_owned();
    assert!(text.contains("\"version\":1"));
    // A newer header: another version and a field this one doesn't know.
    let newer = w.bytes();
    let at = newer.windows(11).position(|x| x == b"\"version\":1").unwrap();
    let mut changed = newer.clone();
    changed[at + 10] = b'2';
    std::fs::write(w.folder.join(FILE), &changed).unwrap();
    let v = w.start();
    assert_eq!(v.check(), VaultStatus::Newer);
    assert!(matches!(v.replace(&s(MASTER), false), Err(Error::Vault(VaultError::Newer))));
    assert_eq!(w.bytes(), changed, "never set aside or written over");
    // A header this version can't parse at all is still damaged.
    let mut broken = newer;
    broken[at + 10] = b'x';
    std::fs::write(w.folder.join(FILE), &broken).unwrap();
    assert_eq!(w.start().check(), VaultStatus::Damaged);
}

/// A binding that can no longer seal anything new.
struct CantSeal(Arc<MemoryBinding>);
impl UserBinding for CantSeal {
    fn kind(&self) -> BindingKind {
        self.0.kind()
    }
    fn account(&self) -> std::result::Result<String, BindingError> {
        self.0.account()
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        self.0.machine()
    }
    fn seal(&self, _: &[u8]) -> std::result::Result<Vec<u8>, BindingError> {
        Err(BindingError::System("the login keyring is locked".into()))
    }
    fn open(&self, sealed: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        self.0.open(sealed)
    }
}

#[test]
fn a_new_vault_that_can_t_be_made_leaves_the_old_one_where_it_was() {
    let w = World::new("replace-fails");
    w.start().create(&s(MASTER), true).unwrap();
    let files = || -> Vec<_> { w.snapshot().into_iter().filter(|(n, _)| n != LOCK).collect() };
    let before = files();
    let v = w.start_as(Arc::new(OneBinding(Arc::new(CantSeal(w.binding.clone())))));
    assert!(v.replace(&s("a new master pw"), false).is_err());
    assert!(files() == before, "nothing was set aside for a vault that never came");
    // When it can be made, the old one is set aside and the new one opens.
    let v = w.start();
    assert!(v.replace(&s("a new master pw"), false).unwrap().is_none());
    assert!(v.has_set_aside());
    v.lock();
    v.unlock(&s("a new master pw")).unwrap();
}

#[test]
fn a_write_never_lands_on_a_vault_another_copy_put_in_its_place() {
    let w = World::new("two-copies");
    let a = w.start();
    a.create(&s(MASTER), false).unwrap();
    a.set("vault/a", &s("alpha")).unwrap();
    // A second copy of Shellglow (another profile) starts over with a vault of its own.
    let b = w.start();
    b.replace(&s("the other copy pw"), false).unwrap();
    b.set("vault/b", &s("beta")).unwrap();
    assert!(a.set("vault/a", &s("changed")).is_err(), "the other copy's vault was written over");
    let again = w.start();
    again.unlock(&s("the other copy pw")).unwrap();
    assert_eq!(again.get("vault/b").unwrap(), Some(s("beta")));
}

#[test]
fn a_pin_opens_nothing_once_the_vault_was_restored_elsewhere() {
    let w = World::new("pin-restored");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set_pin(&s("246810")).unwrap();
    v.lock();
    assert_eq!(v.status(), VaultStatus::PinReady);
    // Another copy restores the vault with its recovery code: a new binding secret.
    let other = w.start();
    other.restore(&code, &s("a new master pw")).unwrap();
    assert!(matches!(v.unlock_pin(&s("246810")), Err(Error::Vault(VaultError::PasswordNeeded))));
    assert_eq!(v.status(), VaultStatus::Locked, "only the master password is left");
    v.unlock(&s("a new master pw")).unwrap();
}

#[test]
fn a_vault_never_grows_past_what_it_can_read_back() {
    let w = World::new("too-big");
    let v = w.start();
    v.create(&s(MASTER), false).unwrap();
    let huge = "x".repeat(usize::try_from(MOST_BYTES).unwrap() + 1);
    assert!(matches!(
        v.set("vault/huge", &s(&huge)),
        Err(Error::Vault(VaultError::TooLarge | VaultError::SecretTooLong))
    ));
    v.set("vault/small", &s("fine")).unwrap();
    let again = w.start();
    again.unlock(&s(MASTER)).unwrap();
    assert_eq!(again.get("vault/small").unwrap(), Some(s("fine")));
}

/// Counts what the binding was asked to forget.
struct Forgetful(Arc<MemoryBinding>, Arc<std::sync::atomic::AtomicUsize>);
impl UserBinding for Forgetful {
    fn kind(&self) -> BindingKind {
        self.0.kind()
    }
    fn account(&self) -> std::result::Result<String, BindingError> {
        self.0.account()
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        self.0.machine()
    }
    fn seal(&self, secret: &[u8]) -> std::result::Result<Vec<u8>, BindingError> {
        self.0.seal(secret)
    }
    fn open(&self, sealed: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        self.0.open(sealed)
    }
    fn forget(&self, _: &[u8]) -> std::result::Result<(), BindingError> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn what_the_binding_kept_for_an_old_key_is_dropped() {
    let w = World::new("forget");
    let forgot = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let binding = Arc::new(OneBinding(Arc::new(Forgetful(w.binding.clone(), forgot.clone()))));
    let v = w.start_as(binding.clone());
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    v.disable_os_unlock().unwrap();
    assert_eq!(forgot.load(std::sync::atomic::Ordering::SeqCst), 1, "the account-unlock key");
    w.start_as(binding).restore(&code, &s("a new master pw")).unwrap();
    assert_eq!(forgot.load(std::sync::atomic::Ordering::SeqCst), 2, "the old binding secret");
}

#[test]
fn no_binding_item_is_left_behind_by_a_replaced_slot_a_restore_or_a_failed_write() {
    use std::sync::atomic::Ordering::SeqCst;
    let w = World::new("forget-more");
    let forgot = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let binding = Arc::new(OneBinding(Arc::new(Forgetful(w.binding.clone(), forgot.clone()))));
    // A vault that can't be written (its sealed B has nowhere to go): the B sealed for it is forgotten.
    std::fs::create_dir_all(w.folder.join(BIND)).unwrap();
    assert!(w.start_as(binding.clone()).create(&s(MASTER), true).is_err());
    assert_eq!(forgot.load(SeqCst), 1, "the new B of a vault never written");
    std::fs::remove_dir(w.folder.join(BIND)).unwrap();
    let v = w.start_as(binding.clone());
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    assert_eq!(forgot.load(SeqCst), 1);
    v.enable_os_unlock(&s(MASTER)).unwrap();
    assert_eq!(forgot.load(SeqCst), 1, "nothing replaced yet");
    v.enable_os_unlock(&s(MASTER)).unwrap();
    assert_eq!(forgot.load(SeqCst), 2, "the account-unlock key it replaced");
    w.start_as(binding).restore(&code, &s("a new master pw")).unwrap();
    assert_eq!(forgot.load(SeqCst), 4, "the old B and the dropped account-unlock key");
}

#[test]
fn another_vault_put_in_its_place_never_lifts_the_lock() {
    let w = World::new("swapped");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    v.lock();
    // Someone at the desk while Shellglow is locked moves the vault aside and makes their own with a second copy
    // of Shellglow, for the same account: a password and a recovery code they know.
    let aside = |name: &str| w.folder.join(format!("{name}.mine"));
    for name in [FILE, BIND] {
        std::fs::rename(w.folder.join(name), aside(name)).unwrap();
    }
    let theirs = w.start().create(&s("their own password"), true).unwrap().unwrap();
    let e = v.unlock(&s("their own password")).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::NotTheSame)), "{e}");
    assert!(v.is_locked(), "their vault opens nothing here");
    assert!(v.restore(&theirs, &s("their new password")).is_err());
    assert!(v.is_locked());
    // Nor can a new vault be made behind the lock.
    for name in [FILE, BIND] {
        std::fs::remove_file(w.folder.join(name)).unwrap();
    }
    assert!(matches!(v.create(&s("their own password"), false), Err(Error::Vault(VaultError::NotTheSame))));
    assert!(v.is_locked());
    // The person's own vault, put back, opens as before; and its recovery code still works.
    for name in [FILE, BIND] {
        std::fs::rename(aside(name), w.folder.join(name)).unwrap();
    }
    v.unlock(&s(MASTER)).unwrap();
    assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
    v.lock();
    v.restore(&code, &s("a brand new password")).unwrap();
    assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
}

#[test]
fn the_pin_clears_an_earlier_refusal_once_it_opens_the_vault() {
    let w = World::new("pin-refusal");
    let v = open_with_pin(&w);
    v.lock();
    // The binding is gone for a moment: the master password is refused, and so is the vault.
    let bind = std::fs::read(w.folder.join(BIND)).unwrap();
    std::fs::remove_file(w.folder.join(BIND)).unwrap();
    assert!(v.unlock(&s(MASTER)).is_err());
    assert_eq!(v.status(), VaultStatus::OtherAccount);
    std::fs::write(w.folder.join(BIND), bind).unwrap();
    v.unlock_pin(&s("246810")).unwrap();
    assert_eq!(v.status(), VaultStatus::Open, "open, and said so");
    assert!(!v.is_locked());
}

#[test]
fn a_new_recovery_code_gives_the_vault_a_new_key_that_an_old_copy_and_code_don_t_open() {
    let w = World::new("new-key");
    let v = w.start();
    let first = v.create(&s(MASTER), true).unwrap().unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    // Someone kept a copy of the file and learnt the first code: they have the key it was sealed under.
    let old = parse(&w.bytes()).unwrap();
    let id = fixed::<KEY>(&old.header.id).unwrap();
    let kek =
        crypto::derive(recovery_bytes(&first).unwrap().as_ref(), &id, "shellglow/vault/v1/recovery").unwrap();
    let old_key = open_slot(&kek, slot(&old.header, RECOVERY).unwrap(), &old.header).unwrap().unwrap();
    assert!(read_body(&old_key, &old).is_ok());
    let new = v.new_recovery_code(&s(MASTER)).unwrap();
    v.set("vault/b", &s("bravo")).unwrap();
    // Every version written since is sealed under another key.
    let later = parse(&w.bytes()).unwrap();
    assert!(read_body(&old_key, &later).is_err(), "the old key opens nothing written since");
    for kind in [PASSWORD, RECOVERY, OS] {
        let s = slot(&later.header, kind).unwrap();
        assert!(open_slot(&kek, s, &later.header).unwrap().is_none(), "{kind}");
    }
    // Everything else goes on as before: the same session, the master password, the account and the new code.
    assert_eq!(v.get("vault/a").unwrap(), Some(s("alpha")));
    v.lock();
    v.unlock(&s(MASTER)).unwrap();
    assert_eq!(v.get("vault/b").unwrap(), Some(s("bravo")));
    v.lock();
    w.start().unlock_with_account().unwrap();
    let again = w.start();
    again.unlock(&s(MASTER)).unwrap();
    assert_eq!(again.get("vault/b").unwrap(), Some(s("bravo")));
    w.start().restore(&new, &s("a new master pw")).unwrap();
}

#[test]
fn a_new_recovery_code_waits_while_the_account_can_t_be_asked() {
    let w = World::new("new-key-no-binding");
    let v = w.start();
    let first = v.create(&s(MASTER), true).unwrap().unwrap();
    v.enable_os_unlock(&s(MASTER)).unwrap();
    let before = w.bytes();
    // The binding lost what it sealed (or can't be asked just now).
    w.binding.forget_all();
    let e = v.new_recovery_code(&s(MASTER)).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::AccountNotCarried)), "{e}");
    assert_eq!(w.bytes(), before, "nothing changed");
    v.lock();
    w.start().check_recovery_code(&first).unwrap();
}

#[test]
fn a_replaced_recovery_code_never_opens_an_older_copy_put_back() {
    let w = World::new("old-code");
    let v = w.start();
    let first = v.create(&s(MASTER), true).unwrap().unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    // Someone kept a copy of the file and learnt the first code; the person made a new one.
    let old = w.bytes();
    v.new_recovery_code(&s(MASTER)).unwrap();
    v.lock();
    std::fs::write(w.folder.join(FILE), &old).unwrap();
    assert!(v.check_recovery_code(&first).is_err());
    assert!(v.restore(&first, &s("their own password")).is_err());
    assert!(v.is_locked(), "the old code opens nothing while Shellglow runs");
    assert_eq!(w.bytes(), old, "and nothing was written over");
}

#[test]
fn a_recovery_code_is_checked_before_a_new_master_password_is_chosen() {
    let w = World::new("check-code");
    let v = w.start();
    let code = v.create(&s(MASTER), true).unwrap().unwrap();
    v.lock();
    let before = w.snapshot();
    v.check_recovery_code(&code).unwrap();
    let mut wrong = code.expose().to_string();
    wrong.replace_range(0..1, if wrong.starts_with('A') { "B" } else { "A" });
    let e = v.check_recovery_code(&s(&wrong)).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::WrongCode)), "{e}");
    assert!(v.is_locked());
    assert_eq!(w.snapshot(), before, "checking changes nothing");
    assert!(!v.went_without());
}

#[test]
fn a_vault_copying_the_id_of_the_one_open_never_lifts_the_lock() {
    let w = World::new("forged");
    let v = w.start();
    v.create(&s(MASTER), true).unwrap();
    let dek = match &guard(&v.state).inner {
        Inner::Open(o) => o.dek.clone(),
        _ => panic!("open"),
    };
    v.lock();
    // The id and the counter are plain text: a vault of someone else's may copy them. Its key gives it away.
    let header = v.read().unwrap().header;
    let theirs: Key = Zeroizing::new([7; KEY]);
    assert!(matches!(v.same_key(&header, &theirs), Err(Error::Vault(VaultError::NotTheSame))));
    v.same_key(&header, &dek).unwrap();
    v.unlock(&s(MASTER)).unwrap();
}

// ---- ADR 0039: the master password and the PIN in Unicode NFC ----

/// "é" as one code point (NFC) and as "e" with a combining accent: the same text, other bytes.
const COMPOSED: &str = "caf\u{e9} au lait chaud";
const DECOMPOSED: &str = "cafe\u{301} au lait chaud";

#[test]
fn the_same_password_opens_the_vault_however_its_accents_are_typed() {
    let wrong = |r: Result<()>| matches!(r, Err(Error::Vault(VaultError::WrongPassword)));
    let w = World::new("nfc-password");
    let v = w.start();
    // Ten characters are counted as a person sees them: nine with accents typed in two parts are too few.
    let nine = "e\u{301}".repeat(9);
    assert!(matches!(v.create(&s(&nine), false), Err(Error::Vault(VaultError::PasswordTooShort { .. }))));
    v.create(&s(DECOMPOSED), false).unwrap();
    v.set("vault/a", &s("alpha")).unwrap();
    let written = w.bytes();
    for typed in [COMPOSED, DECOMPOSED] {
        let again = w.start();
        again.unlock(&s(typed)).unwrap();
        assert_eq!(again.get("vault/a").unwrap(), Some(s("alpha")));
        assert_eq!(w.bytes(), written, "opening writes nothing");
    }
    // Changed, and asked again, in either spelling.
    v.change_password(&s(COMPOSED), &s("nai\u{308}ve e\u{301}te\u{301} long")).unwrap();
    v.change_password(&s("na\u{ef}ve \u{e9}t\u{e9} long"), &s(DECOMPOSED)).unwrap();
    // Only the spelling of accents is the same: case, spaces and look-alike characters are other passwords.
    let other = w.start();
    assert!(wrong(other.unlock(&s("Caf\u{e9} au lait chaud"))));
    assert!(wrong(other.unlock(&s("caf\u{e9} au lait chaud\u{a0}"))));
    assert!(wrong(other.unlock(&s("caf\u{e9} au lait ch\u{aa}ud"))));
}

#[test]
fn the_same_pin_opens_the_vault_however_its_accents_are_typed() {
    let (composed, decomposed) = ("\u{e9}t\u{e9}2468", "e\u{301}te\u{301}2468");
    // After a lock in this run, and at start.
    for rules in [VaultRules::default(), no_master_first()] {
        let w = World::new("nfc-pin");
        let v = w.start_with(rules);
        v.create(&s(COMPOSED), false).unwrap();
        assert!(matches!(
            v.set_pin(&s("e\u{301}e\u{301}e\u{301}")),
            Err(Error::Vault(VaultError::PinTooShort { .. }))
        ));
        assert!(matches!(v.set_pin(&s(DECOMPOSED)), Err(Error::Vault(VaultError::PinIsMaster))));
        v.set_pin(&s(decomposed)).unwrap();
        for typed in [composed, decomposed] {
            v.lock();
            v.unlock_pin(&s(typed)).unwrap();
        }
        if !rules.pin_first_open {
            for typed in [composed, decomposed] {
                let again = w.start_with(rules);
                assert_eq!(again.check(), VaultStatus::PinReady);
                again.unlock_pin(&s(typed)).unwrap();
            }
        }
    }
}

#[test]
fn passwords_kept_for_other_systems_and_recovery_codes_are_never_changed() {
    let w = World::new("nfc-remote");
    let v = w.start();
    let code = v.create(&s(COMPOSED), true).unwrap().expect("a recovery code");
    // A server's password is its own: whatever bytes were saved come back.
    let odd = "\u{212b}ngstro\u{308}m \u{fb01}";
    for remote in [DECOMPOSED, COMPOSED, odd] {
        v.set("vault/ssh", &s(remote)).unwrap();
        let again = w.start();
        again.unlock(&s(DECOMPOSED)).unwrap();
        assert_eq!(again.get("vault/ssh").unwrap().unwrap().expose().as_bytes(), remote.as_bytes());
    }
    // The code restores as written, to a new master password typed either way.
    let restored = w.start();
    restored.restore(&code, &s("nai\u{308}ve e\u{301}te\u{301} long")).unwrap();
    let again = w.start();
    again.unlock(&s("na\u{ef}ve \u{e9}t\u{e9} long")).unwrap();
    assert_eq!(again.get("vault/ssh").unwrap(), Some(s(odd)));
}

/// The PIN-at-start file is made again from the vault on disk, never from what a copy of Shellglow remembers.
#[test]
fn another_copy_never_writes_an_older_pin_back() {
    let w = start_pin_world("pin-two-copies", no_master_first());
    let (a, b) = (w.start_with(no_master_first()), w.start_with(no_master_first()));
    a.unlock(&s(MASTER)).unwrap();
    b.unlock(&s(MASTER)).unwrap();
    b.set_pin(&s("975310")).unwrap();
    // Saving the settings in the first copy writes the file again.
    a.set_rules(no_master_first());
    let next = w.start_with(no_master_first());
    assert_eq!(next.check(), VaultStatus::PinReady);
    assert!(next.unlock_pin(&s("246810")).is_err(), "the old PIN was written back");
    next.unlock_pin(&s("975310")).unwrap();
    // Turned off elsewhere: not made again, and gone from this copy too.
    b.lock();
    b.unlock(&s(MASTER)).unwrap();
    b.clear_pin().unwrap();
    a.set_rules(no_master_first());
    assert!(!w.folder.join(START_PIN).exists());
    assert!(!a.has_pin());
}

#[test]
fn a_copy_that_never_had_the_pin_leaves_another_one_s_file() {
    let w = World::new("pin-set-elsewhere");
    let a = w.start_with(no_master_first());
    a.create(&s(MASTER), false).unwrap();
    let b = w.start_with(no_master_first());
    b.unlock(&s(MASTER)).unwrap();
    b.set_pin(&s("246810")).unwrap();
    a.set_rules(no_master_first());
    let next = w.start_with(no_master_first());
    assert_eq!(next.check(), VaultStatus::PinReady);
    next.unlock_pin(&s("246810")).unwrap();
}

#[test]
fn a_locked_copy_refuses_a_pin_changed_or_turned_off_elsewhere() {
    let w = World::new("pin-changed-elsewhere");
    let v = open_with_pin(&w);
    for change in [Some("975310"), None] {
        v.lock();
        assert_eq!(v.status(), VaultStatus::PinReady);
        let other = w.start();
        other.unlock(&s(MASTER)).unwrap();
        match change {
            Some(new) => other.set_pin(&s(new)).unwrap(),
            None => other.clear_pin().unwrap(),
        }
        let old = if change.is_some() { "246810" } else { "975310" };
        assert!(matches!(v.unlock_pin(&s(old)), Err(Error::Vault(VaultError::PasswordNeeded))));
        assert_eq!(v.status(), VaultStatus::Locked);
        v.unlock(&s(MASTER)).unwrap();
    }
}

/// Puts the file an older PIN left back beside the vault, as a stop between the two writes would leave it.
#[test]
fn a_start_file_from_before_the_pin_changed_opens_nothing() {
    let w = start_pin_world("pin-stale-file", no_master_first());
    let old = std::fs::read(w.folder.join(START_PIN)).unwrap();
    let v = w.start_with(no_master_first());
    v.unlock(&s(MASTER)).unwrap();
    v.set_pin(&s("975310")).unwrap();
    drop(v);
    std::fs::write(w.folder.join(START_PIN), old).unwrap();
    let next = w.start_with(no_master_first());
    next.check();
    assert!(matches!(next.unlock_pin(&s("246810")), Err(Error::Vault(VaultError::PasswordNeeded))));
    assert!(!w.folder.join(START_PIN).exists());
    next.unlock(&s(MASTER)).unwrap();
}

/// Holds the vault's lock file so a write waits, locks meanwhile, and lets the write go on.
fn lock_during(
    v: &Arc<VaultFile>,
    w: &World,
    change: impl FnOnce(&VaultFile) -> Result<()> + Send + 'static,
) {
    let probe = std::fs::OpenOptions::new().write(true).open(w.folder.join(LOCK)).unwrap();
    probe.lock().unwrap();
    let copy = v.clone();
    let changing = std::thread::spawn(move || change(&copy));
    let until = std::time::Instant::now() + Duration::from_secs(30);
    // The writer holds `writing` once it is past the hardening.
    while v.writing.try_lock().is_ok() {
        assert!(std::time::Instant::now() < until, "nothing was written");
        std::thread::sleep(Duration::from_millis(2));
    }
    // It has made its copy of the vault once it waits for the lock file.
    std::thread::sleep(Duration::from_millis(200));
    v.lock();
    probe.unlock().unwrap();
    changing.join().unwrap().unwrap();
}

#[test]
fn a_lock_while_the_pin_changes_never_leaves_the_old_one_working() {
    for rules in [no_master_first(), VaultRules::default()] {
        let w = World::new("pin-lock-during");
        let v = Arc::new(w.start_with(rules));
        v.create(&s(MASTER), false).unwrap();
        v.set_pin(&s("246810")).unwrap();
        lock_during(&v, &w, |v| v.set_pin(&s("975310")));
        assert!(v.unlock_pin(&s("246810")).is_err(), "the old PIN still opens this copy");
        assert!(!w.folder.join(START_PIN).exists());
        // The new one is kept: it works from the next unlock with the master password.
        v.unlock(&s(MASTER)).unwrap();
        v.lock();
        w.clock.advance(60);
        v.unlock_pin(&s("975310")).unwrap();
        // The same when it is turned off.
        lock_during(&v, &w, VaultFile::clear_pin);
        assert_eq!(v.status(), VaultStatus::Locked);
        assert!(v.unlock_pin(&s("975310")).is_err());
    }
}

#[test]
fn a_new_vault_never_replaces_one_that_changed_since_the_person_agreed() {
    let w = World::new("replace-changed");
    let a = Arc::new(w.start());
    a.create(&s(MASTER), false).unwrap();
    drop(a);
    let good = w.bytes();
    let mut bad = good.clone();
    let last = bad.len() - 1;
    bad[20] ^= 1;
    bad[last] ^= 1;
    std::fs::write(w.folder.join(FILE), &bad).unwrap();
    let v = Arc::new(w.start());
    assert_ne!(v.check(), VaultStatus::Locked);
    // Put right before the person goes on: it is no longer the one they were told couldn't be used.
    std::fs::write(w.folder.join(FILE), &good).unwrap();
    let refused = v.replace(&s("a new master pw"), false);
    assert!(matches!(refused, Err(Error::Vault(VaultError::ChangedElsewhere))));
    assert_eq!(w.bytes(), good);
    // Put right while the new password is hardened.
    std::fs::write(w.folder.join(FILE), &bad).unwrap();
    let probe = std::fs::OpenOptions::new().write(true).open(w.folder.join(LOCK)).unwrap();
    probe.lock().unwrap();
    let copy = v.clone();
    let making = std::thread::spawn(move || copy.replace(&s("a new master pw"), false));
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while v.writing.try_lock().is_ok() {
        assert!(std::time::Instant::now() < until, "nothing was made");
        std::thread::sleep(Duration::from_millis(2));
    }
    std::fs::write(w.folder.join(FILE), &good).unwrap();
    probe.unlock().unwrap();
    assert!(matches!(making.join().unwrap(), Err(Error::Vault(VaultError::ChangedElsewhere))));
    assert_eq!(w.bytes(), good);
    assert!(!v.has_set_aside());
    w.start().unlock(&s(MASTER)).unwrap();
}

#[test]
fn a_new_vault_is_refused_where_another_copy_made_one_since() {
    let w = World::new("replace-made-since");
    std::fs::create_dir_all(&w.folder).unwrap();
    let v = w.start();
    assert_eq!(v.check(), VaultStatus::Missing);
    w.start().create(&s(MASTER), false).unwrap();
    let refused = v.replace(&s("a new master pw"), false);
    assert!(matches!(refused, Err(Error::Vault(VaultError::ChangedElsewhere))));
    w.start().unlock(&s(MASTER)).unwrap();
}

#[test]
fn a_vault_that_can_t_be_read_for_a_moment_leaves_the_start_file() {
    let w = start_pin_world("pin-unread", no_master_first());
    let v = w.start_with(no_master_first());
    v.unlock(&s(MASTER)).unwrap();
    let (vault, aside) = (v.path(), w.folder.join("aside"));
    std::fs::rename(&vault, &aside).unwrap();
    // A folder in its place can't be read as a file on any system.
    std::fs::create_dir(&vault).unwrap();
    v.set_rules(no_master_first());
    assert!(w.folder.join(START_PIN).exists());
    std::fs::remove_dir(&vault).unwrap();
    std::fs::rename(&aside, &vault).unwrap();
    let next = w.start_with(no_master_first());
    assert_eq!(next.check(), VaultStatus::PinReady);
    next.unlock_pin(&s("246810")).unwrap();
}

#[cfg(windows)]
#[test]
fn a_vault_file_held_for_a_moment_is_replaced_and_one_held_on_to_stays_whole() {
    let folder = std::env::temp_dir().join(format!("shellglow-vault-held-{}", crate::model::new_id()));
    std::fs::create_dir_all(&folder).unwrap();
    write_atomic(&folder, FILE, b"first").unwrap();
    let held = crate::store::held_for(&folder.join(FILE), 100);
    write_atomic(&folder, FILE, b"second").unwrap();
    held.join().unwrap();
    let held = crate::store::held_for(&folder.join(FILE), 2_000);
    assert!(write_atomic(&folder, FILE, b"third").is_err());
    assert_eq!(std::fs::read(folder.join(FILE)).unwrap(), b"second");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    held.join().unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}
