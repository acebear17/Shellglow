// SPDX-License-Identifier: GPL-3.0-only
//! What an organisation turns off is refused. One table per area: a new policy is one more line in it.
// Tests: a failure is the finding.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::export::Strip;
use crate::model::{Forward, Options};
use crate::secrets::{MemoryKeychain, NoRunner, VaultPlace};
use crate::servers::{ServerKind, setup};
use crate::session::net::Tcp;
use crate::transfer::policy::{Operation, TransferPolicy};
use crate::transfer::queue::limit::Direction;
use crate::transfer::verify::VerifyPolicy;
use shellglow_policy::RawValue::{self, Bool, Int, List, Str};
use shellglow_policy::{Layer, Source};
use std::collections::BTreeMap;

/// Set by the organisation for the machine.
struct Managed(Vec<(&'static str, RawValue)>);
impl Source for Managed {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        match layer {
            Layer::MachineManaged => self.0.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect(),
            _ => BTreeMap::new(),
        }
    }
}

struct World {
    core: Arc<Core>,
    dir: PathBuf,
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn world(policy: Vec<(&'static str, RawValue)>) -> World {
    let dir = std::env::temp_dir().join(format!("shellglow-policies-{}", crate::model::new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: Policy::load(&Managed(policy)),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: VaultPlace::pretend(dir.join("vault")),
        runner: Arc::new(NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(crate::access::SystemClock::new()),
        profile: dir.join("profile"),
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
        claims: None,
    })
    .unwrap();
    World { core, dir }
}

fn denied<T>(r: Result<T>) -> bool {
    matches!(r, Err(Error::Denied(_)))
}

#[tokio::test]
async fn kinds_of_session_that_are_turned_off_are_refused() {
    let table: [(&'static str, bool, &[Protocol]); 10] = [
        ("sessions.disable_local_shell", true, &[Protocol::Shell, Protocol::Wsl]),
        ("sessions.disable_serial", true, &[Protocol::Serial]),
        ("sessions.disable_browser", true, &[Protocol::Browser]),
        ("sessions.disable_telnet_rlogin", true, &[Protocol::Telnet, Protocol::Rlogin]),
        ("sessions.disable_ftp", true, &[Protocol::Ftp]),
        ("sessions.disable_s3", true, &[Protocol::S3]),
        ("sessions.disable_mosh", true, &[Protocol::Mosh]),
        ("sessions.disable_vnc", true, &[Protocol::Vnc]),
        ("sessions.disable_rdp", true, &[Protocol::Rdp]),
        ("sftp.enabled", false, &[Protocol::Sftp]),
    ];
    let all: Vec<Protocol> = table.iter().flat_map(|(_, _, p)| p.iter().copied()).collect();
    let open = world(vec![]);
    for p in &all {
        open.core.allowed(*p).unwrap();
    }
    for (key, value, off) in table {
        let w = world(vec![(key, Bool(value))]);
        for p in &all {
            assert_eq!(denied(w.core.allowed(*p)), off.contains(p), "{key}: {}", p.id());
        }
    }
    let w = world(vec![("sessions.allowed_protocols", List(vec!["ssh".into()]))]);
    w.core.allowed(Protocol::Ssh).unwrap();
    for p in &all {
        assert!(denied(w.core.allowed(*p)), "only SSH is listed, not {}", p.id());
    }
}

#[tokio::test]
async fn how_ssh_connects_follows_the_policy_over_what_the_host_asks_for() {
    let host = Host {
        label: "web".into(),
        address: "192.0.2.1".into(),
        options: Options {
            username: Some("ana".into()),
            agent_auth: Some(true),
            agent_forwarding: Some(true),
            x11_forwarding: Some(true),
            ..Options::default()
        },
        ..Host::default()
    };
    let w = world(vec![]);
    let t = w.core.target(&host, 0).await.unwrap();
    assert!(t.agent == ssh::Agent::System && t.agent_forwarding && t.x11);
    assert_eq!(t.host_keys, ssh::HostKeyPolicy::Ask);

    let w = world(vec![
        ("ssh.agent", Str("off".into())),
        ("ssh.agent_forwarding", Bool(false)),
        ("ssh.x11_forwarding", Bool(false)),
        ("ssh.strict_host_keys", Str("strict".into())),
        ("ssh.allow_legacy_algorithms", Bool(false)),
    ]);
    let legacy =
        Host { options: Options { legacy_algorithms: Some(true), ..host.options.clone() }, ..host.clone() };
    let t = w.core.target(&legacy, 0).await.unwrap();
    assert_eq!(t.agent, ssh::Agent::Off);
    assert!(!t.agent_forwarding && !t.x11 && !t.legacy);
    assert_eq!(t.host_keys, ssh::HostKeyPolicy::Strict);
}

#[tokio::test]
async fn servers_that_are_turned_off_do_not_start() {
    let here = std::net::IpAddr::from([127, 0, 0, 1]);
    let everyone = std::net::IpAddr::from([0, 0, 0, 0]);
    // Servers are off until somebody turns them on.
    let on = || {
        let kinds = setup::KINDS.iter().map(|(_, key)| (*key, Bool(true)));
        kinds.chain([("servers.enabled", Bool(true))]).collect::<Vec<_>>()
    };
    let with = |extra: Vec<(&'static str, RawValue)>| {
        let mut policy = on();
        policy.retain(|(k, _)| extra.iter().all(|(e, _)| e != k));
        policy.extend(extra);
        setup::guard(&world(policy).core.settings)
    };
    let reach = || ("servers.allow_non_loopback", Bool(true));
    let open = with(vec![reach()]);
    for (kind, _) in setup::KINDS {
        open.allows(kind, everyone).unwrap();
    }
    for (kind, key) in setup::KINDS {
        let guard = with(vec![(key, Bool(false)), reach()]);
        for (other, _) in setup::KINDS {
            assert_eq!(denied(guard.allows(other, here)), other == kind, "{key}: {}", other.name());
        }
    }
    let off = with(vec![("servers.enabled", Bool(false))]);
    let near = with(vec![("servers.allow_non_loopback", Bool(false))]);
    for (kind, _) in setup::KINDS {
        assert!(denied(off.allows(kind, here)), "{}", kind.name());
        assert!(denied(near.allows(kind, everyone)), "{}", kind.name());
        // DHCP is heard by the whole network wherever it listens.
        assert_eq!(denied(near.allows(kind, here)), kind == ServerKind::Dhcp, "{}", kind.name());
    }
}

#[tokio::test]
async fn transfers_follow_the_policy() {
    use Operation::{ChangePermissions, Delete, ExternalDrag, Modify, Persist, Schedule, Transfer};
    let policy = |p: Vec<(&'static str, RawValue)>| TransferPolicy::from_settings(&world(p).core.settings);
    let table: [(&'static str, &[Operation]); 9] = [
        ("transfer.allow_upload", &[Transfer(Direction::Upload), Transfer(Direction::Between)]),
        ("transfer.allow_download", &[Transfer(Direction::Download), Transfer(Direction::Between)]),
        ("transfer.allow_remote_to_remote", &[Transfer(Direction::Between)]),
        ("transfer.allow_remote_modify", &[Modify, ChangePermissions]),
        ("transfer.allow_remote_delete", &[Delete]),
        ("transfer.allow_permission_edit", &[ChangePermissions]),
        ("transfer.keep_queue", &[Persist]),
        ("transfer.allow_scheduled", &[Schedule]),
        ("transfer.allow_external_drag", &[ExternalDrag]),
    ];
    for (key, off) in table {
        let p = policy(vec![(key, Bool(false))]);
        for op in off {
            assert!(p.check(*op).is_err(), "{key}: {op:?}");
        }
        assert!(p.check(Transfer(Direction::Local)).is_ok(), "{key}");
    }
    let p = policy(vec![
        ("transfer.minimum_verification", Str("always".into())),
        ("transfer.history_days", Int(0)),
        ("transfer.max_per_host", Int(1)),
        ("transfer.bandwidth_kib", Int(64)),
    ]);
    assert_eq!(p.minimum_verification, VerifyPolicy::Always);
    assert_eq!((p.history_days, p.max_per_host, p.bandwidth.total), (0, 1, 64 * 1024));
}

#[tokio::test]
async fn forwards_snippets_macros_and_tools_that_are_turned_off_are_refused() {
    let w = world(vec![
        ("forwarding.enabled", Bool(false)),
        ("snippets.enabled", Bool(false)),
        ("macros.enabled", Bool(false)),
        ("tools.wake_on_lan", Bool(false)),
        ("tools.port_scanner", Bool(false)),
        ("tools.network_scanner", Bool(false)),
    ]);
    let rule = Forward { id: "f".into(), host: "nowhere".into(), ..Forward::default() };
    w.core.store.put(&rule).unwrap();
    // The host isn't there: refused before it is even looked for.
    assert!(denied(w.core.start_forward("f").await));
    let (values, stop) = (BTreeMap::new(), crate::tools::Cancel::new());
    assert!(denied(w.core.run_on("nowhere", "id", &values, 1024, &stop, || {}).await));
    assert!(denied(w.core.plan_run("s", "id", &values, &crate::targets::Chosen::default())));
    assert!(denied(w.core.snippet_here("nowhere", "id", &values)));
    assert!(denied(w.core.record_macro("nowhere", true)));
    assert!(denied(w.core.play_macro("m", "nowhere").await));
    for tool in ["wake", "ports", "network"] {
        let cancel = crate::tools::Cancel::new();
        let r = crate::tools::run::run_allowed(tool, "127.0.0.1", "", &w.core.settings, &cancel).await;
        assert!(denied(r), "{tool}");
    }
}

#[tokio::test]
async fn the_vault_follows_the_policy() {
    let rules = |p: Vec<(&'static str, RawValue)>| vault::vault_rules(&world(p).core.settings);
    assert!(!rules(vec![("vault.require_user_binding", Bool(false))]).require_binding);
    assert!(!rules(vec![("vault.allow_os_unlock", Bool(false))]).allow_os_unlock);
    assert!(!rules(vec![("vault.allow_recovery_code", Bool(false))]).allow_recovery);
    assert!(!rules(vec![("vault.allow_pin", Bool(false))]).allow_pin);
    assert_eq!(rules(vec![("vault.pin_attempts", Int(2))]).pin_attempts, 2);
    assert!(rules(vec![("vault.kdf_profile", Str("rfc9106-second".into()))]).second_profile);
    let w = world(vec![("vault.save_passwords", Str("never".into()))]);
    assert!(!w.core.can_keep_secrets());
    assert!(denied(w.core.keep_secret("ana", Secret::new("made up")).await));
}

#[tokio::test]
async fn hosts_are_exported_only_where_the_organisation_allows() {
    let strip = || Strip { secrets: true, usernames: false };
    let w = world(vec![]);
    w.core.export(&w.dir.join("hosts.shellglow"), strip()).unwrap();
    assert!(w.dir.join("hosts.shellglow").exists(), "anywhere, unless something says otherwise");

    let w = world(vec![("sharing.enabled", Bool(false))]);
    assert!(denied(w.core.may_export()));
    assert!(denied(w.core.export(&w.dir.join("hosts.shellglow"), strip())));
    assert!(!w.dir.join("hosts.shellglow").exists());

    let shared = std::env::temp_dir().join(format!("shellglow-shared-{}", crate::model::new_id()));
    let beside = shared.with_extension("not");
    std::fs::create_dir_all(shared.join("team")).unwrap();
    std::fs::create_dir_all(&beside).unwrap();
    let w = world(vec![("sharing.locations", List(vec![shared.to_string_lossy().into_owned()]))]);
    w.core.export(&shared.join("a"), strip()).unwrap();
    w.core.export(&shared.join("team").join("b"), strip()).unwrap();
    for outside in [w.dir.join("c"), beside.join("c"), shared.join("..").join("c"), PathBuf::from("c")] {
        assert!(denied(w.core.export(&outside, strip())), "{}", outside.display());
        assert!(!outside.exists());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&beside, shared.join("way-out")).unwrap();
        assert!(denied(w.core.export(&shared.join("way-out").join("c"), strip())));
    }
    let _ = std::fs::remove_dir_all(&shared);
    let _ = std::fs::remove_dir_all(&beside);
}

#[tokio::test]
async fn clearing_the_history_forgets_typed_commands_too() {
    let w = world(vec![]);
    w.core.store.add_history("web", "ls -la", 1).unwrap();
    w.core.store.add_history("", "uptime", 2).unwrap();
    w.core.add_visit(Visit { id: "v".into(), ..Visit::default() });
    assert_eq!((w.core.visits().len(), w.core.store.history("web", "", 9).unwrap().len()), (1, 1));
    w.core.clear_history().unwrap();
    assert!(w.core.visits().is_empty());
    for host in ["web", ""] {
        assert!(w.core.store.history(host, "", 9).unwrap().is_empty());
    }
}

#[tokio::test]
async fn shared_vault_reference_survives_host_removal_but_not_credential_deletion() {
    let w = world(vec![]);
    let core = &w.core;
    let master = Secret::new("synthetic master passphrase");
    let sentinel = Secret::new("synthetic-7e6a-hidden");
    core.create_vault(&master).unwrap();
    let reference = core.keep_secret("shared", sentinel.clone()).await.unwrap();
    let save = |label: &str| {
        core.save_host(Host {
            label: label.into(),
            address: format!("{label}.invalid"),
            options: Options { password: Some(reference.clone()), ..Default::default() },
            ..Default::default()
        })
        .unwrap()
    };
    let (a, b) = (save("first"), save("second"));
    core.remove_hosts(&[a]).unwrap();
    core.lock();
    assert!(core.secret(&reference).await.is_err());
    core.unlock(&master).unwrap();
    assert_eq!(core.secret(&reference).await.unwrap(), Some(sentinel.clone()));
    let file = w.dir.join("public.shellglow");
    core.export(&file, Strip { secrets: true, usernames: true }).unwrap();
    let exported = std::fs::read_to_string(file).unwrap();
    assert!(exported.contains("second.invalid"));
    assert!(!exported.contains(sentinel.expose()) && !exported.contains(&reference.to_string()));
    assert!(!format!("{sentinel:?}").contains(sentinel.expose()));
    core.secrets.delete(&reference).unwrap();
    core.lock();
    core.unlock(&master).unwrap();
    assert_eq!(core.store.get::<Host>(&b).unwrap().unwrap().options.password, Some(reference.clone()));
    assert!(core.secret(&reference).await.is_err());
}
