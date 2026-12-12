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
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::SeqCst};
use std::sync::{OnceLock, Weak};
use vaultmove::{MOVED, NEW, RETIRE};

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
    locked: AtomicBool,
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
    /// As [`Self::start_with`], with the test stepping in at the moments it names.
    fn start_at(&self, rules: VaultRules, step: impl Fn(Point) -> bool + Send + Sync + 'static) -> VaultFile {
        let mut place = VaultPlace::testing(&self.folder, Arc::new(OneBinding(self.binding.clone())));
        place.seam = Some(Arc::new(step));
        let vault = VaultFile::new(place, self.clock.clone(), rules);
        vault.check();
        vault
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
        assert_eq!(
            self.names(),
            ["v2/vault.bind", "v2/vault.sgv", "vault.moved", "vault.sgv"].map(String::from).to_vec()
        );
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
        ["v2/vault.bind", "v2/vault.pin", "v2/vault.sgv", "vault.moved", "vault.sgv"]
            .map(String::from)
            .to_vec()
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
    // The vault that is gone is the new one: said to be damaged, not passed over as if there had been none.
    assert_eq!(v.status(), VaultStatus::Damaged);
    assert!(v.has_set_aside() && !v.moves_on_restore());
    v.restore(&s(CODE.trim()), &s("another master password")).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
}

/// A moved vault that isn't there is missing only when it was set aside on purpose, in its own folder.
#[test]
fn only_a_vault_set_aside_on_purpose_makes_a_moved_vault_missing() {
    let w = Old::empty("aside-home");
    w.start().create(&s("a master password"), false).unwrap();
    w.start().set_aside().unwrap();
    let v = w.start();
    assert_eq!(v.status(), VaultStatus::Missing);
    assert!(v.has_set_aside());
}

/// Waiting for the old folder's lock while another copy installs the new one: nothing of it is set aside.
#[test]
fn a_set_aside_that_waited_for_the_lock_leaves_a_vault_installed_meanwhile_alone() {
    let old = Old::new("aside-race");
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    // Said once it has picked the old place, before it asks for the lock: from then on it can only find out
    // under the lock.
    let a = old.start_at(at_start(), move |point| {
        if point == Point::AsidePicked {
            tx.lock().unwrap().send(()).unwrap();
        }
        false
    });
    let b = old.start();
    let held = b.hold_files(&old.folder).unwrap();
    std::thread::scope(|sc| {
        let waiting = sc.spawn(|| a.set_aside());
        // Not for ever: if it never says so, the lock is let go and the test fails instead of hanging.
        let picked = rx.recv_timeout(Duration::from_secs(60));
        if picked.is_ok() {
            std::fs::create_dir(old.new_dir()).unwrap();
            std::fs::write(old.new_dir().join(FILE), b"installed meanwhile").unwrap();
            std::fs::write(old.new_dir().join(BIND), b"its binding").unwrap();
        }
        drop(held);
        let set_aside = waiting.join().unwrap();
        picked.expect("it never picked the old place");
        assert!(set_aside.is_err());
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
        // Whether this copy holds its vault's folder, as it does from its last look at where the vault lives
        // until the vault is open.
        let holding = Arc::new(AtomicBool::new(false));
        let mut place = VaultPlace::testing(&old.folder, Arc::new(OneBinding(old.binding.clone())));
        let held = holding.clone();
        place.seam = Some(Arc::new(move |point| {
            if point == Point::HomeHeld {
                held.store(true, SeqCst);
            }
            false
        }));
        let a = VaultFile::new(place, clock.clone(), rules);
        a.check();
        if !at_start {
            a.unlock(&s(OLD_PASSWORD)).unwrap();
            a.lock();
        }
        assert!(a.has_pin());
        holding.store(false, SeqCst);
        let b = old.open();
        let waiting = Arc::new(Mutex::new(None));
        let (held, waits) = (holding.clone(), waiting.clone());
        *clock.then.lock().unwrap() = Some(Box::new(move || {
            let moves = move || b.set_pin(&s("a new PIN 77")).unwrap();
            // While this copy holds the folder the other one waits for it, as another process would.
            if held.load(SeqCst) {
                *waits.lock().unwrap() = Some(std::thread::spawn(moves));
            } else {
                moves();
            }
        }));
        clock.left.store(reading, SeqCst);
        let opened = a.unlock_pin(&s(OLD_PIN));
        assert!(clock.then.lock().unwrap().is_none(), "the vault moved at reading {reading}");
        let waited = waiting.lock().unwrap().take();
        match waited {
            // The move came after: the PIN opened the vault there was, and nothing is saved to it from here.
            Some(moving) => {
                moving.join().unwrap();
                assert!(opened.is_ok() && a.is_open(), "at reading {reading}: {opened:?}");
                let e = a.set("vault/late", &s("late")).unwrap_err();
                assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{e}");
            }
            None => assert!(opened.is_err() && !a.is_open(), "at reading {reading}"),
        }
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

/// A PIN-at-start file is in the old folder when a move begins, and the rules come to allow the PIN at start
/// only while the move is under way, after it looked. (Only the rules change here: `set_rules` itself waits
/// for the move, so the file it would write is put there beforehand.) After the move the PIN at start is the
/// moved vault's own, made under the rules as they are then, and the old folder's file is gone.
#[test]
fn a_pin_at_start_in_the_old_folder_is_made_anew_under_the_rules_there_are_after_a_move() {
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
    // Never checked before: making the vault is what closes the folder. When it looks at who may read the
    // folder, nothing has been written into it yet.
    let (new_dir, empty_then) = (w.new_dir(), Arc::new(AtomicBool::new(false)));
    let empty = empty_then.clone();
    let mut place = VaultPlace::testing(&w.folder, Arc::new(OneBinding(w.binding.clone())));
    place.seam = Some(Arc::new(move |point| {
        if point == Point::NotMine {
            empty.store(std::fs::read_dir(&new_dir).unwrap().count() == 0, SeqCst);
        }
        false
    }));
    let v = VaultFile::new(place, w.clock.clone(), at_start());
    assert_eq!(shellglow_osbind::access(&w.new_dir()).unwrap(), Access::Wider);
    v.create(&s("a new master password"), false).unwrap();
    assert!(empty_then.load(SeqCst), "looked at before anything was written");
    assert_eq!(shellglow_osbind::access(&w.new_dir()).unwrap(), Access::Private);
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
    // As if there had never been one: the record that it was made goes too.
    std::fs::remove_dir_all(w.new_dir()).unwrap();
    std::fs::remove_file(w.folder.join(FILE)).unwrap();
    std::fs::remove_file(w.folder.join(MOVED)).unwrap();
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
    assert!(!v.take_back(&w.new_dir(), &made, false));
    let again = w.start();
    again.unlock(&s("a new master password")).unwrap();
    assert_eq!(again.get("vault/kept").unwrap(), Some(s("kept")));
    // As it was made, it goes whole.
    let now = std::fs::read(w.new_dir().join(FILE)).unwrap();
    assert!(v.take_back(&w.new_dir(), &now, true) && !w.new_dir().exists());
}

/// The new folder lost, with the old vault's files all back at the old place: a 0.1.0 still running saved them
/// over the marker, or the move stopped between the rename and the marker. The record beside them still says
/// the vault moved (ADR 0038): it is reported as damaged, and nothing there opens in its stead or is touched.
#[test]
fn a_lost_new_folder_never_brings_back_the_old_vault() {
    let old = Old::new("lost-new");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    old.write_old_files();
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    let left = old.snapshot();
    // The record as the move wrote it, then one that can't be read: either says the vault moved.
    for unreadable in [false, true] {
        if unreadable {
            std::fs::write(old.folder.join(MOVED), b"\xff not a record").unwrap();
        }
        let v = old.start();
        assert_eq!(v.status(), VaultStatus::Damaged);
        assert!(!v.moves_on_new_credential() && !v.moves_on_restore());
        assert!(v.unlock(&s(OLD_PASSWORD)).is_err() && v.unlock(&s("a new master password")).is_err());
        assert!(v.unlock_pin(&s(OLD_PIN)).is_err() && v.unlock_with_account().is_err());
        assert!(v.restore(&s(CODE.trim()), &s("another password")).is_err());
        assert!(!v.is_open());
    }
    std::fs::write(old.folder.join(MOVED), &left.iter().find(|(n, _)| n == MOVED).unwrap().1).unwrap();
    assert_eq!(old.snapshot(), left, "nothing at the old place was written over or removed");
}

/// A move stopped just before the rename wasn't made: the record names the folder that is still there, both
/// are cleared away, and the old vault is the vault.
#[test]
fn a_move_stopped_just_before_the_rename_was_not_made() {
    let old = Old::new("before-rename");
    let staging = old.folder.join("v2.new-0011223344556677");
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join(FILE), b"half written").unwrap();
    std::fs::write(old.folder.join(MOVED), "shellglow-vault-moved 1\nv2.new-0011223344556677\n").unwrap();
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::PinReady);
    assert!(!staging.exists() && !old.folder.join(MOVED).exists() && !old.new_dir().exists());
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    // A move that is made leaves the record in that same form, naming a folder that is no longer there.
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    let record = std::fs::read_to_string(old.folder.join(MOVED)).unwrap();
    let name = record.strip_prefix("shellglow-vault-moved 1\nv2.new-").unwrap().trim_end();
    assert!(name.len() == 16 && !old.folder.join(format!("v2.new-{name}")).exists(), "{record:?}");
    // And a folder whose record is gone gets one again at the next start.
    std::fs::remove_file(old.folder.join(MOVED)).unwrap();
    old.start();
    assert_eq!(std::fs::read_to_string(old.folder.join(MOVED)).unwrap(), "shellglow-vault-moved 1\n\n");
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    assert_eq!(old.start().status(), VaultStatus::Damaged);
}

/// A vault whose folder was lost stays moved while it is replaced or recovered: what a 0.1.0 left at the old
/// place is set aside like any vault a new one takes the place of, never read and never written over.
#[test]
fn a_vault_whose_folder_was_lost_is_replaced_or_recovered_without_reading_the_old_place() {
    let old = Old::new("lost-replace");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    old.write_old_files();
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    let aside = |old: &Old| old.names().iter().filter(|n| n.contains(".set-aside-")).count();
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::Damaged);
    v.replace(&s("another master password"), false).unwrap();
    assert_eq!(aside(&old), 2, "{:?}", old.names());
    assert!(is_marker(&old.folder.join(FILE)) && old.folder.join(MOVED).exists());
    old.start().unlock(&s("another master password")).unwrap();

    // Lost again, and 0.1.0 writes once more: the recovery code brings back the copy set aside before.
    old.write_old_files();
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    old.clock.advance(60);
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::Damaged);
    assert!(v.has_set_aside() && !v.moves_on_restore());
    v.restore(&s(CODE.trim()), &s("a recovered password")).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    assert_eq!(aside(&old), 4, "{:?}", old.names());
    assert!(is_marker(&old.folder.join(FILE)) && old.folder.join(MOVED).exists());
    old.start().unlock(&s("a recovered password")).unwrap();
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

/// A link to a folder, as each system lets anyone make one: a symbolic link, or on Windows a junction.
fn link_folder(to: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(at).arg(to).output();
        let made = made.unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    }
}

#[test]
fn a_link_where_the_new_folder_belongs_is_never_written_through() {
    let old = Old::new("link");
    let elsewhere = old.folder.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    link_folder(&elsewhere, &old.new_dir());
    assert!(std::fs::symlink_metadata(old.new_dir()).is_ok_and(|m| !m.is_dir()), "a link, not a folder");
    assert!(old.start().replace(&s("a new master password"), false).is_err());
    assert!(old.start().restore(&s(CODE.trim()), &s("a new master password")).is_err());
    // Nor is anything set aside through it, or a lock file made there.
    assert!(old.start().set_aside().is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert!(!old.names().iter().any(|n| n.contains(".set-aside-")), "{:?}", old.names());
    // Shellglow never removes it either: taken away by hand, as a link.
    #[cfg(windows)]
    std::fs::remove_dir(old.new_dir()).unwrap();
    #[cfg(unix)]
    std::fs::remove_file(old.new_dir()).unwrap();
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

// ---- the moments a test steps in at ----

/// From its last look at where the vault lives until it has opened it, a copy holds that folder's lock: a move
/// by another copy comes before, and is seen, or after, as when the vault was open here all along. The other
/// copy is started at that very moment and given time: it hasn't moved the vault when this one goes on.
#[test]
fn a_move_by_another_copy_waits_until_a_vault_being_opened_here_is_open() {
    for way in ["the PIN in memory", "the PIN at start", "the master password"] {
        let old = Old::new("unlock-held");
        let other = Mutex::new(Some(old.open()));
        let armed = Arc::new(AtomicBool::new(false));
        let started = Arc::new(Mutex::new(None));
        let (new_dir, now, begun) = (old.new_dir(), armed.clone(), started.clone());
        // Whether the folder's lock is another's to wait for at the moment the vault becomes the open one:
        // asked through a file of its own, as another copy would.
        let held_at_open = Arc::new(AtomicBool::new(false));
        let (lock, still_held) = (old.folder.join(LOCK), held_at_open.clone());
        let step = move |point| {
            if point == Point::Opening && now.load(SeqCst) {
                let asked = std::fs::OpenOptions::new().write(true).open(&lock).unwrap();
                still_held.store(matches!(asked.try_lock(), Err(std::fs::TryLockError::WouldBlock)), SeqCst);
            }
            let other = if point == Point::HomeHeld && now.load(SeqCst) {
                other.lock().unwrap().take()
            } else {
                None
            };
            if let Some(b) = other {
                let moving = std::thread::spawn(move || {
                    b.change_password(&s(OLD_PASSWORD), &s("a new master password"))
                });
                std::thread::sleep(Duration::from_millis(400));
                *begun.lock().unwrap() = Some((moving, new_dir.exists()));
            }
            false
        };
        let rules = if way == "the PIN at start" { at_start() } else { VaultRules::default() };
        let a = old.start_at(rules, step);
        if way == "the PIN in memory" {
            a.unlock(&s(OLD_PASSWORD)).unwrap();
            a.lock();
        }
        armed.store(true, SeqCst);
        let opened =
            if way == "the master password" { a.unlock(&s(OLD_PASSWORD)) } else { a.unlock_pin(&s(OLD_PIN)) };
        opened.unwrap();
        let (moving, moved_meanwhile) = started.lock().unwrap().take().expect("the other copy was started");
        assert!(!moved_meanwhile, "{way}: the vault moved while it was being opened");
        assert!(held_at_open.load(SeqCst), "{way}: the folder's lock was let go before the vault was open");
        moving.join().unwrap().unwrap();
        assert!(a.is_open() && old.new_dir().exists());
        let e = a.set("vault/late", &s("late")).unwrap_err();
        assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{way}: {e}");
    }
}

/// On a file system without file locks nothing keeps another copy from saving to the old vault while it moves:
/// it isn't moved, by a new master password, a new PIN or the recovery code, and goes on working as it is.
#[test]
fn where_files_can_t_be_locked_a_vault_isn_t_moved() {
    let old = Old::new("no-locks");
    let v = old.start_at(at_start(), |point| point == Point::NoLocks);
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    let before = old.snapshot();
    for e in [
        v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap_err(),
        v.set_pin(&s("a new PIN 77")).unwrap_err(),
        v.restore(&s(CODE.trim()), &s("a new master password")).unwrap_err(),
        // Nor is a new vault put in its place: that sets the old one aside, and a save could be lost with it.
        v.replace(&s("a new master password"), false).unwrap_err(),
    ] {
        assert!(matches!(e, Error::Vault(VaultError::CannotMove)), "{e}");
    }
    assert_eq!(old.snapshot(), before);
    v.set("vault/still", &s("still")).unwrap();
    old.start().unlock(&s(OLD_PASSWORD)).unwrap();
}

/// A folder where the new vault belongs that is another account's: no vault is made or recovered into it,
/// nothing in it is set aside, and not even a lock file is put there.
#[test]
fn a_new_folder_of_another_account_s_is_never_written_into() {
    let old = Old::new("not-mine");
    old.start().set_aside().unwrap();
    std::fs::create_dir(old.new_dir()).unwrap();
    let v = old.start_at(at_start(), |point| point == Point::NotMine);
    for e in [
        v.create(&s("a new master password"), false).unwrap_err(),
        v.replace(&s("a new master password"), false).unwrap_err(),
        v.restore(&s(CODE.trim()), &s("a new master password")).unwrap_err(),
        v.set_aside().unwrap_err(),
    ] {
        assert!(matches!(e, Error::Vault(VaultError::OtherAccount)), "{e}");
    }
    assert_eq!(std::fs::read_dir(old.new_dir()).unwrap().count(), 0);
    assert!(!v.is_open() && !old.folder.join(MOVED).exists());
    // This account's own, it is used.
    old.start().create(&s("a new master password"), false).unwrap();
}

/// A new vault is in its folder, and before this copy can open it, it is locked here and another copy opens
/// the new vault and saves to it: the vault stays, with what ties it to the account, and isn't opened here.
#[test]
fn a_new_vault_another_copy_saved_to_before_it_was_opened_here_is_kept() {
    let w = Old::empty("kept-meanwhile");
    let armed = Arc::new(AtomicBool::new(false));
    let (folder, binding, clock, now) = (w.folder.clone(), w.binding.clone(), w.clock.clone(), armed.clone());
    let v = Arc::new(w.start_at(at_start(), move |point| {
        if point == Point::Installed && now.load(SeqCst) {
            let place = VaultPlace::testing(&folder, Arc::new(OneBinding(binding.clone())));
            let other = VaultFile::new(place, clock.clone(), at_start());
            other.unlock(&s("another master password")).unwrap();
            other.set("vault/kept", &s("kept")).unwrap();
        }
        false
    }));
    // This copy had a vault open before, as the lock needs; that one is gone without a trace.
    v.create(&s("a new master password"), false).unwrap();
    std::fs::remove_dir_all(w.new_dir()).unwrap();
    std::fs::remove_file(w.folder.join(FILE)).unwrap();
    std::fs::remove_file(w.folder.join(MOVED)).unwrap();
    let again = v.clone();
    *w.binding.on_seal.lock().unwrap() = Some(Box::new(move || again.lock()));
    armed.store(true, SeqCst);
    let e = v.create(&s("another master password"), false).unwrap_err();
    // Said in words of its own: the recovery code of the vault that stays was never shown.
    assert!(matches!(e, Error::Vault(VaultError::MadeWhileLocked)), "{e}");
    assert!(!v.is_open());
    w.assert_moved();
    let tied = std::fs::read(w.new_dir().join(BIND)).unwrap();
    assert!(!w.binding.forgotten.lock().unwrap().contains(&tied), "what ties it to the account is kept");
    let other = w.start();
    other.unlock(&s("another master password")).unwrap();
    assert_eq!(other.get("vault/kept").unwrap(), Some(s("kept")));
}

/// Retiring found more to forget than its record holds, and the record can't be written: it stops there.
/// Nothing that names an item is removed, and it is done at a later start.
#[test]
fn retiring_stops_when_what_it_has_to_forget_can_t_be_written_down() {
    let old = Old::new("record-fails");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    // As if stopped right after the rename, with a record that names no item yet.
    old.write_old_files();
    std::fs::write(old.new_dir().join(RETIRE), old.header(&old.folder).id).unwrap();
    let (before, forgotten) = (old.snapshot(), old.binding.forgotten.lock().unwrap().len());
    let v = old.start_at(at_start(), |point| point == Point::RecordFails);
    assert!(v.move_unfinished());
    assert_eq!(old.snapshot(), before, "the old vault and its binding file are still there");
    assert_eq!(old.binding.forgotten.lock().unwrap().len(), forgotten);
    assert!(!old.start().move_unfinished());
    assert!(is_marker(&old.folder.join(FILE)) && !old.folder.join(BIND).exists());
    assert!(old.binding.forgotten.lock().unwrap().contains(&FIXTURES[1].1.to_vec()));
}

/// What the binding sealed for a move that stopped before the rename (a login-keyring item) is forgotten with
/// the folder left behind; while the keyring can't be asked, the folder waits.
#[test]
fn what_was_sealed_for_a_move_that_stopped_halfway_is_forgotten_with_its_folder() {
    // A folder as a move makes it, taken from a move that was made.
    let made = Old::new("staged-from");
    let v = made.open();
    v.enable_os_unlock().unwrap();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    let os = slot(&made.header(&made.new_dir()), OS).unwrap().sealed.clone().unwrap();
    let items = [B64.decode(os).unwrap(), std::fs::read(made.new_dir().join(BIND)).unwrap()];

    let old = Old::new("staged");
    let staging = old.folder.join("v2.new-0011223344556677");
    std::fs::create_dir_all(&staging).unwrap();
    for name in [FILE, BIND] {
        std::fs::copy(made.new_dir().join(name), staging.join(name)).unwrap();
    }
    old.binding.locked.store(true, SeqCst);
    old.start();
    assert!(staging.exists(), "kept until its items can be forgotten");
    old.binding.locked.store(false, SeqCst);
    let v = old.start();
    assert!(!staging.exists());
    assert_eq!(*old.binding.forgotten.lock().unwrap(), items);
    v.unlock(&s(OLD_PASSWORD)).unwrap();
}

/// A binding file that is there and can't be read is never taken for none: what it names would be left in the
/// keyring with nothing to forget it by.
#[test]
fn a_binding_file_that_can_t_be_read_is_never_taken_for_none() {
    let unreadable = |old: &Old| {
        std::fs::remove_file(old.folder.join(BIND)).unwrap();
        std::fs::create_dir(old.folder.join(BIND)).unwrap();
    };
    // Recovering with the code: nothing moves.
    let old = Old::new("bind-unreadable");
    unreadable(&old);
    let before = old.snapshot();
    assert!(old.start().restore(&s(CODE.trim()), &s("a new master password")).is_err());
    assert_eq!(old.snapshot(), before);
    assert!(!old.new_dir().exists() && !old.folder.join(MOVED).exists());

    // Retiring: the old place is closed to 0.1.0 all the same, and the file waits until it can be read.
    let old = Old::new("bind-unreadable-retire");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    old.write_old_files();
    unreadable(&old);
    std::fs::write(old.new_dir().join(RETIRE), old.header(&old.folder).id).unwrap();
    let forgotten = old.binding.forgotten.lock().unwrap().len();
    let v = old.start();
    assert!(v.move_unfinished() && is_marker(&old.folder.join(FILE)) && old.folder.join(BIND).is_dir());
    assert_eq!(old.binding.forgotten.lock().unwrap().len(), forgotten);
    std::fs::remove_dir(old.folder.join(BIND)).unwrap();
    std::fs::write(old.folder.join(BIND), FIXTURES[1].1).unwrap();
    assert!(!old.start().move_unfinished() && !old.folder.join(BIND).exists());
    assert!(old.binding.forgotten.lock().unwrap().contains(&FIXTURES[1].1.to_vec()));
}

/// Shellglow locks between a new PIN's writing and its taking, or a PIN's turning off: nothing of the PIN
/// there was before opens it, in memory or at start. The master password does, and then the vault's PIN.
#[test]
fn a_lock_between_a_pin_s_writing_and_its_taking_leaves_nothing_of_the_pin_before() {
    for rules in [at_start(), VaultRules::default()] {
        let w = Old::empty("pin-between");
        let me: Arc<OnceLock<Weak<VaultFile>>> = Arc::default();
        let armed = Arc::new(AtomicBool::new(false));
        let (this, now) = (me.clone(), armed.clone());
        let v = Arc::new(w.start_at(rules, move |point| {
            if point == Point::PinWritten && now.swap(false, SeqCst) {
                this.get().and_then(Weak::upgrade).unwrap().lock();
            }
            false
        }));
        me.set(Arc::downgrade(&v)).unwrap();
        v.create(&s("a new master password"), false).unwrap();
        v.set_pin(&s("first PIN 11")).unwrap();

        armed.store(true, SeqCst);
        v.set_pin(&s("second PIN 22")).unwrap();
        assert_eq!(v.status(), VaultStatus::Locked, "neither PIN opens it now");
        let e = v.unlock_pin(&s("first PIN 11")).unwrap_err();
        assert!(matches!(e, Error::Vault(VaultError::PasswordNeeded)), "{e}");
        assert!(!w.new_dir().join(START_PIN).exists());
        assert_eq!(w.start_with(rules).status(), VaultStatus::Locked);
        v.unlock(&s("a new master password")).unwrap();
        v.lock();
        let e = v.unlock_pin(&s("first PIN 11")).unwrap_err();
        assert!(matches!(e, Error::Vault(VaultError::WrongPin)), "{e}");
        v.unlock_pin(&s("second PIN 22")).unwrap();

        armed.store(true, SeqCst);
        v.clear_pin().unwrap();
        assert_eq!(v.status(), VaultStatus::Locked, "the PIN is off");
        assert!(v.unlock_pin(&s("second PIN 22")).is_err() && !v.is_open());
        assert!(!w.new_dir().join(START_PIN).exists());
        v.unlock(&s("a new master password")).unwrap();
        assert!(!v.has_pin());
    }
}

/// A new PIN that can't be written, because another copy saved since, leaves the PIN at start as it was:
/// the one there was, or the one that copy chose meanwhile. Nothing of it is removed or written over.
#[test]
fn a_new_pin_that_can_t_be_written_leaves_the_pin_at_start_as_it_was() {
    let w = Old::empty("pin-kept");
    let v = w.start();
    v.create(&s("a new master password"), false).unwrap();
    v.set_pin(&s("first PIN 11")).unwrap();
    // Another copy saves: this one's next write is refused.
    let other = w.start();
    other.unlock(&s("a new master password")).unwrap();
    other.set("vault/elsewhere", &s("elsewhere")).unwrap();
    let before = std::fs::read(w.new_dir().join(START_PIN)).unwrap();
    let e = v.set_pin(&s("second PIN 22")).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{e}");
    assert_eq!(std::fs::read(w.new_dir().join(START_PIN)).unwrap(), before);
    w.start().unlock_pin(&s("first PIN 11")).unwrap();
    // The other copy chose a PIN of its own since: that one's file is the one left.
    other.set_pin(&s("their PIN 33")).unwrap();
    let theirs = std::fs::read(w.new_dir().join(START_PIN)).unwrap();
    let e = v.set_pin(&s("second PIN 22")).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{e}");
    assert_eq!(std::fs::read(w.new_dir().join(START_PIN)).unwrap(), theirs);
    w.start().unlock_pin(&s("their PIN 33")).unwrap();
}

/// Whether recovering moves the vault is read from the file's header alone, and only from a plain file.
#[test]
fn whether_recovering_moves_the_vault_is_read_from_its_header_alone() {
    let old = Old::new("header-only");
    let whole = FIXTURES[0].1;
    let header = usize::try_from(u32::from_le_bytes(whole[8..12].try_into().unwrap())).unwrap();
    // Cut off after the header: nothing of the body is there to be read.
    std::fs::write(old.folder.join(FILE), &whole[..12 + header]).unwrap();
    assert_eq!(version_of(&old.folder.join(FILE)), Some(LEGACY));
    assert!(old.start().moves_on_restore());
    std::fs::write(old.folder.join(FILE), &whole[..12 + header - 1]).unwrap();
    assert_eq!(version_of(&old.folder.join(FILE)), None);
    assert!(!old.start().moves_on_restore());
    std::fs::remove_file(old.folder.join(FILE)).unwrap();
    std::fs::create_dir(old.folder.join(FILE)).unwrap();
    assert!(!old.start().moves_on_restore());
}

/// A pipe put where a file of the vault's belongs would keep whatever opens it waiting for ever: none is
/// opened, at start, while retiring, or when the recovery code is used.
#[cfg(unix)]
#[test]
fn a_pipe_where_a_file_of_the_vault_s_belongs_never_keeps_shellglow_waiting() {
    fn pipe(at: &Path) {
        let _ = std::fs::remove_file(at);
        assert!(std::process::Command::new("mkfifo").arg(at).status().unwrap().success());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // As the record of a retirement still to finish: it stays, and the vault opens.
        let old = Old::new("pipe-record");
        old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
        pipe(&old.new_dir().join(RETIRE));
        let v = old.start();
        assert!(v.move_unfinished());
        v.unlock(&s("a new master password")).unwrap();

        // Where the old vault was, with its retirement still to finish.
        let old = Old::new("pipe-retire");
        old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
        std::fs::write(old.new_dir().join(RETIRE), old.header(&old.new_dir()).id).unwrap();
        pipe(&old.folder.join(FILE));
        old.start().unlock(&s("a new master password")).unwrap();
        assert!(is_marker(&old.folder.join(FILE)));

        // As the vault, and so as what the recovery code would be tried on.
        let old = Old::new("pipe-vault");
        pipe(&old.folder.join(FILE));
        let v = old.start();
        assert!(!v.moves_on_restore());
        assert!(v.unlock(&s(OLD_PASSWORD)).is_err());
        assert!(v.restore(&s(CODE.trim()), &s("a new master password")).is_err());

        // As the PIN at start, then as the sealed B.
        let old = Old::new("pipe-pin");
        pipe(&old.folder.join(START_PIN));
        let v = old.start();
        assert_eq!(v.status(), VaultStatus::Locked);
        v.unlock(&s(OLD_PASSWORD)).unwrap();
        pipe(&old.folder.join(BIND));
        assert!(matches!(old.start().status(), VaultStatus::Blocked(_)));
        tx.send(()).unwrap();
    });
    rx.recv_timeout(Duration::from_secs(120)).expect("still waiting on a pipe, or a check failed");
}

/// Where files can't be locked, a retirement left to finish waits: nothing at the old place is written over
/// or removed without its lock (ADR 0036).
#[test]
fn retiring_waits_where_the_old_folder_can_t_be_locked() {
    let old = Old::new("retire-no-lock");
    old.open().change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    old.write_old_files();
    std::fs::write(old.new_dir().join(RETIRE), old.header(&old.new_dir()).id).unwrap();
    let before = old.snapshot();
    let v = old.start_at(at_start(), |point| point == Point::NoLocks);
    assert!(v.move_unfinished());
    assert_eq!(old.snapshot(), before);
    // With the lock it is finished.
    assert!(!old.start().move_unfinished() && is_marker(&old.folder.join(FILE)));
}

/// A vault just made is taken back only when it is known to be as it was made: under its folder's lock, read
/// and the same. Otherwise it may be one another copy saved to, and it stays.
#[test]
fn a_new_vault_is_taken_back_only_when_it_is_known_to_be_unchanged() {
    let w = Old::empty("take-back-known");
    let v = w.start_at(at_start(), |point| point == Point::NoLocks);
    v.create(&s("a new master password"), false).unwrap();
    let made = std::fs::read(w.new_dir().join(FILE)).unwrap();
    assert!(!v.take_back(&w.new_dir(), &made, false), "no lock to decide under");
    assert_eq!(std::fs::read(w.new_dir().join(FILE)).unwrap(), made);
    // One that can't be read isn't known to be unchanged.
    let v = w.start();
    std::fs::remove_file(w.new_dir().join(FILE)).unwrap();
    std::fs::create_dir(w.new_dir().join(FILE)).unwrap();
    assert!(!v.take_back(&w.new_dir(), &made, false) && w.new_dir().join(FILE).is_dir());
}

/// A PIN try at start that opens nothing, because another copy put a new vault in the old one's place while
/// the PIN was hardened, holds this copy to no vault: the new vault's master password opens it here.
#[test]
fn a_pin_try_that_opened_nothing_holds_shellglow_to_no_vault() {
    let mut tried = 0;
    for reading in 1..=6 {
        let old = Old::new("pin-try-seen");
        let clock = Arc::new(Meanwhile {
            clock: old.clock.clone(),
            left: AtomicUsize::new(0),
            then: Mutex::new(None),
        });
        let holding = Arc::new(AtomicBool::new(false));
        let mut place = VaultPlace::testing(&old.folder, Arc::new(OneBinding(old.binding.clone())));
        let held = holding.clone();
        place.seam = Some(Arc::new(move |point| {
            if point == Point::HomeHeld {
                held.store(true, SeqCst);
            }
            false
        }));
        let a = VaultFile::new(place, clock.clone(), at_start());
        a.check();
        let b = old.start();
        let replaced = Arc::new(AtomicBool::new(false));
        let (held, done) = (holding.clone(), replaced.clone());
        *clock.then.lock().unwrap() = Some(Box::new(move || {
            // While this copy holds the folder another one would wait: that is another test's.
            if !held.load(SeqCst) {
                b.replace(&s("another master password"), false).unwrap();
                done.store(true, SeqCst);
            }
        }));
        clock.left.store(reading, SeqCst);
        let opened = a.unlock_pin(&s(OLD_PIN));
        if !replaced.load(SeqCst) {
            continue;
        }
        tried += 1;
        assert!(opened.is_err() && !a.is_open(), "at reading {reading}");
        a.check();
        a.unlock(&s("another master password")).unwrap_or_else(|e| panic!("at reading {reading}: {e}"));
    }
    assert!(tried > 0);
}

/// "Create a new vault" takes the place of the vault the person was asked about, as it was then: one that
/// another copy saved to since isn't set aside unasked.
#[test]
fn a_vault_saved_to_since_the_question_is_not_replaced() {
    let w = Old::empty("replace-revision");
    w.start().create(&s("a master password"), false).unwrap();
    let other = w.start();
    other.unlock(&s("a master password")).unwrap();
    let v = w.start();
    *w.binding.on_seal.lock().unwrap() = Some(Box::new(move || other.set("vault/late", &s("late")).unwrap()));
    let e = v.replace(&s("another master password"), false).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::ChangedElsewhere)), "{e}");
    let still = w.start();
    still.unlock(&s("a master password")).unwrap();
    assert_eq!(still.get("vault/late").unwrap(), Some(s("late")));
}

/// A vault set aside behind a link where the new folder belongs is never offered for recovery: the code isn't
/// even tried on it, so nobody chooses a new master password for a recovery that can't be made.
#[test]
fn a_vault_set_aside_behind_a_link_is_never_offered_for_recovery() {
    let old = Old::new("link-aside");
    let elsewhere = old.folder.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join(format!("{FILE}.set-aside-1700000000-0")), FIXTURES[0].1).unwrap();
    std::fs::remove_file(old.folder.join(FILE)).unwrap();
    link_folder(&elsewhere, &old.new_dir());
    let v = old.start();
    assert!(!v.has_set_aside());
    assert!(v.check_recovery_code(&s(CODE.trim())).is_err());
}

/// The PIN at start another copy wrote since this one last saved is the newer one: this copy neither writes
/// its own over it nor removes it.
#[test]
fn a_pin_at_start_another_copy_wrote_since_is_never_written_over() {
    let w = Old::empty("start-newer");
    let a = w.start();
    a.create(&s("a master password"), false).unwrap();
    a.set_pin(&s("first PIN 11")).unwrap();
    let b = w.start();
    b.unlock(&s("a master password")).unwrap();
    b.set_pin(&s("second PIN 22")).unwrap();
    let theirs = std::fs::read(w.new_dir().join(START_PIN)).unwrap();
    a.sync_start();
    assert_eq!(std::fs::read(w.new_dir().join(START_PIN)).unwrap(), theirs);
    // Nor when this copy's rules want none.
    guard(&a.state).rules = VaultRules::default();
    a.sync_start();
    assert_eq!(std::fs::read(w.new_dir().join(START_PIN)).unwrap(), theirs);
    w.start().unlock_pin(&s("second PIN 22")).unwrap();
}

/// The PIN at start goes in with the folder a vault moves to. A wrong try another copy counts in it right
/// after isn't undone by the copy that moved the vault.
#[test]
fn a_wrong_try_counted_in_the_moved_folder_is_kept_by_the_copy_that_moved_it() {
    let old = Old::new("start-count");
    let (folder, binding, clock) = (old.folder.clone(), old.binding.clone(), old.clock.clone());
    let v = old.start_at(at_start(), move |point| {
        if point == Point::MoveDone {
            let place = VaultPlace::testing(&folder, Arc::new(OneBinding(binding.clone())));
            let other = VaultFile::new(place, clock.clone(), at_start());
            other.check();
            assert!(matches!(other.unlock_pin(&s("not the PIN")), Err(Error::Vault(VaultError::WrongPin))));
        }
        false
    });
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    let file: StartPin =
        serde_json::from_slice(&std::fs::read(old.new_dir().join(START_PIN)).unwrap()).unwrap();
    assert_eq!(file.wrong, 1);
}

/// Shellglow locks while the vault is moving, with the PIN there was in memory. Where only the master password
/// changed that PIN is the moved vault's too, and goes on opening it; where a new PIN took its place it opens
/// nothing any more, and isn't said to.
#[test]
fn a_lock_while_the_vault_moves_keeps_the_pin_in_memory_only_if_it_is_still_the_vault_s() {
    let start = |name: &str| {
        let old = Old::new(name);
        let v = Arc::new(old.start_with(VaultRules::default()));
        v.unlock(&s(OLD_PASSWORD)).unwrap();
        let again = v.clone();
        *old.binding.on_seal.lock().unwrap() = Some(Box::new(move || again.lock()));
        (old, v)
    };
    let (old, v) = start("lock-during-move");
    v.change_password(&s(OLD_PASSWORD), &s("a new master password")).unwrap();
    assert_eq!(old.header(&old.new_dir()).version, VERSION);
    assert!(v.is_locked() && v.has_pin(), "{:?}", v.status());
    v.unlock_pin(&s(OLD_PIN)).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));

    let (old, v) = start("lock-during-pin-move");
    v.set_pin(&s("a new PIN 77")).unwrap();
    assert_eq!(old.header(&old.new_dir()).version, VERSION);
    assert!(v.is_locked() && !v.has_pin(), "{:?}", v.status());
    assert!(v.unlock_pin(&s(OLD_PIN)).is_err() && !v.is_open());
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    v.lock();
    v.unlock_pin(&s("a new PIN 77")).unwrap();
}

/// The record of a move that wasn't made can't be removed: the folder it names stays too, and goes on saying
/// so. Removed alone, the record left behind would say the vault moved, and the old vault would be passed over.
#[test]
fn a_record_that_can_t_be_removed_keeps_the_folder_that_says_the_move_wasn_t_made() {
    let old = Old::new("record-stays");
    let staging = old.folder.join("v2.new-0011223344556677");
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join(FILE), b"half written").unwrap();
    std::fs::write(old.folder.join(MOVED), "shellglow-vault-moved 1\nv2.new-0011223344556677\n").unwrap();
    let v = old.start_at(at_start(), |point| point == Point::RecordStays);
    assert!(staging.exists() && old.folder.join(MOVED).exists());
    assert_eq!(v.status(), VaultStatus::PinReady, "the old vault is still the vault");
    let v = old.start();
    assert!(!staging.exists() && !old.folder.join(MOVED).exists());
    assert_eq!(v.status(), VaultStatus::PinReady);

    // The same when a move fails at its last step and can't take its record back.
    let v = old.start_at(at_start(), |point| matches!(point, Point::InstallFails | Point::RecordStays));
    v.unlock(&s(OLD_PASSWORD)).unwrap();
    assert!(v.change_password(&s(OLD_PASSWORD), &s("a new master password")).is_err());
    assert!(old.folder.join(MOVED).exists() && old.names().iter().any(|n| n.starts_with("v2.new-")));
    let v = old.start();
    assert_eq!(v.status(), VaultStatus::PinReady);
    assert!(!old.folder.join(MOVED).exists() && !old.names().iter().any(|n| n.starts_with("v2.new-")));
    v.unlock(&s(OLD_PASSWORD)).unwrap();
}

/// A binding file left at the old place when a vault set aside is recovered was sealed by that vault's
/// binding, not by the one the recovered vault is tied with: it is that one which is asked to forget it.
#[test]
fn a_binding_file_left_at_the_old_place_is_forgotten_by_the_binding_of_the_vault_recovered() {
    let old = Old::new("stray-bind");
    let b = old.binding.open(FIXTURES[1].1).unwrap();
    let (dek, entries) = {
        let v = old.open();
        let state = guard(&v.state);
        let Inner::Open(o) = &state.inner else { unreachable!("just opened") };
        (o.dek.clone(), o.entries.clone())
    };
    // The vault set aside says another binding sealed for it than the one in use here.
    let mut header = old.header(&old.folder);
    header.binding = BindingKind::SecretService.name().into();
    let aside = old.folder.join(format!("{FILE}.set-aside-1700000000-0"));
    std::fs::write(aside, encode_file(&dek, &b, &header, &entries).unwrap()).unwrap();
    std::fs::remove_file(old.folder.join(FILE)).unwrap();
    // Stopped before anything is forgotten, so the record is still as recovering wrote it.
    let v = old.start_at(at_start(), |point| point == Point::RecordFails);
    v.restore(&s(CODE.trim()), &s("a new master password")).unwrap();
    let record = std::fs::read_to_string(old.new_dir().join(RETIRE)).unwrap();
    assert_eq!(record.lines().nth(1), Some(BindingKind::SecretService.name()), "{record}");
}

/// A recovery that fails after the moved vault's folder was lost puts back what it set aside at the old place:
/// tried again, the code is tried on the same copy as the first time, not on what was moved out of the way.
#[test]
fn a_recovery_that_fails_after_a_lost_folder_puts_back_what_it_set_aside() {
    let old = Old::new("lost-retry");
    old.start().replace(&s("a new master password"), false).unwrap();
    old.write_old_files();
    std::fs::remove_dir_all(old.new_dir()).unwrap();
    let before = old.snapshot();
    let v = old.start_at(at_start(), |point| point == Point::InstallFails);
    assert!(v.restore(&s(CODE.trim()), &s("a recovered password")).is_err());
    assert_eq!(old.snapshot(), before, "nothing more is set aside by a recovery that wasn't made");
    old.start().restore(&s(CODE.trim()), &s("a recovered password")).unwrap();
}

#[path = "vault_0_1_0_tests.rs"]
mod against_0_1_0;
