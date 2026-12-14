// SPDX-License-Identifier: GPL-3.0-only
//! Who ends the running servers, and when their way in closes. Over loopback, with a firewall that is made up: a
//! server "for other computers" is one that holds a lease, or whose start is turned away before it listens.

use super::super::firewall;
use super::super::tests::{
    Changes, Place, for_others, is_free, leased, port_of_its_own, run, windows_keeper,
};
use super::*;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct World {
    place: Place,
    changes: Arc<Changes>,
    keeper: Arc<Keeper>,
    servers: Arc<Servers>,
    told: Arc<Mutex<Vec<Change>>>,
    /// What "Let other computers connect" says.
    others: Arc<AtomicBool>,
}

impl World {
    fn new() -> Self {
        let place = Place::new();
        let changes = Arc::new(Changes::default());
        let keeper = windows_keeper(changes.clone(), &place);
        let told: Arc<Mutex<Vec<Change>>> = Arc::default();
        let others = Arc::new(AtomicBool::new(true));
        let (t, o) = (told.clone(), others.clone());
        let guard = move || ServerGuard { allow_non_loopback: o.load(Ordering::SeqCst), ..for_others() };
        let servers = Servers::new(keeper.clone(), guard, move |c| t.lock().unwrap().push(c));
        Self { place, changes, keeper, servers, told, others }
    }
    fn told(&self) -> Vec<Change> {
        self.told.lock().unwrap().clone()
    }
    /// A server that listens and has a way in through the firewall, as a start for other computers leaves it.
    async fn with_a_way_in(&self, config: ServerConfig) -> ServerHandle {
        let kind = config.kind;
        let mut server = run(config).await;
        server.lease = Some(leased(&self.keeper, kind, server.addr().port()).await);
        server
    }
    /// Asks for an HTTP server that other computers may reach.
    fn shared_http(&self) -> ServerConfig {
        let mut config = self.place.config(ServerKind::Http);
        (config.bind, config.port) = (IpAddr::V4(Ipv4Addr::UNSPECIFIED), port_of_its_own());
        config
    }
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("still waiting: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_server_of_each_kind_runs_at_a_time() {
    let w = World::new();
    let first = w.servers.start(w.place.config(ServerKind::Http)).unwrap();
    // From the call on, before anything listens.
    assert!(w.servers.is_starting(ServerKind::Http) && w.servers.get(ServerKind::Http).is_none());
    assert!(w.servers.start(w.place.config(ServerKind::Http)).is_none());
    let server = first.await.unwrap();
    assert!(!w.servers.is_starting(ServerKind::Http));
    assert!(Arc::ptr_eq(&server, &w.servers.get(ServerKind::Http).unwrap()));
    assert!(w.servers.start(w.place.config(ServerKind::Http)).is_none());
    assert!(w.servers.start(w.place.config(ServerKind::Dns)).unwrap().await.is_ok());
    // A start that fails, or is given up, leaves its kind free.
    let nowhere = ServerConfig::new(ServerKind::Ftp, w.place.share().join("nowhere"));
    assert!(matches!(w.servers.start(nowhere).unwrap().await, Err(NotStarted::Server(Error::NotFound(_)))));
    drop(w.servers.start(w.place.config(ServerKind::Ftp)).unwrap());
    assert!(!w.servers.is_starting(ServerKind::Ftp));
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_others_away_while_a_start_waits_for_the_firewall_leaves_nothing_listening() {
    let w = World::new();
    // While the firewall's question waits, the switch goes off and on again: the setting says yes at every step.
    let (servers, runtime) = (w.servers.clone(), tokio::runtime::Handle::current());
    *w.changes.meanwhile.lock().unwrap() = Some(Box::new(move || {
        assert!(servers.is_starting(ServerKind::Http));
        drop(runtime.spawn(servers.turn_others_away()));
    }));
    let config = w.shared_http();
    let at = (config.bind, config.port).into();
    let refused = w.servers.start(config).unwrap().await.err();
    assert!(matches!(refused, Some(NotStarted::Server(Error::Denied(_)))), "{refused:?}");
    assert!(w.servers.get(ServerKind::Http).is_none() && !w.servers.is_starting(ServerKind::Http));
    assert!(is_free(at).await);
    until("the rule made for it is gone", || w.changes.count() == 2).await;
    assert!(!w.keeper.holds(ServerKind::Http));
    // The kind is free for a new start.
    assert!(w.servers.start(w.place.config(ServerKind::Http)).unwrap().await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_that_ends_after_others_were_turned_away_never_gets_on_the_list() {
    let w = World::new();
    // It listens, with its way in open, and isn't on the list yet.
    let server = w.with_a_way_in(w.place.config(ServerKind::Http)).await;
    let at = server.addr();
    assert_eq!(w.servers.turn_others_away().await, Ok(()));
    assert!(w.keeper.holds(ServerKind::Http), "nothing closes under a server that listens");
    let refused = w.servers.admit(ServerKind::Http, server).await;
    assert!(matches!(refused, Err(Error::Denied(_))));
    // It stopped, and then its own lease was given back.
    assert!(w.servers.get(ServerKind::Http).is_none() && !w.keeper.holds(ServerKind::Http));
    assert!(is_free(at).await);
    assert!(w.told().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_that_ends_after_its_kind_was_turned_off_never_gets_on_the_list() {
    let place = Place::new();
    let on = Arc::new(AtomicBool::new(true));
    let asked = on.clone();
    let guard = move || match asked.load(Ordering::SeqCst) {
        true => ServerGuard::loopback_only(),
        false => ServerGuard::default(),
    };
    let servers = Servers::new(windows_keeper(Arc::new(Changes::default()), &place), guard, |_| {});
    let server = run(place.config(ServerKind::Http)).await;
    on.store(false, Ordering::SeqCst);
    assert!(servers.stop(ServerKind::Http).is_none());
    assert!(matches!(servers.admit(ServerKind::Http, server).await, Err(Error::Denied(_))));
    assert!(servers.get(ServerKind::Http).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_is_stopped_gives_its_way_in_back() {
    let w = World::new();
    let http = w.with_a_way_in(w.place.config(ServerKind::Http)).await;
    let dns = w.with_a_way_in(w.place.config(ServerKind::Dns)).await;
    let http = w.servers.admit(ServerKind::Http, http).await.unwrap();
    w.servers.admit(ServerKind::Dns, dns).await.unwrap();
    let stopping = w.servers.stop(ServerKind::Http).unwrap();
    // Off the list at once; the rule goes only after it has stopped.
    assert!(w.servers.get(ServerKind::Http).is_none() && w.keeper.holds(ServerKind::Http));
    assert!(w.servers.stop(ServerKind::Http).is_none());
    assert_eq!(stopping.await, Ok(()));
    assert!(!http.is_running() && !w.keeper.holds(ServerKind::Http));
    // The other one is left alone, and nothing is told of what was asked for.
    assert!(w.servers.any_running() && w.keeper.is_open(ServerKind::Dns));
    assert!(w.told().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_stops_by_itself_leaves_the_list_and_gives_its_way_in_back() {
    let w = World::new();
    let config = ServerConfig { auto_stop_secs: Some(1), ..w.place.config(ServerKind::Http) };
    let server = w.with_a_way_in(config).await;
    w.servers.admit(ServerKind::Http, server).await.unwrap();
    assert!(w.servers.any_running());
    until("its way in is closed", || !w.keeper.holds(ServerKind::Http)).await;
    assert!(w.servers.get(ServerKind::Http).is_none() && !w.servers.any_running());
    assert_eq!(w.told(), [Change::Stopped(ServerKind::Http)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_one_server_takes_no_later_one_off_the_list() {
    let w = World::new();
    let first = w.servers.start(w.place.config(ServerKind::Http)).unwrap().await.unwrap();
    let stopping = w.servers.stop(ServerKind::Http).unwrap();
    let second = w.servers.start(w.place.config(ServerKind::Http)).unwrap().await;
    // The folder is the first one's until it has stopped, where the system holds it.
    stopping.await.unwrap();
    let second = match second {
        Ok(second) => second,
        Err(_) => w.servers.start(w.place.config(ServerKind::Http)).unwrap().await.unwrap(),
    };
    assert!(!first.is_running());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(Arc::ptr_eq(&second, &w.servers.get(ServerKind::Http).unwrap()) && second.is_running());
    assert!(w.told().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn servers_for_this_computer_go_on_when_others_are_turned_away() {
    let w = World::new();
    w.servers.start(w.place.config(ServerKind::Http)).unwrap().await.unwrap();
    w.others.store(false, Ordering::SeqCst);
    assert_eq!(w.servers.turn_others_away().await, Ok(()));
    assert!(w.servers.get(ServerKind::Http).unwrap().is_running());
}

#[tokio::test(flavor = "multi_thread")]
async fn shutting_down_stops_every_server_closes_every_way_in_and_starts_nothing_more() {
    let w = World::new();
    let http = w.with_a_way_in(w.place.config(ServerKind::Http)).await;
    let http = w.servers.admit(ServerKind::Http, http).await.unwrap();
    let dns = w.servers.start(w.place.config(ServerKind::Dns)).unwrap().await.unwrap();
    // One start is asked for and hasn't run; another listens already and isn't on the list yet.
    let late = w.servers.start(w.place.config(ServerKind::Tftp)).unwrap();
    let unlisted = w.with_a_way_in(w.place.config(ServerKind::Syslog)).await;
    let before = w.changes.count();
    assert_eq!(w.servers.shut_down().await, Ok(()));
    assert!(!http.is_running() && !dns.is_running() && !w.servers.any_running());
    assert!(!w.keeper.holds(ServerKind::Http) && !w.keeper.holds(ServerKind::Syslog));
    assert_eq!(w.changes.count(), before + 1, "one question for everything");
    assert!(!w.place.ledger().exists());
    assert!(w.servers.start(w.place.config(ServerKind::Http)).is_none());
    assert!(late.await.is_err());
    assert!(w.servers.admit(ServerKind::Syslog, unlisted).await.is_err());
    assert!(!w.servers.any_running());
    assert!(w.told().is_empty());
}

/// Lets everything in, and closes nothing.
#[derive(Default)]
struct OnlyOpens(AtomicBool);

impl firewall::Runner for OnlyOpens {
    fn run(&self, _: std::process::Command, _: Option<&str>) -> std::io::Result<firewall::Ran> {
        let code = if self.0.swap(true, Ordering::SeqCst) { 2 } else { 0 };
        Ok(firewall::Ran { code: Some(code), out: String::new(), err: String::new() })
    }
    fn read(&self, _: &std::path::Path) -> std::io::Result<String> {
        Err(std::io::ErrorKind::NotFound.into())
    }
    fn exists(&self, _: &std::path::Path) -> bool {
        false
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_way_in_that_can_t_be_closed_is_said_whoever_stopped_the_server() {
    for by_itself in [false, true] {
        let place = Place::new();
        let keeper = windows_keeper(Arc::new(OnlyOpens::default()), &place);
        let told: Arc<Mutex<Vec<Change>>> = Arc::default();
        let t = told.clone();
        let servers = Servers::new(keeper.clone(), for_others, move |c| t.lock().unwrap().push(c));
        let auto_stop_secs = by_itself.then_some(0);
        let mut server = run(ServerConfig { auto_stop_secs, ..place.config(ServerKind::Http) }).await;
        server.lease = Some(leased(&keeper, ServerKind::Http, server.addr().port()).await);
        servers.admit(ServerKind::Http, server).await.unwrap();
        if by_itself {
            until("it is told", || told.lock().unwrap().len() == 2).await;
            let all = [Change::Stopped(ServerKind::Http), Change::LeftOpen];
            assert_eq!(*told.lock().unwrap(), all);
        } else {
            assert_eq!(servers.stop(ServerKind::Http).unwrap().await, Err(Trouble::SaidNo));
            assert!(told.lock().unwrap().is_empty(), "whoever asked has the answer");
        }
        assert!(servers.get(ServerKind::Http).is_none());
    }
}
