// SPDX-License-Identifier: GPL-3.0-only
//! Secrets, tested from the outside. Nothing here touches a real keychain or a password manager.

use super::*;
use crate::Error;
use crate::access::redact::Scrub;
use crate::error::VaultError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

type Answer = Box<dyn Fn(&str, &[&str], &[String]) -> Result<Output> + Send + Sync>;

struct Fake {
    ran: Mutex<Vec<String>>,
    /// What each run was given through its environment, as `NAME=value`.
    given: Mutex<Vec<Vec<String>>>,
    answer: Answer,
}
impl Fake {
    fn new(answer: impl Fn(&str, &[&str]) -> Result<Output> + Send + Sync + 'static) -> Arc<Self> {
        Self::seeing(move |program, args, _| answer(program, args))
    }
    /// One whose answers depend on what it is given through its environment too.
    fn seeing(
        answer: impl Fn(&str, &[&str], &[String]) -> Result<Output> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self { ran: Mutex::default(), given: Mutex::default(), answer: Box::new(answer) })
    }
    fn says(stdout: &'static str) -> Arc<Self> {
        Self::new(move |_, _| ok(stdout))
    }
    fn ran(&self) -> Vec<String> {
        self.ran.lock().unwrap().clone()
    }
    fn given(&self) -> Vec<Vec<String>> {
        self.given.lock().unwrap().clone()
    }
    /// What the run of a command that starts like this was given.
    /// What a command was given, besides where to find the certificates this computer trusts, which
    /// `bw` is given each time.
    fn given_to(&self, command: &str) -> Vec<String> {
        let at = self.ran().iter().rposition(|r| r.starts_with(command)).expect(command);
        self.given()[at].iter().filter(|g| !g.starts_with("NODE_")).cloned().collect()
    }
}
impl CommandRunner for Fake {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        assert!(stdin.is_none());
        self.ran.lock().unwrap().push(format!("{program} {}", args.join(" ")));
        let given: Vec<String> = env.iter().map(|(k, v)| format!("{k}={}", v.expose())).collect();
        self.given.lock().unwrap().push(given.clone());
        (self.answer)(program, args, &given)
    }
}
fn said(stderr: &str) -> Result<Output> {
    Ok(Output { success: false, stdout: Zeroizing::default(), stderr: Zeroizing::new(stderr.into()) })
}
fn ok(stdout: &str) -> Result<Output> {
    Ok(Output { success: true, stdout: Zeroizing::new(stdout.into()), stderr: Zeroizing::default() })
}
fn fails(stderr: &'static str) -> Arc<Fake> {
    Fake::new(move |_, _| {
        Ok(Output {
            success: false,
            stdout: Zeroizing::new(b"hunter2".to_vec()),
            stderr: Zeroizing::new(stderr.into()),
        })
    })
}
fn missing() -> Arc<Fake> {
    Fake::new(|_, _| Err(Error::Io(std::io::ErrorKind::NotFound.into())))
}
fn v(id: &str) -> SecretRef {
    SecretRef::Vault(id.into())
}
fn s(text: &str) -> Secret {
    Secret::new(text)
}

const ID: &str = "8b3e4f7a-1c2d-4e5f-9a0b-1c2d3e4f5a6b";

#[test]
fn the_vault_keeps_changes_lists_and_forgets() {
    let vault = KeychainVault::new(Arc::new(MemoryKeychain::new()));
    assert!(matches!(vault.get(&v("web")), Err(Error::NotFound(_))));
    vault.put(&v("web"), &s("one")).unwrap();
    vault.put(&v("db"), &s("two")).unwrap();
    vault.put(&v("web"), &s("three")).unwrap();
    assert_eq!(vault.get(&v("web")).unwrap().expose(), "three");
    let names: Vec<_> = vault.list().unwrap().into_iter().map(|n| n.label).collect();
    assert_eq!(names, ["db", "web"]);
    vault.delete(&v("web")).unwrap();
    vault.delete(&v("web")).unwrap();
    assert!(vault.get(&v("web")).is_err());
    assert_eq!(vault.list().unwrap().len(), 1);
    assert_eq!(vault.status(), ProviderStatus::Ready);
}

#[test]
fn long_secrets_are_kept_in_pieces_and_leave_nothing_behind() {
    let chain = Arc::new(MemoryKeychain::with_limit(100));
    let vault = KeychainVault::new(chain.clone());
    let long = "\u{e9}\u{20ac}\u{1f600}x".repeat(200);
    vault.put(&v("key"), &s(&long)).unwrap();
    assert_eq!(vault.get(&v("key")).unwrap().expose(), long);
    let longer = long.repeat(2);
    vault.put(&v("key"), &s(&longer)).unwrap();
    assert_eq!(vault.get(&v("key")).unwrap().expose(), longer);
    vault.put(&v("key"), &s("short")).unwrap();
    assert_eq!(vault.get(&v("key")).unwrap().expose(), "short");
    assert!(!chain.names().iter().any(|n| n.starts_with("piece/")));
    vault.put(&v("key"), &s(&long)).unwrap();
    // A lost piece is an error, not half a key.
    let piece = chain.names().into_iter().find(|n| n.starts_with("piece/")).unwrap();
    chain.delete(&piece).unwrap();
    assert!(vault.get(&v("key")).is_err());
    vault.delete(&v("key")).unwrap();
    assert!(!chain.names().iter().any(|n| n.starts_with("piece/") || n.starts_with("vault/")));
    // Values that look like the vault's own notes are still just values.
    for odd in ["p:abc:3", "w:x", ""] {
        vault.put(&v("odd"), &s(odd)).unwrap();
        assert_eq!(vault.get(&v("odd")).unwrap().expose(), odd);
    }
}

#[test]
fn vault_names_are_checked() {
    let vault = KeychainVault::new(Arc::new(MemoryKeychain::new()));
    for bad in ["", " a", "a\n", "a\0b", &"x".repeat(200)] {
        assert!(vault.put(&v(bad), &s("x")).is_err(), "{bad:?}");
    }
    assert!(vault.get(&SecretRef::Ask).is_err());
}

#[test]
fn password_managers_are_asked_the_right_way() {
    let op = Fake::says("hunter2");
    let p = OnePassword::new(op.clone());
    let r = SecretRef::OnePassword("op://Work/Web server/password".into());
    assert_eq!(p.get(&r).unwrap().expose(), "hunter2");
    assert_eq!(op.ran(), ["op read --no-newline op://Work/Web server/password"]);

    let pass = Fake::says("hunter2\r\n");
    let p = ProtonPass::new(pass.clone());
    let r = SecretRef::ProtonPass("pass://abc_-==/item/password".into());
    assert_eq!(p.get(&r).unwrap().expose(), "hunter2");
    assert_eq!(pass.ran(), ["pass-cli item view pass://abc_-==/item/password"]);
}

#[test]
fn references_cannot_smuggle_anything_in() {
    let runner = Fake::says("x");
    let op = OnePassword::new(runner.clone());
    let pass = ProtonPass::new(runner.clone());
    let bolt = Passbolt::new(Arc::new(NoWeb));
    for bad in [
        "op://",
        "op://a",
        "op://a/b",
        "op://a/b/c/d/e",
        "op://a//c",
        "op://a/../c",
        "op://-a/b/c",
        "op://a/b/c\n--x",
        "op://a/b/c\0",
        "op://a/b/$(x)",
        "op://a/b/`x`",
        "op://a/b/c;x",
        "op://a/b/c|x",
        "op://a/b/c&x",
        "op://a/b/\"c",
        "op://a/b/c?x=y",
        "op://a/b/c?attribute=o/../x",
        "--help",
        "https://a/b/c",
        "op://a/b/c d ",
        "op://a/b/%x%",
    ] {
        assert!(op.get(&SecretRef::OnePassword(bad.into())).is_err(), "{bad:?}");
    }
    assert!(OnePassword::check("op://a/b/s/c?attribute=otp").is_ok());
    for bad in [
        "pass://",
        "pass://a/b",
        "pass://a/b/c/d",
        "pass://a/b/-c",
        "pass://a/../c",
        "pass://a/b/c\r",
        "pass://a/b/c;d",
    ] {
        assert!(pass.get(&SecretRef::ProtonPass(bad.into())).is_err(), "{bad:?}");
    }
    for bad in [
        "x",
        "--help",
        "8b3e4f7a",
        "8b3e4f7a11c2d14e5f19a0b11c2d3e4f5a6b",
        &format!("{ID} --x"),
        &format!("{ID}/../x"),
        &format!("{ID}/a b"),
        &format!("{ID}/secret"),
    ] {
        assert!(bolt.get(&SecretRef::Passbolt(format!("passbolt://{bad}"))).is_err(), "{bad:?}");
    }
    // A reference of one kind is no good to another.
    assert!(op.get(&v("x")).is_err() && pass.get(&v("x")).is_err() && bolt.get(&v("x")).is_err());
    assert!(runner.ran().is_empty(), "{:?}", runner.ran());
}

#[test]
fn problems_are_explained_without_repeating_what_was_printed() {
    let r = SecretRef::OnePassword("op://a/b/c".into());
    let e = OnePassword::new(missing()).get(&r).unwrap_err();
    assert!(matches!(e, Error::NotFound(_)) && e.to_string().contains("installed"));
    let e = OnePassword::new(fails("[ERROR] you are not signed in hunter2")).get(&r).unwrap_err();
    assert!(matches!(e, Error::Auth(_)) && !e.to_string().contains("hunter2"));
    let e = OnePassword::new(fails("\"b\" isn't an item hunter2")).get(&r).unwrap_err();
    assert!(matches!(e, Error::NotFound(_)) && !e.to_string().contains("hunter2"));
    let e = OnePassword::new(fails("boom hunter2")).get(&r).unwrap_err();
    assert!(matches!(e, Error::Protocol(_)) && !e.to_string().contains("hunter2"));
    assert!(OnePassword::new(Fake::says("")).get(&r).is_err());

    assert_eq!(OnePassword::new(missing()).status(), ProviderStatus::NotInstalled);
    assert!(matches!(ProtonPass::new(fails("x")).status(), ProviderStatus::SignedOut(_)));
    let all: [&dyn SecretProvider; 3] =
        [&OnePassword::new(missing()), &Passbolt::new(Arc::new(NoWeb)), &ProtonPass::new(missing())];
    for p in all {
        assert!(matches!(p.put(&r, &s("x")), Err(Error::Unsupported(_))));
        assert!(matches!(p.delete(&r), Err(Error::Unsupported(_))));
    }
}

#[test]
fn the_organisation_s_lists_of_accounts_and_vaults_refuse_the_others() {
    // ADR 0006 P5: 1Password vaults, by name or id.
    let op = Fake::says("hunter2");
    let p = OnePassword::new(op.clone()).limited(vec![], vec!["Work".into()]);
    let ok_ref = SecretRef::OnePassword("op://work/Web/password".into());
    assert_eq!(p.get(&ok_ref).unwrap().expose(), "hunter2", "case doesn't matter");
    let e = p.get(&SecretRef::OnePassword("op://Private/Web/password".into())).unwrap_err();
    assert!(matches!(e, Error::Denied(_)) && e.to_string().contains("vault"));
    assert_eq!(op.ran().len(), 1, "the refused one never reached op");
    // 1Password accounts: the one signed in must be listed, and every read names it.
    let whoami = |url: &'static str| {
        Fake::new(move |_, args| {
            if args.first() == Some(&"whoami") {
                ok(&format!(r#"{{"url":"{url}","email":"joe@acme.example","account_uuid":"ACC123"}}"#))
            } else {
                ok("hunter2")
            }
        })
    };
    // `op` says its address with https://, which the organisation may leave out or not.
    let op = whoami("https://acme.1password.com");
    let p = OnePassword::new(op.clone()).limited(vec!["acme.1password.com".into()], vec![]);
    assert_eq!(p.get(&ok_ref).unwrap().expose(), "hunter2");
    let p = OnePassword::new(whoami("acme.1password.com"))
        .limited(vec!["https://acme.1password.com/".into()], vec![]);
    assert_eq!(p.get(&ok_ref).unwrap().expose(), "hunter2");
    assert_eq!(op.ran().last().unwrap(), "op read --account ACC123 --no-newline op://work/Web/password");
    let op = whoami("https://my.1password.com");
    let p = OnePassword::new(op.clone()).limited(vec!["acme.1password.com".into()], vec![]);
    let e = p.get(&ok_ref).unwrap_err();
    assert!(matches!(e, Error::Denied(_)) && e.to_string().contains("account"));
    assert_eq!(op.ran(), ["op whoami --format=json"], "nothing read from another account");
    // And it says so before anything is asked of it.
    assert!(matches!(p.status(), ProviderStatus::SignedOut(why) if why.contains("account")));
    let op = whoami("https://acme.1password.com");
    let p = OnePassword::new(op.clone()).limited(vec!["acme.1password.com".into()], vec![]);
    assert_eq!(p.status(), ProviderStatus::Ready);
    assert_eq!(op.ran(), ["op whoami --format=json"], "asked once");
    // Proton Pass vaults (shares).
    let pass = Fake::says("hunter2");
    let p = ProtonPass::new(pass.clone()).limited(vec!["share1".into()]);
    assert!(p.get(&SecretRef::ProtonPass("pass://share1/item/password".into())).is_ok());
    let e = p.get(&SecretRef::ProtonPass("pass://share2/item/password".into())).unwrap_err();
    assert!(matches!(e, Error::Denied(_)));
    assert_eq!(pass.ran().len(), 1);
}

#[test]
fn the_picker_never_offers_items_of_a_vault_that_isn_t_allowed() {
    // ADR 0006 P7.
    let op = Fake::says(
        r#"[{"id":"i1","title":"Web","vault":{"id":"v1","name":"Work"}},
            {"id":"i2","title":"Home","vault":{"id":"v2","name":"Private"}}]"#,
    );
    let names = OnePassword::new(op).limited(vec![], vec!["Work".into()]).list().unwrap();
    let labels: Vec<_> = names.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(labels, ["Web"]);
    // Allowed by its vault's name, it is named by it too, so reading what was picked is allowed.
    assert_eq!(names[0].reference, SecretRef::OnePassword("op://Work/i1/password".into()));
    let op = Fake::new(|_, args| {
        if args.first() == Some(&"item") {
            ok(r#"[{"id":"i1","title":"Web","vault":{"id":"v1","name":"Work"}}]"#)
        } else {
            ok("hunter2")
        }
    });
    let p = OnePassword::new(op).limited(vec![], vec!["Work".into()]);
    let picked = p.list().unwrap();
    assert_eq!(p.get(&picked[0].reference).unwrap().expose(), "hunter2");
    // Allowed by its id: named by it.
    let op = Fake::says(r#"[{"id":"i1","title":"Web","vault":{"id":"v1","name":"Work"}}]"#);
    let names = OnePassword::new(op).limited(vec![], vec!["v1".into()]).list().unwrap();
    assert_eq!(names[0].reference, SecretRef::OnePassword("op://v1/i1/password".into()));
}

/// Runs `bw`: the first read finds the vault locked by `bw` itself; the app locks while the second runs.
struct RelocksThenLocks {
    bw: Arc<Fake>,
    gets: AtomicUsize,
    provider: Mutex<Option<Arc<Bitwarden>>>,
}
impl CommandRunner for RelocksThenLocks {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        self.bw.run(program, args, env, stdin)
    }
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        if args.first() == Some(&"get") {
            match self.gets.fetch_add(1, Ordering::SeqCst) {
                // Without its key: "Vault is locked."
                0 => return self.bw.run(program, args, &[], stdin),
                1 => {
                    if let Some(p) = &*self.provider.lock().unwrap() {
                        p.lock();
                    }
                    if stop() {
                        return Err(Error::Cancelled);
                    }
                }
                _ => {}
            }
        }
        self.run(program, args, env, stdin)
    }
}

#[test]
fn a_bitwarden_read_tried_again_stops_when_the_app_locks() {
    let (_, vault) = kept();
    let runner = Arc::new(RelocksThenLocks {
        bw: bw_program(),
        gets: AtomicUsize::new(0),
        provider: Mutex::new(None),
    });
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    *runner.provider.lock().unwrap() = Some(bw.clone());
    let e = bw.get(&bw_ref("password")).unwrap_err();
    assert!(matches!(e, Error::Denied(_)), "{e:?}");
    assert_eq!(runner.gets.load(Ordering::SeqCst), 2);
}

/// Runs `bw`; once armed, the app locks while `bw` is asked its state, before the vault is opened.
struct LocksDuringStatus {
    bw: Arc<Fake>,
    armed: AtomicBool,
    provider: Mutex<Option<Arc<Bitwarden>>>,
}
impl CommandRunner for LocksDuringStatus {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        self.bw.run(program, args, env, stdin)
    }
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        if args.first() == Some(&"status") && self.armed.swap(false, Ordering::SeqCst) {
            if let Some(p) = &*self.provider.lock().unwrap() {
                p.lock();
            }
            if stop() {
                return Err(Error::Cancelled);
            }
        }
        self.run(program, args, env, stdin)
    }
}

#[test]
fn opening_a_bitwarden_vault_stops_at_its_first_step_when_the_app_locks() {
    let (_, vault) = kept();
    let bw = bw_program();
    let runner = Arc::new(LocksDuringStatus {
        bw: bw.clone(),
        armed: AtomicBool::new(false),
        provider: Mutex::new(None),
    });
    let provider = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    provider.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    *runner.provider.lock().unwrap() = Some(provider.clone());
    provider.lock();
    runner.armed.store(true, Ordering::SeqCst);
    let before = bw.ran().len();
    let e = provider.get(&bw_ref("password")).unwrap_err();
    assert!(matches!(e, Error::Denied(_)), "{e:?}");
    assert!(!runner.armed.load(Ordering::SeqCst), "its state was asked");
    assert_eq!(bw.ran().len(), before, "nothing ran after it: {:?}", bw.ran());
}

#[test]
fn a_bitwarden_server_s_path_keeps_its_capitals() {
    use super::bitwarden::pointed;
    assert_eq!(pointed("HTTPS://Vault.Acme.Example/Vault/"), "https://vault.acme.example/Vault");
    assert_eq!(pointed("https://vault.bitwarden.eu/"), "https://vault.bitwarden.eu");
    assert_eq!(pointed("https://Host:8443"), "https://host:8443");
}

/// Runs `bw`; a read of an item takes long.
/// Runs `bw`, holding a `get` (when `slow`) until the test lets it go, so the test needn't guess how long it takes.
struct SlowRead {
    bw: Arc<Fake>,
    slow: std::sync::atomic::AtomicBool,
    started: std::sync::atomic::AtomicBool,
    release: std::sync::atomic::AtomicBool,
}
impl CommandRunner for SlowRead {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        if args.first() == Some(&"get") && self.slow.load(Ordering::SeqCst) {
            self.started.store(true, Ordering::SeqCst);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while !self.release.load(Ordering::SeqCst) && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        self.bw.run(program, args, env, stdin)
    }
}

#[test]
fn a_bitwarden_read_waiting_its_turn_stops_when_the_app_locks() {
    let (_, vault) = kept();
    let runner = Arc::new(SlowRead {
        bw: bw_program(),
        slow: Default::default(),
        started: Default::default(),
        release: Default::default(),
    });
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    runner.slow.store(true, Ordering::SeqCst);
    let read = || {
        let bw = bw.clone();
        std::thread::spawn(move || bw.get(&bw_ref("password")))
    };
    // The first read holds bw until it is let go; wait until it really does, however slow the machine.
    let first = read();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !runner.started.load(Ordering::SeqCst) {
        assert!(std::time::Instant::now() < until, "the first read never started");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let waiting = read();
    std::thread::sleep(std::time::Duration::from_millis(500));
    bw.lock();
    let locked = std::time::Instant::now();
    // The one waiting its turn gives up at once, saying why: it doesn't wait for the first, which is still held.
    assert!(matches!(waiting.join().unwrap(), Err(Error::Denied(_))));
    assert!(locked.elapsed() < std::time::Duration::from_secs(10), "{:?}", locked.elapsed());
    runner.release.store(true, Ordering::SeqCst);
    let _ = first.join();
}

#[test]
fn lists_hold_names_only() {
    let op = Fake::says(
        r#"[{"id":"i1","title":"Web","vault":{"id":"v1","name":"Work"},"additional_information":"joe"},
            {"id":"$(x)","title":"Bad","vault":{"id":"v"}}]"#,
    );
    let names = OnePassword::new(op).list().unwrap();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].label, "Web");
    assert_eq!(names[0].reference.to_string(), "op://v1/i1/password");
}

/// Stands in for a password manager.
struct Manager {
    asked: AtomicUsize,
    /// Locked while the question is being answered.
    locks: Mutex<Option<Arc<Secrets>>>,
    /// Changed while the question is being answered.
    changes: Mutex<Option<Arc<Secrets>>>,
    /// The sources allowed change while it lists.
    chooses: Mutex<Option<Arc<Secrets>>>,
}
impl Manager {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            asked: AtomicUsize::new(0),
            locks: Mutex::new(None),
            changes: Mutex::new(None),
            chooses: Mutex::new(None),
        })
    }
}
impl SecretProvider for Manager {
    fn id(&self) -> &'static str {
        "1password"
    }
    fn get(&self, _: &SecretRef) -> Result<Secret> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let Some(all) = self.locks.lock().unwrap().take() {
            all.lock();
        }
        if let Some(all) = self.changes.lock().unwrap().take() {
            all.put(&op_ref(), &s("newer-value")).unwrap();
        }
        Ok(s("from-op-12345"))
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        Ok(())
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        Ok(())
    }
    fn list(&self) -> Result<Vec<SecretName>> {
        if let Some(all) = self.locks.lock().unwrap().take() {
            all.lock();
        }
        if let Some(all) = self.chooses.lock().unwrap().take() {
            all.choose(["vault".to_string()].into());
        }
        Ok(vec![SecretName::new(op_ref(), "Web")])
    }
    fn status(&self) -> ProviderStatus {
        ProviderStatus::Ready
    }
}

#[test]
fn logins_listed_while_it_locks_are_not_given() {
    let w = world();
    assert_eq!(w.secrets.logins().len(), 1);
    w.clock.advance(61);
    *w.op.locks.lock().unwrap() = Some(w.secrets.clone());
    // The lock came while the managers were listing: what they listed goes with it.
    assert!(w.secrets.logins().is_empty());
    assert!(w.secrets.logins().is_empty(), "and nothing is listed while locked");
}

#[test]
fn logins_listed_while_the_allowed_sources_change_are_not_given() {
    let w = world();
    assert_eq!(w.secrets.logins().len(), 1);
    w.clock.advance(61);
    *w.op.chooses.lock().unwrap() = Some(w.secrets.clone());
    // 1Password was taken away while it listed: what it listed isn't given.
    assert!(w.secrets.logins().is_empty());
    assert!(w.secrets.logins().is_empty(), "and it isn't asked again");
}

struct World {
    secrets: Arc<Secrets>,
    clock: Arc<ManualClock>,
    op: Arc<Manager>,
    place: Place,
}

/// A vault folder for one test, and the pretend account it is tied to; removed afterwards.
#[derive(Clone)]
struct Place {
    folder: Arc<TempFolder>,
    binding: Arc<shellglow_osbind::MemoryBinding>,
}
struct TempFolder(std::path::PathBuf);
impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Place {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("shellglow-secrets-{}", crate::model::new_id()));
        Self {
            folder: Arc::new(TempFolder(folder)),
            binding: Arc::new(shellglow_osbind::MemoryBinding::new("1000", "m1")),
        }
    }
    /// Shellglow starting (again) on this vault.
    fn open(&self, clock: Arc<ManualClock>) -> Arc<VaultFile> {
        let bindings = Arc::new(shellglow_osbind::OneBinding(self.binding.clone()));
        Arc::new(VaultFile::new(VaultPlace::testing(&self.folder.0, bindings), clock, VaultRules::default()))
    }
    /// The vault itself, in its own folder: at the old place there is only the marker.
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.folder.0.join("v2").join("vault.sgv")).unwrap()
    }
}

const MASTER: &str = "correct horse battery";
fn master() -> Secret {
    s(MASTER)
}

const OPTIONS: SecretsOptions = SecretsOptions { auto_lock_minutes: Some(10), provider_cache_seconds: 3600 };

/// Secrets over a vault that exists and is open, as after the master password was typed.
fn open_secrets(place: &Place, clock: Arc<ManualClock>) -> Secrets {
    let vault = place.open(clock.clone());
    if vault.check() == VaultStatus::Missing {
        vault.create(&master(), false).unwrap();
    } else {
        vault.unlock(&master()).unwrap();
    }
    let secrets = Secrets::new(vault, clock, OPTIONS);
    // Every source may be used, as the engine chooses them at start-up from the settings.
    let every = ["vault", "1password", "proton_pass", "passbolt", "bitwarden", "keepassxc"];
    secrets.choose(every.iter().map(|id| (*id).to_string()).collect());
    secrets
}

fn build(place: Place, clock: Arc<ManualClock>) -> World {
    let op = Manager::new();
    let secrets = open_secrets(&place, clock.clone());
    let chain = secrets.keychain();
    let secrets = secrets.with(Arc::new(KeychainVault::new(chain))).with(op.clone());
    World { secrets: Arc::new(secrets), clock, op, place }
}

#[test]
fn nothing_is_used_before_the_sources_are_chosen() {
    let place = Place::new();
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let op = Manager::new();
    let vault = place.open(clock.clone());
    vault.create(&master(), false).unwrap();
    let secrets = Secrets::new(vault, clock, OPTIONS).with(op.clone());
    assert!(secrets.status_ids().is_empty());
    assert_eq!(secrets.status_of("1password"), None);
    assert!(secrets.status().is_empty());
    assert!(secrets.logins().is_empty());
    assert!(matches!(secrets.get(&op_ref()), Err(Error::Denied(_))));
    assert_eq!(op.asked.load(Ordering::SeqCst), 0, "never reached");
    // Chosen: used.
    secrets.choose(["1password".to_string()].into());
    assert_eq!(secrets.status_ids(), ["1password"]);
    assert_eq!(secrets.logins().len(), 1);
}
fn world() -> World {
    build(Place::new(), Arc::new(ManualClock::new(1_800_000_000)))
}
fn op_ref() -> SecretRef {
    SecretRef::OnePassword("op://a/b/c".into())
}

#[test]
fn references_reach_their_provider_and_are_cached_until_locked() {
    let w = world();
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    assert_eq!(w.secrets.get(&v("web")).unwrap().expose(), "hunter2");
    w.secrets.put(&v("web"), &s("changed")).unwrap();
    assert_eq!(w.secrets.get(&v("web")).unwrap().expose(), "changed");
    for _ in 0..3 {
        w.secrets.get(&op_ref()).unwrap();
    }
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 1);
    w.secrets.lock();
    assert!(matches!(w.secrets.get(&op_ref()), Err(Error::Denied(_))), "locked: nothing is asked");
    w.secrets.unlock(&master()).unwrap();
    w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 2);
    assert!(matches!(w.secrets.get(&SecretRef::Ask), Err(Error::Unsupported(_))));
    let bolt = SecretRef::Passbolt(format!("passbolt://{ID}/password"));
    assert!(matches!(w.secrets.get(&bolt), Err(Error::Unsupported(_))));
    w.secrets.delete(&v("web")).unwrap();
    assert!(w.secrets.get(&v("web")).is_err());
}

#[test]
fn a_password_manager_s_value_is_kept_only_as_long_as_allowed() {
    // ADR 0006 P4: within the limit, not asked again; after it, asked; the lock wipes it.
    let w = world();
    w.secrets.set_provider_cache(60);
    w.secrets.get(&op_ref()).unwrap();
    w.clock.advance(30);
    w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 1, "within the limit");
    w.clock.advance(31);
    w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 2, "after the limit");
    w.secrets.lock();
    assert!(!crate::access::redact::Scrub::scrub(&*w.secrets, "from-op-12345").contains("hidden"), "wiped");
    w.secrets.unlock(&master()).unwrap();
    w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 3, "the lock wiped it");
    // 0: asked each time, never kept.
    w.secrets.set_provider_cache(0);
    w.secrets.get(&op_ref()).unwrap();
    w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 5);
    // The built-in vault keeps its values until the lock, whatever the limit.
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.get(&v("web")).unwrap();
    w.clock.advance(5);
    assert!(
        crate::access::redact::Scrub::scrub(&*w.secrets, "x hunter2 x")
            .contains(crate::access::redact::HIDDEN)
    );
}

#[test]
fn it_locks_by_itself_and_the_pin_opens_it_again() {
    let w = world();
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.set_pin(&s("246813")).unwrap();
    w.clock.advance(9 * 60);
    // The person is there: using the app (not a connection reading a password) keeps it open.
    w.secrets.touch();
    w.secrets.get(&v("web")).unwrap();
    w.clock.advance(9 * 60);
    w.secrets.touch();
    w.clock.advance(9 * 60);
    assert!(!w.secrets.is_locked());
    w.clock.advance(60);
    assert!(w.secrets.tick());
    assert_eq!(w.secrets.vault_status(), VaultStatus::PinReady);
    for r in [v("web"), op_ref()] {
        assert!(matches!(w.secrets.get(&r), Err(Error::Denied(_))));
    }
    assert!(w.secrets.put(&v("x"), &s("y")).is_err());
    assert!(w.secrets.delete(&v("web")).is_err());
    assert!(w.secrets.list("vault").is_err());
    // Using a locked app doesn't open it.
    w.secrets.touch();
    assert!(w.secrets.is_locked());
    assert!(matches!(w.secrets.unlock_pin(&s("111111")), Err(Error::Vault(VaultError::WrongPin))));
    w.secrets.unlock_pin(&s("246813")).unwrap();
    assert_eq!(w.secrets.get(&v("web")).unwrap().expose(), "hunter2");
    // The computer setting its time right, a few seconds back, locks nothing; setting the clock back does.
    let now = w.clock.unix();
    w.clock.set_unix(now - 3);
    assert!(!w.secrets.is_locked());
    w.clock.set_unix(1);
    assert!(w.secrets.is_locked());
}

#[test]
fn a_restart_starts_locked_and_forgets_the_pin() {
    let w = world();
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.set_pin(&s("246813")).unwrap();
    let again = Secrets::new(w.place.open(w.clock.clone()), w.clock.clone(), OPTIONS);
    let chain = again.keychain();
    let again = again.with(Arc::new(KeychainVault::new(chain)));
    again.choose(["vault".to_string()].into());
    assert_eq!(again.vault().check(), VaultStatus::Locked);
    assert!(again.is_locked() && !again.has_pin());
    assert!(again.unlock_pin(&s("246813")).is_err());
    again.unlock(&master()).unwrap();
    assert_eq!(again.get(&v("web")).unwrap().expose(), "hunter2");
}

#[test]
fn without_a_vault_nothing_is_kept_and_nothing_is_locked() {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let place = Place::new();
    let secrets = Secrets::new(place.open(clock.clone()), clock, OPTIONS);
    let chain = secrets.keychain();
    let secrets = secrets.with(Arc::new(KeychainVault::new(chain)));
    secrets.choose(["vault".to_string()].into());
    assert_eq!(secrets.vault().check(), VaultStatus::Missing);
    assert!(!secrets.is_locked() && !secrets.has_pin());
    assert!(matches!(secrets.put(&v("web"), &s("hunter2")), Err(Error::Denied(_))));
    assert!(secrets.list("vault").unwrap().is_empty());
    assert!(secrets.set_pin(&s("246813")).is_err(), "a PIN needs an open vault");
    secrets.lock();
    assert!(!secrets.is_locked());
}

#[test]
fn locking_never_touches_the_vault_file() {
    let w = world();
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.set_pin(&s("246813")).unwrap();
    let before = w.place.bytes();
    w.secrets.lock();
    assert!(w.secrets.is_locked() && w.secrets.tick() && w.secrets.has_pin());
    w.clock.advance(3600);
    assert!(w.secrets.is_locked());
    w.secrets.unlock_pin(&s("246813")).unwrap();
    assert_eq!(w.place.bytes(), before);
}

#[test]
fn locking_runs_what_was_asked_once_everything_is_wiped() {
    let w = world();
    let ran = Arc::new(AtomicUsize::new(0));
    let (count, secrets) = (ran.clone(), Arc::downgrade(&w.secrets));
    w.secrets.when_locked(move || {
        // Nothing is held: it may use the registry itself.
        let all = secrets.upgrade().unwrap();
        assert!(all.is_locked() && all.scrub("hunter2") == "hunter2");
        count.fetch_add(1, Ordering::SeqCst);
    });
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.get(&v("web")).unwrap();
    w.secrets.lock();
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    // Locking by itself, once.
    w.secrets.unlock(&master()).unwrap();
    w.secrets.get(&v("web")).unwrap();
    w.clock.advance(3600);
    assert!(w.secrets.is_locked() && w.secrets.tick());
    assert_eq!(ran.load(Ordering::SeqCst), 2);
}

#[test]
fn a_read_on_its_way_while_the_secret_changes_is_not_kept() {
    let w = world();
    *w.op.changes.lock().unwrap() = Some(w.secrets.clone());
    w.secrets.get(&op_ref()).unwrap();
    w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.op.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn only_the_chosen_providers_are_used() {
    let w = world();
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.get(&op_ref()).unwrap();
    w.secrets.choose(["vault".to_string()].into());
    // Also when it was already in memory.
    assert!(matches!(w.secrets.get(&op_ref()), Err(Error::Denied(_))));
    assert!(w.secrets.list("1password").is_err());
    assert_eq!(w.secrets.status().len(), 1);
    assert!(w.secrets.get(&v("web")).is_ok());
    w.secrets.set_auto_lock(Some(1));
    w.clock.advance(61);
    assert!(w.secrets.is_locked());
}

#[test]
fn an_answer_that_comes_after_locking_is_thrown_away() {
    let w = world();
    *w.op.locks.lock().unwrap() = Some(w.secrets.clone());
    assert!(matches!(w.secrets.get(&op_ref()), Err(Error::Denied(_))));
    assert_eq!(w.secrets.scrub("from-op-12345"), "from-op-12345");
    w.secrets.unlock(&master()).unwrap();
    assert!(w.secrets.get(&op_ref()).is_ok());
}

/// Says back what it was asked for: a value of its own for every reference.
struct Echo;
impl SecretProvider for Echo {
    fn id(&self) -> &'static str {
        "1password"
    }
    fn get(&self, r: &SecretRef) -> Result<Secret> {
        let SecretRef::OnePassword(p) = r else { return Err(Error::Cancelled) };
        Ok(s(&format!("echo-{p}")))
    }
    fn put(&self, _: &SecretRef, _: &Secret) -> Result<()> {
        Ok(())
    }
    fn delete(&self, _: &SecretRef) -> Result<()> {
        Ok(())
    }
    fn list(&self) -> Result<Vec<SecretName>> {
        Ok(vec![])
    }
    fn status(&self) -> ProviderStatus {
        ProviderStatus::Ready
    }
}

#[test]
fn the_values_hidden_without_the_cache_are_the_most_recently_used() {
    let place = Place::new();
    let secrets = open_secrets(&place, Arc::new(ManualClock::new(1_800_000_000))).with(Arc::new(Echo));
    secrets.set_provider_cache(0);
    let at = |i: usize| SecretRef::OnePassword(format!("op://a/b/{i:03}"));
    for i in 0..256 {
        secrets.get(&at(i)).unwrap();
    }
    // The first is used again, then one more comes: the one let go of is the least recently used.
    secrets.get(&at(0)).unwrap();
    secrets.get(&at(256)).unwrap();
    assert_eq!(secrets.scrub("echo-op://a/b/000"), "[redacted]");
    assert_eq!(secrets.scrub("echo-op://a/b/256"), "[redacted]");
    assert_eq!(secrets.scrub("echo-op://a/b/001"), "echo-op://a/b/001");
}

#[test]
fn a_value_used_from_the_cache_counts_as_recently_used() {
    let place = Place::new();
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let secrets = open_secrets(&place, clock.clone()).with(Arc::new(Echo));
    secrets.set_provider_cache(60);
    let at = |i: usize| SecretRef::OnePassword(format!("op://a/b/{i:03}"));
    for i in 0..256 {
        secrets.get(&at(i)).unwrap();
    }
    // From the cache this time: it counts as used all the same.
    secrets.get(&at(0)).unwrap();
    secrets.get(&at(256)).unwrap();
    clock.advance(61);
    secrets.status();
    assert_eq!(secrets.scrub("echo-op://a/b/000"), "[redacted]");
    assert_eq!(secrets.scrub("echo-op://a/b/001"), "echo-op://a/b/001");
}

#[test]
fn each_provider_can_be_asked_how_it_is_on_its_own() {
    let w = world();
    let ids = w.secrets.status_ids();
    assert!(ids.contains(&"1password") && ids.contains(&"vault"));
    assert_eq!(w.secrets.status_of("1password"), Some(ProviderStatus::Ready));
    assert_eq!(w.secrets.status_of("nothing"), None);
    w.secrets.choose(["vault".to_string()].into());
    assert_eq!(w.secrets.status_ids(), ["vault"]);
    assert_eq!(w.secrets.status_of("1password"), None);
    w.secrets.lock();
    assert!(w.secrets.status_ids().is_empty() && w.secrets.status_of("vault").is_none());
}

#[test]
fn a_value_is_hidden_as_other_encoders_escape_it_too() {
    let w = world();
    w.secrets.put(&v("j"), &s("pa/ss é x😀")).unwrap();
    w.secrets.get(&v("j")).unwrap();
    for shown in [
        // Python's json.dumps: every character beyond ASCII as \uXXXX, as a pair beyond the first plane.
        r"pa/ss \u00e9 x\ud83d\ude00",
        // PHP's json_encode: / as \/ too.
        r"pa\/ss \u00E9 x\uD83D\uDE00",
        r"pa\/ss é x😀",
        // A form's encoding: a space as +.
        "pa%2Fss+%C3%A9+x%F0%9F%98%80",
        // Python's urllib.parse.quote: / left as it is.
        "pa/ss%20%C3%A9%20x%F0%9F%98%80",
    ] {
        assert_eq!(w.secrets.scrub(&format!("<{shown}>")), "<[redacted]>", "{shown}");
    }
    w.secrets.put(&v("k"), &s("p&ss<w0rd>!'(x)*")).unwrap();
    w.secrets.get(&v("k")).unwrap();
    for shown in [
        // Go's encoding/json: & < > as \u0026 \u003c \u003e.
        r"p\u0026ss\u003cw0rd\u003e!'(x)*",
        // JavaScript's encodeURIComponent: ! ' ( ) * left as they are.
        "p%26ss%3Cw0rd%3E!'(x)*",
    ] {
        assert_eq!(w.secrets.scrub(&format!("<{shown}>")), "<[redacted]>", "{shown}");
    }
    w.secrets.put(&v("m"), &s("p@ss~w*rd x")).unwrap();
    w.secrets.get(&v("m")).unwrap();
    for shown in [
        // PHP's urlencode: ~ and * written out too.
        "p%40ss%7Ew%2Ard+x",
        // Java's URLEncoder and JavaScript's URLSearchParams: * left as it is, ~ written out.
        "p%40ss%7Ew*rd+x",
    ] {
        assert_eq!(w.secrets.scrub(&format!("<{shown}>")), "<[redacted]>", "{shown}");
    }
}

#[test]
fn a_value_is_hidden_when_its_encoding_is_wrapped_in_lines() {
    use base64::Engine;
    let w = world();
    let value = format!("{}{}", "Zq8#mT2!vR9&kL4@pX7*nB3^hJ6%wC1$", "yF5(dG0)sA8+eU2=iO4~tH6-gN1_bQ3.");
    w.secrets.put(&v("w"), &s(&value)).unwrap();
    w.secrets.get(&v("w")).unwrap();
    let wrapped = |text: &str, width: usize| {
        text.as_bytes().chunks(width).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\n")
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&value);
    let hex: String = value.bytes().map(|b| format!("{b:02x}")).collect();
    // base64 and Python's encodebytes at 76, openssl base64 at 64, xxd -p at 60.
    for (text, width) in [(&b64, 76), (&b64, 64), (&hex, 60)] {
        let shown = wrapped(text, width);
        let lines = shown.lines().count();
        assert_eq!(w.secrets.scrub(&shown), vec!["[redacted]"; lines].join("\n"), "{shown}");
    }
}

#[test]
fn a_password_managers_value_is_hidden_even_when_it_is_not_kept() {
    let w = world();
    w.secrets.set_provider_cache(0);
    let value = w.secrets.get(&op_ref()).unwrap();
    assert_eq!(w.secrets.scrub(&format!("x {} y", value.expose())), "x [redacted] y");
    // Kept for a while, then let go of: hidden all the same until the lock.
    w.secrets.set_provider_cache(60);
    w.secrets.lock();
    w.secrets.unlock(&master()).unwrap();
    let value = w.secrets.get(&op_ref()).unwrap();
    w.clock.advance(61);
    w.secrets.status();
    assert_eq!(w.secrets.scrub(&format!("x {} y", value.expose())), "x [redacted] y");
    w.secrets.lock();
    assert_eq!(w.secrets.scrub(value.expose()), value.expose());
}

#[test]
fn values_in_memory_are_hidden_from_text_until_wiped() {
    let w = world();
    let key = "-----BEGIN X-----\nline-one-of-the-key\nline-two-of-the-key\n-----END X-----";
    for (id, value) in [("a", "hunter2"), ("b", "hunter2-longer"), ("k", key)] {
        w.secrets.put(&v(id), &s(value)).unwrap();
        w.secrets.get(&v(id)).unwrap();
    }
    assert_eq!(
        w.secrets.scrub("x hunter2-longer y hunter2 z line-two-of-the-key"),
        "x [redacted] y [redacted] z [redacted]"
    );
    w.secrets.lock();
    assert_eq!(w.secrets.scrub("hunter2"), "hunter2");
}

#[test]
fn values_are_also_hidden_in_other_cases_and_common_encodings() {
    use base64::Engine;
    let w = world();
    let value = "Pa55 \"word\"/x\u{200b}";
    w.secrets.put(&v("a"), &s(value)).unwrap();
    w.secrets.get(&v("a")).unwrap();
    let b64 = |t: &str| base64::engine::general_purpose::STANDARD.encode(t);
    let hex: String = value.bytes().map(|b| format!("{b:02X}")).collect();
    for shown in [
        value.to_uppercase(),
        "Pa55 \"word\"/x".into(),
        hex,
        "Pa55%20%22word%22%2Fx%E2%80%8B".into(),
        serde_json::to_string(value).unwrap(),
        b64(value),
        b64(&format!("a{value}")),
        b64(&format!("ab{value}\n")),
    ] {
        let out = w.secrets.scrub(&format!("before {shown} after"));
        assert!(out.contains("[redacted]"), "{shown} -> {out}");
        assert!(!out.contains("word"), "{shown} -> {out}");
    }
}

#[test]
fn nothing_prints_a_value() {
    let w = world();
    w.secrets.put(&v("a"), &s("hunter2")).unwrap();
    let value = w.secrets.get(&v("a")).unwrap();
    let text = format!("{value:?} {:?} {:?}", w.secrets.list("vault").unwrap(), w.secrets.status());
    assert!(!text.contains("hunter2"));
}

#[test]
fn real_programs_are_run_without_a_shell() {
    let runner = SystemRunner::new(std::time::Duration::from_secs(20));
    let missing = runner.run("shellglow-no-such-program", &[], &[], None);
    assert!(matches!(missing, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound));
    // The test program itself is the one program sure to be here.
    let me = std::env::current_exe().unwrap();
    let me = me.to_str().unwrap();
    let out = runner.run(me, &["--list", "real_programs"], &[], None).unwrap();
    assert!(out.success);
    assert!(String::from_utf8_lossy(&out.stdout).contains("real_programs_are_run_without_a_shell"));
    assert!(runner.run(me, &["a\0b"], &[], None).is_err());
}

// ---- managers that are given an account: Bitwarden (Passbolt's are in passbolt_tests.rs) ----

/// A vault whose keychain holds little, so a key is kept in pieces as a real one keeps it.
fn kept() -> (Arc<MemoryKeychain>, Arc<KeychainVault>) {
    let chain = Arc::new(MemoryKeychain::with_limit(64));
    (chain.clone(), Arc::new(KeychainVault::new(chain)))
}
fn lines(all: &[&str]) -> Vec<String> {
    all.iter().map(|l| (*l).to_string()).collect()
}

const BW_ITEM: &str = r#"{"object":"item","id":"8b3e4f7a-1c2d-4e5f-9a0b-1c2d3e4f5a6b","name":"Web server",
    "notes":"password: not-this",
    "fields":[{"name":"note","value":"plain","type":0},{"name":"API key","value":"k-123","type":1},
              {"name":"empty","value":null,"type":0}],
    "login":{"uris":[{"match":null,"uri":"https://example.com"}],"username":"joe","password":"hun\"ter2",
             "totp":"otpauth://totp/x?secret=SEEDSEED"}}"#;
const BW_NOTE: &str =
    r#"{"object":"item","id":"9c4f5a8b-2d3e-4f6a-8b1c-2d3e4f5a6b7c","name":"A note","login":null}"#;
const SESSION: &str = "c2Vzc2lvbi1rZXktZm9yLXRoZS12YXVsdA==";
const EU: &str = "https://vault.bitwarden.eu";

#[test]
fn bitwarden_references_are_read_and_checked() {
    assert_eq!(Bitwarden::parse(&format!("bw://{ID}")).unwrap(), (ID, "password"));
    assert_eq!(Bitwarden::parse(&format!("bw://{ID}/username")).unwrap(), (ID, "username"));
    assert_eq!(Bitwarden::parse(&format!("bw://{ID}/totp")).unwrap(), (ID, "totp"));
    assert_eq!(Bitwarden::parse(&format!("bw://{ID}/API key")).unwrap(), (ID, "API key"));
    for bad in [
        "",
        "x",
        "--help",
        "8b3e4f7a",
        "8b3e4f7a11c2d14e5f19a0b11c2d3e4f5a6b",
        &format!("{ID} --x"),
        &format!("{ID}/"),
        &format!("{ID}/ a"),
        &format!("{ID}/a\nb"),
        &format!("-{}", &ID[1..]),
    ] {
        assert!(Bitwarden::parse(&format!("bw://{bad}")).is_err(), "{bad:?}");
    }
    assert!(Bitwarden::parse(&format!("passbolt://{ID}/password")).is_err());

    let r: SecretRef = format!(" bw://{ID}/totp ").parse().unwrap();
    assert_eq!(r, SecretRef::Bitwarden(format!("bw://{ID}/totp")));
    assert_eq!(r.to_string(), format!("bw://{ID}/totp"));
    assert_eq!(provider_of(&r), Some("bitwarden"));
    assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"bw://{ID}/totp\""));
    assert!("bw://".parse::<SecretRef>().is_err());

    // A reference of another kind, or one that isn't right, runs nothing.
    let runner = Fake::says("x");
    let bw = Bitwarden::new(runner.clone());
    assert!(bw.get(&v("x")).is_err());
    assert!(bw.get(&SecretRef::Passbolt(format!("passbolt://{ID}/password"))).is_err());
    assert!(bw.get(&SecretRef::Bitwarden("bw://--help/password".into())).is_err());
    assert!(runner.ran().is_empty());
}

#[test]
fn bitwarden_fields_are_picked_out_of_an_item() {
    let pick = |field: &str| Bitwarden::pick(BW_ITEM.as_bytes(), field).map(|s| s.expose().to_string());
    assert_eq!(pick("password").as_deref(), Some("hun\"ter2"));
    assert_eq!(pick("username").as_deref(), Some("joe"));
    assert_eq!(pick("API key").as_deref(), Some("k-123"));
    assert_eq!(pick("note").as_deref(), Some("plain"));
    // Only its own fields have names: not what an item is made of, and not one without a value.
    for none in ["notes", "name", "id", "uris", "empty", "missing", "api key"] {
        assert_eq!(pick(none), None, "{none}");
    }
    assert!(Bitwarden::pick(BW_NOTE.as_bytes(), "password").is_none());
    assert!(Bitwarden::pick(BW_NOTE.as_bytes(), "anything").is_none());
    assert!(Bitwarden::pick(b"not an item", "password").is_none());
    assert!(Bitwarden::pick(br#"{"login":{"password":""}}"#, "password").is_none());

    let state = |text: &str| Bitwarden::state_of(text.as_bytes());
    let signed_out = r#"{"serverUrl":null,"lastSync":null,"status":"unauthenticated"}"#;
    assert_eq!(state(signed_out), Some(BitwardenState::SignedOut));
    assert_eq!(state(r#"{"userEmail":"a@b.c","status":"locked"}"#), Some(BitwardenState::Locked));
    assert_eq!(state(r#"{"status":"unlocked"}"#), Some(BitwardenState::Unlocked));
    assert_eq!(state(r#"{"status":"odd"}"#), None);
    assert_eq!(state("{}"), None);
    assert_eq!(state("mac failed."), None);
}

/// Stands in for `bw`: nobody is signed in at first, and it knows one API key and one master password.
fn bw_program() -> Arc<Fake> {
    use std::sync::atomic::AtomicBool;
    let signed_in = AtomicBool::new(false);
    // Bitwarden's US cloud until pointed elsewhere.
    let server = Mutex::new(None::<String>);
    Fake::seeing(move |program, args, given| {
        assert_eq!(program, "bw");
        assert_eq!(args.last(), Some(&"--nointeraction"));
        let has = |what: &str| given.iter().any(|g| g == what);
        let inside = signed_in.load(Ordering::SeqCst);
        let open = inside && has(&format!("BW_SESSION={SESSION}"));
        match (args.first().copied().unwrap_or(""), args.get(1).copied().unwrap_or("")) {
            ("status", _) => {
                let state = if open {
                    "unlocked"
                } else if inside {
                    "locked"
                } else {
                    "unauthenticated"
                };
                let url = server.lock().unwrap().as_ref().map_or("null".to_string(), |s| format!("\"{s}\""));
                let user = if inside { "\"9f1c-user-abc\"" } else { "null" };
                ok(&format!(r#"{{"serverUrl":{url},"lastSync":null,"userId":{user},"status":"{state}"}}"#))
            }
            ("config", "server") if inside => said("Logout required before server config update."),
            ("config", "server") => {
                *server.lock().unwrap() = args.get(2).map(|s| s.to_string());
                ok("Saved setting `config`.")
            }
            ("login", "--apikey") if has("BW_CLIENTID=user.abc") && has("BW_CLIENTSECRET=s3cr3t-key") => {
                signed_in.store(true, Ordering::SeqCst);
                ok("You are logged in!")
            }
            ("login", _) => said("client_id or client_secret is incorrect. Try again."),
            ("logout", _) => {
                signed_in.store(false, Ordering::SeqCst);
                ok("You have logged out.")
            }
            ("unlock", _) if !inside => said("You are not logged in."),
            ("unlock", _) if has("BW_PASSWORD=master pass") => ok(&format!("{SESSION}\n")),
            ("unlock", _) => said("Invalid master password."),
            ("get" | "list" | "sync", _) if !inside => said("You are not logged in."),
            ("get" | "list" | "sync", _) if !open => said("Vault is locked."),
            ("sync", _) => ok("Syncing complete."),
            ("get", "totp") => ok("123456\n"),
            ("get", "item") if args.get(2) != Some(&ID) => said("Not found."),
            ("get", "item") => ok(BW_ITEM),
            ("list", "items") => ok(&format!("[{BW_ITEM},{BW_NOTE}]")),
            _ => said("unknown command"),
        }
    })
}
fn bw_account(password: &str) -> BitwardenAccount {
    BitwardenAccount { client_id: s("user.abc"), client_secret: s("s3cr3t-key"), password: s(password) }
}
fn bw_ref(field: &str) -> SecretRef {
    SecretRef::Bitwarden(format!("bw://{ID}/{field}"))
}

#[test]
fn bitwarden_signs_in_through_the_environment_and_holds_the_vault_key_in_memory_only() {
    let (chain, vault) = kept();
    let runner = bw_program();
    let bw = Bitwarden::new(runner.clone()).keeping(vault.clone());
    assert_eq!(bw.status(), ProviderStatus::NotConnected);
    assert!(matches!(bw.get(&bw_ref("password")), Err(Error::Auth(_))));

    let before = runner.ran().len();
    let status = bw.connect(&format!("{EU}/"), &bw_account("master pass"), &|| false).unwrap();
    assert_eq!(status, ProviderStatus::Ready);
    assert_eq!(
        runner.ran()[before..],
        lines(&[
            "bw status --nointeraction",
            "bw config server https://vault.bitwarden.eu --nointeraction",
            "bw login --apikey --nointeraction",
            "bw unlock --passwordenv BW_PASSWORD --raw --nointeraction",
            "bw status --nointeraction",
        ])
    );
    assert!(runner.given_to("bw config server").is_empty());
    // Each run of it is told to trust this computer's certificates too.
    if std::env::var_os("NODE_USE_SYSTEM_CA").is_none() {
        assert!(runner.given().iter().all(|g| g.iter().any(|v| v == "NODE_USE_SYSTEM_CA=1")));
    }
    assert_eq!(runner.given_to("bw login"), lines(&["BW_CLIENTID=user.abc", "BW_CLIENTSECRET=s3cr3t-key"]));
    assert_eq!(runner.given_to("bw unlock"), lines(&["BW_PASSWORD=master pass"]));

    // Reading: the key of the open vault goes along, in the environment.
    let session = vec![format!("BW_SESSION={SESSION}")];
    assert_eq!(bw.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    assert_eq!(*runner.ran().last().unwrap(), format!("bw get item {ID} --nointeraction"));
    assert_eq!(runner.given_to("bw get item"), session);
    assert_eq!(bw.get(&bw_ref("username")).unwrap().expose(), "joe");
    assert_eq!(bw.get(&bw_ref("API key")).unwrap().expose(), "k-123");
    assert!(matches!(bw.get(&bw_ref("missing")), Err(Error::NotFound(_))));
    // A one-time code is worked out by the program, not read as the seed it is made from.
    assert_eq!(bw.get(&bw_ref("totp")).unwrap().expose(), "123456");
    assert_eq!(*runner.ran().last().unwrap(), format!("bw get totp {ID} --nointeraction"));
    assert_eq!(runner.given_to("bw get totp"), session);

    // Picking: names only, and only what one signs in with.
    let names = bw.search(" web ").unwrap();
    assert_eq!(*runner.ran().last().unwrap(), "bw list items --search web --nointeraction");
    assert_eq!(runner.given_to("bw list items"), session);
    assert_eq!(names.len(), 1);
    assert_eq!((names[0].label.as_str(), &names[0].reference), ("Web server", &bw_ref("password")));
    assert!(!format!("{names:?}").contains("hun"));
    assert_eq!(bw.list().unwrap(), names);
    assert_eq!(*runner.ran().last().unwrap(), "bw list items --nointeraction");
    let before = runner.ran().len();
    assert!(bw.search("--help").is_err() && bw.search("a\nb").is_err());
    assert_eq!(runner.ran().len(), before);
    assert_eq!(bw.status(), ProviderStatus::Ready);

    // Nothing secret was ever an argument.
    for ran in runner.ran() {
        for secret in ["user.abc", "s3cr3t-key", "master pass", SESSION] {
            assert!(!ran.contains(secret), "{ran}");
        }
    }
    // The account is kept by the built-in vault, out of sight; the key of the open vault is kept nowhere.
    assert!(vault.list().unwrap().is_empty());
    for own in ["own/bitwarden/client-id", "own/bitwarden/client-secret", "own/bitwarden/password"] {
        assert!(chain.names().iter().any(|n| n == own), "{own}");
    }
    for n in chain.names() {
        assert!(!chain.get(&n).unwrap().unwrap().expose().contains(SESSION), "{n}");
    }

    // After a restart the vault is opened again with what was kept.
    let before = runner.ran().len();
    let again = Bitwarden::new(runner.clone()).keeping(vault.clone());
    assert_eq!(again.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    assert_eq!(
        runner.ran()[before..],
        vec![
            "bw status --nointeraction".to_string(),
            "bw unlock --passwordenv BW_PASSWORD --raw --nointeraction".to_string(),
            // Its own copy of the vault may be old by now.
            "bw sync --nointeraction".to_string(),
            format!("bw get item {ID} --nointeraction"),
        ]
    );
    assert_eq!(runner.given_to("bw sync"), session);
    // Not there: it may have been made since, so the vault is fetched and it is looked for once more.
    let other = "9c4f5a8b-2d3e-4f6a-8b1c-2d3e4f5a6b7c";
    let before = runner.ran().len();
    let e = again.get(&SecretRef::Bitwarden(format!("bw://{other}/password"))).unwrap_err();
    assert!(matches!(e, Error::NotFound(_)), "{e}");
    assert_eq!(
        runner.ran()[before..],
        vec![
            format!("bw get item {other} --nointeraction"),
            "bw sync --nointeraction".to_string(),
            format!("bw get item {other} --nointeraction"),
        ]
    );
    // Signed out with `bw` itself meanwhile: the key held no longer counts, so it signs in again, once.
    runner.run("bw", &["logout", "--nointeraction"], &[], None).unwrap();
    let before = runner.ran().len();
    assert_eq!(again.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    let after: Vec<String> = runner.ran()[before..].iter().map(|r| r.replace(ID, "ID")).collect();
    assert_eq!(
        after,
        lines(&[
            "bw get item ID --nointeraction",
            "bw status --nointeraction",
            // Pointed at its server again first.
            "bw config server https://vault.bitwarden.eu --nointeraction",
            "bw login --apikey --nointeraction",
            "bw unlock --passwordenv BW_PASSWORD --raw --nointeraction",
            "bw get item ID --nointeraction",
        ])
    );

    again.forget().unwrap();
    assert!(!chain.names().iter().any(|n| n.starts_with("own/")));
    assert!(matches!(again.get(&bw_ref("password")), Err(Error::Auth(_))));
    assert_eq!(again.status(), ProviderStatus::NotConnected);
}

#[test]
fn bitwarden_says_plainly_why_it_did_not_connect_and_leaves_nothing_behind() {
    let (chain, vault) = kept();
    let runner = bw_program();
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    // A wrong master password: signed in with the API key, so signed out again.
    assert_eq!(bw.connect(EU, &bw_account("wrong"), &|| false).unwrap(), ProviderStatus::Refused);
    assert_eq!(*runner.ran().last().unwrap(), "bw logout --nointeraction");
    assert!(chain.names().is_empty());
    let wrong_key = BitwardenAccount { client_secret: s("nope"), ..bw_account("master pass") };
    assert_eq!(bw.connect(EU, &wrong_key, &|| false).unwrap(), ProviderStatus::Refused);
    assert!(chain.names().is_empty());

    // Cancelled once it had signed in: taken back.
    let asked = AtomicUsize::new(0);
    // Asked before starting, once pointed at the server, then once signed in.
    let signed_in = || asked.fetch_add(1, Ordering::SeqCst) >= 2;
    let before = runner.ran().len();
    assert!(matches!(bw.connect(EU, &bw_account("master pass"), &signed_in), Err(Error::Cancelled)));
    assert!(runner.ran()[before..].iter().any(|r| r.starts_with("bw login")));
    assert!(!runner.ran()[before..].iter().any(|r| r.starts_with("bw unlock")));
    assert_eq!(*runner.ran().last().unwrap(), "bw logout --nointeraction");
    assert!(chain.names().is_empty());
    assert_eq!(bw.status(), ProviderStatus::NotConnected);

    // What can't be right is refused before anything runs.
    let before = runner.ran().len();
    for server in ["", "http://vault.example.com", "vault.example.com", "https://x y", "https://--help"] {
        let got = bw.connect(server, &bw_account("master pass"), &|| false);
        assert!(matches!(got, Err(Error::Invalid(_))), "{server}");
    }
    for empty in [
        bw_account(""),
        BitwardenAccount { client_id: s(""), ..bw_account("master pass") },
        BitwardenAccount { client_secret: s(" x"), ..bw_account("master pass") },
    ] {
        assert!(matches!(bw.connect(EU, &empty, &|| false), Err(Error::Invalid(_))));
    }
    assert_eq!(runner.ran().len(), before);

    // The program isn't there at all.
    let (chain, vault) = kept();
    let none = Bitwarden::new(missing()).keeping(vault);
    let got = none.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    assert_eq!(got, ProviderStatus::NotInstalled);
    assert_eq!(none.status(), ProviderStatus::NotInstalled);
    assert!(chain.names().is_empty());
    let e = none.get(&bw_ref("password")).unwrap_err();
    assert!(matches!(e, Error::Auth(_)), "{e}");

    // Somebody was signed in already: signed out first, because the server can only be changed then.
    let runner = bw_program();
    let (id, secret) = (s("user.abc"), s("s3cr3t-key"));
    let env = [("BW_CLIENTID", &id), ("BW_CLIENTSECRET", &secret)];
    runner.run("bw", &["login", "--apikey", "--nointeraction"], &env, None).unwrap();
    let (_, vault) = kept();
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    let us = "https://vault.bitwarden.com";
    assert_eq!(bw.connect(us, &bw_account("master pass"), &|| false).unwrap(), ProviderStatus::Ready);
    let ran = runner.ran();
    let at = |what: &str| ran.iter().position(|r| r == what).expect(what);
    assert!(
        at("bw logout --nointeraction") < at("bw config server https://vault.bitwarden.com --nointeraction")
    );
}

/// Runs `bw`, which the person may since have pointed at another server of their own.
struct Moved {
    bw: Arc<Fake>,
    moved: std::sync::atomic::AtomicBool,
    /// Signed in there as someone else.
    other: std::sync::atomic::AtomicBool,
}
impl CommandRunner for Moved {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        let mut out = self.bw.run(program, args, env, stdin)?;
        if self.moved.load(Ordering::SeqCst) && args.first() == Some(&"status") {
            let text = String::from_utf8_lossy(&out.stdout).replace(EU, "https://vault.work.example");
            out.stdout = Zeroizing::new(text.into_bytes());
        }
        if self.other.load(Ordering::SeqCst) && args.first() == Some(&"status") {
            let text = String::from_utf8_lossy(&out.stdout).replace("9f1c-user-abc", "someone-else");
            out.stdout = Zeroizing::new(text.into_bytes());
        }
        Ok(out)
    }
}

#[test]
fn bitwarden_pointed_at_another_server_since_gets_nothing_of_the_account() {
    let (_, vault) = kept();
    let runner = Arc::new(Moved { bw: bw_program(), moved: Default::default(), other: Default::default() });
    let bw = Bitwarden::new(runner.clone()).keeping(vault.clone());
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    bw.lock();
    runner.moved.store(true, Ordering::SeqCst);
    let before = runner.bw.ran().len();
    assert!(matches!(bw.get(&bw_ref("password")), Err(Error::Auth(_))));
    assert_eq!(bw.status(), ProviderStatus::NotConnected);
    // Forgetting it leaves the person's own sign-in there alone.
    bw.forget().unwrap();
    let ran = runner.bw.ran();
    assert!(ran[before..].iter().all(|r| r.starts_with("bw status")), "{ran:?}");

    // The same server, signed in as someone else: not even the master password goes there.
    runner.moved.store(false, Ordering::SeqCst);
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    bw.lock();
    runner.other.store(true, Ordering::SeqCst);
    let before = runner.bw.ran().len();
    assert!(matches!(bw.get(&bw_ref("password")), Err(Error::Auth(_))));
    bw.forget().unwrap();
    let ran = runner.bw.ran();
    assert!(ran[before..].iter().all(|r| r.starts_with("bw status")), "{ran:?}");
}

#[test]
fn a_bitwarden_account_an_earlier_build_kept_is_connected_again_first() {
    let (_, vault) = kept();
    let runner = bw_program();
    let bw = Bitwarden::new(runner.clone()).keeping(vault.clone());
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    assert_eq!(vault.own("bitwarden/user").unwrap().unwrap().expose(), "9f1c-user-abc");
    bw.lock();
    // As an earlier build kept it: nothing says whose sign-in `bw` holds now, so nothing of it goes anywhere.
    vault.forget_own("bitwarden/server").unwrap();
    vault.forget_own("bitwarden/user").unwrap();
    let before = runner.ran().len();
    assert!(matches!(bw.get(&bw_ref("password")), Err(Error::Auth(_))));
    assert_eq!(bw.status(), ProviderStatus::NotConnected);
    assert!(runner.ran()[before..].iter().all(|r| r.starts_with("bw status")), "{:?}", runner.ran());
    // Forgetting it leaves `bw` alone: it may be the person's own sign-in.
    bw.forget().unwrap();
    assert_eq!(*runner.ran().last().unwrap(), "bw status --nointeraction");
    // Connected again, it works.
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    assert_eq!(bw.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
}

/// Runs `bw`, and stops signing in as soon as it is taken back, as a real program is.
struct StopsSigningIn {
    bw: Arc<Fake>,
    stopped: std::sync::atomic::AtomicBool,
}
impl CommandRunner for StopsSigningIn {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        self.bw.run(program, args, env, stdin)
    }
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        if args.first() == Some(&"login") && stop() {
            self.stopped.store(true, Ordering::SeqCst);
            return Err(Error::Cancelled);
        }
        self.run(program, args, env, stdin)
    }
}

#[test]
fn a_bitwarden_connect_taken_back_stops_the_step_it_is_in() {
    let (_, vault) = kept();
    let runner = Arc::new(StopsSigningIn { bw: bw_program(), stopped: Default::default() });
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    // Taken back once `bw` is pointed at the server, while it signs in.
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let cancelled = || asked.fetch_add(1, Ordering::SeqCst) >= 2;
    assert!(matches!(bw.connect(EU, &bw_account("master pass"), &cancelled), Err(Error::Cancelled)));
    assert!(runner.stopped.load(Ordering::SeqCst));
    assert_eq!(bw.status(), ProviderStatus::NotConnected);
}

/// Runs `bw`; the app locks while one command runs, and a later one stops as soon as it is asked to.
struct LocksThenStops {
    bw: Arc<Fake>,
    lock_on: &'static str,
    stop_on: &'static str,
    provider: Mutex<Option<Arc<Bitwarden>>>,
    stopped: std::sync::atomic::AtomicBool,
}
impl LocksThenStops {
    fn new(lock_on: &'static str, stop_on: &'static str) -> Arc<Self> {
        Arc::new(Self {
            bw: bw_program(),
            lock_on,
            stop_on,
            provider: Mutex::default(),
            stopped: Default::default(),
        })
    }
}
impl CommandRunner for LocksThenStops {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        let out = self.bw.run(program, args, env, stdin)?;
        if args.first() == Some(&self.lock_on)
            && let Some(p) = &*self.provider.lock().unwrap()
        {
            p.lock();
        }
        Ok(out)
    }
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        if args.first() == Some(&self.stop_on) && stop() {
            self.stopped.store(true, Ordering::SeqCst);
            return Err(Error::Cancelled);
        }
        self.run(program, args, env, stdin)
    }
}

#[test]
fn a_read_that_opens_bitwarden_stops_when_the_app_locks() {
    let (_, vault) = kept();
    let runner = LocksThenStops::new("login", "unlock");
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    // Signed out since: a read signs in again, and the app locks meanwhile.
    runner.bw.run("bw", &["logout", "--nointeraction"], &[], None).unwrap();
    bw.lock();
    *runner.provider.lock().unwrap() = Some(bw.clone());
    assert!(matches!(bw.get(&bw_ref("password")), Err(Error::Denied(_))));
    assert!(runner.stopped.load(Ordering::SeqCst));
}

#[test]
fn looking_again_for_a_missing_item_stops_when_the_app_locks() {
    let (_, vault) = kept();
    let runner = LocksThenStops::new("get", "sync");
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    *runner.provider.lock().unwrap() = Some(bw.clone());
    let missing = SecretRef::Bitwarden("bw://00000000-0000-4000-8000-000000000000/password".into());
    assert!(bw.get(&missing).is_err());
    assert!(runner.stopped.load(Ordering::SeqCst));
}

/// Runs `bw`, whose signing in waits (on a server that doesn't answer) until it is stopped.
struct SlowSignIn {
    bw: Arc<Fake>,
    slow: std::sync::atomic::AtomicBool,
    started: std::sync::atomic::AtomicBool,
    stopped: std::sync::atomic::AtomicBool,
}
impl CommandRunner for SlowSignIn {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        self.bw.run(program, args, env, stdin)
    }
    fn run_until(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Output> {
        if args.first() == Some(&"login") && self.slow.load(Ordering::SeqCst) {
            self.started.store(true, Ordering::SeqCst);
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_secs(10) {
                if stop() {
                    self.stopped.store(true, Ordering::SeqCst);
                    return Err(Error::Cancelled);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        self.run(program, args, env, stdin)
    }
}

/// A read is signing in to a server that doesn't answer when `then` is done to the account: the read stops.
fn a_slow_sign_in_stops_when(then: impl FnOnce(&Bitwarden, &SlowSignIn)) {
    let (_, vault) = kept();
    let runner = Arc::new(SlowSignIn {
        bw: bw_program(),
        slow: Default::default(),
        started: Default::default(),
        stopped: Default::default(),
    });
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    runner.bw.run("bw", &["logout", "--nointeraction"], &[], None).unwrap();
    bw.lock();
    runner.slow.store(true, Ordering::SeqCst);
    let reading = std::thread::spawn({
        let bw = bw.clone();
        move || bw.get(&bw_ref("password"))
    });
    for _ in 0..500 {
        if runner.started.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    then(&bw, &runner);
    assert!(runner.stopped.load(Ordering::SeqCst));
    assert!(matches!(reading.join().unwrap(), Err(Error::Denied(_))));
}

#[test]
fn forgetting_bitwarden_stops_a_sign_in_on_its_way_rather_than_wait_for_it() {
    a_slow_sign_in_stops_when(|bw, _| bw.forget().unwrap());
}

#[test]
fn connecting_another_bitwarden_stops_a_sign_in_on_its_way_rather_than_wait_for_it() {
    a_slow_sign_in_stops_when(|bw, runner| {
        // Its own signing in answers.
        runner.slow.store(false, Ordering::SeqCst);
        bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    });
}

#[test]
fn a_bitwarden_connect_that_stops_before_signing_in_signs_nothing_more_out() {
    let (_, vault) = kept();
    let runner = bw_program();
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    let before = runner.ran().len();
    // Taken back once `bw` is pointed at the server, before signing in.
    let asked = AtomicUsize::new(0);
    let cancelled = || asked.fetch_add(1, Ordering::SeqCst) >= 1;
    assert!(matches!(bw.connect(EU, &bw_account("master pass"), &cancelled), Err(Error::Cancelled)));
    let ran = runner.ran();
    // Only its own account, signed out to change the server; nothing after.
    assert_eq!(ran[before..].iter().filter(|r| r.starts_with("bw logout")).count(), 1, "{ran:?}");
}

#[test]
fn forgetting_bitwarden_signs_it_out() {
    let (_, vault) = kept();
    let runner = bw_program();
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    bw.forget().unwrap();
    assert_eq!(*runner.ran().last().unwrap(), "bw logout --nointeraction");
    assert_eq!(bw.status(), ProviderStatus::NotConnected);
}

#[test]
fn locking_the_app_wipes_the_key_a_manager_holds() {
    let (_, vault) = kept();
    let runner = bw_program();
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault.clone()));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    let place = Place::new();
    let secrets = open_secrets(&place, Arc::new(ManualClock::new(1_800_000_000))).with(vault).with(bw);
    assert_eq!(secrets.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    assert_eq!(secrets.status().len(), 2);
    let before = runner.ran().len();
    secrets.lock();
    secrets.unlock(&master()).unwrap();
    assert_eq!(secrets.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    // Asked how it is, opened again, brought up to date, then read.
    assert_eq!(runner.ran().len(), before + 4, "{:?}", &runner.ran()[before..]);
    assert_eq!(runner.given_to("bw unlock"), lines(&["BW_PASSWORD=master pass"]));
}

/// Runs `bw`, and locks the app while one command of it runs.
struct LocksDuring {
    bw: Arc<Fake>,
    command: &'static str,
    app: Mutex<Option<Arc<Secrets>>>,
}
impl CommandRunner for LocksDuring {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        let out = self.bw.run(program, args, env, stdin);
        if args.first() == Some(&self.command)
            && let Some(app) = self.app.lock().unwrap().take()
        {
            app.lock();
        }
        out
    }
}

/// Runs `bw`, and does something else on another thread while one command of it runs.
struct Meanwhile {
    bw: Arc<Fake>,
    command: &'static str,
    then: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    done: Mutex<Option<std::thread::JoinHandle<()>>>,
}
impl Meanwhile {
    fn new(command: &'static str) -> Arc<Self> {
        Arc::new(Self { bw: bw_program(), command, then: Mutex::new(None), done: Mutex::new(None) })
    }
    fn then(&self, f: impl FnOnce() + Send + 'static) {
        *self.then.lock().unwrap() = Some(Box::new(f));
    }
    fn wait(&self) {
        if let Some(done) = self.done.lock().unwrap().take() {
            done.join().unwrap();
        }
    }
}
impl CommandRunner for Meanwhile {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        let out = self.bw.run(program, args, env, stdin);
        if args.first() == Some(&self.command)
            && let Some(then) = self.then.lock().unwrap().take()
        {
            *self.done.lock().unwrap() = Some(std::thread::spawn(then));
            // Time for it to go ahead, if it could.
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        out
    }
}

#[test]
fn reading_while_bitwarden_connects_waits_for_the_connect() {
    let (_, vault) = kept();
    let runner = Meanwhile::new("config");
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    let read = Arc::new(Mutex::new(None));
    let (reader, into) = (bw.clone(), read.clone());
    runner.then(move || *into.lock().unwrap() = Some(reader.get(&bw_ref("password"))));
    let before = runner.bw.ran().len();
    assert_eq!(bw.connect(EU, &bw_account("master pass"), &|| false).unwrap(), ProviderStatus::Ready);
    runner.wait();
    let read = read.lock().unwrap().take().unwrap();
    assert_eq!(read.unwrap().expose(), "hun\"ter2");
    // The read went after the connect, with its key: not in between, with the account kept before.
    let ran = runner.bw.ran();
    let config = before + ran.iter().skip(before).position(|r| r.starts_with("bw config")).unwrap();
    assert!(ran[config + 1].starts_with("bw login"), "{ran:?}");
}

#[test]
fn asking_how_bitwarden_is_while_it_opens_the_vault_leaves_that_alone() {
    let (_, vault) = kept();
    let runner = Meanwhile::new("unlock");
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    bw.lock();
    let asker = bw.clone();
    runner.then(move || assert_eq!(asker.status(), ProviderStatus::Ready));
    // Asking how it is isn't the app locking: the key the read gets is kept, and used by both.
    assert_eq!(bw.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    runner.wait();
    assert_eq!(runner.bw.ran().iter().filter(|r| r.starts_with("bw unlock")).count(), 2);
}

#[test]
fn a_vault_key_that_comes_after_locking_is_not_held_and_nothing_is_asked_while_locked() {
    let (_, vault) = kept();
    let runner = Arc::new(LocksDuring { bw: bw_program(), command: "unlock", app: Mutex::new(None) });
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault.clone()));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    let place = Place::new();
    let secrets = Arc::new(
        open_secrets(&place, Arc::new(ManualClock::new(1_800_000_000))).with(vault).with(bw.clone()),
    );
    secrets.lock();
    assert!(!bw.holds_key());
    secrets.unlock(&master()).unwrap();
    // The app locks while `bw` opens the vault: the key it gives back is dropped.
    *runner.app.lock().unwrap() = Some(secrets.clone());
    assert!(matches!(secrets.get(&bw_ref("password")), Err(Error::Denied(_))));
    assert!(secrets.is_locked());
    assert!(!bw.holds_key());
    // Asking how the managers are would open the vault again: not while locked.
    let before = runner.bw.ran().len();
    assert!(secrets.status().is_empty());
    assert_eq!(runner.bw.ran().len(), before);
    assert!(!bw.holds_key());
    secrets.unlock(&master()).unwrap();
    assert_eq!(secrets.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    assert!(bw.holds_key());
}

#[test]
fn secrets_read_by_connections_never_keep_the_app_open() {
    let w = world();
    w.secrets.put(&v("web"), &s("hunter2")).unwrap();
    w.secrets.touch();
    // An AI tool or a reconnect reads the password every few minutes; nobody is at the keyboard.
    for _ in 0..12 {
        w.clock.advance(5 * 60);
        let _ = w.secrets.get(&v("web"));
        w.secrets.tick();
    }
    assert!(w.secrets.is_locked(), "reads alone kept the vault open for an hour");
}

#[test]
fn only_an_ordinary_file_is_read_as_a_key() {
    // A folder (or, on Linux, a pipe that would never end) is not a key file, said plainly.
    let dir = std::env::temp_dir();
    assert!(matches!(key_file(&dir), Err(Error::Invalid(m)) if m == external::NO_KEY));
    let file = dir.join(format!("shellglow-key-{}.asc", std::process::id()));
    std::fs::write(&file, "-----BEGIN PGP PUBLIC KEY BLOCK-----\nx\n-----END PGP PUBLIC KEY BLOCK-----\n")
        .unwrap();
    assert!(matches!(key_file(&file), Err(Error::Invalid(m)) if m == external::NO_KEY));
    let _ = std::fs::remove_file(&file);
}

#[test]
fn bitwarden_is_told_where_the_trusted_certificates_are() {
    use super::bitwarden::ca_bundle;
    let fedora = |p: &str| p == "/etc/pki/tls/certs/ca-bundle.crt";
    assert_eq!(ca_bundle(fedora), Some("/etc/pki/tls/certs/ca-bundle.crt"));
    assert_eq!(
        ca_bundle(|p: &str| p.contains("ca-certificates")),
        Some("/etc/ssl/certs/ca-certificates.crt")
    );
    assert_eq!(ca_bundle(|_: &str| false), None);
    // A server whose certificate this computer doesn't trust is said so, not as one that can't be reached.
    let (_, vault) = kept();
    let runner = Fake::seeing(|_, args, given| match args.first().copied().unwrap_or("") {
        "status" => ok(r#"{"serverUrl":null,"lastSync":null,"userId":null,"status":"unauthenticated"}"#),
        "config" => ok("Saved setting `config`."),
        "login"
            if given.iter().any(|g| g == "NODE_USE_SYSTEM_CA=1")
                || std::env::var_os("NODE_USE_SYSTEM_CA").is_some() =>
        {
            said(
                "request to https://vault.acme.example/identity/connect/token failed, reason: self signed certificate in certificate chain",
            )
        }
        _ => said("unknown command"),
    });
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    let status = bw.connect("https://vault.acme.example", &bw_account("master pass"), &|| false).unwrap();
    assert_eq!(status, ProviderStatus::Untrusted);
}

#[test]
fn bitwarden_signing_in_again_points_bw_at_the_account_s_server_first() {
    let (_, vault) = kept();
    let runner = bw_program();
    let bw = Bitwarden::new(runner.clone()).keeping(vault);
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    runner.run("bw", &["logout", "--nointeraction"], &[], None).unwrap();
    bw.lock();
    let before = runner.ran().len();
    assert_eq!(bw.get(&bw_ref("password")).unwrap().expose(), "hun\"ter2");
    let ran = runner.ran()[before..].to_vec();
    let at = |what: &str| ran.iter().position(|r| r.starts_with(what));
    let config = at(&format!("bw config server {EU}")).expect("pointed again");
    assert!(at("bw login").is_some_and(|login| config < login), "{ran:?}");
}

/// Runs `bw`, slowly, counting how many run at once.
struct Counted {
    bw: Arc<Fake>,
    now: AtomicUsize,
    most: AtomicUsize,
}
impl CommandRunner for Counted {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        stdin: Option<&Secret>,
    ) -> Result<Output> {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(40));
        let out = self.bw.run(program, args, env, stdin);
        self.now.fetch_sub(1, Ordering::SeqCst);
        out
    }
}

#[test]
fn bitwarden_runs_one_bw_at_a_time() {
    let (_, vault) = kept();
    let runner = Arc::new(Counted { bw: bw_program(), now: AtomicUsize::new(0), most: AtomicUsize::new(0) });
    let bw = Arc::new(Bitwarden::new(runner.clone()).keeping(vault));
    bw.connect(EU, &bw_account("master pass"), &|| false).unwrap();
    let reads: Vec<_> = (0..3)
        .map(|_| {
            let bw = bw.clone();
            std::thread::spawn(move || bw.get(&bw_ref("password")).map(|s| s.expose().to_string()))
        })
        .collect();
    for read in reads {
        assert_eq!(read.join().unwrap().unwrap(), "hun\"ter2");
    }
    assert_eq!(runner.most.load(Ordering::SeqCst), 1);
}

#[test]
fn hiding_values_never_works_out_their_forms_again_and_hides_what_it_did_before() {
    let place = Place::new();
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let secrets = open_secrets(&place, clock).with(Arc::new(Echo));
    secrets.set_provider_cache(3600);
    let at = |i: usize| SecretRef::OnePassword(format!("op://a/b/{i:03}"));
    // More than are remembered as handed out: the oldest are only in the cache.
    for i in 0..300 {
        secrets.get(&at(i)).unwrap();
    }
    let texts = [
        "echo-op://a/b/000 and echo-op://a/b/299".to_string(),
        "ECHO-OP://A/B/010".to_string(),
        hex(b"echo-op://a/b/020"),
        "nothing to hide here".to_string(),
        String::new(),
    ];
    for t in &texts {
        assert_eq!(secrets.scrub(t), secrets.scrub_as_before(t), "{t}");
    }
    // The old way worked out each cached value's forms again for every text; now they are made once, kept.
    let before = super::registry::forms_made();
    for t in &texts {
        secrets.scrub(t);
    }
    assert_eq!(super::registry::forms_made() - before, 0, "nothing is worked out again");
    assert_eq!(secrets.scrub("echo-op://a/b/000"), "[redacted]");
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
