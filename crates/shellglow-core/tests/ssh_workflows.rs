// SPDX-License-Identifier: GPL-3.0-only
//! Importing OpenSSH hosts through the engine.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::hosts::{self, Filter};
use shellglow_core::import::import_ssh_config;
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use std::sync::Arc;

fn core(rt: &tokio::runtime::Runtime) -> Arc<Core> {
    using_store(rt, Store::memory().unwrap())
}

fn using_store(rt: &tokio::runtime::Runtime, store: Store) -> Arc<Core> {
    let root = std::env::temp_dir().join(format!("sy-config-{}", shellglow_core::model::new_id()));
    Core::new(Parts {
        store,
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: rt.handle().clone(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap()
}

#[test]
fn aliases_and_compound_intervals_survive_import() {
    let found = import_ssh_config("Host web other\n HostName web.test\n ServerAliveInterval 1m30s\n");
    assert_eq!(found.hosts[0].options.keepalive_secs, Some(90));
    assert_eq!(
        hosts::find(&Filter { text: "OTHER".into(), ..Default::default() }, &found.hosts, &[][..]).len(),
        1
    );
}

#[test]
fn missing_identity_is_named_and_does_not_prevent_password_sign_in() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let missing =
        std::env::temp_dir().join(shellglow_core::model::new_id()).to_string_lossy().replace('\\', "/");
    let p = core.preview(import_ssh_config(&format!("Host web\n IdentityFile \"{missing}\"\n"))).unwrap();
    assert!(p.warnings.iter().any(|w| w.contains(&missing)), "{:?}", p.warnings);
    core.add_import(p.found).unwrap();
    let h = core.hosts()[0].clone();
    let mut target = rt.block_on(core.target(&h, 0)).unwrap();
    assert!(target.keys.is_empty());
    assert!(target.key_warnings[0].contains(&missing));
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    target.host = "127.0.0.1".into();
    target.port = listener.local_addr().unwrap().port();
    target.user = "tester".into();
    target.password = Some(shellglow_core::secret::Secret::new("temporary"));
    target.agent = ssh::Agent::Off;
    target.host_keys = ssh::HostKeyPolicy::AcceptNew;
    let mut server = russh::server::Config::default();
    server.keys = vec![PrivateKey::from(Ed25519Keypair::from_seed(&[32; 32]))];
    server.auth_rejection_time = std::time::Duration::ZERO;
    let server = Arc::new(server);
    rt.spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let session = russh::server::run_stream(server, socket, PasswordOnly).await.unwrap();
        let _ = session.await;
    });
    let env = ssh::Env {
        dialer: Arc::new(Tcp::default()),
        known: Arc::new(MemoryKnownHosts::default()),
        prompter: Arc::new(Quiet),
        x11: Arc::new(x11::ThisComputer),
    };
    let connection = rt.block_on(ssh::connect(&target, &env)).unwrap();
    rt.block_on(connection.close());
}

struct PasswordOnly;
impl russh::server::Handler for PasswordOnly {
    type Error = russh::Error;
    async fn auth_password(
        &mut self,
        user: &str,
        password: &str,
    ) -> Result<russh::server::Auth, Self::Error> {
        assert_eq!((user, password), ("tester", "temporary"));
        Ok(russh::server::Auth::Accept)
    }
}

use russh::keys::{
    Certificate, PrivateKey,
    ssh_key::{LineEnding, certificate::Builder, private::Ed25519Keypair},
};
use shellglow_core::session::{Answer, MemoryKnownHosts, Prompter, Question, ssh, x11};

struct Quiet;
impl Prompter for Quiet {
    fn ask(&self, _: Question) -> shellglow_core::fs::BoxFuture<'_, Answer> {
        Box::pin(async { Answer::Cancel })
    }
    fn log(&self, _: String) {}
}
struct CertificateOnly(Certificate);
impl russh::server::Handler for CertificateOnly {
    type Error = russh::Error;
    async fn auth_openssh_certificate(
        &mut self,
        user: &str,
        cert: &Certificate,
    ) -> Result<russh::server::Auth, Self::Error> {
        assert_eq!(user, "tester");
        assert_eq!(cert, &self.0);
        Ok(russh::server::Auth::Accept)
    }
}
struct Folder(std::path::PathBuf);
impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(shellglow_core::model::new_id());
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().replace('\\', "/")
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn imported_certificate_is_read_at_connection_and_authenticates() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let folder = Folder::new();
    let id = folder.path("id test");
    let file = folder.path("id test-cert.pub");
    let key = |n| PrivateKey::from(Ed25519Keypair::from_seed(&[n; 32]));
    let private = key(1);
    let mut builder =
        Builder::new(vec![8; 32], private.public_key().key_data().clone(), 1, 4102444800).unwrap();
    builder.valid_principal("tester").unwrap();
    let cert = builder.sign(&key(2)).unwrap();
    let text = cert.to_openssh().unwrap();
    std::fs::write(&id, private.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let missing = folder.path("missing");
    let other = folder.path("other");
    std::fs::write(&other, key(4).to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
    let config = format!(
        "Host site\n HostName 127.0.0.1\n Port {port}\n User tester\n IdentitiesOnly yes\n \
         IdentityFile \"{missing}\"\n IdentityFile \"{other}\"\n IdentityFile \"{id}\"\n CertificateFile \"{file}\"\n"
    );
    let path = folder.0.join("config");
    std::fs::write(&path, config).unwrap();
    let preview = core.read_import(&path).unwrap();
    assert!(preview.warnings.iter().any(|w| w.contains(&missing)));
    core.apply_preview(preview).unwrap();
    let host = core.bundle().unwrap().hosts.remove(0);
    assert!(rt.block_on(core.target(&host, 0)).unwrap_err().to_string().contains(&file));
    std::fs::write(&file, "invalid").unwrap();
    assert!(rt.block_on(core.target(&host, 0)).unwrap_err().to_string().contains(&file));
    std::fs::write(&file, format!("{text}\n")).unwrap();
    let mut target = rt.block_on(core.target(&host, 0)).unwrap();
    assert_eq!(target.keys.len(), 2);
    assert_eq!(target.keys[0].certificate.as_deref(), Some(text.as_str()));
    assert_eq!(target.agent, ssh::Agent::Off);
    target.host_keys = ssh::HostKeyPolicy::AcceptNew;
    let mut server = russh::server::Config::default();
    server.keys = vec![key(3)];
    server.auth_rejection_time = std::time::Duration::ZERO;
    let server = Arc::new(server);
    let env = ssh::Env {
        dialer: Arc::new(Tcp::default()),
        known: Arc::new(MemoryKnownHosts::default()),
        prompter: Arc::new(Quiet),
        x11: Arc::new(x11::ThisComputer),
    };
    rt.spawn(async move {
        for _ in 0..2 {
            let (socket, _) = listener.accept().await.unwrap();
            let session = russh::server::run_stream(server.clone(), socket, CertificateOnly(cert.clone()))
                .await
                .unwrap();
            tokio::spawn(async move {
                let _ = session.await;
            });
        }
    });
    let mut wrong = target.clone();
    wrong.keys.truncate(1);
    let error = rt.block_on(ssh::connect(&wrong, &env)).err().unwrap().to_string();
    assert!(error.contains("does not match"), "{error}");
    let connection = rt.block_on(ssh::connect(&target, &env)).unwrap();
    rt.block_on(connection.close());
    let mut stored = core.bundle().unwrap().keys.remove(0);
    stored.certificate = Some(text.clone());
    core.store.put(&stored).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(rt.block_on(core.target(&host, 0)).unwrap().keys[0].certificate, Some(text));
}

#[test]
fn refresh_is_reviewed_stable_and_preserves_local_choices() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let folder = Folder::new();
    let file = folder.0.join("config");
    let write = |s: &str| std::fs::write(&file, s).unwrap();
    let preview = || core.read_import(&file).unwrap();
    write("Host web other\n HostName old.test\nHost gone\n");
    let initial = preview();
    assert_eq!(initial.added.len(), 2);
    core.apply_preview(initial).unwrap();
    let mut web = core.hosts().into_iter().find(|h| h.label == "web").unwrap();
    web.notes = "local".into();
    web.label = "renamed".into();
    core.save_host(web.clone()).unwrap();
    write("Host web other\n HostName new.test\n Port 2222\n User alice\nHost fresh\n");
    let cancelled = preview();
    assert_eq!(cancelled.updated.len(), 1);
    assert_eq!(cancelled.added.len(), 1);
    assert!(cancelled.warnings.iter().any(|w| w.contains("gone")));
    drop(cancelled);
    assert_eq!(core.host(&web.id).unwrap(), web);
    let stale = preview();
    web.notes = "edited during review".into();
    core.save_host(web.clone()).unwrap();
    assert!(core.apply_preview(stale).is_err());
    core.apply_preview(preview()).unwrap();
    let updated = core.host(&web.id).unwrap();
    assert_eq!(updated.address, "new.test");
    assert_eq!(updated.options.port, Some(2222));
    assert_eq!(updated.options.username.as_deref(), Some("alice"));
    assert_eq!((updated.label, updated.notes), (web.label, web.notes));
    assert_eq!(core.hosts().len(), 3);
    let unchanged = preview();
    assert_eq!(unchanged.same.len(), 2);
    assert!(unchanged.updated.is_empty() && unchanged.added.is_empty());
    write("Host web\n Port invalid\n");
    assert!(core.read_import(&file).is_err());
    std::fs::remove_file(&file).unwrap();
    assert!(core.read_import(&file).is_err());
    assert_eq!(core.hosts().len(), 3);
}

#[test]
fn unavailable_identity_is_rechecked_and_a_replacement_clears_alternatives() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let dir = Folder::new();
    let file = dir.path("pending");
    std::fs::create_dir(&file).unwrap();
    let input =
        import_ssh_config(&format!("Host site\n IdentityFile \"{file}\"\n IdentityFile \"{file}.other\"\n"));
    let p = core.preview(input).unwrap();
    assert!(p.warnings.iter().any(|w| w.contains(&file) && w.contains("Cannot read")));
    core.apply_preview(p).unwrap();
    let mut host = core.hosts().remove(0);
    let target = rt.block_on(core.target(&host, 0)).unwrap();
    assert!(target.keys.is_empty());
    assert_eq!(target.key_warnings.len(), 2);
    std::fs::remove_dir(&file).unwrap();
    let key = PrivateKey::from(Ed25519Keypair::from_seed(&[21; 32]));
    std::fs::write(&file, key.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
    assert_eq!(rt.block_on(core.target(&host, 0)).unwrap().keys.len(), 1);
    shellglow_core::import::forget_other_keys(&mut host.extra);
    assert!(rt.block_on(core.target(&host, 0)).unwrap().key_warnings.is_empty());
}

#[test]
fn a_refresh_preserves_independent_hosts_and_never_acts_on_exec() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let dir = Folder::new();
    let path = dir.0.join("config");
    let id = core
        .save_host(shellglow_core::model::Host {
            label: "local".into(),
            address: "mine.test".into(),
            ..Default::default()
        })
        .unwrap();
    let marker = dir.path("never");
    std::fs::write(&path,format!("Host local\n HostName elsewhere.test\nHost new\n HostName mine.test\nMatch exec \"touch {marker}\"\n User forbidden\n")).unwrap();
    let preview = core.preview_ssh_file(&path).unwrap();
    assert_eq!(preview.added.len(), 1);
    assert!(preview.warnings.iter().any(|w| w.contains("local")));
    assert!(preview.added[0].options.username.is_none());
    core.apply_preview(preview).unwrap();
    assert_eq!(core.host(&id).unwrap().address, "mine.test");
    assert_eq!(core.hosts().len(), 2);
    assert!(!std::path::Path::new(&marker).exists());
}

#[test]
fn refresh_rolls_back_and_reopens_with_stable_keys_and_host_ids() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = Folder::new();
    let db = dir.0.join("hosts.db");
    let file = dir.0.join("config");
    let open = || using_store(&rt, Store::open(&db).unwrap());
    let saved = open();
    let key = dir.path("identity");
    let first =
        format!("Host web\n HostName old.test\n IdentityFile \"{key}\"\n CertificateFile \"{key}.pub\"\n");
    std::fs::write(&file, &first).unwrap();
    saved.apply_preview(saved.read_import(&file).unwrap()).unwrap();
    let before = saved.bundle().unwrap();
    let host = &before.hosts[0];
    drop(saved);
    let restored = open();
    assert_eq!(restored.host(&host.id).unwrap(), *host);
    assert_eq!(restored.bundle().unwrap().keys, before.keys);
    std::fs::write(
        &file,
        format!("{}Host new\n IdentityFile \"{key}.other\"\n", first.replace("old.test", "new.test")),
    )
    .unwrap();
    let preview = || restored.read_import(&file).unwrap();
    let fail = rusqlite::Connection::open(&db).unwrap();
    fail.execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON item WHEN NEW.kind = 'host' BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
    assert!(restored.apply_preview(preview()).is_err());
    assert_eq!(restored.bundle().unwrap(), before);
    fail.execute_batch("DROP TRIGGER refuse").unwrap();
    restored.apply_preview(preview()).unwrap();
    assert_eq!(restored.host(&host.id).unwrap().address, "new.test");
    assert_eq!(restored.bundle().unwrap().keys.len(), 2);
    let again = preview();
    assert_eq!(again.others, 0);
    assert_eq!(again.same.len(), 2);
    assert!(again.updated.is_empty() && again.added.is_empty());
}
