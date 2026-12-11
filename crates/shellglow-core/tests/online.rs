// SPDX-License-Identifier: GPL-3.0-only
//! Checking whether saved hosts answer, through the engine (ADR 0028): which hosts are checked, and when not.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::{Clock, ManualClock, SystemClock};
use shellglow_core::engine::{CHECK_HOSTS, Core, Event, Parts};
use shellglow_core::fs::BoxFuture;
use shellglow_core::model::{Host, Options, Protocol, Serial};
use shellglow_core::online::{Found, Knock, Reach};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Answers as told, and writes down every host it was asked about.
#[derive(Default)]
struct Counting {
    asked: Mutex<Vec<(String, u16)>>,
    answer: Mutex<Option<Found>>,
    /// When set, every check waits for it before answering.
    hold: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// When set, the next check fails with a panic.
    panics: std::sync::atomic::AtomicBool,
}
impl Knock for Counting {
    fn knock<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, Found> {
        self.asked.lock().unwrap().push((host.to_string(), port));
        let found = self.answer.lock().unwrap().unwrap_or(Found::Answered);
        let hold = self.hold.lock().unwrap().clone();
        let panics = self.panics.swap(false, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            assert!(!panics, "a check that fails as badly as it can");
            if let Some(h) = hold {
                h.notified().await;
            }
            found
        })
    }
}

struct World {
    core: Arc<Core>,
    knock: Arc<Counting>,
    events: Arc<Mutex<Vec<Event>>>,
}

fn world() -> World {
    world_on(Arc::new(SystemClock::new()))
}

fn world_on(clock: Arc<dyn Clock>) -> World {
    let knock = Arc::new(Counting::default());
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let e2 = events.clone();
    let root = std::env::temp_dir().join(format!("sy-online-{}", shellglow_core::model::new_id()));
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock,
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(move |e| e2.lock().unwrap().push(e)),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: Some(knock.clone()),
    })
    .unwrap();
    World { core, knock, events }
}

fn save(core: &Core, label: &str, protocol: Protocol, address: &str, options: Options) -> String {
    let serial = (protocol == Protocol::Serial).then(|| Serial {
        port: "COM3".into(),
        baud: 9600,
        ..Serial::default()
    });
    core.save_host(Host {
        label: label.into(),
        address: address.into(),
        protocol,
        options,
        serial,
        ..Host::default()
    })
    .unwrap()
}

/// Waits for the checks started to finish.
async fn settle(w: &World, want: usize) {
    for _ in 0..200 {
        let reached = w.events.lock().unwrap().iter().filter(|e| **e == Event::Reach).count();
        if reached >= want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn asked(w: &World) -> Vec<String> {
    let mut a: Vec<String> = w.knock.asked.lock().unwrap().iter().map(|(h, p)| format!("{h}:{p}")).collect();
    a.sort();
    a
}

#[tokio::test(flavor = "multi_thread")]
async fn only_hosts_reached_directly_are_checked_never_serial_or_local() {
    let w = world();
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    let rdp =
        save(&w.core, "desk", Protocol::Rdp, "10.0.0.9", Options { port: Some(3390), ..Options::default() });
    let serial = save(&w.core, "console", Protocol::Serial, "", Options::default());
    let shell = save(&w.core, "pwsh", Protocol::Shell, "pwsh.exe", Options::default());
    let wsl = save(&w.core, "ubuntu", Protocol::Wsl, "Ubuntu", Options::default());
    let behind = save(
        &w.core,
        "inner",
        Protocol::Ssh,
        "10.1.1.1",
        Options { jump: Some(vec![web.clone()]), ..Options::default() },
    );
    w.core.check_hosts();
    settle(&w, 2).await;
    assert_eq!(asked(&w), ["10.0.0.9:3390", "web1.example:22"]);
    assert_eq!(w.core.host_reach(&web).unwrap().reach, Reach::Online);
    assert_eq!(w.core.host_reach(&rdp).unwrap().reach, Reach::Online);
    for id in [&serial, &shell, &wsl, &behind] {
        assert!(w.core.host_reach(id).is_none(), "{id} stays unknown");
        // Not even when asked for one host at once.
        w.core.check_host_now(id);
    }
    // Nothing is due again so soon either.
    w.core.check_hosts();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(asked(&w).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_checked_when_turned_off_and_what_was_known_goes() {
    let w = world();
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    w.core.check_hosts();
    settle(&w, 1).await;
    assert_eq!(asked(&w).len(), 1);
    w.core.settings.set(CHECK_HOSTS, shellglow_policy::Value::Bool(false)).unwrap();
    w.core.check_hosts();
    assert!(!w.core.checks_on());
    assert!(w.core.host_reach(&web).is_none(), "nothing old is shown");
    w.core.check_host_now(&web);
    w.core.check_hosts();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(asked(&w).len(), 1, "no new check while off");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_checked_while_locked() {
    let w = world();
    w.core.create_vault(&Secret::new("correct horse battery")).unwrap();
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    w.core.lock();
    w.core.check_hosts();
    w.core.check_host_now(&web);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(asked(&w).is_empty());
    assert!(w.core.host_reach(&web).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_ends_after_locking_is_let_go_unheard() {
    let w = world();
    w.core.create_vault(&Secret::new("correct horse battery")).unwrap();
    let hold = Arc::new(tokio::sync::Notify::new());
    *w.knock.hold.lock().unwrap() = Some(hold.clone());
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    w.core.check_hosts();
    for _ in 0..200 {
        if !asked(&w).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(asked(&w).len(), 1, "the check started");
    w.core.lock();
    w.events.lock().unwrap().clear();
    hold.notify_one();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(w.core.host_reach(&web).is_none(), "nothing learnt while locked");
    assert!(!w.events.lock().unwrap().contains(&Event::Reach));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_check_is_doubt_not_offline() {
    let w = world();
    *w.knock.answer.lock().unwrap() = Some(Found::Silent);
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    w.core.check_hosts();
    settle(&w, 1).await;
    let seen = w.core.host_reach(&web).unwrap();
    assert_eq!((seen.reach, seen.doubt, seen.last.map(|l| l.0)), (Reach::Unknown, true, Some(Found::Silent)));
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_after_failures_over_a_minute_and_online_after_one_answer() {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let w = world_on(clock.clone());
    *w.knock.answer.lock().unwrap() = Some(Found::Refused);
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    let mut told = 0;
    for step in 0..3 {
        w.core.check_hosts();
        told += 1;
        settle(&w, told).await;
        let reach = w.core.host_reach(&web).unwrap().reach;
        assert_eq!(reach, if step < 2 { Reach::Unknown } else { Reach::Offline }, "after check {step}");
        clock.advance(30);
    }
    // One answer: online at once.
    *w.knock.answer.lock().unwrap() = Some(Found::Answered);
    clock.advance(60);
    w.core.check_host_now(&web);
    settle(&w, told + 1).await;
    assert_eq!(w.core.host_reach(&web).unwrap().reach, Reach::Online);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_panics_does_not_leave_its_host_busy_for_good() {
    let w = world();
    let web = save(&w.core, "web", Protocol::Ssh, "web1.example", Options::default());
    w.knock.panics.store(true, std::sync::atomic::Ordering::SeqCst);
    w.core.check_host_now(&web);
    for _ in 0..200 {
        if !asked(&w).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(asked(&w).len(), 1, "the check started");
    // Its task has ended by now; the host can be checked again.
    let mut again = 1;
    for _ in 0..200 {
        w.core.check_host_now(&web);
        again = asked(&w).len();
        if again > 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // A later check started at all: on a slow machine the second can end before it is counted, and the next
    // try then starts a third.
    assert!(again >= 2, "the host was left busy");
    settle(&w, 1).await;
    assert_eq!(w.core.host_reach(&web).unwrap().reach, Reach::Online);
}
