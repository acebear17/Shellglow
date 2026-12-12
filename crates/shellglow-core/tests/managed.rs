// SPDX-License-Identifier: GPL-3.0-only
//! The organisation's host directory through the engine (ADR 0004 M3, M4).
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::fs::BoxFuture;
use shellglow_core::model::{Group, Host};
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use shellglow_core::update::{Chunks, Fetched, Web};
use shellglow_core::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const DIRECTORY: &str = r#"{"version": 1, "groups": [{"id": "prod", "name": "Production"}],
    "hosts": [{"id": "web1", "address": "web1.acme.example", "group": "prod", "password": "ask"}]}"#;

/// A web that answers the directory, and counts how often it was asked.
#[derive(Default)]
struct Intranet {
    asked: AtomicUsize,
}
struct Once(Option<Vec<u8>>);
impl Chunks for Once {
    fn next(&mut self) -> BoxFuture<'_, Result<Vec<u8>>> {
        let next = self.0.take().unwrap_or_default();
        Box::pin(async move { Ok(next) })
    }
}
impl Web for Intranet {
    fn get<'a>(&'a self, host: &'a str, target: &'a str, _: &'a str) -> BoxFuture<'a, Result<Fetched>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let found = host == "intranet.acme.example" && target == "/hosts.json";
        Box::pin(async move {
            Ok(Fetched {
                status: if found { 200 } else { 404 },
                location: None,
                length: None,
                body: Box::new(Once(Some(DIRECTORY.as_bytes().to_vec()))),
            })
        })
    }
}

struct Org(String);
impl shellglow_policy::Source for Org {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        let key = if self.0.contains("highlight") {
            "terminal.highlight_managed_source"
        } else {
            "hosts.managed_source"
        };
        [(key.to_string(), shellglow_policy::RawValue::Str(self.0.clone()))].into()
    }
}

fn core(profile: &Path, source: Option<&str>, web: Arc<Intranet>) -> Arc<Core> {
    let policy = source.map_or_else(Default::default, |s| shellglow_policy::Policy::load(&Org(s.into())));
    core_under(profile, policy, web)
}

fn core_under(profile: &Path, policy: shellglow_policy::Policy, web: Arc<Intranet>) -> Arc<Core> {
    Core::new(Parts {
        store: Store::memory().unwrap(),
        policy,
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(
            std::env::temp_dir().join("shellglow-vault-test").join(shellglow_core::model::new_id()),
        ),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: profile.to_path_buf(),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: Some(web),
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap()
}

fn profile() -> PathBuf {
    let p = std::env::temp_dir().join("shellglow-managed-engine").join(shellglow_core::model::new_id());
    std::fs::create_dir_all(&p).unwrap();
    p
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..200 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never happened");
}

const SOURCE: &str = "https://intranet.acme.example/hosts.json";

#[tokio::test(flavor = "multi_thread")]
async fn without_the_policy_no_managed_group_shows_and_nothing_is_fetched() {
    let web = Arc::new(Intranet::default());
    let c = core(&profile(), None, web.clone());
    c.fetch_managed();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(c.hosts().is_empty() && c.groups().is_empty());
    assert_eq!(web.asked.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn start_up_uses_the_kept_copy_without_the_network() {
    let at = profile();
    let web = Arc::new(Intranet::default());
    let first = core(&at, Some(SOURCE), web.clone());
    assert!(first.hosts().is_empty(), "nothing kept yet, and nothing fetched while starting");
    assert_eq!(web.asked.load(Ordering::SeqCst), 0);
    first.fetch_managed();
    until(|| first.host("managed:web1").is_some()).await;
    drop(first);
    // The next start: the kept copy is there at once, with no call to the network.
    let web = Arc::new(Intranet::default());
    let again = core(&at, Some(SOURCE), web.clone());
    assert_eq!(web.asked.load(Ordering::SeqCst), 0);
    let h = again.host("managed:web1").unwrap();
    assert_eq!(h.group.as_deref(), Some("managed:prod"));
    let names: Vec<String> = again.groups().into_iter().map(|g| g.name).collect();
    assert_eq!(names, ["Managed by your organisation", "Production"]);
    // A source that fails keeps what was read before, and the failure is listed for About → Policies.
    let gone = core(&at, Some("https://intranet.acme.example/missing.json"), Arc::new(Intranet::default()));
    gone.fetch_managed();
    until(|| !gone.branding_problems().is_empty()).await;
    assert!(gone.branding_problems().iter().any(|(k, _)| k == "hosts.managed_source"));
}

#[tokio::test(flavor = "multi_thread")]
async fn managed_hosts_and_groups_refuse_edit_and_delete() {
    let web = Arc::new(Intranet::default());
    let c = core(&profile(), Some(SOURCE), web);
    c.fetch_managed();
    until(|| c.host("managed:web1").is_some()).await;
    let h = c.host("managed:web1").unwrap();
    let denied = |r: Result<String>| assert!(matches!(r, Err(Error::Denied(_))), "{r:?}");
    denied(c.save_host(Host { label: "mine now".into(), ..h.clone() }));
    denied(c.save_host(Host {
        address: "mine.example".into(),
        group: Some("managed:prod".into()),
        ..Host::default()
    }));
    denied(c.save_group(Group { id: "managed:prod".into(), name: "x".into(), ..Group::default() }));
    denied(c.save_group(Group { name: "inside".into(), parent: Some("managed".into()), ..Group::default() }));
    assert!(matches!(c.remove_hosts(&["managed:web1".into()]), Err(Error::Denied(_))));
    assert!(matches!(c.remove_group("managed"), Err(Error::Denied(_))));
    assert!(c.host("managed:web1").is_some(), "still there");
    // A copy is the person's own, outside the organisation's group.
    let copy = c.duplicate_host("managed:web1").unwrap();
    let copy = c.host(&copy).unwrap();
    assert!(copy.group.is_none() && !copy.id.starts_with("managed"));
}

/// The organisation's highlighting profiles come the same way its hosts do (ADR 0054 §7).
#[tokio::test(flavor = "multi_thread")]
async fn highlighting_profiles_are_fetched_offered_and_kept() {
    use shellglow_core::terminal::highlight::profiles::{Origin, find};
    let profile = profile();
    let file = profile.join("highlight.json");
    let text = r#"{"format":"shellglow-highlighting","version":1,"profiles":[{"id":"noc","name":"NOC",
        "rules":[{"name":"t","pattern":"INC\\d+","color":14}]}]}"#;
    std::fs::write(&file, text).unwrap();
    let source = file.to_string_lossy().into_owned();
    let c = core(&profile, Some(&source), Arc::default());
    assert!(find(&c.highlight_profiles(), "managed:noc").is_none(), "start-up never waits for it");
    c.fetch_managed();
    for _ in 0..200 {
        if find(&c.highlight_profiles(), "managed:noc").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(find(&c.highlight_profiles(), "managed:noc").unwrap().origin, Origin::Managed);
    // Gone, and started again: the last good copy.
    std::fs::remove_file(&file).unwrap();
    let again = core(&profile, Some(&source), Arc::default());
    assert!(find(&again.highlight_profiles(), "managed:noc").is_some());
}

struct X11(bool);
impl shellglow_policy::Source for X11 {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        [("ssh.x11_untrusted".to_string(), shellglow_policy::RawValue::Bool(self.0))].into()
    }
}

/// An organisation can require untrusted X11 forwarding of every host; ruling it out never turns a host
/// that asks for it into a trusted one.
#[tokio::test(flavor = "multi_thread")]
async fn policy_can_require_untrusted_x11_and_never_forces_a_host_to_trusted() {
    for (locked, host, expected) in
        [(true, Some(false), true), (false, Some(true), true), (false, None, false)]
    {
        let policy = shellglow_policy::Policy::load(&X11(locked));
        let core = core_under(&profile(), policy, Arc::new(Intranet::default()));
        let mut h = Host { label: "a".into(), address: "127.0.0.1".into(), ..Host::default() };
        h.options.x11_untrusted = host;
        h.options.agent_auth = Some(false);
        assert_eq!(core.target(&h, 0).await.unwrap().x11_untrusted, expected, "{locked} {host:?}");
    }
}
