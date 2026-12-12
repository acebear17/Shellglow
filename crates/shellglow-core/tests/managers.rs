// SPDX-License-Identifier: GPL-3.0-only
//! Connecting password managers through the engine, with a stand-in for their programs.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::secrets::{
    BitwardenAccount, CommandRunner, KeePassXcConn, KeePassXcLink, MemoryKeychain, Output, PassboltAccount,
    PassboltWeb, ProviderStatus, WebAnswer, WebRequest,
};
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use shellglow_core::{Error, Result};
use std::sync::{Arc, Mutex};

#[path = "common/keepassxc_fake.rs"]
mod kpxc;
#[path = "common/passbolt_server.rs"]
mod server;
const ID: &str = "8b3e4f7a-1c2d-4e5f-9a0b-1c2d3e4f5a6b";
const OTHER: &str = "9b3e4f7a-1c2d-4e5f-9a0b-1c2d3e4f5a6b";

/// Stands in for `bw` and `op`. Both accept whatever they are given.
#[derive(Default)]
struct Programs {
    /// Each run, and the names (never the values) of what it was given through its environment.
    ran: Mutex<Vec<(String, Vec<String>)>>,
}

impl CommandRunner for Programs {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &Secret)],
        _: Option<&Secret>,
    ) -> Result<Output> {
        let names = env.iter().map(|(name, _)| (*name).to_string()).collect();
        self.ran.lock().unwrap().push((format!("{program} {}", args.join(" ")), names));
        let said = match (program, args.first().copied().unwrap_or("")) {
            ("bw", "status") if env.is_empty() => {
                r#"{"serverUrl":"https://vault.bitwarden.eu","status":"unauthenticated"}"#.to_string()
            }
            ("bw", "status") => {
                r#"{"serverUrl":"https://vault.bitwarden.eu","status":"unlocked"}"#.to_string()
            }
            ("bw", "unlock") => "the-session-key".to_string(),
            // A login kept for web.example.com, and a note, which has nothing to sign in with.
            ("bw", "list") => format!(
                r#"[{{"id":"{ID}","name":"Web (Bitwarden)","login":{{"username":"root","password":"x",
                "uris":[{{"match":null,"uri":"https://WEB.example.com:8443/admin"}}]}}}},
                {{"id":"{OTHER}","name":"A note","login":null}}]"#
            ),
            ("bw", "get") => r#"{"login":{"username":"joe","password":"from-bitwarden"}}"#.to_string(),
            ("bw", _) => String::new(),
            ("op", "read") => "from-1password".to_string(),
            ("op", "item") => {
                r#"[{"id":"abcdefghijklmnopqrstuvwxyz","title":"Web (1Password)","category":"LOGIN",
                "additional_information":"joe","urls":[{"primary":true,"href":"web.example.com"}],
                "vault":{"id":"v1","name":"Work"}}]"#
                    .to_string()
            }
            _ => return Err(Error::Io(std::io::ErrorKind::NotFound.into())),
        };
        Ok(Output { success: true, stdout: said.into_bytes().into(), stderr: Vec::new().into() })
    }
}

fn core(runner: Arc<Programs>, keychain: Arc<MemoryKeychain>) -> Arc<Core> {
    core_with(runner, keychain, Default::default(), None)
}

fn core_with(
    runner: Arc<Programs>,
    keychain: Arc<MemoryKeychain>,
    policy: shellglow_policy::Policy,
    passbolt: Option<Arc<dyn PassboltWeb>>,
) -> Arc<Core> {
    core_full(runner, keychain, policy, passbolt, None)
}

fn core_full(
    runner: Arc<Programs>,
    keychain: Arc<MemoryKeychain>,
    policy: shellglow_policy::Policy,
    passbolt: Option<Arc<dyn PassboltWeb>>,
    keepassxc: Option<Arc<dyn KeePassXcLink>>,
) -> Arc<Core> {
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy,
        keychain,
        vault: shellglow_core::secrets::VaultPlace::pretend(
            std::env::temp_dir().join("shellglow-vault-test").join(shellglow_core::model::new_id()),
        ),
        runner,
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: std::env::temp_dir().join("shellglow-managers-test"),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt,
        keepassxc,
        knock: None,
    })
    .unwrap();
    // A vault made and open, as after the master password was first chosen.
    core.create_vault(&Secret::new("correct horse battery")).unwrap();
    core
}

/// What the engine keeps for itself in the vault: a password manager's sign-in.
fn own(core: &Core, name: &str) -> Option<Secret> {
    shellglow_core::secrets::KeychainVault::new(core.secrets.keychain()).own(name).unwrap()
}
const OWN: [&str; 7] = [
    "bitwarden/server",
    "bitwarden/user",
    "bitwarden/client-id",
    "bitwarden/client-secret",
    "bitwarden/password",
    "passbolt/key",
    "passbolt/passphrase",
];
fn owns_any(core: &Core) -> bool {
    OWN.iter().any(|n| own(core, n).is_some())
}

/// Values the organisation set, for this computer.
struct Org(Vec<(&'static str, shellglow_policy::RawValue)>);
impl shellglow_policy::Source for Org {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        self.0.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
    }
}
fn org(values: Vec<(&'static str, shellglow_policy::RawValue)>) -> Arc<Core> {
    let policy = shellglow_policy::Policy::load(&Org(values));
    core_with(Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()), policy, None)
}
fn list(names: &[&str]) -> shellglow_policy::RawValue {
    shellglow_policy::RawValue::List(names.iter().map(|n| (*n).to_string()).collect())
}
fn host_with(password: SecretRef) -> shellglow_core::model::Host {
    let mut h = shellglow_core::model::Host { address: "web.example".into(), ..Default::default() };
    h.options.password = Some(password);
    h
}
const OP_REF: &str = "op://Work/Web/password";

#[tokio::test(flavor = "multi_thread")]
async fn without_these_policies_the_vault_and_every_source_stay_open() {
    let c = core(Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()));
    assert!(c.can_keep_secrets() && c.vault_open() && c.can_refer_secrets());
    assert!(c.keep_secret("web", Secret::new("hunter2")).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn requiring_a_password_manager_refuses_the_built_in_vault() {
    // ADR 0006 P5: vault.require_external_provider.
    let c = org(vec![
        ("vault.require_external_provider", shellglow_policy::RawValue::Dword(1)),
        ("vault.providers", list(&["vault", "onepassword"])),
    ]);
    let e = c.keep_secret("web", Secret::new("hunter2")).await.unwrap_err();
    assert!(matches!(e, Error::Denied(_)) && e.to_string().contains("password manager"), "{e}");
    assert!(!c.can_keep_secrets() && !c.vault_open() && c.can_refer_secrets());
    // A password manager still answers, and asking each time still goes.
    let got = c.secret(&SecretRef::OnePassword(OP_REF.into())).await.unwrap().unwrap();
    assert_eq!(got.expose(), "from-1password");
    assert!(c.save_host(host_with(SecretRef::Ask)).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn hosts_may_only_use_the_sources_the_organisation_lists() {
    // ADR 0006 P5: vault.required_providers.
    let c = org(vec![
        ("vault.required_providers", list(&["onepassword"])),
        ("vault.providers", list(&["vault", "onepassword"])),
    ]);
    let e = c.save_host(host_with(SecretRef::Vault("p".into()))).unwrap_err();
    assert!(matches!(e, Error::Denied(_)) && e.to_string().contains("onepassword"), "{e}");
    assert!(c.save_host(host_with(SecretRef::OnePassword(OP_REF.into()))).is_ok());
    assert!(c.save_host(host_with(SecretRef::Ask)).is_ok(), "asking each time keeps nothing");
    // A host saved before the policy can't read from the vault either, and nothing new is kept there.
    assert!(matches!(c.secret(&SecretRef::Vault("p".into())).await, Err(Error::Denied(_))));
    assert!(matches!(c.keep_secret("web", Secret::new("hunter2")).await, Err(Error::Denied(_))));
    assert!(!c.vault_open() && c.can_refer_secrets());
    assert!(c.secret(&SecretRef::OnePassword(OP_REF.into())).await.unwrap().is_some());
    // Only the vault listed: no password manager's reference is offered.
    let c = org(vec![("vault.required_providers", list(&["vault"]))]);
    assert!(c.vault_open() && !c.can_refer_secrets());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_organisation_s_1password_vaults_and_proton_pass_vaults_are_the_only_ones_read() {
    // ADR 0006 P5, through the engine as set up from policy.
    let c = org(vec![
        ("vault.providers", list(&["vault", "onepassword", "protonpass"])),
        ("vault.onepassword_vaults", list(&["Work"])),
        ("vault.protonpass_vaults", list(&["share1"])),
    ]);
    assert!(c.secret(&SecretRef::OnePassword(OP_REF.into())).await.is_ok());
    let other = SecretRef::OnePassword("op://Private/Web/password".into());
    assert!(matches!(c.secret(&other).await, Err(Error::Denied(_))));
    let other = SecretRef::ProtonPass("pass://share2/item/password".into());
    assert!(matches!(c.secret(&other).await, Err(Error::Denied(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn passbolt_is_connected_kept_and_forgotten() {
    let (runner, chain) = (Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()));
    let bolt = Arc::new(server::Server::default());
    let core = core_with(runner.clone(), chain.clone(), Default::default(), Some(bolt.clone()));
    let account = PassboltAccount {
        address: format!("{}/", server::ADDRESS),
        key: Secret::new(format!("kit\n{}\n", server::keys().armored)),
        passphrase: Secret::new(server::PASSPHRASE),
    };
    assert!(!core.manager_on("passbolt"));
    assert_eq!(core.passbolt_connect(&account, &|| false).unwrap(), ProviderStatus::Ready);
    // The address is a setting; the key and passphrase are in the vault, never the keychain or the settings.
    assert!(core.manager_on("passbolt"));
    assert_eq!(core.passbolt_address(), server::ADDRESS);
    assert_eq!(own(&core, "passbolt/passphrase").unwrap().expose(), server::PASSPHRASE);
    assert!(chain.names().is_empty());
    let r = SecretRef::Passbolt(format!("passbolt://{}/password", server::V4));
    assert_eq!(core.secrets.get(&r).unwrap().expose(), "hun\"ter2");
    // Spoken to directly: no program is run, nothing has to be installed.
    assert!(runner.ran.lock().unwrap().is_empty());
    // The address setting changed to another server: the key isn't sent there, or anywhere, until it is
    // connected again; changed back, it is read again.
    let before = bolt.asked().len();
    let address =
        |a: &str| core.change_setting("vault.passbolt_address", shellglow_policy::Value::Str(a.into()));
    address("https://elsewhere.example.com").unwrap();
    assert!(core.secrets.get(&r).is_err());
    assert_eq!(bolt.asked().len(), before);
    address(server::ADDRESS).unwrap();
    assert_eq!(core.secrets.get(&r).unwrap().expose(), "hun\"ter2");

    // Forgotten while what it gave is remembered for a while: that goes with it.
    let remember =
        |s: i64| core.change_setting("vault.provider_cache_seconds", shellglow_policy::Value::Int(s));
    remember(600).unwrap();
    assert_eq!(core.secrets.get(&r).unwrap().expose(), "hun\"ter2");
    core.forget_manager("passbolt").unwrap();
    assert!(core.secrets.get(&r).is_err());
    remember(0).unwrap();
    assert_eq!(core.passbolt_connect(&account, &|| false).unwrap(), ProviderStatus::Ready);

    // Turning it off forgets the account, and signs its session out.
    core.set_manager("passbolt", false).unwrap();
    assert!(!core.manager_on("passbolt"));
    assert!(!owns_any(&core));
    assert!(core.secrets.get(&r).is_err());
    assert_eq!(bolt.signed_in(), 0);

    // Cancelled before it was checked: nothing stays.
    assert!(matches!(core.passbolt_connect(&account, &|| true), Err(Error::Cancelled)));
    assert!(!core.manager_on("passbolt"));
    assert!(!owns_any(&core));
    let plain = PassboltAccount { address: "http://pass.example.com".into(), ..account };
    assert!(matches!(core.passbolt_connect(&plain, &|| false), Err(Error::Invalid(_))));

    // Locking the app lets the session go.
    let account = PassboltAccount { address: server::ADDRESS.into(), ..plain };
    assert_eq!(core.passbolt_connect(&account, &|| false).unwrap(), ProviderStatus::Ready);
    assert_eq!(bolt.signed_in(), 1);
    core.lock();
    assert_eq!(bolt.signed_in(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn bitwarden_is_connected_kept_and_forgotten() {
    let (runner, chain) = (Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()));
    let core = core(runner.clone(), chain.clone());
    let account = BitwardenAccount {
        client_id: Secret::new("user.abc"),
        client_secret: Secret::new("s3cr3t-key"),
        password: Secret::new("master pass"),
    };
    assert!(core.bitwarden_search("web").is_err());
    let status = core.bitwarden_connect("https://vault.bitwarden.eu", &account, &|| false).unwrap();
    assert_eq!(status, ProviderStatus::Ready);
    assert!(core.manager_on("bitwarden"));
    let r = SecretRef::Bitwarden(format!("bw://{ID}/password"));
    assert_eq!(core.secrets.get(&r).unwrap().expose(), "from-bitwarden");
    let ran = runner.ran.lock().unwrap().clone();
    assert!(ran.iter().any(|(r, _)| r == "bw config server https://vault.bitwarden.eu --nointeraction"));
    // The key of the open vault, and where the certificates this computer trusts are.
    let given: Vec<&String> = ran.last().unwrap().1.iter().filter(|n| !n.starts_with("NODE_")).collect();
    assert_eq!(given, ["BW_SESSION"]);
    for (ran, _) in &ran {
        for secret in ["user.abc", "s3cr3t-key", "master pass", "the-session-key"] {
            assert!(!ran.contains(secret), "{ran}");
        }
    }
    // The key of the open vault is in memory only: neither the keychain nor the vault file holds it.
    assert!(chain.names().is_empty());
    for name in OWN {
        assert!(own(&core, name).is_none_or(|v| !v.expose().contains("the-session-key")));
    }
    assert_eq!(own(&core, "bitwarden/client-id").unwrap().expose(), "user.abc");
    assert_eq!(
        core.secrets.status().iter().find(|(id, _)| *id == "bitwarden").unwrap().1,
        ProviderStatus::Ready
    );

    // Turned off at once, with no program run for it: the account is forgotten after, off the window's
    // thread, and not when it was turned on again by then.
    let before = runner.ran.lock().unwrap().len();
    assert!(matches!(core.set_manager_now("bitwarden", false), Some(Ok(()))));
    assert!(!core.manager_on("bitwarden") && owns_any(&core));
    assert_eq!(runner.ran.lock().unwrap().len(), before);
    core.set_manager("bitwarden", true).unwrap();
    core.forget_if_off("bitwarden").unwrap();
    assert!(owns_any(&core));

    // A reconnect that doesn't finish forgets the account before, and what it gave with it.
    let remember =
        |s: i64| core.change_setting("vault.provider_cache_seconds", shellglow_policy::Value::Int(s));
    remember(600).unwrap();
    assert_eq!(core.secrets.get(&r).unwrap().expose(), "from-bitwarden");
    // Taken back before its turn came: nothing was done, so nothing changes.
    let before = runner.ran.lock().unwrap().len();
    assert!(core.bitwarden_connect("https://vault.bitwarden.eu", &account, &|| true).is_err());
    assert_eq!(runner.ran.lock().unwrap().len(), before);
    assert!(owns_any(&core));
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let halfway = || asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0;
    assert!(core.bitwarden_connect("https://vault.bitwarden.eu", &account, &halfway).is_err());
    assert!(!owns_any(&core));
    assert!(core.secrets.get(&r).is_err());
    remember(0).unwrap();
    let status = core.bitwarden_connect("https://vault.bitwarden.eu", &account, &|| false).unwrap();
    assert_eq!(status, ProviderStatus::Ready);

    // The app locks while connecting: what is left of it isn't done.
    let before = runner.ran.lock().unwrap().len();
    let locks = || {
        core.secrets.lock();
        false
    };
    assert!(core.bitwarden_connect("https://vault.bitwarden.eu", &account, &locks).is_err());
    // Nothing at all: `bw` isn't even signed out of the person's own account.
    let ran = runner.ran.lock().unwrap().clone();
    assert_eq!(ran.len(), before, "{ran:?}");
    core.secrets.unlock(&Secret::new("correct horse battery")).unwrap();

    // Turned off, and the app locked before the account was forgotten: forgotten once it is opened again.
    assert!(matches!(core.set_manager_now("bitwarden", false), Some(Ok(()))));
    core.lock();
    assert!(core.forget_if_off("bitwarden").is_err());
    core.unlock(&Secret::new("correct horse battery")).unwrap();
    for _ in 0..500 {
        if !owns_any(&core) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!owns_any(&core));

    let master = Secret::new("correct horse battery");
    let gone = || {
        for _ in 0..500 {
            if !owns_any(&core) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        !owns_any(&core)
    };
    // Turned off while a connect is on its way, and the app locks before the connect gives up: the change
    // is still made, and the account is forgotten once the app is open again.
    assert_eq!(
        core.bitwarden_connect("https://vault.bitwarden.eu", &account, &|| false).unwrap(),
        ProviderStatus::Ready
    );
    std::thread::scope(|scope| {
        let off = Mutex::new(None);
        let asks = || {
            if off.lock().unwrap().is_none() {
                *off.lock().unwrap() = Some(scope.spawn(|| core.set_manager("bitwarden", false)));
                std::thread::sleep(std::time::Duration::from_millis(300));
                core.lock();
            }
            false
        };
        assert!(core.bitwarden_connect("https://vault.bitwarden.eu", &account, &asks).is_err());
        let done = off.lock().unwrap().take().unwrap().join().unwrap();
        assert!(done.is_ok(), "{done:?}");
    });
    assert!(!core.manager_on("bitwarden"));
    core.unlock(&master).unwrap();
    assert!(gone());

    // The app locks halfway through connecting another account: the one before was forgotten first.
    assert_eq!(
        core.bitwarden_connect("https://vault.bitwarden.eu", &account, &|| false).unwrap(),
        ProviderStatus::Ready
    );
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let locks_halfway = || {
        if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
            core.lock();
        }
        false
    };
    assert!(core.bitwarden_connect("https://vault.bitwarden.eu", &account, &locks_halfway).is_err());
    core.unlock(&master).unwrap();
    assert!(!owns_any(&core));

    // Opened with the recovery code: what a manager turned off left behind is forgotten then too.
    assert_eq!(
        core.bitwarden_connect("https://vault.bitwarden.eu", &account, &|| false).unwrap(),
        ProviderStatus::Ready
    );
    let code = core.new_recovery_code(&master).unwrap();
    assert!(matches!(core.set_manager_now("bitwarden", false), Some(Ok(()))));
    core.lock();
    core.restore_vault(&code, &master).unwrap();
    assert!(gone());

    core.set_manager("bitwarden", false).unwrap();
    assert!(!owns_any(&core));
    assert!(core.secrets.get(&r).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn passbolt_connects_when_the_organisation_turns_it_on() {
    let bolt = Arc::new(server::Server::default());
    let policy =
        shellglow_policy::Policy::load(&Org(vec![("vault.providers", list(&["vault", "passbolt"]))]));
    let core = core_with(Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()), policy, Some(bolt));
    assert!(core.settings.get("vault.providers").locked);
    let account = PassboltAccount {
        address: server::ADDRESS.into(),
        key: Secret::new(server::keys().armored.as_str()),
        passphrase: Secret::new(server::PASSPHRASE),
    };
    assert_eq!(core.passbolt_connect(&account, &|| false).unwrap(), ProviderStatus::Ready);
    let r = SecretRef::Passbolt(format!("passbolt://{}/password", server::V4));
    assert_eq!(core.secrets.get(&r).unwrap().expose(), "hun\"ter2");
}

fn passbolt_account() -> PassboltAccount {
    PassboltAccount {
        address: server::ADDRESS.into(),
        key: Secret::new(server::keys().armored.as_str()),
        passphrase: Secret::new(server::PASSPHRASE),
    }
}

fn bitwarden_account() -> BitwardenAccount {
    BitwardenAccount {
        client_id: Secret::new("user.abc"),
        client_secret: Secret::new("s3cr3t-key"),
        password: Secret::new("master pass"),
    }
}

fn labels(found: &[shellglow_core::secrets::Login]) -> Vec<(&str, Option<&str>)> {
    found.iter().map(|l| (l.label.as_str(), l.username.as_deref())).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_s_address_finds_the_logins_every_password_manager_keeps_for_it() {
    // ADR 0025.
    let bolt = Arc::new(server::Server::default());
    let core = core_with(
        Arc::new(Programs::default()),
        Arc::new(MemoryKeychain::new()),
        Default::default(),
        Some(bolt.clone()),
    );
    assert!(core.logins_for("web.example.com", 22, "joe").await.is_empty(), "nothing is connected yet");
    assert_eq!(core.passbolt_connect(&passbolt_account(), &|| false).unwrap(), ProviderStatus::Ready);
    let status =
        core.bitwarden_connect("https://vault.bitwarden.eu", &bitwarden_account(), &|| false).unwrap();
    assert_eq!(status, ProviderStatus::Ready);
    core.set_manager("onepassword", true).unwrap();
    // However the host's address is written; the logins for its user first. The Bitwarden login is kept for
    // port 8443, so it is not for the host's SSH port.
    let found = core.logins_for("joe@WEB.example.com:22", 22, "joe").await;
    assert_eq!(labels(&found), [("Web (1Password)", Some("joe")), ("Web server", Some("joe"))]);
    let passbolt = found.iter().find(|l| l.provider == "passbolt").unwrap();
    assert_eq!(passbolt.reference, SecretRef::Passbolt(format!("passbolt://{}/password", server::V4)));
    let on_8443 = core.logins_for("web.example.com", 8443, "joe").await;
    assert_eq!(
        labels(&on_8443),
        [("Web (1Password)", Some("joe")), ("Web server", Some("joe")), ("Web (Bitwarden)", Some("root"))]
    );
    let bitwarden = on_8443.iter().find(|l| l.provider == "bitwarden").unwrap();
    assert_eq!(bitwarden.reference, SecretRef::Bitwarden(format!("bw://{ID}/password")));
    assert!(
        found
            .iter()
            .any(|l| l.reference
                == SecretRef::OnePassword("op://v1/abcdefghijklmnopqrstuvwxyz/password".into()))
    );
    // A v5 resource, whose addresses are encrypted.
    assert_eq!(labels(&core.logins_for("db.example.com", 22, "").await), [("Database", Some("dba"))]);
    // No near misses.
    for other in ["example.com", "web.example.co", "db.example.com.evil", ""] {
        assert!(core.logins_for(other, 22, "").await.is_empty(), "{other}");
    }
    // Every login, for picking by name.
    let all = core.logins().await;
    assert!(all.iter().any(|l| l.label == "Router") && !all.iter().any(|l| l.label == "A note"));
    // Listed once for a while, not at every sign-in.
    let asked = bolt.asked().len();
    assert_eq!(core.logins_for("web.example.com", 22, "").await.len(), 2);
    assert_eq!(bolt.asked().len(), asked);
    // Nothing while locked, and what was listed goes with the lock.
    core.lock();
    assert!(core.logins_for("web.example.com", 22, "").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn logins_are_only_offered_from_the_sources_the_organisation_lets_hosts_use() {
    // ADR 0006 P5 still holds for what is offered.
    let bolt = Arc::new(server::Server::default());
    let policy =
        shellglow_policy::Policy::load(&Org(vec![("vault.required_providers", list(&["onepassword"]))]));
    let core = core_with(Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()), policy, Some(bolt));
    assert_eq!(core.passbolt_connect(&passbolt_account(), &|| false).unwrap(), ProviderStatus::Ready);
    assert!(core.logins_for("web.example.com", 22, "").await.is_empty());
    assert!(core.logins().await.is_empty());
    core.set_manager("onepassword", true).unwrap();
    assert_eq!(labels(&core.logins_for("web.example.com", 22, "").await), [("Web (1Password)", Some("joe"))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_is_offered_the_login_and_answered_from_the_manager() {
    use shellglow_core::access::redact::Scrub;
    use shellglow_core::session::{Answer, Question};
    let bolt = Arc::new(server::Server::default());
    let core = core_with(
        Arc::new(Programs::default()),
        Arc::new(MemoryKeychain::new()),
        Default::default(),
        Some(bolt),
    );
    assert_eq!(core.passbolt_connect(&passbolt_account(), &|| false).unwrap(), ProviderStatus::Ready);
    let host = core
        .save_host(shellglow_core::model::Host { address: "web.example.com".into(), ..Default::default() })
        .unwrap();
    let c = core.clone();
    let asked = tokio::spawn(async move {
        c.ask_for_test(Question::SignIn {
            host: "web.example.com".into(),
            port: 22,
            user: String::new(),
            retry: false,
        })
        .await
    });
    let mut offered = None;
    for _ in 0..400 {
        offered = core.questions().into_iter().find(|p| !p.logins.is_empty());
        if offered.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let p = offered.expect("the login is offered");
    assert_eq!(labels(&p.logins), [("Web server", Some("joe"))]);
    let r = p.logins[0].reference.clone();
    // Only a login offered for this host.
    let other = SecretRef::Passbolt(format!("passbolt://{}/password", server::V4_PLAIN));
    assert!(matches!(core.answer_with_login(p.id, "joe", &other, false), Err(Error::Denied(_))));
    // The question of a host the person keeps: linked as they asked.
    core.offer_for_test(p.id, Some(host.clone()), p.logins.clone());
    core.answer_with_login(p.id, "joe", &r, true).unwrap();
    let answer = tokio::time::timeout(std::time::Duration::from_secs(10), asked).await.unwrap().unwrap();
    assert_eq!(answer, Answer::Text(vec![Secret::new("joe"), Secret::new("hun\"ter2")]));
    // Not linked until the sign-in works: one that fails leaves the host as it was.
    assert_eq!(core.host(&host).unwrap().options.password, None);
    core.sign_in_ended_for_test(&p.session, false);
    core.sign_in_ended_for_test(&p.session, true);
    assert_eq!(core.host(&host).unwrap().options.password, None, "a failed sign-in drops the link");
    let c = core.clone();
    let again = tokio::spawn(async move {
        c.ask_for_test(Question::SignIn {
            host: "web.example.com".into(),
            port: 22,
            user: String::new(),
            retry: false,
        })
        .await
    });
    let mut q = None;
    for _ in 0..400 {
        q = core.questions().into_iter().find(|q| !q.logins.is_empty());
        if q.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let q = q.expect("the login is offered again");
    core.offer_for_test(q.id, Some(host.clone()), q.logins.clone());
    core.answer_with_login(q.id, "joe", &r, true).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), again).await.unwrap().unwrap();
    assert_eq!(core.host(&host).unwrap().options.password, None);
    core.sign_in_ended_for_test(&q.session, true);
    let h = core.host(&host).unwrap();
    assert_eq!(h.options.password, Some(r));
    assert_eq!(h.options.username.as_deref(), Some("joe"));
    // What was handed out is hidden from AI access, as every value is.
    assert!(!core.secrets.scrub("it is hun\"ter2").contains("hun\"ter2"));
}

fn with_keepassxc(fake: &kpxc::Fake, policy: shellglow_policy::Policy) -> Arc<Core> {
    let link: Arc<dyn KeePassXcLink> = Arc::new(fake.clone());
    core_full(Arc::new(Programs::default()), Arc::new(MemoryKeychain::new()), policy, None, Some(link))
}

#[tokio::test(flavor = "multi_thread")]
async fn keepassxc_stays_dormant_while_it_is_off() {
    // ADR 0031: no conversation, no socket, while its switch is off.
    let fake = kpxc::Fake::default();
    let core = with_keepassxc(&fake, Default::default());
    assert!(!core.manager_on("keepassxc"));
    assert!(core.logins_for("10.0.0.5", 22, "admin").await.is_empty());
    assert!(core.logins().await.is_empty());
    assert_eq!(core.secrets.status_of("keepassxc"), None);
    assert!(core.secrets.status().iter().all(|(id, _)| *id != "keepassxc"));
    let reference = SecretRef::KeePassXc(format!("keepassxc://{}/ssh://10.0.0.5", kpxc::UUID));
    assert!(core.secret(&reference).await.is_err());
    assert_eq!(fake.opened(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn connecting_keepassxc_turns_it_on_and_offers_its_logins_for_the_host() {
    let fake = kpxc::Fake::default();
    let core = with_keepassxc(&fake, Default::default());
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Ready);
    assert!(core.manager_on("keepassxc"));
    assert!(own(&core, "keepassxc/id").is_some() && own(&core, "keepassxc/key").is_some());
    assert_eq!(core.secrets.status_of("keepassxc"), Some(ProviderStatus::Ready));
    let found = core.logins_for("admin@10.0.0.5", 22, "admin").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].provider, "keepassxc");
    assert_eq!(found[0].username.as_deref(), Some("admin"));
    let password = core.secret(&found[0].reference).await.unwrap().unwrap();
    assert_eq!(password.expose(), kpxc::PASSWORD);
    // Turned off: the association is forgotten and nothing more is asked.
    core.set_manager("keepassxc", false).unwrap();
    assert!(own(&core, "keepassxc/id").is_none() && own(&core, "keepassxc/key").is_none());
    let opened = fake.opened();
    assert!(core.logins_for("10.0.0.5", 22, "admin").await.is_empty());
    assert!(core.secret(&found[0].reference).await.is_err());
    assert_eq!(fake.opened(), opened);
}

#[tokio::test(flavor = "multi_thread")]
async fn keepassxc_turned_off_is_left_alone_while_its_association_waits_to_be_forgotten() {
    let fake = kpxc::Fake::default();
    let core = with_keepassxc(&fake, Default::default());
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Ready);
    let reference = core.logins_for("10.0.0.5", 22, "admin").await[0].reference.clone();
    // Off at once, as the window does; what it kept is forgotten after, off the window's thread.
    core.set_manager_now("keepassxc", false).unwrap().unwrap();
    assert!(own(&core, "keepassxc/id").is_some(), "not forgotten yet");
    let opened = fake.opened();
    assert!(core.logins_for("10.0.0.5", 22, "admin").await.is_empty());
    assert!(core.secret(&reference).await.is_err());
    assert_eq!(core.secrets.status_of("keepassxc"), None);
    assert_eq!(fake.opened(), opened, "nothing reached while it is off");
    core.forget_if_off("keepassxc").unwrap();
    assert!(own(&core, "keepassxc/id").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn keepassxc_logins_follow_the_sources_the_organisation_lets_hosts_use() {
    let fake = kpxc::Fake::default();
    let policy =
        shellglow_policy::Policy::load(&Org(vec![("vault.required_providers", list(&["onepassword"]))]));
    let core = with_keepassxc(&fake, policy);
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Ready);
    assert!(core.logins_for("10.0.0.5", 22, "admin").await.is_empty());
}

/// Ask a sign-in for 10.0.0.5, as a connection does; the question waits until it is answered or dropped.
fn sign_in(core: &Arc<Core>) -> tokio::task::JoinHandle<shellglow_core::session::Answer> {
    let c = core.clone();
    tokio::spawn(async move {
        c.ask_for_test(shellglow_core::session::Question::SignIn {
            host: "10.0.0.5".into(),
            port: 22,
            user: "admin".into(),
            retry: false,
        })
        .await
    })
}

/// Wait until something is true, or fail.
async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("never happened: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_says_when_keepassxc_is_locked() {
    let fake = kpxc::Fake::default();
    let core = with_keepassxc(&fake, Default::default());
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Ready);
    fake.state.lock().unwrap().locked = true;
    let asked = sign_in(&core);
    until("the sign-in says KeePassXC is locked", || {
        core.questions().iter().any(|p| p.locked == ["keepassxc"] && p.logins.is_empty())
    })
    .await;
    asked.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn looking_for_keepassxc_s_logins_stops_when_the_sign_in_goes() {
    let fake = kpxc::Fake::default();
    let core = with_keepassxc(&fake, Default::default());
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Ready);
    // KeePassXC asks the person whether Shellglow may see the logins; nobody answers.
    fake.state.lock().unwrap().access = None;
    let asked = sign_in(&core);
    let waiting = || fake.state.lock().unwrap().urls.len();
    until("KeePassXC is asked", || waiting() == 1).await;
    // The tab closes: the question goes, and so does the wait, well before KeePassXC would give up.
    asked.abort();
    let _ = asked.await;
    until("the wait is given up", || fake.state.lock().unwrap().cancelled == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_a_keepassxc_password_stops_when_the_sign_in_goes() {
    let fake = kpxc::Fake::default();
    let core = with_keepassxc(&fake, Default::default());
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Ready);
    let asked = sign_in(&core);
    until("the login is offered", || core.questions().iter().any(|p| !p.logins.is_empty())).await;
    let p = core.questions().into_iter().find(|p| !p.logins.is_empty()).unwrap();
    // KeePassXC asks the person before giving the password; nobody answers, and the tab closes.
    fake.state.lock().unwrap().access = None;
    core.answer_with_login(p.id, "admin", &p.logins[0].reference, false).unwrap();
    until("KeePassXC is asked for the password", || fake.state.lock().unwrap().urls.len() == 2).await;
    asked.abort();
    let _ = asked.await;
    until("the wait is given up", || fake.state.lock().unwrap().cancelled == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_denied_keepassxc_association_leaves_it_off() {
    let fake = kpxc::Fake::with(|s| s.approve = Some(false));
    let core = with_keepassxc(&fake, Default::default());
    assert_eq!(core.keepassxc_connect(&|| false).unwrap(), ProviderStatus::Refused);
    assert!(!core.manager_on("keepassxc"));
    assert!(own(&core, "keepassxc/id").is_none());
}
