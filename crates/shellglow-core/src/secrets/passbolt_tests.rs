// SPDX-License-Identifier: GPL-3.0-only
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::secrets::{Keychain, MemoryKeychain};

#[path = "../../tests/common/passbolt_server.rs"]
mod server;
use server::{ADDRESS, FORBIDDEN, PASSPHRASE, Server, V4, V4_PLAIN, V5_BROKEN, V5_OWN, V5_SHARED, keys};

fn account() -> PassboltAccount {
    PassboltAccount {
        address: format!("{ADDRESS}/"),
        // The recovery kit has words around the key.
        key: Secret::new(format!(
            "Passbolt recovery kit\r\n\r\n{}\r\nKeep it somewhere safe.\r\n",
            keys().armored
        )),
        passphrase: Secret::new(PASSPHRASE),
    }
}

fn connected() -> (Arc<Server>, Passbolt, Arc<MemoryKeychain>) {
    let server = Arc::new(Server::default());
    let chain = Arc::new(MemoryKeychain::new());
    let bolt = Passbolt::new(server.clone()).keeping(Arc::new(KeychainVault::new(chain.clone())));
    assert_eq!(bolt.connect(&account(), &|| false).unwrap(), ProviderStatus::Ready);
    (server, bolt, chain)
}

fn get(bolt: &Passbolt, id: &str, field: &str) -> Result<Secret> {
    bolt.get(&SecretRef::Passbolt(format!("passbolt://{id}/{field}")))
}

#[test]
fn an_answer_is_as_large_as_adr_0044_allows_and_only_the_list_larger() {
    let (server, bolt, _) = connected();
    assert!(!bolt.list().unwrap().is_empty());
    get(&bolt, V4, "password").unwrap();
    let most = server.most();
    assert!(most.iter().any(|(t, _)| t == "/resources.json"));
    for (target, bytes) in most {
        let allowed = if target == "/resources.json" { 256 << 20 } else { 16 << 20 };
        assert_eq!(bytes, allowed, "{target}");
    }
}

#[test]
fn every_field_of_both_kinds_of_resource_is_read() {
    let (_, bolt, _) = connected();
    let field = |id, f| get(&bolt, id, f).map(|s| s.expose().to_string());
    assert_eq!(field(V4, "password").unwrap(), "hun\"ter2");
    assert_eq!(field(V4, "username").unwrap(), "joe");
    assert_eq!(field(V4, "uri").unwrap(), "ssh://web.example.com");
    assert_eq!(field(V4, "name").unwrap(), "Web server");
    // Empty in the details, so the secret's own is given.
    assert_eq!(field(V4, "description").unwrap(), "the old one");
    // A secret that is the password alone.
    assert_eq!(field(V4_PLAIN, "password").unwrap(), "s3cret pass");
    assert_eq!(field(V4_PLAIN, "description").unwrap(), "plain one");
    // v5: the details are encrypted to the account's key, or to the organisation's shared key.
    assert_eq!(field(V5_OWN, "password").unwrap(), "db-pass");
    assert_eq!(field(V5_OWN, "username").unwrap(), "dba");
    assert_eq!(field(V5_OWN, "uri").unwrap(), "db.example.com");
    assert_eq!(field(V5_OWN, "description").unwrap(), "from secret");
    assert_eq!(field(V5_SHARED, "name").unwrap(), "Shared box");
    assert_eq!(field(V5_SHARED, "password").unwrap(), "team-pass");
    assert_eq!(field(V5_SHARED, "description").unwrap(), "team");
    assert!(matches!(field(V5_SHARED, "uri"), Err(Error::NotFound(_))));
    assert!(matches!(field("99999999-9999-4999-8999-999999999999", "password"), Err(Error::NotFound(_))));
}

#[test]
fn the_session_is_kept_and_signed_in_again_once_it_has_ended() {
    let (server, bolt, _) = connected();
    let logins = || server.asked().iter().filter(|a| *a == "POST /auth/login.json").count();
    assert_eq!(logins(), 2, "GPGAuth takes two steps");
    get(&bolt, V4, "password").unwrap();
    get(&bolt, V4, "username").unwrap();
    assert_eq!(logins(), 2, "the session from connecting is used");
    let kinds = || server.asked().iter().filter(|a| a.starts_with("GET /resource-types/")).count();
    assert_eq!(kinds(), 1, "a kind of resource is asked for once");
    // Refused to a session that is still signed in: not a reason to sign in again.
    assert!(get(&bolt, FORBIDDEN, "password").is_err());
    assert_eq!(logins(), 2);
    assert!(server.cookies().iter().any(|c| c.contains("passbolt_session=") && c.contains("csrfToken=")));
    assert!(!server.cookies().iter().any(|c| c.contains("theme=")), "only the session's own cookies go back");
    server.expire();
    assert_eq!(get(&bolt, V4, "password").unwrap().expose(), "hun\"ter2");
    assert_eq!(logins(), 4);
    assert!(server.asked().contains(&"GET /auth/is-authenticated.json".to_string()));
    // Nothing is ever written or changed on the server: only signing in and out are sent.
    for asked in server.asked() {
        assert!(asked.starts_with("GET ") || asked == "POST /auth/login.json", "{asked}");
    }
    bolt.forget().unwrap();
    assert_eq!(server.asked().last().unwrap(), "POST /auth/logout.json");
    assert_eq!(server.signed_in(), 0);
    assert!(get(&bolt, V4, "password").is_err());
}

#[test]
fn the_account_is_kept_in_the_vault_and_only_there() {
    // A keychain that holds little, so the key is kept in pieces as a real one keeps it.
    let server = Arc::new(Server::default());
    let chain = Arc::new(MemoryKeychain::with_limit(64));
    let vault = Arc::new(KeychainVault::new(chain.clone()));
    let bolt = Passbolt::new(server.clone()).keeping(vault.clone());
    assert_eq!(bolt.connect(&account(), &|| false).unwrap(), ProviderStatus::Ready);
    // Only the key is kept, not the words of the kit around it; no list shows it, no reference reaches it.
    let kept = vault.own("passbolt/key").unwrap().unwrap();
    assert!(kept.expose().starts_with("-----BEGIN PGP PRIVATE KEY BLOCK-----"), "{kept:?}");
    assert!(kept.expose().ends_with("-----END PGP PRIVATE KEY BLOCK-----"));
    assert!(chain.names().iter().any(|n| n.starts_with("piece/")));
    assert!(vault.list().unwrap().is_empty());
    assert!(vault.get(&SecretRef::Vault("passbolt/key".into())).is_err());
    assert_eq!(bolt.status(), ProviderStatus::Ready);

    // The server's address is kept with the key: after a restart the account is found again, settings or not.
    assert_eq!(vault.own("passbolt/address").unwrap().unwrap().expose(), ADDRESS);
    let again = Passbolt::new(server.clone()).keeping(vault.clone());
    let me = || server.asked().iter().filter(|a| *a == "GET /users/me.json").count();
    let before = me();
    assert_eq!(again.status(), ProviderStatus::Ready);
    assert_eq!(me(), before + 1, "a session signed in for the check isn't asked about again");
    again.set_address(ADDRESS);
    assert_eq!(get(&again, V4, "username").unwrap().expose(), "joe");
    // Settings changed to name another server, from outside or not, never send the key there: it has to be
    // connected again.
    let before = server.asked().len();
    for elsewhere in ["https://evil.example.com", "http://pass.example.com"] {
        again.set_address(elsewhere);
        assert!(matches!(get(&again, V4, "password"), Err(Error::Auth(_))), "{elsewhere}");
        assert_eq!(again.status(), ProviderStatus::NotConnected);
    }
    assert_eq!(server.asked().len(), before);
    again.set_address("");
    assert_eq!(get(&again, V4, "username").unwrap().expose(), "joe");
    // Connected before the address was kept: taken from the settings once.
    vault.forget_own("passbolt/address").unwrap();
    let older = Passbolt::new(server.clone()).keeping(vault.clone());
    assert_eq!(older.status(), ProviderStatus::NotConnected);
    older.set_address(&format!("{ADDRESS}/"));
    assert_eq!(older.status(), ProviderStatus::Ready);
    assert_eq!(vault.own("passbolt/address").unwrap().unwrap().expose(), ADDRESS);
    // Another account, taken back once the server had answered: the first one stays as it was.
    let other = PassboltAccount { address: "https://nobody.example.com".into(), ..account() };
    assert_eq!(bolt.connect(&other, &|| false).unwrap(), ProviderStatus::Unreachable);
    let checks = std::cell::Cell::new(0);
    let once_answered = || {
        checks.set(checks.get() + 1);
        checks.get() > 2
    };
    let live = server.signed_in();
    assert!(matches!(bolt.connect(&account(), &once_answered), Err(Error::Cancelled)));
    assert_eq!(server.signed_in(), live, "the session it made is signed out");
    assert_eq!(vault.own("passbolt/key").unwrap().unwrap(), kept);

    bolt.forget().unwrap();
    assert!(!chain.names().iter().any(|n| n.starts_with("own/") || n.starts_with("piece/")));
    assert_eq!(bolt.status(), ProviderStatus::NotConnected);
}

#[test]
fn an_account_that_cannot_be_kept_leaves_the_one_before_as_it_was() {
    /// A keychain that refuses to keep the passphrase once told to.
    struct Refuses {
        inner: MemoryKeychain,
        on: std::sync::atomic::AtomicBool,
    }
    impl Keychain for Refuses {
        fn get(&self, name: &str) -> Result<Option<Secret>> {
            self.inner.get(name)
        }
        fn set(&self, name: &str, value: &Secret) -> Result<()> {
            if self.on.load(std::sync::atomic::Ordering::SeqCst) && name == "own/passbolt/passphrase" {
                return Err(Error::Store("the system keychain is full".into()));
            }
            self.inner.set(name, value)
        }
        fn delete(&self, name: &str) -> Result<()> {
            self.inner.delete(name)
        }
        fn max_len(&self) -> usize {
            self.inner.max_len()
        }
    }
    let chain = Arc::new(Refuses { inner: MemoryKeychain::new(), on: Default::default() });
    let vault = Arc::new(KeychainVault::new(chain.clone()));
    vault.keep_own("passbolt/key", &Secret::new("the key before")).unwrap();
    vault.keep_own("passbolt/passphrase", &Secret::new("the passphrase before")).unwrap();
    chain.on.store(true, std::sync::atomic::Ordering::SeqCst);
    let bolt = Passbolt::new(Arc::new(Server::default())).keeping(vault.clone());
    assert!(matches!(bolt.connect(&account(), &|| false), Err(Error::Store(_))));
    assert_eq!(vault.own("passbolt/key").unwrap().unwrap().expose(), "the key before");
    assert_eq!(vault.own("passbolt/passphrase").unwrap().unwrap().expose(), "the passphrase before");
}

#[test]
fn an_account_is_kept_in_one_write_so_a_lock_halfway_mixes_nothing() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    /// A vault that locks after so many writes; it writes several values together, as the vault file does.
    struct LocksAfter {
        inner: MemoryKeychain,
        left: AtomicUsize,
    }
    impl LocksAfter {
        fn write(&self) -> Result<()> {
            match self.left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)) {
                Ok(_) => Ok(()),
                Err(_) => Err(Error::Denied("Shellglow is locked".into())),
            }
        }
    }
    impl Keychain for LocksAfter {
        fn get(&self, name: &str) -> Result<Option<Secret>> {
            self.inner.get(name)
        }
        fn set(&self, name: &str, value: &Secret) -> Result<()> {
            self.write()?;
            self.inner.set(name, value)
        }
        fn delete(&self, name: &str) -> Result<()> {
            self.write()?;
            self.inner.delete(name)
        }
        fn change_all(&self, changes: &[(&str, Option<&Secret>)]) -> Result<()> {
            self.write()?;
            for (name, value) in changes {
                match value {
                    Some(v) => self.inner.set(name, v)?,
                    None => self.inner.delete(name)?,
                }
            }
            Ok(())
        }
        fn max_len(&self) -> usize {
            self.inner.max_len()
        }
    }
    let chain = Arc::new(LocksAfter { inner: MemoryKeychain::new(), left: AtomicUsize::new(usize::MAX) });
    let vault = Arc::new(KeychainVault::new(chain.clone()));
    vault.keep_own("passbolt/key", &Secret::new("the key before")).unwrap();
    vault.keep_own("passbolt/passphrase", &Secret::new("the passphrase before")).unwrap();
    // The app locks right after the next write.
    chain.left.store(1, Ordering::SeqCst);
    let bolt = Passbolt::new(Arc::new(Server::default())).keeping(vault.clone());
    assert_eq!(bolt.connect(&account(), &|| false).unwrap(), ProviderStatus::Ready);
    assert!(
        vault.own("passbolt/key").unwrap().unwrap().expose().starts_with("-----BEGIN PGP PRIVATE KEY BLOCK")
    );
    assert_eq!(vault.own("passbolt/passphrase").unwrap().unwrap().expose(), PASSPHRASE);
    assert_eq!(vault.own("passbolt/address").unwrap().unwrap().expose(), ADDRESS);
    // Forgotten in one write too.
    chain.left.store(1, Ordering::SeqCst);
    bolt.forget().unwrap();
    assert!(chain.inner.names().is_empty());
}

#[test]
fn why_it_did_not_connect_is_said_plainly_and_nothing_is_kept() {
    let try_with = |server: Arc<Server>, account: PassboltAccount| {
        let chain = Arc::new(MemoryKeychain::new());
        let bolt = Passbolt::new(server).keeping(Arc::new(KeychainVault::new(chain.clone())));
        let got = bolt.connect(&account, &|| false);
        assert!(chain.names().is_empty(), "nothing is kept");
        got
    };
    // A wrong passphrase is found out before any server is asked.
    let server = Arc::new(Server::default());
    let wrong = PassboltAccount { passphrase: Secret::new("wrong"), ..account() };
    assert_eq!(try_with(server.clone(), wrong).unwrap(), ProviderStatus::Refused);
    assert!(server.asked().is_empty());
    // A key the server doesn't know.
    let stranger = PassboltAccount { key: Secret::new(keys().shared_armored.as_str()), ..account() };
    assert_eq!(try_with(server.clone(), stranger).unwrap(), ProviderStatus::Refused);
    // A second step when signing in.
    let mfa = Arc::new(Server::default());
    mfa.mfa.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(try_with(mfa.clone(), account()).unwrap(), ProviderStatus::Mfa);
    assert_eq!(mfa.signed_in(), 0, "the session made before the second step was asked for is signed out");
    // Nobody there.
    let elsewhere = PassboltAccount { address: "https://nobody.example.com".into(), ..account() };
    assert_eq!(try_with(server.clone(), elsewhere).unwrap(), ProviderStatus::Unreachable);
    // Never a plain address, never without a passphrase or a key: refused before anything is sent.
    let before = server.asked().len();
    for address in [
        "",
        "http://pass.example.com",
        "pass.example.com",
        "https://",
        "https://a b",
        "https://joe:pw@pass.example.com",
        "https://-x",
        "https://pass.example.com/?x=$(y)",
    ] {
        let bad = PassboltAccount { address: address.into(), ..account() };
        assert!(matches!(try_with(server.clone(), bad), Err(Error::Invalid(_))), "{address}");
    }
    for bad in [
        PassboltAccount { passphrase: Secret::new(""), ..account() },
        PassboltAccount { key: Secret::new("nothing like a key"), ..account() },
    ] {
        assert!(matches!(try_with(server.clone(), bad), Err(Error::Invalid(_))));
    }
    assert_eq!(server.asked().len(), before);
    // A read says the same, plainly.
    let mfa = Arc::new(Server::default());
    let chain = Arc::new(MemoryKeychain::new());
    let bolt = Passbolt::new(mfa.clone()).keeping(Arc::new(KeychainVault::new(chain)));
    bolt.connect(&account(), &|| false).unwrap();
    mfa.expire();
    mfa.mfa.store(true, std::sync::atomic::Ordering::SeqCst);
    let e = get(&bolt, V4, "password").unwrap_err();
    assert!(matches!(e, Error::Unsupported(_)) && e.to_string().contains("MFA"), "{e}");
    assert_eq!(bolt.status(), ProviderStatus::Mfa);
    // Cancelled before anything was sent.
    let chain = Arc::new(MemoryKeychain::new());
    let bolt = Passbolt::new(server.clone()).keeping(Arc::new(KeychainVault::new(chain.clone())));
    let before = server.asked().len();
    assert!(matches!(bolt.connect(&account(), &|| true), Err(Error::Cancelled)));
    assert_eq!(server.asked().len(), before);
    assert!(chain.names().is_empty());
    // Cancelled between the steps of signing in: nothing more is sent.
    let asked = Arc::new(Server::default());
    let bolt = Passbolt::new(asked.clone()).keeping(Arc::new(KeychainVault::new(chain.clone())));
    let checks = std::cell::Cell::new(0);
    let after_one = || {
        checks.set(checks.get() + 1);
        checks.get() > 1
    };
    assert!(matches!(bolt.connect(&account(), &after_one), Err(Error::Cancelled)));
    assert_eq!(asked.asked(), ["POST /auth/login.json"]);
    assert!(chain.names().is_empty());
    // Cancelled once signing in had worked: the session it made is signed out.
    let checks = std::cell::Cell::new(0);
    let once_signed_in = || {
        checks.set(checks.get() + 1);
        checks.get() > 2
    };
    assert!(matches!(bolt.connect(&account(), &once_signed_in), Err(Error::Cancelled)));
    assert!(asked.asked().contains(&"GET /users/me.json".to_string()));
    assert_eq!(asked.signed_in(), 0, "a session made only to be cancelled is signed out");
    assert!(chain.names().is_empty());
}

#[test]
fn a_session_made_while_the_account_was_forgotten_is_not_kept() {
    let (server, bolt, _) = connected();
    let talk = Talk { web: &*bolt.web, address: ADDRESS, cancelled: None };
    let key = Key::read(&account().key, &account().passphrase).unwrap();
    let generation = bolt.kept.lock().unwrap().generation;
    let session = talk.sign_in(&key).unwrap();
    bolt.forget().unwrap();
    let signed = Signed { address: ADDRESS.into(), fingerprint: key.fingerprint.clone(), session };
    assert!(!bolt.keep_session(generation, false, signed, &talk));
    assert!(bolt.kept.lock().unwrap().signed.is_none());
    assert_eq!(server.signed_in(), 0);
}

#[test]
fn a_session_made_while_the_app_locked_is_not_kept() {
    let server = Arc::new(Server::default());
    let vault = Arc::new(KeychainVault::new(Arc::new(MemoryKeychain::new())));
    let bolt = Arc::new(Passbolt::new(server.clone()).keeping(vault));
    let locker = bolt.clone();
    // The app locks as the account is being kept.
    let commit = move || {
        locker.lock();
        Ok(())
    };
    assert_eq!(bolt.connect_then(&account(), &|| false, &commit).unwrap(), ProviderStatus::Ready);
    assert_eq!(server.signed_in(), 0, "its session was signed out, not kept");
}

#[test]
fn locking_lets_the_session_go() {
    let (server, bolt, _) = connected();
    assert_eq!(server.signed_in(), 1);
    bolt.lock();
    assert_eq!(server.signed_in(), 0);
    // The account stays: the next read signs in again.
    assert_eq!(get(&bolt, V4, "username").unwrap().expose(), "joe");
}

#[test]
fn a_message_is_refused_before_it_can_cost_much() {
    use pgp::composed::{ArmorOptions, MessageBuilder};
    use pgp::crypto::sym::SymmetricKeyAlgorithm;
    let key = Key::read(&account().key, &account().passphrase).unwrap();
    let ours = &keys().public.public_subkeys[0];
    let theirs = &keys().shared_public.public_subkeys[0];
    // Copies of the message's key: for us, for someone else, or for anyone at all.
    let sealed = |ours_named: usize, theirs_named: usize, anyone: usize| {
        let mut rng = rand::thread_rng();
        let mut builder = MessageBuilder::from_bytes("", b"hello".to_vec())
            .seipd_v1(&mut rng, SymmetricKeyAlgorithm::AES128);
        for _ in 0..ours_named {
            builder.encrypt_to_key(&mut rng, ours).unwrap();
        }
        for _ in 0..theirs_named {
            builder.encrypt_to_key(&mut rng, theirs).unwrap();
        }
        for _ in 0..anyone {
            builder.encrypt_to_key_anonymous(&mut rng, ours).unwrap();
        }
        builder.to_armored_string(&mut rng, ArmorOptions::default()).unwrap()
    };
    let read = |armored: String| key.decrypt(armored.as_bytes()).map(|t| t.to_vec());
    assert_eq!(read(sealed(1, 0, 0)).unwrap(), b"hello");
    // A part that didn't unlock isn't tried again: each try costs a passphrase derivation.
    let wrong = Key::read(&account().key, &Secret::new("wrong")).unwrap();
    assert_eq!(wrong.unlock(Part::Primary).err(), Some(Trouble::Refused));
    assert_eq!(wrong.failed.borrow().len(), 1);
    assert_eq!(wrong.unlock(Part::Primary).err(), Some(Trouble::Refused));
    assert_eq!(wrong.failed.borrow().len(), 1);
    // Only the part the message was for was unlocked: no passphrase derivation for the rest.
    assert!(key.key.borrow().primary_key.secret_params().is_encrypted());
    assert_eq!(read(sealed(1, MOST_RECIPIENTS - 1, 0)).unwrap(), b"hello");
    // Each copy the key could open would cost a private-key operation: one at most is tried.
    for (ours, theirs, anyone) in [(2, 0, 0), (0, 0, 1), (1, 0, 1), (1, MOST_RECIPIENTS, 0)] {
        assert_eq!(
            read(sealed(ours, theirs, anyone)).err(),
            Some(Trouble::Unknown),
            "{ours} {theirs} {anyone}"
        );
    }
    assert_eq!(key.decrypt(&vec![b'x'; MOST_SEALED + 1]).err(), Some(Trouble::Unknown));
}

#[test]
fn what_is_inside_a_message_is_bounded_too() {
    use pgp::composed::{ArmorOptions, MessageBuilder};
    use pgp::crypto::hash::HashAlgorithm;
    use pgp::crypto::sym::SymmetricKeyAlgorithm;
    use pgp::types::CompressionAlgorithm;
    let key = Key::read(&account().key, &account().passphrase).unwrap();
    let (signer, _) = SignedSecretKey::from_string(&keys().shared_armored).unwrap();
    let sealed = |text: Vec<u8>, compressed: bool, signatures: usize| {
        let mut rng = rand::thread_rng();
        let mut builder =
            MessageBuilder::from_bytes("", text).seipd_v1(&mut rng, SymmetricKeyAlgorithm::AES128);
        if compressed {
            builder.compression(CompressionAlgorithm::ZLIB);
        }
        for _ in 0..signatures {
            builder.sign(&signer.primary_key, Password::empty(), HashAlgorithm::Sha256);
        }
        builder.encrypt_to_key(&mut rng, &keys().public.public_subkeys[0]).unwrap();
        builder.to_armored_string(&mut rng, ArmorOptions::default()).unwrap()
    };
    let read = |armored: String| key.decrypt(armored.as_bytes()).map(|t| t.to_vec());
    // As GnuPG and OpenPGP.js send them: compressed, signed, or both.
    for (compressed, signatures) in [(false, 0), (true, 0), (false, 1), (true, 1), (true, MOST_SIGNATURES)] {
        assert_eq!(read(sealed(b"hello".to_vec(), compressed, signatures)).unwrap(), b"hello");
    }
    // Each signature costs a hash of everything; a small message mustn't unfold into a huge one.
    assert_eq!(read(sealed(b"hello".to_vec(), false, MOST_SIGNATURES + 1)).err(), Some(Trouble::Unknown));
    assert_eq!(read(sealed(vec![b'x'; MOST_SEALED + 1], true, 0)).err(), Some(Trouble::Unknown));
    assert_eq!(read(sealed(vec![b'x'; MOST_PLAIN + 1], false, 0)).err(), Some(Trouble::Unknown));
}

#[test]
fn the_organisation_keys_are_asked_for_once() {
    let (server, bolt, _) = connected();
    bolt.list().unwrap();
    assert_eq!(server.asked().iter().filter(|a| a.contains("/metadata/keys")).count(), 1);
}

#[test]
fn a_password_is_read_without_its_details() {
    let (server, bolt, _) = connected();
    assert_eq!(get(&bolt, V5_SHARED, "password").unwrap().expose(), "team-pass");
    assert!(!server.asked().iter().any(|a| a.contains("/metadata/")), "{:?}", server.asked());
}

#[test]
fn lists_hold_names_only() {
    let (server, bolt, _) = connected();
    let names = bolt.list().unwrap();
    let labels: Vec<&str> = names.iter().map(|n| n.label.as_str()).collect();
    // One whose details can't be read is left out, not the whole list.
    assert_eq!(labels, ["Web server", "Router", "Database", "Shared box"]);
    assert_eq!(names[0].reference.to_string(), format!("passbolt://{V4}/password"));
    assert!(!format!("{names:?}").contains(V5_BROKEN));
    assert!(!server.asked().iter().any(|a| a.contains("/secrets/")), "no secret is fetched for a list");
    // Without the organisation's keys, a list would leave out what they open: it isn't given at all.
    server.keys_broken.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(bolt.list().is_err());
}

#[test]
fn a_server_whose_certificate_is_not_trusted_is_said_so() {
    struct Untrusted;
    impl PassboltWeb for Untrusted {
        fn send(&self, _: &str, _: &WebRequest<'_>) -> Result<WebAnswer> {
            Err(Error::HostKey("pass.example.com: unknown issuer".into()))
        }
    }
    let vault = Arc::new(KeychainVault::new(Arc::new(MemoryKeychain::new())));
    let bolt = Passbolt::new(Arc::new(Untrusted)).keeping(vault);
    assert_eq!(bolt.connect(&account(), &|| false).unwrap(), ProviderStatus::Untrusted);
}

#[test]
fn without_an_account_nothing_is_asked() {
    let server = Arc::new(Server::default());
    let bolt =
        Passbolt::new(server.clone()).keeping(Arc::new(KeychainVault::new(Arc::new(MemoryKeychain::new()))));
    assert_eq!(bolt.status(), ProviderStatus::NotConnected);
    assert!(matches!(get(&bolt, V4, "password"), Err(Error::Auth(_))));
    assert!(bolt.list().is_err());
    assert!(server.asked().is_empty());
    // References that aren't Passbolt's own never reach it.
    assert!(get(&bolt, "../x", "password").is_err());
    assert!(bolt.get(&SecretRef::OnePassword("op://a/b/c".into())).is_err());
    assert!(server.asked().is_empty());
}

#[test]
fn what_the_server_sends_is_read_carefully() {
    assert_eq!(unescape("a+b%2Fc%5C+d").unwrap().as_str(), "a b/c d");
    assert!(unescape("%4").is_none() && unescape("%zz").is_none());
    assert!(token_ok("gpgauthv1.3.0|36|00000000-0000-4000-8000-000000000001|gpgauthv1.3.0"));
    for bad in [
        "gpgauthv1.3.0|36|00000000-0000-4000-8000-000000000001|gpgauthv1.2.0",
        "gpgauthv1.3.0|35|00000000-0000-4000-8000-000000000001|gpgauthv1.3.0",
        "gpgauthv1.3.0|36|00000000-0000-4000-8000-00000000000\"|gpgauthv1.3.0",
        "other|1|a|other",
        "gpgauth|1|a",
        "gpgauthv1.2.0|36|00000000-0000-4000-8000-000000000001|gpgauthv1.2.0",
        "gpgauthv1.3.0|5|abcde|gpgauthv1.3.0",
        "gpgauthv1.3.0|36|zzzzzzzz-0000-4000-8000-000000000001|gpgauthv1.3.0",
        "gpgauthv1.3.0|36|000000000-000-4000-8000-000000000001|gpgauthv1.3.0",
    ] {
        assert!(!token_ok(bad), "{bad}");
    }
    assert_eq!(cookie("passbolt_session=abc; path=/; secure"), Some(("passbolt_session", "abc")));
    assert_eq!(cookie("nothing"), None);
    let (endpoint, base) = split_address("https://pass.example.com:8443/passbolt/").unwrap();
    assert_eq!(
        (endpoint.host.as_str(), endpoint.port, endpoint.https, base.as_str()),
        ("pass.example.com", 8443, true, "/passbolt")
    );
    assert_eq!(split_address("https://pass.example.com").unwrap().1, "");
    assert!(split_address("http://pass.example.com").is_err());
    // Too much decrypted text is refused, not kept growing.
    let mut big = std::io::repeat(b'x').take(MOST_PLAIN as u64 + 1);
    assert!(read_wiped(&mut big, 10, MOST_PLAIN).is_none());
    let mut small = std::io::repeat(b'x').take(10_000);
    assert_eq!(read_wiped(&mut small, 10, MOST_PLAIN).unwrap().len(), 10_000);
}
