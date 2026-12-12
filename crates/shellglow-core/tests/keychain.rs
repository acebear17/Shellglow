// SPDX-License-Identifier: GPL-3.0-only
//! The engine, the vault file and the system keychain earlier versions used: nothing kept without a master
//! password, passwords nothing uses any more, what the lock keeps closed, and the move out of the keychain
//! (ADR 0020 D10). Only in-memory stand-ins and temporary folders are used; the real keychain is never touched.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::{Clock, ManualClock, SystemClock};
use shellglow_core::engine::{Core, Event, Parts};
use shellglow_core::import::Imported;
use shellglow_core::model::{Group, Host};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::secrets::{
    BitwardenAccount, CommandRunner, Keychain, KeychainVault, MemoryKeychain, Output, PassboltAccount,
    SecretProvider, VaultPlace, VaultStatus,
};
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use shellglow_core::{Error, Result};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const MASTER: &str = "correct horse battery";

/// Notes every program it is asked to run, and runs none.
#[derive(Default)]
struct Programs {
    ran: AtomicUsize,
}

impl CommandRunner for Programs {
    fn run(&self, _: &str, _: &[&str], _: &[(&str, &Secret)], _: Option<&Secret>) -> Result<Output> {
        self.ran.fetch_add(1, Ordering::SeqCst);
        Err(Error::Io(std::io::ErrorKind::NotFound.into()))
    }
}

struct Made {
    core: Arc<Core>,
    programs: Arc<Programs>,
    events: Arc<Mutex<Vec<Event>>>,
    folder: PathBuf,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn make(store: Store, keychain: Arc<dyn Keychain>, clock: Arc<dyn Clock>) -> Made {
    let programs = Arc::new(Programs::default());
    let events = Arc::new(Mutex::new(Vec::new()));
    let told = events.clone();
    let folder = std::env::temp_dir().join(format!("shellglow-keychain-{}", shellglow_core::model::new_id()));
    let core = Core::new(Parts {
        store,
        policy: Default::default(),
        keychain,
        vault: VaultPlace::pretend(&folder),
        runner: programs.clone(),
        dialer: Arc::new(Tcp::default()),
        clock,
        profile: std::env::temp_dir().join("shellglow-keychain-test"),
        claims: None,
        tell: Arc::new(move |e| told.lock().unwrap().push(e)),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    Made { core, programs, events, folder }
}

fn plain() -> Made {
    make(Store::memory().unwrap(), Arc::new(MemoryKeychain::new()), Arc::new(SystemClock::new()))
}

/// The same, with a vault made and open.
fn opened(m: Made) -> Made {
    assert_eq!(m.core.check_vault(), VaultStatus::Missing);
    m.core.create_vault(&Secret::new(MASTER)).unwrap();
    m
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_master_password_no_password_is_saved() {
    let Made { core, .. } = &plain();
    assert_eq!(core.check_vault(), VaultStatus::Missing);
    // Nothing to unlock yet.
    assert!(!core.secrets.is_locked());
    let kept = core.keep_secret("web", Secret::new("hunter2")).await;
    assert!(matches!(kept, Err(Error::Denied(_))), "{kept:?}");
    // Nothing was noted as kept, so nothing is swept.
    assert!(core.store.setting::<Vec<String>>("vault.kept").unwrap().unwrap_or_default().is_empty());
    core.sweep_secrets().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn passwords_still_named_somewhere_are_not_swept() {
    let dir = std::env::temp_dir().join(format!("shellglow-sweep-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("profile.db");
    let m = opened(make(
        Store::open(&file).unwrap(),
        Arc::new(MemoryKeychain::new()),
        Arc::new(SystemClock::new()),
    ));
    let core = &m.core;
    let newer = core.keep_secret("newer", Secret::new("one")).await.unwrap();
    let setting = core.keep_secret("setting", Secret::new("two")).await.unwrap();
    let unused = core.keep_secret("unused", Secret::new("three")).await.unwrap();
    // A host written by a newer Shellglow, which this one can't read.
    let db = rusqlite::Connection::open(&file).unwrap();
    let row = format!(r#"{{"id":"h","label":["new"],"options":{{"password":"{newer}"}}}}"#);
    db.execute("INSERT INTO item (kind, id, json) VALUES ('host', 'h', ?1)", [row]).unwrap();
    drop(db);
    let readable = core.store.all::<Host>().unwrap_or_default();
    assert!(!readable.iter().any(|h| h.id == "h"), "the row is meant to be unreadable");
    core.store.set_setting("something.else", &setting.to_string()).unwrap();

    core.sweep_secrets().await;
    assert_eq!(core.secrets.get(&newer).unwrap().expose(), "one");
    assert_eq!(core.secrets.get(&setting).unwrap().expose(), "two");
    assert!(core.secrets.get(&unused).is_err());
    let kept: Vec<String> = core.store.setting("vault.kept").unwrap().unwrap();
    assert_eq!(kept, [newer.to_string(), setting.to_string()]);
    drop(m);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_vault_sweeps_nothing() {
    let m = opened(plain());
    let unused = m.core.keep_secret("unused", Secret::new("three")).await.unwrap();
    m.core.lock();
    m.core.sweep_secrets().await;
    m.core.unlock(&Secret::new(MASTER)).unwrap();
    assert_eq!(m.core.secrets.get(&unused).unwrap().expose(), "three", "left until it can be looked at");
    m.core.sweep_secrets().await;
    assert!(m.core.secrets.get(&unused).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn password_managers_are_left_alone_while_locked() {
    let m = opened(plain());
    let (core, programs) = (&m.core, &m.programs);
    core.lock();
    assert!(core.secrets.is_locked());
    let passbolt = PassboltAccount {
        address: "https://pass.example.com".into(),
        key: Secret::new(
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\nxcaG\n-----END PGP PRIVATE KEY BLOCK-----",
        ),
        passphrase: Secret::new("correct horse"),
    };
    let bitwarden = BitwardenAccount {
        client_id: Secret::new("user.abc"),
        client_secret: Secret::new("s3cr3t"),
        password: Secret::new("master"),
    };
    let denied = |r: Result<_>| matches!(r, Err(Error::Denied(_)));
    assert!(denied(core.passbolt_connect(&passbolt, &|| false).map(|_| ())));
    assert!(denied(core.bitwarden_connect("https://vault.bitwarden.com", &bitwarden, &|| false).map(|_| ())));
    assert!(denied(core.forget_manager("passbolt")));
    assert!(denied(core.set_manager("bitwarden", true)));
    assert!(core.bitwarden_search("web").is_err());
    assert_eq!(programs.ran.load(Ordering::SeqCst), 0, "no password manager was asked anything");
    assert!(!core.manager_on("bitwarden"));
}

#[tokio::test(flavor = "multi_thread")]
async fn locking_by_itself_is_told_once() {
    let clock = Arc::new(ManualClock::new(1_000_000));
    let m = opened(make(Store::memory().unwrap(), Arc::new(MemoryKeychain::new()), clock.clone()));
    let (core, events) = (&m.core, &m.events);
    let pin = Secret::new("246813");
    core.set_pin(&pin).unwrap();
    core.secrets.set_auto_lock(Some(1));
    core.secrets.touch();
    let told = || events.lock().unwrap().iter().filter(|e| **e == Event::Locked).count();
    core.tick();
    assert_eq!(told(), 0);
    clock.advance(61);
    for _ in 0..3 {
        core.tick();
    }
    assert!(core.secrets.is_locked());
    assert_eq!(told(), 1);
    // Open again, and later locked again: told again.
    core.unlock_pin(&pin).unwrap();
    core.tick();
    clock.advance(61);
    core.tick();
    core.tick();
    assert_eq!(told(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_import_is_undone_as_one_step() {
    let Made { core, .. } = &plain();
    let group = Group { id: "g".into(), name: "Servers".into(), ..Group::default() };
    let host = |id: &str| Host {
        id: id.into(),
        label: id.into(),
        address: format!("{id}.example.com"),
        group: Some("g".into()),
        ..Host::default()
    };
    let found = Imported { hosts: vec![host("web"), host("db")], groups: vec![group], ..Imported::default() };
    let report = core.add_import(found).unwrap();
    assert_eq!(report.added.len(), 2);
    assert_eq!((core.hosts().len(), core.groups().len()), (2, 1));
    let step = core.store.newest_change().unwrap();
    core.undo(step).unwrap();
    assert_eq!((core.hosts().len(), core.groups().len()), (0, 0));
    assert_eq!(core.store.newest_change(), None, "nothing else was left to undo");
}

// ---- ADR 0020 D10: moving what earlier versions kept in the keychain ----

/// A keychain as an earlier version left it: two named passwords (one long enough to be kept in pieces), a
/// password manager's sign-in and the old PIN's verifier.
fn earlier_keychain() -> Arc<MemoryKeychain> {
    let chain = Arc::new(MemoryKeychain::with_limit(64));
    let old = KeychainVault::new(chain.clone());
    old.put(&SecretRef::Vault("web".into()), &Secret::new("hunter2")).unwrap();
    old.put(&SecretRef::Vault("key".into()), &Secret::new("k".repeat(300))).unwrap();
    old.keep_own("bitwarden/password", &Secret::new("bw master")).unwrap();
    old.keep_own("passbolt/passphrase", &Secret::new("pb phrase")).unwrap();
    chain.set("lock/verifier", &Secret::new("old pin verifier")).unwrap();
    chain
}

#[tokio::test(flavor = "multi_thread")]
async fn the_keychain_s_secrets_move_into_the_vault_and_leave_the_keychain() {
    let chain = earlier_keychain();
    let m = make(Store::memory().unwrap(), chain.clone(), Arc::new(SystemClock::new()));
    assert!(m.core.keychain_has_secrets());
    assert!(m.core.move_keychain_secrets().is_err(), "not before the vault is open");
    assert!(!chain.names().is_empty());
    let m = opened(m);
    assert_eq!(m.core.move_keychain_secrets().unwrap(), 4);
    assert!(chain.names().is_empty(), "left behind: {:?}", chain.names());
    assert!(!m.core.keychain_has_secrets());
    assert_eq!(m.core.secrets.get(&SecretRef::Vault("web".into())).unwrap().expose(), "hunter2");
    assert_eq!(m.core.secrets.get(&SecretRef::Vault("key".into())).unwrap().expose(), "k".repeat(300));
    let new = KeychainVault::new(m.core.secrets.keychain());
    assert_eq!(new.own("bitwarden/password").unwrap().unwrap().expose(), "bw master");
    assert_eq!(new.own("passbolt/passphrase").unwrap().unwrap().expose(), "pb phrase");
    // The old PIN never comes along.
    assert_eq!(m.core.secrets.keychain().get("lock/verifier").unwrap(), None);
    // Whatever was moved survives the lock: it is in the file.
    m.core.lock();
    m.core.unlock(&Secret::new(MASTER)).unwrap();
    assert_eq!(m.core.secrets.get(&SecretRef::Vault("web".into())).unwrap().expose(), "hunter2");
}

/// A keychain that stops answering after a number of reads.
struct Fails {
    inner: Arc<MemoryKeychain>,
    reads_left: AtomicUsize,
}
impl Keychain for Fails {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        if self.reads_left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_err() {
            return Err(Error::Store("the keychain stopped answering".into()));
        }
        self.inner.get(name)
    }
    fn set(&self, name: &str, value: &Secret) -> Result<()> {
        self.inner.set(name, value)
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.inner.delete(name)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_halfway_through_leaves_every_keychain_entry_in_place() {
    let chain = earlier_keychain();
    let before: Vec<(String, Secret)> =
        chain.names().into_iter().map(|n| (n.clone(), chain.get(&n).unwrap().unwrap())).collect();
    // Enough reads for the list and the first secret, not for the rest.
    let failing = Arc::new(Fails { inner: chain.clone(), reads_left: AtomicUsize::new(3) });
    let m = opened(make(Store::memory().unwrap(), failing, Arc::new(SystemClock::new())));
    assert!(m.core.move_keychain_secrets().is_err());
    let after: Vec<(String, Secret)> =
        chain.names().into_iter().map(|n| (n.clone(), chain.get(&n).unwrap().unwrap())).collect();
    assert_eq!(after, before, "the keychain is exactly as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_the_vault_already_holds_is_newer_and_the_keychain_s_copy_never_replaces_it() {
    // A move that stopped halfway, then the person changed that password in the vault.
    let chain = earlier_keychain();
    let m = opened(make(Store::memory().unwrap(), chain.clone(), Arc::new(SystemClock::new())));
    m.core.secrets.put(&SecretRef::Vault("web".into()), &Secret::new("changed since")).unwrap();
    KeychainVault::new(m.core.secrets.keychain())
        .keep_own("bitwarden/password", &Secret::new("bw changed"))
        .unwrap();
    assert_eq!(m.core.move_keychain_secrets().unwrap(), 2, "only what the vault didn't have");
    assert!(chain.names().is_empty(), "the old copies go too: {:?}", chain.names());
    assert_eq!(m.core.secrets.get(&SecretRef::Vault("web".into())).unwrap().expose(), "changed since");
    let new = KeychainVault::new(m.core.secrets.keychain());
    assert_eq!(new.own("bitwarden/password").unwrap().unwrap().expose(), "bw changed");
    assert_eq!(new.own("passbolt/passphrase").unwrap().unwrap().expose(), "pb phrase");
}
