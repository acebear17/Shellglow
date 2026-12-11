// SPDX-License-Identifier: GPL-3.0-only
//! The acceptance tests of ADR 0035 (Unicode input) and ADR 0036 (the move away from 0.1.0's files).
//!
//! `tests/fixtures/vault-0.1.0/` was written by the v0.1.0 code itself: a master password and a PIN typed
//! decomposed (a letter and a combining mark), a recovery code, one entry and a PIN-at-start file. All of it is
//! made up. Its binding keeps B in the sealed bytes, after `fixture:`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)] // Tests: a failure is the finding.

use super::*;
use crate::access::clock::ManualClock;
use shellglow_osbind::{OneBinding, UserBinding};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::SeqCst};
use vaultmove::{NEW, RETIRE};

const OLD_PASSWORD: &str = "legacy cafe\u{301} master";
const OLD_PASSWORD_NFC: &str = "legacy caf\u{e9} master";
const OLD_PIN: &str = "e\u{301}246";
const OLD_PIN_NFC: &str = "\u{e9}246";

const FIXTURES: [(&str, &[u8]); 3] = [
    (FILE, include_bytes!("../../tests/fixtures/vault-0.1.0/vault.sgv")),
    (BIND, include_bytes!("../../tests/fixtures/vault-0.1.0/vault.bind")),
    (START_PIN, include_bytes!("../../tests/fixtures/vault-0.1.0/vault.pin")),
];
const CODE: &str = include_str!("../../tests/fixtures/vault-0.1.0/recovery-code.txt");

/// What the binding does when asked to seal.
const FRESH: u8 = 0;
/// The same bytes every time, as an item both vaults would share.
const SHARED: u8 = 1;
/// Nothing can be sealed.
const REFUSES: u8 = 2;

#[derive(Default)]
struct Fixture {
    seals: AtomicUsize,
    mode: AtomicU8,
    forgotten: Mutex<Vec<Vec<u8>>>,
    /// Nothing kept can be forgotten, as with a locked keyring.
    locked: std::sync::atomic::AtomicBool,
    /// Done once, when something is next sealed or forgotten: what else happens while a vault is at work.
    on_seal: Then,
    on_forget: Then,
}

type Then = Mutex<Option<Box<dyn FnOnce() + Send + Sync>>>;

fn now(then: &Then) {
    let then = then.lock().unwrap().take();
    if let Some(then) = then {
        then();
    }
}

impl UserBinding for Fixture {
    fn kind(&self) -> BindingKind {
        BindingKind::Memory
    }
    fn account(&self) -> std::result::Result<String, BindingError> {
        Ok("1000".into())
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        Ok("m1".into())
    }
    fn seal(&self, secret: &[u8]) -> std::result::Result<Vec<u8>, BindingError> {
        now(&self.on_seal);
        let n = self.seals.fetch_add(1, SeqCst);
        let mark = match self.mode.load(SeqCst) {
            REFUSES => return Err(BindingError::System("refused".into())),
            SHARED => "fixture:".to_string(),
            FRESH => format!("fixture-{n}:"),
            _ => return Err(BindingError::Unavailable),
        };
        Ok([mark.as_bytes(), secret].concat())
    }
    fn open(&self, sealed: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        let at = sealed.iter().position(|b| *b == b':').ok_or(BindingError::OtherAccount)?;
        if !sealed.starts_with(b"fixture") {
            return Err(BindingError::OtherAccount);
        }
        Ok(Zeroizing::new(sealed[at + 1..].to_vec()))
    }
    fn forget(&self, sealed: &[u8]) -> std::result::Result<(), BindingError> {
        now(&self.on_forget);
        if self.locked.load(SeqCst) {
            return Err(BindingError::System("locked".into()));
        }
        self.forgotten.lock().unwrap().push(sealed.to_vec());
        Ok(())
    }
}

struct Old {
    folder: PathBuf,
    clock: Arc<ManualClock>,
    binding: Arc<Fixture>,
}

impl Drop for Old {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn s(v: &str) -> Secret {
    Secret::new(v)
}

fn at_start() -> VaultRules {
    VaultRules { pin_first_open: false, ..VaultRules::default() }
}

impl Old {
    /// A folder as 0.1.0 left it.
    fn new(name: &str) -> Self {
        let old = Self::empty(name);
        std::fs::create_dir_all(&old.folder).unwrap();
        old.write_old_files();
        old
    }
    fn empty(name: &str) -> Self {
        Self {
            folder: std::env::temp_dir().join(format!("shellglow-move-{name}-{}", crate::model::new_id())),
            clock: Arc::new(ManualClock::new(1_800_000_000)),
            binding: Arc::new(Fixture::default()),
        }
    }
    fn write_old_files(&self) {
        for (name, bytes) in FIXTURES {
            std::fs::write(self.folder.join(name), bytes).unwrap();
        }
    }
    fn start_with(&self, rules: VaultRules) -> VaultFile {
        let place = VaultPlace::testing(&self.folder, Arc::new(OneBinding(self.binding.clone())));
        let vault = VaultFile::new(place, self.clock.clone(), rules);
        vault.check();
        vault
    }
    fn start(&self) -> VaultFile {
        self.start_with(at_start())
    }
    fn open(&self) -> VaultFile {
        let v = self.start();
        v.unlock(&s(OLD_PASSWORD)).unwrap();
        v
    }
    fn new_dir(&self) -> PathBuf {
        self.folder.join(NEW)
    }
    /// Every file under the folder, lock files aside.
    fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        fn walk(root: &Path, at: &Path, all: &mut Vec<(String, Vec<u8>)>) {
            for e in std::fs::read_dir(at).unwrap().map(|e| e.unwrap()) {
                if e.path().is_dir() {
                    walk(root, &e.path(), all);
                } else if e.file_name() != LOCK {
                    let name = e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                    all.push((name, std::fs::read(e.path()).unwrap()));
                }
            }
        }
        let mut all = Vec::new();
        walk(&self.folder, &self.folder, &mut all);
        all.sort();
        all
    }
    fn names(&self) -> Vec<String> {
        self.snapshot().into_iter().map(|(n, _)| n).collect()
    }
    fn header(&self, dir: &Path) -> Header {
        read_file(&dir.join(FILE)).unwrap().header
    }
    /// The old place holds only the marker a 0.1.0 reader refuses; the vault is in its own folder.
    fn assert_moved(&self) {
        assert_eq!(self.names(), ["v2/vault.bind", "v2/vault.sgv", "vault.sgv"].map(String::from).to_vec());
        assert!(is_marker(&self.folder.join(FILE)));
        assert_eq!(self.header(&self.new_dir()).version, VERSION);
    }
}

fn slots_json(h: &Header, kind: &str) -> String {
    serde_json::to_string(slot(h, kind).unwrap()).unwrap()
}

// ---- ADR 0035 ----

#[test]
fn a_0_1_0_vault_keeps_its_exact_password_and_pin_and_is_left_where_it_is() {
    let old = Old::new("exact");
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::PinReady);
    assert!(
        matches!(v.unlock_pin(&s(OLD_PIN_NFC)), Err(Error::Vault(VaultError::WrongPin))),
        "never normalised"
    );
    v.unlock_pin(&s(OLD_PIN)).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    drop(v);
    let v = old.start();
    assert!(
        matches!(v.unlock(&s(OLD_PASSWORD_NFC)), Err(Error::Vault(VaultError::WrongPassword))),
        "never normalised"
    );
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    // Saving and a new recovery code leave it a version 1 vault under the same rules.
    v.set("vault/more", &s("more")).unwrap();
    v.new_recovery_code(&s(OLD_PASSWORD)).unwrap();
    assert_eq!(old.header(&old.folder).version, LEGACY);
    assert!(!old.new_dir().exists());
    let raw: serde_json::Value =
        serde_json::from_slice(&read_file(&old.folder.join(FILE)).unwrap().raw).unwrap();
    assert!(raw.get("password_nfc").is_none(), "{raw}");
    old.start().unlock_pin(&s(OLD_PIN)).unwrap();
}

#[test]
fn newly_chosen_credentials_are_the_same_however_they_are_typed() {
    let w = Old::empty("nfc");
    let v = w.start();
    // Ten code points typed, nine characters: the length is counted after NFC.
    assert!(matches!(
        v.create(&s("cafe\u{301} 1234"), false),
        Err(Error::Vault(VaultError::PasswordTooShort { .. }))
    ));
    v.create(&s("cafe\u{301} 12345"), false).unwrap();
    assert!(w.header(&w.new_dir()).password_nfc);
    for typed in ["caf\u{e9} 12345", "cafe\u{301} 12345"] {
        w.start().unlock(&s(typed)).unwrap();
    }
    // Case, spaces and compatibility forms stay apart.
    for typed in ["Caf\u{e9} 12345", "caf\u{e9} 12345 ", "caf\u{e9} \u{ff11}2345", "cafe 12345"] {
        let again = w.start();
        assert!(matches!(again.unlock(&s(typed)), Err(Error::Vault(VaultError::WrongPassword))), "{typed:?}");
    }
    // Four code points, but three characters once composed: too short for a PIN.
    assert!(matches!(v.set_pin(&s("e\u{301}12")), Err(Error::Vault(VaultError::PinTooShort { .. }))));
    assert!(
        matches!(v.set_pin(&s("cafe\u{301} 12345")), Err(Error::Vault(VaultError::PinIsMaster))),
        "the master password"
    );
    v.set_pin(&s(OLD_PIN)).unwrap();
    let again = w.start();
    again.unlock_pin(&s(OLD_PIN_NFC)).unwrap();
    again.lock();
    again.unlock_pin(&s(OLD_PIN)).unwrap();
    // After a lock in memory too (the master password first).
    let first = w.start_with(VaultRules::default());
    first.unlock(&s("caf\u{e9} 12345")).unwrap();
    first.lock();
    first.unlock_pin(&s(OLD_PIN_NFC)).unwrap();
    first.lock();
    first.unlock_pin(&s(OLD_PIN)).unwrap();
}

#[test]
fn a_legacy_password_typed_either_way_can_t_become_the_pin() {
    let old = Old::new("pin-is-password");
    let v = old.open();
    let before = old.snapshot();
    for typed in [OLD_PASSWORD, OLD_PASSWORD_NFC] {
        assert!(matches!(v.set_pin(&s(typed)), Err(Error::Vault(VaultError::PinIsMaster))), "{typed:?}");
    }
    assert_eq!(old.snapshot(), before, "a refusal moves nothing");
    // Nor a PIN the new master password, however it is typed.
    v.set_pin(&s("long pin \u{e9} here")).unwrap();
    let again = v.change_password(&s(OLD_PASSWORD), &s("long pin e\u{301} here"));
    assert!(matches!(again, Err(Error::Vault(VaultError::MasterIsPin))));
}

// ---- ADR 0036 ----

#[test]
fn a_new_pin_moves_the_vault_and_leaves_the_password_exactly_as_it_was() {
    let old = Old::new("pin-change");
    let v = old.open();
    let was = old.header(&old.folder);
    assert!(v.moves_on_new_credential());
    v.set_pin(&s("n\u{303}e\u{301}w pin")).unwrap();
    assert!(!v.moves_on_new_credential());
    let now = old.header(&old.new_dir());
    assert_eq!(slots_json(&now, PASSWORD), slots_json(&was, PASSWORD));
    assert_eq!(slots_json(&now, RECOVERY), slots_json(&was, RECOVERY));
    assert_eq!((&now.id, now.password_nfc), (&was.id, false));
    assert!(old.new_dir().join(START_PIN).exists());
    assert!(!old.folder.join(START_PIN).exists() && !old.folder.join(BIND).exists());
    assert!(!old.new_dir().join(RETIRE).exists());
    v.set("vault/after", &s("after")).unwrap();

    let v = old.start();
    assert!(
        matches!(v.unlock_pin(&s(OLD_PIN)), Err(Error::Vault(VaultError::WrongPin))),
        "the old PIN is gone"
    );
    v.unlock_pin(&s("\u{f1}\u{e9}w pin")).unwrap();
    assert_eq!(v.get("vault/after").unwrap(), Some(s("after")));
    let v = old.start();
    assert!(matches!(v.unlock(&s(OLD_PASSWORD_NFC)), Err(Error::Vault(VaultError::WrongPassword))));
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    v.check_recovery_code(&s(CODE)).unwrap();
}

#[test]
fn a_new_master_password_moves_the_vault_and_the_legacy_pin_stays_exact() {
    let old = Old::new("password-change");
    let v = old.open();
    v.change_password(&s(OLD_PASSWORD), &s("a brand ne\u{301}w master")).unwrap();
    v.set("vault/after", &s("after")).unwrap();
    assert_eq!(
        old.names(),
        ["v2/vault.bind", "v2/vault.pin", "v2/vault.sgv", "vault.sgv"].map(String::from).to_vec()
    );
    let v = old.start();
    assert!(
        matches!(v.unlock_pin(&s(OLD_PIN_NFC)), Err(Error::Vault(VaultError::WrongPin))),
        "still the exact bytes"
    );
    v.unlock_pin(&s(OLD_PIN)).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    let v = old.start();
    assert!(v.unlock(&s(OLD_PASSWORD)).is_err());
    v.unlock(&s("a brand n\u{e9}w master")).unwrap();
    assert_eq!(v.get("vault/after").unwrap(), Some(s("after")));
    // And after a lock in memory.
    let v = old.start_with(VaultRules::default());
    v.unlock(&s("a brand n\u{e9}w master")).unwrap();
    v.lock();
    assert!(v.unlock_pin(&s(OLD_PIN_NFC)).is_err());
    v.unlock_pin(&s(OLD_PIN)).unwrap();
}

#[test]
fn a_recovery_code_moves_an_old_vault_and_goes_on_working() {
    let old = Old::new("recovery");
    let v = old.start();
    v.restore(&s(CODE), &s("recovered cafe\u{301}")).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    old.assert_moved();
    let v = old.start();
    v.unlock(&s("recovered caf\u{e9}")).unwrap();
    v.check_recovery_code(&s(CODE)).unwrap();
}

#[test]
fn what_0_1_0_writes_or_removes_after_the_move_changes_nothing_here() {
    let old = Old::new("old-writer");
    let v = old.open();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    // A 0.1.0 still running saves again: its vault, binding file and PIN at the old place.
    old.write_old_files();
    let outside = |all: Vec<(String, Vec<u8>)>| {
        all.into_iter().filter(|(n, _)| !n.starts_with("v2/")).collect::<Vec<_>>()
    };
    let theirs = outside(old.snapshot());
    let again = old.start();
    again.unlock(&s("a new master password")).unwrap();
    again.set("vault/new", &s("new")).unwrap();
    assert_eq!(outside(old.snapshot()), theirs, "left alone");
    // Or removes them.
    for (name, _) in FIXTURES {
        std::fs::remove_file(old.folder.join(name)).unwrap();
    }
    let again = old.start();
    again.unlock(&s("a new master password")).unwrap();
    again.set("vault/newer", &s("newer")).unwrap();
    assert_eq!(again.get("vault/new").unwrap(), Some(s("new")));
}

#[test]
fn a_moved_vault_that_is_damaged_or_gone_is_reported_and_no_older_copy_opens() {
    let old = Old::new("damaged");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    old.write_old_files();
    let file = old.new_dir().join(FILE);
    std::fs::write(&file, b"damaged").unwrap();
    for gone in [false, true] {
        if gone {
            std::fs::remove_file(&file).unwrap();
        }
        let v = old.start();
        assert_eq!(v.status(), VaultStatus::Damaged);
        assert!(v.unlock(&s(OLD_PASSWORD)).is_err());
        assert!(v.unlock_pin(&s(OLD_PIN)).is_err());
        assert!(v.restore(&s(CODE), &s("another password")).is_err());
        assert!(!v.is_open());
    }
}

#[test]
fn an_instance_that_had_the_old_vault_open_never_writes_after_another_moved_it() {
    let old = Old::new("two");
    let (a, b) = (old.open(), old.open());
    a.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    let after = old.snapshot();
    for e in [
        b.change_password(&s(OLD_PASSWORD), &s("b's master password")).unwrap_err(),
        b.set_pin(&s("b's pin")).unwrap_err(),
        b.set("vault/b", &s("b")).unwrap_err(),
        b.clear_pin().unwrap_err(),
    ] {
        assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{e}");
    }
    b.set_rules(at_start());
    assert_eq!(old.snapshot(), after);
}

#[test]
fn of_two_moves_at_once_only_one_happens() {
    for _ in 0..8 {
        let old = Old::new("race");
        let (a, b) = (old.open(), old.open());
        let (one, two) = std::thread::scope(|t| {
            let one = t.spawn(|| a.change_password(&s(OLD_PASSWORD), &s("first master password")));
            let two = t.spawn(|| b.change_password(&s(OLD_PASSWORD), &s("second master password")));
            (one.join().unwrap(), two.join().unwrap())
        });
        assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
        let winner = if one.is_ok() { "first master password" } else { "second master password" };
        old.start().unlock(&s(winner)).unwrap();
        assert!(!old.names().iter().any(|n| n.starts_with("v2.new-")));
    }
}

#[test]
fn a_move_that_can_t_be_made_changes_nothing() {
    for mode in [SHARED, REFUSES] {
        let old = Old::new("cannot");
        let v = old.open();
        let before = old.snapshot();
        old.binding.mode.store(mode, SeqCst);
        assert!(v.change_password(&s(OLD_PASSWORD), &s("a new master password")).is_err());
        assert!(v.set_pin(&s("new pin")).is_err());
        if mode == REFUSES {
            assert!(v.restore(&s(CODE), &s("a new master password")).is_err());
        }
        assert_eq!(old.snapshot(), before);
        assert!(!old.new_dir().exists());
        v.set("vault/still", &s("still")).unwrap();
        old.start().unlock(&s(OLD_PASSWORD)).unwrap();
    }
}

#[test]
fn a_move_stopped_before_it_is_made_leaves_the_old_vault_and_is_cleared_away() {
    let old = Old::new("before");
    let staging = old.folder.join("v2.new-0011223344556677");
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join(FILE), b"half written").unwrap();
    let v = old.start();
    assert!(!staging.exists() && !old.new_dir().exists());
    v.unlock(&s(OLD_PASSWORD)).unwrap();
}

#[test]
fn a_move_stopped_after_it_is_made_finishes_retiring_the_old_files() {
    let old = Old::new("after");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    // As if stopped right after the rename: the old files still there, still to be retired.
    old.write_old_files();
    let id = old.header(&old.folder).id;
    std::fs::write(old.new_dir().join(RETIRE), id).unwrap();
    let v = old.start();
    assert!(!old.folder.join(START_PIN).exists() && !old.folder.join(BIND).exists());
    assert!(is_marker(&old.folder.join(FILE)));
    assert!(!old.new_dir().join(RETIRE).exists());
    v.unlock(&s("a new master password")).unwrap();
    // Another vault's files there are not this one's to retire.
    old.write_old_files();
    std::fs::write(old.new_dir().join(RETIRE), "another vault").unwrap();
    old.start();
    assert_eq!(std::fs::read(old.folder.join(FILE)).unwrap(), FIXTURES[0].1);
    assert!(old.folder.join(BIND).exists());
}

#[test]
fn account_unlock_moves_with_items_of_its_own() {
    let old = Old::new("account");
    old.open().enable_os_unlock().unwrap();
    let v = old.start();
    v.unlock_with_account().unwrap();
    let sealed = |h: &Header| B64.decode(slot(h, OS).unwrap().sealed.as_deref().unwrap()).unwrap();
    let old_os = sealed(&old.header(&old.folder));
    let old_b = std::fs::read(old.folder.join(BIND)).unwrap();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    assert_ne!(sealed(&old.header(&old.new_dir())), old_os);
    assert_ne!(std::fs::read(old.new_dir().join(BIND)).unwrap(), old_b);
    assert_eq!(*old.binding.forgotten.lock().unwrap(), [old_os, old_b], "only the old vault's items");
    old.start().unlock_with_account().unwrap();
}

#[test]
fn a_moved_vault_is_this_account_s_alone() {
    let old = Old::new("private");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    let new = old.new_dir();
    for p in [new.clone(), new.join(FILE), new.join(BIND), new.join(START_PIN), old.folder.join(FILE)] {
        assert_eq!(shellglow_osbind::access(&p).unwrap(), Access::Private, "{p:?}");
    }
}

#[test]
fn wrong_pins_are_counted_in_the_moved_vault_s_own_file() {
    let old = Old::new("count");
    old.open().set_pin(&s("new pin")).unwrap();
    // A start each time, so the in-app wait doesn't come between.
    for _ in 0..3 {
        assert!(old.start().unlock_pin(&s("wrong pin")).is_err());
    }
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(old.new_dir().join(START_PIN)).unwrap()).unwrap();
    assert_eq!((file["wrong"].as_u64(), file["nfc"].as_bool()), (Some(3), Some(true)));
    for _ in 0..2 {
        assert!(old.start().unlock_pin(&s("wrong pin")).is_err());
    }
    assert!(!old.new_dir().join(START_PIN).exists());
}

#[test]
fn a_new_vault_is_made_in_its_own_folder_with_the_marker_at_the_old_place() {
    let w = Old::empty("fresh");
    w.start().create(&s("a new master password"), true).unwrap();
    w.assert_moved();
    assert_eq!(w.start().status(), VaultStatus::Locked);
}

#[test]
fn replacing_an_old_vault_sets_it_aside_with_nothing_of_its_pin_left() {
    let old = Old::new("replace");
    old.start().replace(&s("a new master password"), false).unwrap();
    let names = old.names();
    assert_eq!(names.iter().filter(|n| n.contains(".set-aside-")).count(), 2, "{names:?}");
    assert!(!old.folder.join(START_PIN).exists() && is_marker(&old.folder.join(FILE)), "{names:?}");
    old.start().unlock(&s("a new master password")).unwrap();
}

/// A copy still holding the old vault's PIN state drops it without touching the moved vault's PIN-at-start file.
#[test]
fn an_old_copy_s_expired_pin_leaves_the_moved_vault_s_pin_alone() {
    let old = Old::new("stale-pin");
    let stale = old.start();
    assert_eq!(stale.status(), VaultStatus::PinReady);
    old.clock.advance(11 * 3600);
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    old.clock.advance(2 * 3600);
    stale.forget_stale_pin();
    assert!(old.new_dir().join(START_PIN).exists());
    assert!(!stale.has_pin());
}

/// Stopped right after the move committed: the PIN at start went in with the folder.
#[test]
fn a_move_stopped_after_committing_keeps_the_pin_at_start() {
    let old = Old::new("pin-carried");
    old.open().move_with(|_, _| Ok(()), None).unwrap();
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::PinReady);
    v.unlock_pin(&s(OLD_PIN)).unwrap();
}

#[test]
fn an_unfinished_retirement_is_known_and_still_forgets_the_old_items_when_finished() {
    let old = Old::new("unfinished");
    let v = old.open();
    v.enable_os_unlock().unwrap();
    let os = slot(&old.header(&old.folder), OS).unwrap().sealed.clone().unwrap();
    let items = [B64.decode(os).unwrap(), std::fs::read(old.folder.join(BIND)).unwrap()];
    // Something that can't be removed as a file.
    std::fs::remove_file(old.folder.join(START_PIN)).unwrap();
    std::fs::create_dir(old.folder.join(START_PIN)).unwrap();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    assert!(v.move_unfinished());
    std::fs::remove_dir(old.folder.join(START_PIN)).unwrap();
    assert!(!old.start().move_unfinished());
    let forgotten = old.binding.forgotten.lock().unwrap();
    assert!(items.iter().all(|i| forgotten.contains(i)), "{forgotten:?}");
}

#[test]
fn old_items_that_can_t_be_forgotten_yet_are_kept_until_they_can() {
    let old = Old::new("locked-items");
    let v = old.open();
    v.enable_os_unlock().unwrap();
    let os = slot(&old.header(&old.folder), OS).unwrap().sealed.clone().unwrap();
    let items = [B64.decode(os).unwrap(), std::fs::read(old.folder.join(BIND)).unwrap()];
    old.binding.locked.store(true, SeqCst);
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    // The old place is closed to 0.1.0 all the same.
    assert!(is_marker(&old.folder.join(FILE)) && v.move_unfinished());
    old.binding.locked.store(false, SeqCst);
    assert!(!old.start().move_unfinished());
    let forgotten = old.binding.forgotten.lock().unwrap();
    assert!(items.iter().all(|i| forgotten.contains(i)), "{forgotten:?}");
}

#[test]
fn recovering_a_set_aside_old_vault_says_that_it_moves() {
    let old = Old::new("aside");
    old.start().set_aside().unwrap();
    let v = old.start();
    assert!(v.moves_on_restore() && !v.moves_on_new_credential());
    v.restore(&s(CODE.trim()), &s("a new master password")).unwrap();
    assert!(old.new_dir().join(FILE).exists() && !v.moves_on_restore());
}

/// The old vault set aside by "Create a new vault" stays recoverable when the new one's file is gone.
#[test]
fn a_set_aside_old_vault_is_still_found_after_a_new_one_replaced_it() {
    let old = Old::new("found");
    old.start().replace(&s("a new master password"), false).unwrap();
    std::fs::remove_file(old.new_dir().join(FILE)).unwrap();
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::Missing);
    assert!(v.has_set_aside() && !v.moves_on_restore());
    v.restore(&s(CODE.trim()), &s("another master password")).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
}

/// Waiting for the old folder's lock while another copy installs the new one: nothing of it is set aside.
#[test]
fn a_set_aside_that_waited_for_the_lock_leaves_a_vault_installed_meanwhile_alone() {
    let old = Old::new("aside-race");
    let (a, b) = (old.start(), old.start());
    let held = b.hold_files(&old.folder).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::scope(|sc| {
        let waiting = sc.spawn(|| {
            tx.send(()).unwrap();
            a.set_aside()
        });
        rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        std::fs::create_dir(old.new_dir()).unwrap();
        std::fs::write(old.new_dir().join(FILE), b"installed meanwhile").unwrap();
        std::fs::write(old.new_dir().join(BIND), b"its binding").unwrap();
        drop(held);
        assert!(waiting.join().unwrap().is_err());
    });
    assert!(old.new_dir().join(FILE).exists() && old.new_dir().join(BIND).exists());
    assert!(old.folder.join(FILE).exists(), "nothing of the old one set aside either");
}

/// A copy that checked the old home writes or removes only there, whatever has moved since.
#[test]
fn a_pin_at_start_operation_stays_in_the_home_it_checked() {
    let old = Old::new("home");
    let stale = old.start();
    old.open().set_pin(&s("a new PIN 77")).unwrap();
    let kept = std::fs::read(old.new_dir().join(START_PIN)).unwrap();
    let file: StartPin = serde_json::from_slice(FIXTURES[2].1).unwrap();
    assert!(stale.write_start_in(&file, &old.folder).is_err());
    stale.forget_start_in(&old.folder);
    assert_eq!(std::fs::read(old.new_dir().join(START_PIN)).unwrap(), kept);
}

/// A PIN kept in memory for the old vault doesn't open the one another copy moved with a new PIN.
#[test]
fn an_old_pin_held_in_memory_doesn_t_open_the_moved_vault() {
    let old = Old::new("wrapped");
    // The PIN only after the master password: it is held in memory, not on disk.
    let a = old.start_with(VaultRules::default());
    a.unlock(&s(OLD_PASSWORD)).unwrap();
    a.lock();
    assert!(a.has_pin());
    old.open().set_pin(&s("a new PIN 77")).unwrap();
    assert!(a.unlock_pin(&s(OLD_PIN)).is_err());
    assert!(!a.is_open());
}

/// A clock that lets another copy of Shellglow do its work at one of this copy's readings of it.
struct Meanwhile {
    clock: Arc<ManualClock>,
    /// Readings left until then; none when it is zero.
    left: AtomicUsize,
    then: Then,
}

impl Meanwhile {
    fn read(&self) {
        if self.left.load(SeqCst) > 0 && self.left.fetch_sub(1, SeqCst) == 1 {
            now(&self.then);
        }
    }
}

impl crate::access::clock::Clock for Meanwhile {
    fn unix(&self) -> i64 {
        self.read();
        self.clock.unix()
    }
    fn monotonic(&self) -> Duration {
        self.read();
        self.clock.monotonic()
    }
}

/// Another copy moves the vault with a new PIN at each moment of a PIN unlock here before it has opened, the
/// last of them once the PIN is hardened and the vault read: the old PIN never opens anything then. `at_start`
/// is the PIN read from disk, else the one held in memory; `readings` is how often the clock is read before
/// the vault is open.
fn the_old_pin_opens_nothing_once_another_copy_moved_the_vault(at_start: bool, readings: usize) {
    for reading in 1..=readings {
        let old = Old::new("meanwhile");
        let clock = Arc::new(Meanwhile {
            clock: old.clock.clone(),
            left: AtomicUsize::new(0),
            then: Mutex::new(None),
        });
        let rules = if at_start { self::at_start() } else { VaultRules::default() };
        let place = VaultPlace::testing(&old.folder, Arc::new(OneBinding(old.binding.clone())));
        let a = VaultFile::new(place, clock.clone(), rules);
        a.check();
        if !at_start {
            a.unlock(&s(OLD_PASSWORD)).unwrap();
            a.lock();
        }
        assert!(a.has_pin());
        let b = old.open();
        *clock.then.lock().unwrap() = Some(Box::new(move || b.set_pin(&s("a new PIN 77")).unwrap()));
        clock.left.store(reading, SeqCst);
        let opened = a.unlock_pin(&s(OLD_PIN));
        assert!(clock.then.lock().unwrap().is_none(), "the vault moved at reading {reading}");
        assert!(opened.is_err() && !a.is_open(), "at reading {reading}");
        assert_eq!(old.header(&old.new_dir()).version, VERSION);
    }
}

#[test]
fn an_old_pin_in_memory_opens_nothing_when_the_vault_moves_while_it_is_hardened() {
    the_old_pin_opens_nothing_once_another_copy_moved_the_vault(false, 4);
}

#[test]
fn an_old_pin_at_start_opens_nothing_when_the_vault_moves_while_it_is_hardened() {
    the_old_pin_opens_nothing_once_another_copy_moved_the_vault(true, 5);
}

/// The lock that comes when Shellglow is left alone can come right after the move, before the new PIN is
/// reported: it is the vault's PIN all the same, said to be, and the only one that opens it.
#[test]
fn a_lock_right_after_the_move_keeps_and_reports_the_new_pin() {
    for rules in [at_start(), VaultRules::default()] {
        let old = Old::new("lock-after-move");
        let v = Arc::new(old.start_with(rules));
        v.unlock(&s(OLD_PASSWORD)).unwrap();
        let again = v.clone();
        // The old items are forgotten once the move is made.
        *old.binding.on_forget.lock().unwrap() = Some(Box::new(move || again.lock()));
        v.set_pin(&s("a new PIN 77")).unwrap();
        assert!(v.is_locked() && v.has_pin(), "{:?}", v.status());
        assert_eq!(old.header(&old.new_dir()).version, VERSION);
        v.unlock_pin(&s("a new PIN 77")).unwrap();
        v.lock();
        assert!(matches!(v.unlock_pin(&s(OLD_PIN)), Err(Error::Vault(VaultError::WrongPin))));
    }
}

/// The rules come to allow the PIN at start while a move is under way, after it looked: `set_rules` wrote the
/// file in the old folder. After the move the PIN at start is the moved vault's own, and works.
#[test]
fn a_pin_at_start_written_to_the_old_folder_during_a_move_is_made_anew_after_it() {
    let old = Old::new("start-meanwhile");
    let v = Arc::new(old.start_with(VaultRules::default()));
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    assert!(!old.folder.join(START_PIN).exists(), "the master password first: no PIN at start");
    let file: StartPin = serde_json::from_slice(FIXTURES[2].1).unwrap();
    v.write_start_in(&file, &old.folder).unwrap();
    let again = v.clone();
    *old.binding.on_seal.lock().unwrap() = Some(Box::new(move || guard(&again.state).rules = at_start()));
    v.set_pin(&s("a new PIN 77")).unwrap();
    assert!(old.new_dir().join(START_PIN).exists() && !old.folder.join(START_PIN).exists());
    v.lock();
    assert_eq!(v.status(), VaultStatus::PinReady);
    v.unlock_pin(&s("a new PIN 77")).unwrap();
}

/// A copy that checked the old vault, which had no PIN at start, leaves the PIN at start of the vault another
/// copy moved meanwhile where it is, and doesn't take it for its own.
#[test]
fn the_pin_at_start_looked_for_after_a_check_is_the_checked_vault_s() {
    let old = Old::new("start-home");
    std::fs::remove_file(old.folder.join(START_PIN)).unwrap();
    let stale = old.start();
    let ready = stale.inspect().unwrap();
    old.open().set_pin(&s("a new PIN 77")).unwrap();
    let kept = std::fs::read(old.new_dir().join(START_PIN)).unwrap();
    stale.load_start(&ready);
    assert_eq!(std::fs::read(old.new_dir().join(START_PIN)).unwrap(), kept);
    assert!(guard(&stale.state).start.is_none());
}

/// A folder for the new vault that others can read is closed to them before anything is written into it.
#[cfg(unix)]
#[test]
fn a_new_folder_open_to_others_is_made_private_before_a_vault_is_put_in_it() {
    use std::os::unix::fs::PermissionsExt;
    let w = Old::empty("wider");
    std::fs::create_dir_all(w.new_dir()).unwrap();
    std::fs::set_permissions(w.new_dir(), std::fs::Permissions::from_mode(0o755)).unwrap();
    w.start().check_new_folder().unwrap();
    assert_eq!(shellglow_osbind::access(&w.new_dir()).unwrap(), Access::Private);
    w.start().create(&s("a new master password"), false).unwrap();
    assert_eq!(w.start().status(), VaultStatus::Locked);
}

/// "Create a new vault" asked for in place of the old vault never takes the place of the one another copy moved
/// while it waited.
#[test]
fn a_replacement_agreed_for_the_old_vault_leaves_one_moved_meanwhile_alone() {
    let old = Old::new("replace-meanwhile");
    let (a, b) = (old.start(), old.open());
    *old.binding.on_seal.lock().unwrap() =
        Some(Box::new(move || b.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap()));
    let e = a.replace(&s("another master password"), false).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{e}");
    assert!(!old.names().iter().any(|n| n.contains(".set-aside-")), "{:?}", old.names());
    old.start().unlock(&s("a new master password")).unwrap();
}

/// Locked while the new vault was being made: it isn't opened behind the lock, and nothing of it is left.
#[test]
fn a_new_vault_not_opened_behind_a_lock_is_taken_back_whole() {
    let w = Old::empty("take-back");
    let v = Arc::new(w.start());
    v.create(&s("a new master password"), false).unwrap();
    std::fs::remove_dir_all(w.new_dir()).unwrap();
    std::fs::remove_file(w.folder.join(FILE)).unwrap();
    let again = v.clone();
    *w.binding.on_seal.lock().unwrap() = Some(Box::new(move || again.lock()));
    let e = v.create(&s("another master password"), false).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::NotTheSame)), "{e}");
    assert!(w.names().is_empty(), "{:?}", w.names());
}

/// A vault just installed that another copy has opened and saved to is never taken back with that save.
#[test]
fn a_new_vault_another_copy_has_saved_to_is_never_taken_back() {
    let w = Old::empty("saved-meanwhile");
    let v = w.start();
    v.create(&s("a new master password"), false).unwrap();
    let made = std::fs::read(w.new_dir().join(FILE)).unwrap();
    let other = w.start();
    other.unlock(&s("a new master password")).unwrap();
    other.set("vault/kept", &s("kept")).unwrap();
    assert!(!v.take_back(&w.new_dir(), &made));
    let again = w.start();
    again.unlock(&s("a new master password")).unwrap();
    assert_eq!(again.get("vault/kept").unwrap(), Some(s("kept")));
    // As it was made, it goes whole.
    let now = std::fs::read(w.new_dir().join(FILE)).unwrap();
    assert!(v.take_back(&w.new_dir(), &now) && !w.new_dir().exists());
}

/// Retirement stopped early and the new folder lost: the old vault is never what opens instead.
#[test]
fn a_lost_new_folder_never_brings_back_the_old_vault() {
    let old = Old::new("lost-new");
    let v = old.open();
    std::fs::remove_file(old.folder.join(START_PIN)).unwrap();
    std::fs::create_dir(old.folder.join(START_PIN)).unwrap();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    let w = old.start();
    assert!(!matches!(w.status(), VaultStatus::Locked | VaultStatus::PinReady), "{:?}", w.status());
    assert!(w.unlock(&s(OLD_PASSWORD)).is_err() && w.unlock(&s("a new master password")).is_err());
}

#[test]
fn a_set_aside_old_vault_is_found_when_the_whole_new_folder_is_gone() {
    let old = Old::new("gone");
    old.start().replace(&s("a new master password"), false).unwrap();
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    let v = old.start();
    assert!(v.has_set_aside());
    v.restore(&s(CODE.trim()), &s("another master password")).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    old.start().unlock(&s("another master password")).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_where_the_new_folder_belongs_is_never_written_through() {
    let old = Old::new("link");
    let elsewhere = old.folder.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, old.new_dir()).unwrap();
    assert!(old.start().replace(&s("a new master password"), false).is_err());
    assert!(old.start().restore(&s(CODE.trim()), &s("a new master password")).is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

/// This computer's own bindings, forgetting at the end what the test had them keep (login-keyring items).
#[derive(Default)]
struct Tidy {
    /// Each item with the kind of binding that sealed it.
    sealed: Sealed,
}

type Sealed = Arc<Mutex<Vec<(BindingKind, Vec<u8>)>>>;

struct Noted(Arc<dyn UserBinding>, Sealed);

impl UserBinding for Noted {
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
        let sealed = self.0.seal(secret)?;
        self.1.lock().unwrap().push((self.0.kind(), sealed.clone()));
        Ok(sealed)
    }
    fn open(&self, sealed: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, BindingError> {
        self.0.open(sealed)
    }
    fn forget(&self, sealed: &[u8]) -> std::result::Result<(), BindingError> {
        self.0.forget(sealed)
    }
}

impl shellglow_osbind::BindingSource for Tidy {
    fn account(&self) -> std::result::Result<String, BindingError> {
        shellglow_osbind::SystemBindings.account()
    }
    fn machine(&self) -> std::result::Result<String, BindingError> {
        shellglow_osbind::SystemBindings.machine()
    }
    fn best(&self) -> std::result::Result<Arc<dyn UserBinding>, BindingError> {
        Ok(Arc::new(Noted(shellglow_osbind::SystemBindings.best()?, self.sealed.clone())))
    }
    fn of(&self, kind: BindingKind) -> std::result::Result<Arc<dyn UserBinding>, BindingError> {
        Ok(Arc::new(Noted(shellglow_osbind::SystemBindings.of(kind)?, self.sealed.clone())))
    }
}

impl Drop for Tidy {
    fn drop(&mut self) {
        for (kind, sealed) in self.sealed.lock().map(|s| s.clone()).unwrap_or_default() {
            // Through the binding that sealed it, whatever `best` would pick now.
            if let Ok(binding) = shellglow_osbind::SystemBindings.of(kind) {
                let _ = binding.forget(&sealed);
            }
        }
    }
}

/// The real binding of this computer: DPAPI on Windows; on Linux `systemd-creds --user`, or the Secret Service,
/// which the test machine has to offer.
#[test]
#[cfg_attr(not(windows), ignore = "needs systemd-creds --user or a Secret Service")]
fn an_old_vault_tied_by_this_computer_s_binding_moves() {
    let old = Old::new("system");
    let system: Arc<dyn shellglow_osbind::BindingSource> = Arc::new(Tidy::default());
    let real = system.best().unwrap();
    println!("binding in use: {}", real.kind().name());
    // The fixture's B, sealed for this account, as 0.1.0 on this computer would have kept it.
    let b = old.binding.open(FIXTURES[1].1).unwrap();
    let (dek, entries) = {
        let v = old.open();
        let state = guard(&v.state);
        let Inner::Open(o) = &state.inner else { unreachable!("just opened") };
        (o.dek.clone(), o.entries.clone())
    };
    let mut header = old.header(&old.folder);
    header.binding = real.kind().name().into();
    let (account, machine) = (system.account().unwrap(), system.machine().unwrap());
    header.owner = B64.encode(owner_tag(&b, &account, &machine).unwrap());
    std::fs::write(old.folder.join(FILE), encode_file(&dek, &b, &header, &entries).unwrap()).unwrap();
    std::fs::write(old.folder.join(BIND), real.seal(&b).unwrap()).unwrap();
    std::fs::remove_file(old.folder.join(START_PIN)).unwrap();

    let start = || {
        let place = VaultPlace::testing(&old.folder, system.clone());
        let v = VaultFile::new(place, old.clock.clone(), at_start());
        assert!(matches!(v.check(), VaultStatus::Locked | VaultStatus::PinReady));
        v
    };
    let v = start();
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    v.enable_os_unlock().unwrap();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    assert!(is_marker(&old.folder.join(FILE)) && !old.folder.join(BIND).exists());
    start().unlock(&s("a new master password")).unwrap();
    start().unlock_with_account().unwrap();
}
