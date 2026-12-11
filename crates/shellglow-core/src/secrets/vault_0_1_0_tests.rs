// SPDX-License-Identifier: GPL-3.0-only
//! ADR 0036's acceptance against Shellglow 0.1.0 itself, and ADR 0038's and ADR 0039's.
//!
//! `vault_0_1_0` is that release's vault code, unchanged (see its first lines). Here it runs in the same
//! process as the code that moves its vault away, on the same folder and through the same binding: it makes
//! the vaults that are moved, stays open across a move and saves afterwards, and is started anew on what a
//! move leaves behind.
//!
//! What this shows: what 0.1.0's reader and writer do with the files, and that nothing they do reaches the
//! moved vault. What it can't show: two separate programs (here the two share one process, so a lock between
//! them is a lock between two open files, which is how both Windows and Linux count it), 0.1.0's window, and
//! the bindings of other systems than the one the tests run on.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)] // Tests: a failure is the finding.

use super::*;
use crate::secrets::vault_0_1_0 as v010;

/// Typed into 0.1.0 with the accent as a mark of its own: used as those exact bytes.
const PASSWORD: &str = "cafe\u{301} from 0.1.0";
const PASSWORD_NFC: &str = "caf\u{e9} from 0.1.0";
const PIN: &str = "e\u{301}2468";
const PIN_NFC: &str = "\u{e9}2468";

/// Shellglow 0.1.0 started on this folder, the PIN allowed at start.
fn started(w: &Old, bindings: Arc<dyn BindingSource>) -> v010::VaultFile {
    let rules = v010::VaultRules { pin_first_open: false, ..v010::VaultRules::default() };
    let v = v010::VaultFile::new(v010::VaultPlace::testing(&w.folder, bindings), w.clock.clone(), rules);
    v.check();
    v
}

fn start_0_1_0(w: &Old) -> v010::VaultFile {
    started(w, Arc::new(OneBinding(w.binding.clone())))
}

/// A vault as 0.1.0 makes it: an entry, a recovery code, a PIN that opens it at start and unlocking with the
/// account. Gives the copy of 0.1.0 that made it, still open, and the recovery code.
fn made_by_0_1_0(w: &Old) -> (v010::VaultFile, Secret) {
    let old = start_0_1_0(w);
    let code = old.create(&s(PASSWORD), true).unwrap().unwrap();
    old.set("vault/example", &s("example value")).unwrap();
    old.set_pin(&s(PIN)).unwrap();
    old.enable_os_unlock().unwrap();
    (old, code)
}

/// Everything in the moved vault's own folder.
fn moved_files(w: &Old) -> Vec<(String, Vec<u8>)> {
    w.snapshot().into_iter().filter(|(n, _)| n.starts_with("v2/")).collect()
}

/// The fixture the other tests move is a vault 0.1.0 opens, with the password and PIN as they were typed.
#[test]
fn the_fixture_is_a_vault_0_1_0_opens() {
    let w = Old::new("fixture-read-by-0.1.0");
    let old = start_0_1_0(&w);
    assert_eq!(old.status(), v010::VaultStatus::PinReady);
    assert!(old.unlock_pin(&s(OLD_PIN_NFC)).is_err());
    old.unlock_pin(&s(OLD_PIN)).unwrap();
    assert_eq!(old.get("vault/example").unwrap(), Some(s("example value")));
    let old = start_0_1_0(&w);
    assert!(old.unlock(&s(OLD_PASSWORD_NFC)).is_err());
    old.unlock(&s(OLD_PASSWORD)).unwrap();
}

#[test]
fn a_vault_0_1_0_made_is_read_exactly_and_moves_whole() {
    let w = Old::empty("made-by-0.1.0");
    let (old, code) = made_by_0_1_0(&w);
    drop(old);
    assert_eq!(w.header(&w.folder).version, LEGACY);
    let v = w.start();
    assert_eq!(v.status(), VaultStatus::PinReady);
    assert!(matches!(v.unlock_pin(&s(PIN_NFC)), Err(Error::Vault(VaultError::WrongPin))), "never normalised");
    v.unlock_pin(&s(PIN)).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    let v = w.start();
    assert!(matches!(v.unlock(&s(PASSWORD_NFC)), Err(Error::Vault(VaultError::WrongPassword))));
    v.unlock(&s(PASSWORD)).unwrap();
    assert!(v.moves_on_new_credential());
    v.change_password(&s(PASSWORD), &s("a new master password")).unwrap();
    assert!(is_marker(&w.folder.join(FILE)) && !w.folder.join(BIND).exists() && !v.move_unfinished());
    // Everything it had came with it: the entry, the PIN as it was typed, the account, the recovery code.
    let v = w.start();
    assert!(matches!(v.unlock_pin(&s(PIN_NFC)), Err(Error::Vault(VaultError::WrongPin))));
    v.unlock_pin(&s(PIN)).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    w.start().unlock_with_account().unwrap();
    w.start().check_recovery_code(&code).unwrap();
    w.start().unlock(&s("a new master password")).unwrap();
}

/// A 0.1.0 started after the move finds the marker, says the vault is from a newer Shellglow, and neither
/// opens, replaces nor makes anything: not a byte in the folder changes, the record of the move included.
#[test]
fn a_0_1_0_started_after_the_move_refuses_what_is_left_and_makes_no_vault() {
    for by_pin in [false, true] {
        let w = Old::empty("0.1.0-reader");
        let (old, code) = made_by_0_1_0(&w);
        drop(old);
        let v = w.start();
        v.unlock(&s(PASSWORD)).unwrap();
        if by_pin {
            v.set_pin(&s("a new PIN 77")).unwrap();
        } else {
            v.change_password(&s(PASSWORD), &s("a new master password")).unwrap();
        }
        drop(v);
        let before = w.snapshot();
        assert!(!before.iter().any(|(n, _)| n == START_PIN || n == BIND), "no PIN or B of 0.1.0's is left");

        let old = start_0_1_0(&w);
        assert_eq!(old.status(), v010::VaultStatus::Newer);
        assert!(old.unlock(&s(PASSWORD)).is_err() && old.unlock_pin(&s(PIN)).is_err());
        assert!(old.unlock_with_account().is_err());
        assert!(old.restore(&code, &s("another master password")).is_err());
        assert!(old.create(&s("another master password"), false).is_err());
        assert!(old.replace(&s("another master password"), false).is_err(), "never made anew in its place");
        assert!(!old.is_open() && !old.has_pin());
        assert_eq!(w.snapshot(), before, "0.1.0 changed nothing");
        let v = w.start();
        v.unlock(&s(if by_pin { PASSWORD } else { "a new master password" })).unwrap();
        assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    }
}

/// A 0.1.0 left running across the move saves afterwards, as ADR 0036 found: its vault comes back at the old
/// place, over the marker. Whatever it then writes, changes or removes, files and binding items alike, nothing
/// of the moved vault changes; this Shellglow goes on opening and saving the moved vault, and never what 0.1.0
/// left, not even once the moved vault's folder is lost.
#[test]
fn a_0_1_0_left_running_changes_nothing_of_the_moved_vault_whatever_it_writes_or_removes() {
    let w = Old::empty("0.1.0-writer");
    let (old, _) = made_by_0_1_0(&w);
    assert!(old.is_open());
    let v = w.start();
    v.unlock(&s(PASSWORD)).unwrap();
    v.change_password(&s(PASSWORD), &s("a new master password")).unwrap();
    v.set("vault/after", &s("after")).unwrap();
    drop(v);
    let (moved, record) = (moved_files(&w), std::fs::read(w.folder.join(MOVED)).unwrap());

    old.set("vault/stale", &s("stale")).unwrap();
    assert!(!is_marker(&w.folder.join(FILE)), "0.1.0 saved over the marker");
    assert_eq!(w.header(&w.folder).version, LEGACY);
    // The rest of what it can do while open. Some of it fails now that its B's file is gone: either way.
    let _ = old.set_pin(&s("a stale PIN 1"));
    let _ = old.disable_os_unlock();
    let _ = old.enable_os_unlock();
    let _ = old.change_password(&s(PASSWORD), &s("a stale master password"));
    let _ = old.new_recovery_code(&s("a stale master password"));
    old.lock();
    let _ = old.unlock_pin(&s("a stale PIN 1"));
    let _ = old.unlock(&s("a stale master password"));
    assert_eq!(moved_files(&w), moved, "nothing in the moved vault's folder changed");
    assert_eq!(std::fs::read(w.folder.join(MOVED)).unwrap(), record, "nor the record that it moved");

    let opens_the_moved_one = || {
        let v = w.start();
        assert!(v.unlock(&s("a stale master password")).is_err() && v.unlock(&s(PASSWORD)).is_err());
        v.unlock(&s("a new master password")).unwrap();
        assert_eq!(v.get("vault/after").unwrap(), Some(s("after")));
        assert_eq!(v.get("vault/stale").unwrap(), None);
        v.set("vault/more", &s("more")).unwrap();
        w.start().unlock_with_account().unwrap();
        w.start().unlock_pin(&s(PIN)).unwrap();
    };
    let theirs: Vec<_> = w.snapshot().into_iter().filter(|(n, _)| !n.starts_with("v2/")).collect();
    opens_the_moved_one();
    let after: Vec<_> = w.snapshot().into_iter().filter(|(n, _)| !n.starts_with("v2/")).collect();
    assert_eq!(after, theirs, "what 0.1.0 wrote is left alone");

    // It takes its files away again, and a fresh 0.1.0 sets what is left aside and makes a vault of its own.
    for (name, _) in theirs.iter().filter(|(n, _)| n != MOVED) {
        std::fs::remove_file(w.folder.join(name)).unwrap();
    }
    opens_the_moved_one();
    let fresh = start_0_1_0(&w);
    fresh.create(&s("a 0.1.0 vault of its own"), false).unwrap();
    fresh.set("vault/theirs", &s("theirs")).unwrap();
    opens_the_moved_one();
    assert_eq!(std::fs::read(w.folder.join(MOVED)).unwrap(), record);

    // The moved vault's folder lost: 0.1.0's vault at the old place is never opened in its stead.
    std::fs::remove_dir_all(w.new_dir()).unwrap();
    let v = w.start();
    assert_eq!(v.status(), VaultStatus::Damaged);
    assert!(
        v.unlock(&s("a 0.1.0 vault of its own")).is_err() && v.unlock(&s("a new master password")).is_err()
    );
    fresh.set("vault/still theirs", &s("still")).unwrap();
}

/// A new master password or PIN is told from the PIN or master password chosen with 0.1.0 however that one
/// was typed then: here half composed and half not, which no keyboard's one way of typing gives (ADR 0039).
#[test]
fn a_new_credential_is_told_from_a_0_1_0_one_however_that_one_was_typed() {
    let many = "\u{e9}\u{e8}\u{e1}\u{e0} many accents";

    let w = Old::empty("mixed-pin");
    let old = start_0_1_0(&w);
    old.create(&s("a 0.1.0 master password"), false).unwrap();
    old.set_pin(&s("e\u{301}\u{e9} is my pin")).unwrap();
    drop(old);
    let v = w.start();
    v.unlock(&s("a 0.1.0 master password")).unwrap();
    let before = w.snapshot();
    for typed in ["\u{e9}\u{e9} is my pin", "e\u{301}e\u{301} is my pin", "e\u{341}\u{e9} is my pin"] {
        let e = v.change_password(&s("a 0.1.0 master password"), &s(typed)).unwrap_err();
        assert!(matches!(e, Error::Vault(VaultError::MasterIsPin)), "{}: {e}", typed.escape_unicode());
    }
    // One that can be written in too many ways to try them all waits until the PIN is chosen again.
    let e = v.change_password(&s("a 0.1.0 master password"), &s(many)).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::RenewPinFirst)), "{e}");
    assert_eq!(w.snapshot(), before, "a refusal moves nothing");
    v.set_pin(&s("a new PIN 77")).unwrap();
    v.change_password(&s("a 0.1.0 master password"), &s(many)).unwrap();

    let w = Old::empty("mixed-master");
    start_0_1_0(&w).create(&s("e\u{301}\u{e9} master pw"), false).unwrap();
    let v = w.start();
    v.unlock(&s("e\u{301}\u{e9} master pw")).unwrap();
    let before = w.snapshot();
    for typed in ["\u{e9}\u{e9} master pw", "e\u{301}e\u{301} master pw", "\u{e9}e\u{341} master pw"] {
        let e = v.set_pin(&s(typed)).unwrap_err();
        assert!(matches!(e, Error::Vault(VaultError::PinIsMaster)), "{}: {e}", typed.escape_unicode());
    }
    let e = v.set_pin(&s(many)).unwrap_err();
    assert!(matches!(e, Error::Vault(VaultError::RenewMasterFirst)), "{e}");
    assert_eq!(w.snapshot(), before, "a refusal moves nothing");
    v.change_password(&s("e\u{301}\u{e9} master pw"), &s("a new master password")).unwrap();
    v.set_pin(&s(many)).unwrap();
}

/// The same with the real binding of this computer: DPAPI on Windows; on Linux `systemd-creds --user`, or the
/// Secret Service, which the test machine has to offer. 0.1.0 makes the vault and ties it to the account; it
/// moves; 0.1.0 refuses what is left, and what it saves afterwards changes nothing.
#[test]
#[cfg_attr(not(windows), ignore = "needs systemd-creds --user or a Secret Service")]
fn a_vault_0_1_0_tied_with_this_computer_s_own_binding_moves() {
    let w = Old::empty("system");
    let system: Arc<dyn BindingSource> = Arc::new(Tidy::default());
    println!("binding in use: {}", system.best().unwrap().kind().name());
    let old = started(&w, system.clone());
    old.create(&s(PASSWORD), true).unwrap();
    old.set("vault/example", &s("example value")).unwrap();
    old.enable_os_unlock().unwrap();

    let start = || {
        let place = VaultPlace::testing(&w.folder, system.clone());
        let v = VaultFile::new(place, w.clock.clone(), at_start());
        assert!(matches!(v.check(), VaultStatus::Locked | VaultStatus::PinReady));
        v
    };
    start().unlock_with_account().unwrap();
    let v = start();
    v.unlock(&s(PASSWORD)).unwrap();
    v.change_password(&s(PASSWORD), &s("a new master password")).unwrap();
    assert!(is_marker(&w.folder.join(FILE)) && !w.folder.join(BIND).exists() && !v.move_unfinished());
    assert_eq!(started(&w, system.clone()).status(), v010::VaultStatus::Newer);
    let moved = moved_files(&w);
    old.set("vault/stale", &s("stale")).unwrap();
    let _ = old.disable_os_unlock();
    assert_eq!(moved_files(&w), moved);
    let v = start();
    v.unlock(&s("a new master password")).unwrap();
    assert_eq!(v.get("vault/example").unwrap(), Some(s("example value")));
    assert_eq!(v.get("vault/stale").unwrap(), None);
    start().unlock_with_account().unwrap();
}
