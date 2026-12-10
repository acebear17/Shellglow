// SPDX-License-Identifier: GPL-3.0-only
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::secrets::MemoryKeychain;

#[path = "../../tests/common/keepassxc_fake.rs"]
mod fake;
use fake::{Fake, NAME, OTHER_UUID, PASSWORD, UUID};

/// How many of the association's two parts the vault holds.
fn kept(chain: &Arc<MemoryKeychain>) -> usize {
    let v = KeychainVault::new(chain.clone());
    [ID, KEY].iter().filter(|n| v.own(n).unwrap().is_some()).count()
}

fn provider(fake: &Fake) -> (KeePassXc, Arc<MemoryKeychain>) {
    let chain = Arc::new(MemoryKeychain::new());
    let p = KeePassXc::new(Arc::new(fake.clone())).keeping(Arc::new(KeychainVault::new(chain.clone())));
    (p, chain)
}

fn connected(fake: &Fake) -> (KeePassXc, Arc<MemoryKeychain>) {
    let (p, chain) = provider(fake);
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Ready);
    (p, chain)
}

fn reference(uuid: &str, address: &str) -> SecretRef {
    SecretRef::KeePassXc(format!("keepassxc://{uuid}/{address}"))
}

#[test]
fn associating_keeps_the_association_in_the_vault_and_logins_come_by_host() {
    let fake = Fake::default();
    let (p, chain) = connected(&fake);
    assert!(p.kept());
    assert_eq!(kept(&chain), 2, "its name and key, in the vault only");
    // KeePassXC keeps the same key: the association is recognised from then on.
    let (name, key) = fake.state.lock().unwrap().associations[0].clone();
    assert_eq!(name, NAME);
    assert_eq!(KeychainVault::new(chain.clone()).own(KEY).unwrap().unwrap().expose(), key);
    assert_eq!(p.status(), ProviderStatus::Ready);

    let found = p.logins_at("admin@10.0.0.5", 22, &|| false).unwrap().names;
    assert_eq!(found.len(), 1);
    let login = &found[0];
    assert_eq!(login.reference, reference(UUID, "ssh://10.0.0.5"));
    assert_eq!(login.label, "Web server");
    assert_eq!(login.username.as_deref(), Some("admin"));
    assert_eq!(login.addresses, ["ssh://10.0.0.5"]);
    assert!(!format!("{found:?}").contains(PASSWORD), "names only, never a password");
    // Listing never asks KeePassXC to open a locked database.
    assert!(fake.state.lock().unwrap().asked.iter().all(|(_, unlock)| !unlock));

    assert_eq!(p.get(&login.reference).unwrap().expose(), PASSWORD);
    // Every other host, and another port, is its own address.
    let other = p.logins_at("10.0.0.5", 2222, &|| false).unwrap().names;
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].reference, reference(OTHER_UUID, "ssh://10.0.0.5:2222"));
    assert!(p.logins_at("10.0.0.50", 22, &|| false).unwrap().names.is_empty());
    assert!(p.list().unwrap().is_empty(), "KeePassXC lists nothing whole");
}

#[test]
fn a_denied_or_cancelled_association_keeps_nothing_and_the_one_before_stays() {
    let fake = Fake::with(|s| s.approve = Some(false));
    let (p, chain) = provider(&fake);
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Refused);
    assert_eq!(kept(&chain), 0);

    // The person hasn't answered KeePassXC's dialog: taking it back keeps nothing.
    fake.state.lock().unwrap().approve = None;
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let cancelled = || asked.fetch_add(1, Ordering::SeqCst) > 3;
    assert!(matches!(p.connect(&cancelled), Err(Error::Cancelled)));
    assert_eq!(kept(&chain), 0);

    // Connected, then KeePassXC forgot it and a second try is refused: the first association is still kept.
    fake.state.lock().unwrap().approve = Some(true);
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Ready);
    let before = KeychainVault::new(chain.clone()).own(KEY).unwrap().unwrap();
    let known = std::mem::take(&mut fake.state.lock().unwrap().associations);
    fake.state.lock().unwrap().approve = Some(false);
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Refused);
    assert_eq!(KeychainVault::new(chain.clone()).own(KEY).unwrap().unwrap(), before);
    // Known to KeePassXC again (the database it was made in, opened again): it works.
    fake.state.lock().unwrap().associations = known;
    assert_eq!(p.status(), ProviderStatus::Ready);
}

#[test]
fn locking_the_app_while_keepassxc_waits_for_the_person_keeps_nothing() {
    let fake = Fake::with(|s| s.approve = None);
    let (p, chain) = provider(&fake);
    let p = Arc::new(p);
    let waiting = {
        let p = p.clone();
        std::thread::spawn(move || p.connect(&|| false))
    };
    while !fake.state.lock().unwrap().asked.iter().any(|(a, _)| a == "associate") {
        std::thread::yield_now();
    }
    // The person allows it just as the app locks: the answer comes too late to be kept.
    p.lock();
    assert!(matches!(waiting.join().unwrap(), Err(Error::Cancelled)));
    assert_eq!(kept(&chain), 0);
}

#[test]
fn an_association_allowed_just_as_the_app_locks_is_not_kept() {
    let now = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fake = Fake::with(|s| s.allowed_now = Some(now.clone()));
    let (p, chain) = provider(&fake);
    let late = now.clone();
    assert!(matches!(
        p.connect(&move || late.load(std::sync::atomic::Ordering::SeqCst)),
        Err(Error::Cancelled)
    ));
    assert!(now.load(std::sync::atomic::Ordering::SeqCst), "KeePassXC did allow it");
    assert_eq!(kept(&chain), 0);
}

#[test]
fn a_locked_database_lists_nothing_and_is_opened_in_keepassxc_only_to_read_a_password() {
    let fake = Fake::default();
    let (p, _chain) = connected(&fake);
    fake.state.lock().unwrap().locked = true;
    assert_eq!(p.status(), ProviderStatus::SignedOut(String::new()));
    let listed = p.logins_at("10.0.0.5", 22, &|| false).unwrap();
    assert!(listed.names.is_empty());
    assert!(listed.locked, "said, so the sign-in can say why nothing is offered");
    assert!(fake.state.lock().unwrap().locked, "listing doesn't ask the person to unlock it");
    assert_eq!(p.get(&reference(UUID, "ssh://10.0.0.5")).unwrap().expose(), PASSWORD);
    let asked = fake.state.lock().unwrap().asked.clone();
    assert_eq!(asked.last(), Some(&("get-logins".to_string(), true)));
}

#[test]
fn an_answer_that_isn_t_to_the_question_asked_is_refused() {
    let fake = Fake::default();
    let (p, _chain) = connected(&fake);
    fake.state.lock().unwrap().replay = true;
    // Refused for its nonce, before it is opened.
    let refused = p.get(&reference(UUID, "ssh://10.0.0.5"));
    assert!(
        matches!(&refused, Err(Error::Protocol(m)) if m.contains("isn't to this question")),
        "{refused:?}"
    );
    assert_ne!(p.status(), ProviderStatus::Ready);
}

#[test]
fn what_keepassxc_says_unasked_is_passed_over() {
    let fake = Fake::with(|s| s.signals = true);
    let (p, _chain) = connected(&fake);
    assert_eq!(p.get(&reference(UUID, "ssh://10.0.0.5")).unwrap().expose(), PASSWORD);
}

#[test]
fn an_entry_or_association_keepassxc_no_longer_has_is_said_as_such() {
    let fake = Fake::default();
    let (p, _chain) = connected(&fake);
    assert!(matches!(p.get(&reference(OTHER_UUID, "ssh://10.0.0.5")), Err(Error::NotFound(_))));
    // Removed in KeePassXC's settings.
    fake.state.lock().unwrap().associations.clear();
    assert_eq!(p.status(), ProviderStatus::NotConnected);
    let listed = p.logins_at("10.0.0.5", 22, &|| false).unwrap();
    assert!(listed.names.is_empty() && !listed.locked);
    assert!(matches!(p.get(&reference(UUID, "ssh://10.0.0.5")), Err(Error::Auth(_))));
}

#[test]
fn keepassxc_closed_or_never_connected_and_forgetting() {
    let fake = Fake::with(|s| s.open = false);
    let (p, chain) = provider(&fake);
    assert_eq!(p.status(), ProviderStatus::NotInstalled);
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::NotInstalled);
    fake.state.lock().unwrap().open = true;
    assert_eq!(p.status(), ProviderStatus::NotConnected);
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Ready);
    p.forget().unwrap();
    assert_eq!(kept(&chain), 0);
    assert!(!p.kept());
}

#[test]
fn nothing_is_reached_before_an_association_is_kept() {
    let fake = Fake::default();
    let (p, _chain) = provider(&fake);
    assert!(p.logins_at("10.0.0.5", 22, &|| false).unwrap().names.is_empty());
    assert!(matches!(p.get(&reference(UUID, "ssh://10.0.0.5")), Err(Error::Auth(_))));
    assert_eq!(fake.opened(), 0, "no conversation at all");
}

/// The waits KeePassXC was allowed for `action`.
fn waits(fake: &Fake, action: &str) -> Vec<Duration> {
    fake.state.lock().unwrap().waits.iter().filter(|(a, _)| a == action).map(|(_, w)| *w).collect()
}

/// Says stop once it was asked `n` times.
fn after(n: usize) -> impl Fn() -> bool {
    let asked = std::sync::atomic::AtomicUsize::new(0);
    move || asked.fetch_add(1, Ordering::SeqCst) >= n
}

#[test]
fn listing_waits_for_keepassxc_s_access_request_until_the_sign_in_goes() {
    let fake = Fake::default();
    let (p, _chain) = connected(&fake);
    // KeePassXC asks the person whether Shellglow may see these logins: listing waits for that answer as long as
    // reading a password would, so KeePassXC's window isn't left behind.
    fake.state.lock().unwrap().access = None;
    let listed = p.logins_at("10.0.0.5", 22, &after(3)).unwrap();
    assert!(listed.names.is_empty() && !listed.locked);
    let waited = waits(&fake, "get-logins");
    assert!(waited.first().is_some_and(|w| *w > PERSON - Duration::from_secs(1)), "{waited:?}");
    // Allowed: offered.
    fake.state.lock().unwrap().access = Some(true);
    assert_eq!(p.logins_at("10.0.0.5", 22, &|| false).unwrap().names.len(), 1);
}

#[test]
fn reading_a_password_stops_waiting_when_the_sign_in_goes() {
    let fake = Fake::default();
    let (p, _chain) = connected(&fake);
    fake.state.lock().unwrap().access = None;
    let started = std::time::Instant::now();
    let read = p.get_until(&reference(UUID, "ssh://10.0.0.5"), &after(3));
    assert!(matches!(read, Err(Error::Cancelled)), "{read:?}");
    assert!(started.elapsed() < Duration::from_secs(4), "not held until KeePassXC gives up");
}

#[test]
fn connecting_again_while_connected_makes_no_second_association() {
    let fake = Fake::default();
    let (p, chain) = connected(&fake);
    let before = KeychainVault::new(chain.clone()).own(KEY).unwrap().unwrap();
    // KeePassXC locked, or closed: said so, and nothing new is asked of it.
    fake.state.lock().unwrap().locked = true;
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::SignedOut(String::new()));
    fake.state.lock().unwrap().open = false;
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::NotInstalled);
    let s = fake.state.lock().unwrap();
    assert_eq!(s.asked.iter().filter(|(a, _)| a == "associate").count(), 1);
    assert_eq!(s.associations.len(), 1);
    drop(s);
    // Open again: still the one association.
    {
        let mut s = fake.state.lock().unwrap();
        s.open = true;
        s.locked = false;
    }
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Ready);
    assert_eq!(fake.state.lock().unwrap().associations.len(), 1);
    assert_eq!(KeychainVault::new(chain.clone()).own(KEY).unwrap().unwrap(), before);
    // Removed in KeePassXC: associated again.
    fake.state.lock().unwrap().associations.clear();
    assert_eq!(p.connect(&|| false).unwrap(), ProviderStatus::Ready);
    assert_eq!(fake.state.lock().unwrap().associations.len(), 1);
    assert_ne!(KeychainVault::new(chain.clone()).own(KEY).unwrap().unwrap(), before);
}

#[test]
fn the_key_trade_must_answer_the_nonce_it_was_asked_with() {
    let fake = Fake::with(|s| s.keys_without_nonce = true);
    let (p, chain) = provider(&fake);
    let made = p.connect(&|| false);
    assert!(matches!(&made, Err(Error::Protocol(m)) if m.contains("isn't to this question")), "{made:?}");
    assert_eq!(kept(&chain), 0);
}

#[test]
fn one_deadline_covers_what_keepassxc_says_unasked() {
    let fake = Fake::default();
    let (p, _chain) = connected(&fake);
    {
        let mut s = fake.state.lock().unwrap();
        s.signals = true;
        s.signal_delay = Duration::from_millis(40);
        s.waits.clear();
    }
    assert_eq!(p.get(&reference(UUID, "ssh://10.0.0.5")).unwrap().expose(), PASSWORD);
    let w = waits(&fake, "get-logins");
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w[1] + Duration::from_millis(40) <= w[0], "what is left, not the whole wait again: {w:?}");
}

#[test]
fn the_logins_message_is_written_at_its_final_size() {
    // A long name, given in KeePassXC's dialog: the message is never moved, which would leave a copy behind.
    let a = Association { id: Secret::new("\"".repeat(3000)), key: Secret::new("k".repeat(44)) };
    let address = "ssh://10.0.0.5";
    let m = KeePassXc::logins_message(address, &a);
    assert_eq!(m.capacity(), room(&[address, a.id.expose(), a.key.expose()]).capacity());
    let v: serde_json::Value = serde_json::from_slice(&m).unwrap();
    assert_eq!(v["keys"][0]["id"].as_str().unwrap().len(), 3000);
    assert_eq!(v["url"], address);
}

#[test]
fn reading_messages_carries_on_where_it_stopped() {
    let mut scan = Scan::default();
    assert_eq!(scan.end(br#"{"a":"x"#), Ok(None));
    // What was looked at already isn't looked at again: only what came since.
    assert_eq!(scan.end(br#"#######"}"#), Ok(Some(9)));
    let mut scan = Scan::default();
    assert_eq!(scan.end(b"  "), Ok(None));
    assert_eq!(scan.end(b"  [1]"), Err(()));
}

#[test]
fn keepassxc_is_looked_for_in_tmp_without_a_runtime_folder() {
    use std::path::PathBuf;
    let name = "org.keepassxc.KeePassXC.BrowserServer";
    let none = places_from(None, None, Some("joe"));
    assert_eq!(
        none,
        [
            PathBuf::from("/tmp/runtime-joe").join("app").join("org.keepassxc.KeePassXC").join(name),
            PathBuf::from("/tmp").join(name),
        ]
    );
    let run =
        places_from(Some(PathBuf::from("/run/user/1000")), Some(PathBuf::from("/home/joe")), Some("joe"));
    assert_eq!(run.first(), Some(&PathBuf::from("/run/user/1000/app/org.keepassxc.KeePassXC").join(name)));
    assert!(!run.iter().any(|p| p.starts_with("/tmp")), "the runtime folder is used when there is one");
    assert_eq!(run.last(), Some(&PathBuf::from("/home/joe/snap/keepassxc/common").join(name)));
    // No user name: only the shared place.
    assert_eq!(places_from(None, None, None), [PathBuf::from("/tmp").join(name)]);
}

#[test]
fn references_and_addresses() {
    assert_eq!(parse(&format!("keepassxc://{UUID}/ssh://10.0.0.5")).unwrap(), (UUID, "ssh://10.0.0.5"));
    assert_eq!(parse("keepassxc://AB12/ssh://[::1]:2222").unwrap(), ("AB12", "ssh://[::1]:2222"));
    for bad in [
        "keepassxc://",
        "keepassxc:///ssh://h",
        "keepassxc://xyz/ssh://h",
        "keepassxc://ab12/https://h",
        "keepassxc://ab12/ssh://",
        "keepassxc://ab12",
        "bw://ab12/ssh://h",
        "keepassxc://ab12/ssh://h\n",
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(address_for("joe@Web.Example.com", 22).as_deref(), Some("ssh://web.example.com"));
    assert_eq!(address_for("10.0.0.5", 2222).as_deref(), Some("ssh://10.0.0.5:2222"));
    assert_eq!(address_for("2001:db8::1", 22).as_deref(), Some("ssh://[2001:db8::1]"));
    assert_eq!(address_for("", 22), None);
}

#[test]
fn nonces_count_up_as_libsodium_s() {
    let mut n = [0u8; 24];
    assert_eq!(increment(&n)[0], 1);
    n[0] = 0xff;
    let up = increment(&n);
    assert_eq!((up[0], up[1]), (0, 1));
    let all = increment(&[0xff; 24]);
    assert_eq!(all, [0u8; 24]);
}

#[test]
fn messages_are_found_whole_in_what_is_read() {
    assert_eq!(object_end(br#"{"a":"}"}{"b":1}"#), Ok(Some(9)));
    assert_eq!(object_end(br#"  {"a":{"b":[1,2]}}"#), Ok(Some(19)));
    assert_eq!(object_end(br#"{"a":"\"}"#), Ok(None));
    assert_eq!(object_end(br#"{"a":"\\"}"#), Ok(Some(10)));
    assert_eq!(object_end(b""), Ok(None));
    assert_eq!(object_end(b"[1]"), Err(()));
}
