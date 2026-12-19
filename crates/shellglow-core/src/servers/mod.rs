// SPDX-License-Identifier: GPL-3.0-only
//! Small servers a person can start on this computer: files (HTTP, TFTP, FTP, SSH/SFTP), shells
//! (SSH, Telnet), scheduled commands, host names (DNS) and a speed test.
//!
//! Every server listens on loopback unless told otherwise, is checked against a [`ServerGuard`]
//! before it starts, and only ever shares files inside its root folder. Shells and scheduled
//! commands are off unless the caller injects a [`Shell`] or [`CommandRunner`]; once on, they run
//! as this user and are not confined to the root.

mod cron;
mod dhcp;
mod dns;
pub mod firewall;
mod ftp;
mod http;
mod iperf;
mod ntp;
mod root;
mod running;
pub mod setup;
mod shell;
mod ssh;
mod syslog;
mod telnet;
mod tftp;

#[cfg(test)]
mod tests;

pub use cron::{
    Clock, CommandOutcome, CommandRunner, CronJob, PlatformRunner, Schedule, SystemClock, parse_crontab,
};
pub use dhcp::{DhcpRange, LeaseInfo, Reservation, parse_mac};
pub use iperf::{Throughput, measure_throughput, measure_to};
#[allow(unused_imports, reason = "for every part of Shellglow that names files on Windows (transfer)")]
pub(crate) use root::is_device_name;
pub use running::{Change, Servers};
pub use shell::{EchoShell, PlatformShell, Shell, ShellIo, ShellRequest};

use crate::secret::Secret;
use crate::{Error, Result};
use root::Root;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinSet;

/// How many clients one server talks to at the same time.
const MAX_CLIENTS: usize = 64;
/// How many of those may come from one address (or one IPv6 network), so one can't take every place.
const PER_ADDRESS: usize = 16;
/// How long a wrong password holds the client up.
const LOGIN_DELAY: Duration = Duration::from_millis(300);
/// After this many wrong passwords an address has to wait.
const MAX_WRONG: u32 = 10;
const WRONG_WAIT: Duration = Duration::from_secs(300);
/// The ports FTP sends files on (passive mode) when other computers may connect: a fixed range, so the firewall
/// can let in exactly these while the server runs. Room for every client at once.
pub const FTP_PASSIVE: (u16, u16) = (50100, 50199);
/// The NTP server's stratum unless the person picks another: a clock that nothing better sets, so devices prefer
/// any real time server to this one (ADR 0009).
pub const NTP_STRATUM: u8 = 10;
/// The strata a server may give: 0 means "unsynchronised" and 16 "no time at all", so neither is a choice.
pub const NTP_STRATA: std::ops::RangeInclusive<u8> = 1..=15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerKind {
    Http,
    Tftp,
    Ftp,
    Ssh,
    Telnet,
    Cron,
    Dns,
    Dhcp,
    Iperf,
    Ntp,
    Syslog,
}

impl ServerKind {
    pub const ALL: [ServerKind; 11] = [
        Self::Http,
        Self::Tftp,
        Self::Ftp,
        Self::Ssh,
        Self::Telnet,
        Self::Cron,
        Self::Dns,
        Self::Dhcp,
        Self::Iperf,
        Self::Ntp,
        Self::Syslog,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Tftp => "TFTP",
            Self::Ftp => "FTP",
            Self::Ssh => "SSH",
            Self::Telnet => "Telnet",
            Self::Cron => "Cron",
            Self::Dns => "DNS",
            Self::Dhcp => "DHCP",
            Self::Iperf => "Speed test",
            Self::Ntp => "NTP",
            Self::Syslog => "Syslog",
        }
    }

    /// The port people expect this server on (0 when it has none).
    pub fn usual_port(self) -> u16 {
        match self {
            Self::Http => 8080,
            Self::Tftp => 69,
            Self::Ftp => 21,
            Self::Ssh => 22,
            Self::Telnet => 23,
            Self::Cron => 0,
            Self::Dns => 53,
            Self::Dhcp => 67,
            Self::Iperf => 5201,
            Self::Ntp => 123,
            Self::Syslog => 514,
        }
    }

    /// Whether everything this server sends, passwords included, can be read on the network.
    pub fn is_clear_text(self) -> bool {
        matches!(self, Self::Http | Self::Tftp | Self::Ftp | Self::Telnet | Self::Syslog)
    }

    /// Whether its clients connect and stay, rather than send a question at a time.
    fn has_connections(self) -> bool {
        matches!(self, Self::Http | Self::Ftp | Self::Ssh | Self::Telnet | Self::Iperf)
    }

    fn uses_root(self) -> bool {
        !matches!(self, Self::Dns | Self::Dhcp | Self::Iperf | Self::Ntp)
    }
}

/// What to start. Build one with [`ServerConfig::new`] and change the fields that matter.
#[derive(Clone)]
pub struct ServerConfig {
    pub kind: ServerKind,
    /// The address to listen on; this computer only (127.0.0.1) by default.
    pub bind: IpAddr,
    /// 0 picks a free port; read it back from [`ServerHandle::addr`].
    pub port: u16,
    /// The only folder the server shares. For shells and Cron: where commands start.
    pub root: PathBuf,
    /// True by default: clients can't change files.
    pub read_only: bool,
    /// Accept only this user name; any name when `None`.
    pub user: Option<String>,
    /// Required by SSH and Telnet, optional for HTTP and FTP.
    pub password: Option<Secret>,
    /// DNS: the names to answer for.
    pub hosts: Vec<(String, IpAddr)>,
    /// DHCP: the addresses to hand out.
    pub dhcp: Option<DhcpRange>,
    /// DHCP: devices that always get the same address. They can change while it runs.
    pub reservations: Vec<Reservation>,
    /// Cron: the crontab text.
    pub crontab: String,
    /// NTP: how far from a reference clock this one says it is, 1 to 15. [`NTP_STRATUM`] by default.
    pub stratum: u8,
    /// Stop by itself after this many seconds.
    pub auto_stop_secs: Option<u64>,
    /// SSH and Telnet: what gives clients a shell. `None` keeps shells off.
    pub shell: Option<Arc<dyn Shell>>,
    /// Cron: what runs commands. Cron refuses to start without one.
    pub runner: Option<Arc<dyn CommandRunner>>,
    /// Cron: what tells the time.
    pub clock: Arc<dyn Clock>,
}

impl ServerConfig {
    pub fn new(kind: ServerKind, root: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            bind: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: 0,
            root: root.into(),
            read_only: true,
            user: None,
            password: None,
            hosts: Vec::new(),
            dhcp: None,
            reservations: Vec::new(),
            crontab: String::new(),
            stratum: NTP_STRATUM,
            auto_stop_secs: None,
            shell: None,
            runner: None,
            clock: Arc::new(SystemClock),
        }
    }

    /// What a person should know before starting this server.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if is_loopback(self.bind) {
            if !self.read_only && self.password.is_none() {
                out.push(
                    "no password is asked for: every program on this computer can change the files".into(),
                );
            }
            return out;
        }
        if self.kind == ServerKind::Dhcp {
            out.push(
                "a network should have only one DHCP server; two give devices conflicting addresses".into(),
            );
        }
        if self.kind.is_clear_text() {
            out.push(format!(
                "{} sends everything as clear text: anyone on the network can read it, passwords included",
                self.kind.name()
            ));
        }
        let open = match self.kind {
            ServerKind::Tftp => true,
            ServerKind::Http | ServerKind::Ftp => self.password.is_none(),
            _ => false,
        };
        if open {
            let may = if self.read_only { "read" } else { "read and change" };
            out.push(format!("no password is asked for: anyone on the network can {may} the files"));
        }
        out
    }
}

impl std::fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerConfig")
            .field("kind", &self.kind)
            .field("bind", &self.bind)
            .field("port", &self.port)
            .field("root", &self.root)
            .field("read_only", &self.read_only)
            .field("user", &self.user)
            .field("has_password", &self.password.is_some())
            .field("auto_stop_secs", &self.auto_stop_secs)
            .finish_non_exhaustive()
    }
}

/// What policy and settings allow. The default allows nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerGuard {
    pub enabled: bool,
    pub allow_non_loopback: bool,
    pub allowed: BTreeSet<ServerKind>,
}

impl ServerGuard {
    /// Every kind of server, reachable from this computer only.
    pub fn loopback_only() -> Self {
        Self { enabled: true, allow_non_loopback: false, allowed: ServerKind::ALL.into_iter().collect() }
    }

    pub fn check(&self, config: &ServerConfig) -> Result<()> {
        self.allows(config.kind, config.bind)
    }

    /// Whether a server of this kind may listen on `bind`: asked before it starts, and again of one that started
    /// while this was changing.
    pub fn allows(&self, kind: ServerKind, bind: IpAddr) -> Result<()> {
        if !self.enabled {
            return Err(Error::Denied("embedded servers are turned off".into()));
        }
        if !self.allowed.contains(&kind) {
            return Err(Error::Denied(format!("the {} server is turned off", kind.name())));
        }
        // DHCP is heard by the whole network, whatever address it is started on.
        if !self.allow_non_loopback && (kind == ServerKind::Dhcp || !is_loopback(bind)) {
            return Err(Error::Denied(not_for_others(bind)));
        }
        Ok(())
    }
}

/// How often a block over a running server's way in is looked at again. Nothing is read while there is none.
const BLOCK_LOOK: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether a server started for other computers may still listen for them: asked by [`Servers`], once
/// the start has come back, since other computers can be turned away at any moment until then. The setting must
/// still allow it, and its lease must still be honoured ([`firewall::Keeper::honours`]): a start from before other
/// computers were turned away stays turned away when they may connect again.
///
/// # Errors
/// When it may not: the server is to be stopped, and its lease given back.
pub(crate) fn may_still_listen(
    server: &ServerHandle,
    kind: ServerKind,
    guard: &ServerGuard,
    keeper: &firewall::Keeper,
) -> Result<()> {
    let bind = server.addr().ip();
    guard.allows(kind, bind)?;
    match server.lease() {
        Some(lease) if !keeper.honours(lease) => Err(Error::Denied(not_for_others(bind))),
        _ => Ok(()),
    }
}

/// What a server is told that may not, or no longer, listen for other computers.
fn not_for_others(bind: IpAddr) -> String {
    format!("servers may only listen on this computer (loopback), not on {bind}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerEvent {
    Started {
        kind: ServerKind,
        addr: SocketAddr,
    },
    /// Something a client did. For Cron the peer is `cron` and it's a job that ran.
    Client {
        peer: String,
        what: String,
    },
    Warning(String),
    Error(String),
    /// Whether other computers can reach it is no longer what it was: a block over its port went, or came.
    Reach,
    Stopped,
}

/// A running server. Dropping it stops the server.
pub struct ServerHandle {
    addr: SocketAddr,
    fingerprint: Option<String>,
    stop: watch::Sender<bool>,
    done: watch::Receiver<bool>,
    sender: broadcast::Sender<ServerEvent>,
    peers: Peers,
    leases: dhcp::Shared,
    /// Its claim on what the firewall lets in for it ([`start_for_others`]).
    lease: Option<firewall::Lease>,
    /// Everything that happens, from `Started` on.
    pub events: broadcast::Receiver<ServerEvent>,
}

impl ServerHandle {
    /// Where the server listens. Cron listens nowhere and reports port 0.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The SSH server's host key fingerprint (`SHA256:...`), for checking a client's first connection.
    pub fn host_key_fingerprint(&self) -> Option<&str> {
        self.fingerprint.as_deref()
    }

    /// Its claim on what the firewall lets in for it, when it was started for other computers
    /// ([`start_for_others`]): to give back once it has stopped ([`firewall::Keeper::release`]).
    pub(crate) fn lease(&self) -> Option<firewall::Lease> {
        self.lease
    }

    /// Whether it listens for other computers: not on this computer alone, and somewhere at all.
    pub fn listens_for_others(&self) -> bool {
        self.addr.port() != 0 && !is_loopback(self.addr.ip())
    }

    /// DHCP: the addresses handed out now.
    pub fn leases(&self) -> Vec<LeaseInfo> {
        self.leases.leases()
    }
    /// DHCP: change the devices that always get the same address, while it runs.
    pub fn set_reservations(&self, list: Vec<Reservation>) {
        self.leases.set_reservations(list);
    }

    /// The clients it has seen, newest first.
    pub fn peers(&self) -> Vec<Peer> {
        self.peers.list()
    }

    /// Another receiver, for events from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.sender.subscribe()
    }

    pub fn is_running(&self) -> bool {
        !*self.done.borrow()
    }

    /// Stop, dropping every client, and wait until the port is free again.
    pub async fn stop(&self) {
        self.stop.send_replace(true);
        // An error means the server's task is already gone, which is what was asked for.
        let _ = self.done.clone().wait_for(|done| *done).await;
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}

/// Other computers may no longer connect: stop these servers, then give their leases back, with one question for
/// everything that closes. The order matters: the last close takes away the rule that keeps Public networks out,
/// and a rule of the person's own may let a Public network reach a port, so nothing may still listen by then.
///
/// From the call on (not from when the work first runs) every start that began before it is turned away
/// ([`firewall::Keeper::turn_away`]): [`start_for_others`] stops it and gives its lease back by itself, also when
/// other computers are let connect again meanwhile. Only the leases of `servers` are given back here: a server
/// that isn't among them (still starting, or being stopped on its own) keeps its rules, and the Public networks'
/// one, until it has stopped and its own lease is given back. A server started afterwards has a lease of its own.
///
/// # Errors
/// When the firewall wasn't closed. The servers are stopped all the same.
pub(crate) fn stop_then_close(
    servers: Vec<Arc<ServerHandle>>,
    keeper: Arc<firewall::Keeper>,
) -> impl Future<Output = std::result::Result<(), firewall::Trouble>> + Send {
    keeper.turn_away();
    async move {
        let leases: Vec<firewall::Lease> = servers.iter().filter_map(|s| s.lease()).collect();
        for server in &servers {
            server.stop().await;
        }
        drop(servers);
        // Asked also with no lease to give back: what a start turned away meanwhile left goes with it.
        tokio::task::spawn_blocking(move || keeper.release(&leases))
            .await
            .unwrap_or(Err(firewall::Trouble::Failed))
    }
}

/// Shellglow is quitting: stop these servers, then close every way in, whoever asked for it and whenever. From
/// the call on no start gets a way in any more ([`firewall::Keeper::quit`]); one whose question is being answered
/// just then is waited for, and what it made closes with the rest.
///
/// # Errors
/// When the firewall wasn't closed: what is open stays written down for the next start.
pub(crate) fn stop_then_close_all(
    servers: Vec<Arc<ServerHandle>>,
    keeper: Arc<firewall::Keeper>,
) -> impl Future<Output = std::result::Result<(), firewall::Trouble>> + Send {
    keeper.quit();
    async move {
        for server in &servers {
            server.stop().await;
        }
        drop(servers);
        tokio::task::spawn_blocking(move || keeper.close_all())
            .await
            .unwrap_or(Err(firewall::Trouble::Failed))
    }
}

/// Why a server didn't start.
#[derive(Debug)]
pub enum NotStarted {
    /// The firewall couldn't be opened for it, so it doesn't listen.
    Firewall(firewall::Trouble),
    Server(Error),
}

/// Start a server and, when it listens for other computers, let them through the firewall: the rule first where
/// the system would otherwise ask by itself ([`firewall::Keeper::opens_first`]), the server first elsewhere.
///
/// The start belongs to the stretch of time that is current at the call ([`firewall::Keeper::epoch`]), not when
/// the work first runs. Once other computers may no longer connect ([`stop_then_close`]) or Shellglow quits, that
/// stretch is over and the start is turned away wherever it has got to, also when other computers are let connect
/// again meanwhile. `guard` is asked again at each step too: the firewall's question can wait a long time for its
/// answer. A server that may no longer listen where it does is stopped, and its lease given back, before this
/// returns: it never ends up listening for others after they were shut out.
///
/// The server that comes back holds the lease for what was opened ([`ServerHandle::lease`]). Whoever keeps the
/// handle asks once more whether it is still honoured ([`firewall::Keeper::honours`]), since the turning away can
/// still happen after this returns, and gives the lease back once the server has stopped
/// ([`firewall::Keeper::release`]).
///
/// # Errors
/// When the server can't start or may not (any longer), or the firewall wasn't opened for it. Nothing listens
/// then, and nothing is left open for it.
pub(crate) fn start_for_others(
    config: ServerConfig,
    guard: impl Fn() -> ServerGuard + Send,
    keeper: Arc<firewall::Keeper>,
) -> impl Future<Output = std::result::Result<ServerHandle, NotStarted>> + Send {
    let epoch = keeper.epoch();
    async move {
        let (kind, bind, port) = (config.kind, config.bind, config.port);
        if is_loopback(bind) {
            return start(config, guard()).await.map_err(NotStarted::Server);
        }
        let turned_away = || NotStarted::Server(Error::Denied(not_for_others(bind)));
        let open = |port: u16| {
            let keeper = keeper.clone();
            async move {
                let opened = tokio::task::spawn_blocking(move || keeper.open(kind, port, epoch));
                match opened.await.unwrap_or(Err(firewall::Refused::Trouble(firewall::Trouble::Failed))) {
                    Ok(opened) => Ok(opened.lease),
                    Err(firewall::Refused::TurnedAway) => Err(turned_away()),
                    Err(firewall::Refused::Trouble(t)) => Err(NotStarted::Firewall(t)),
                }
            }
        };
        // Only this start's claim: a rule another server needs stays (a No leaves it to the next close).
        let release = |lease: firewall::Lease| {
            let keeper = keeper.clone();
            async move {
                let _ = tokio::task::spawn_blocking(move || keeper.release(&[lease])).await;
            }
        };
        let opened = if keeper.opens_first() && port != 0 { Some(open(port).await?) } else { None };
        let mut server = match start(config, guard()).await {
            Ok(server) => server,
            Err(e) => {
                // Nothing listens there.
                if let Some(lease) = opened {
                    release(lease).await;
                }
                return Err(NotStarted::Server(e));
            }
        };
        let lease = match opened {
            Some(lease) => lease,
            None => {
                // It listens already: asked again before the firewall's question, so nothing is asked for a
                // server that stops anyway.
                let may = guard().allows(kind, bind);
                let may = may.and_then(|()| {
                    if keeper.is_current(epoch) { Ok(()) } else { Err(Error::Denied(not_for_others(bind))) }
                });
                if let Err(e) = may {
                    server.stop().await;
                    return Err(NotStarted::Server(e));
                }
                match open(server.addr().port()).await {
                    Ok(lease) => lease,
                    Err(e) => {
                        server.stop().await;
                        return Err(e);
                    }
                }
            }
        };
        let may = guard().allows(kind, bind);
        let may = may.and_then(|()| {
            if keeper.honours(lease) { Ok(()) } else { Err(Error::Denied(not_for_others(bind))) }
        });
        if let Err(e) = may {
            server.stop().await;
            release(lease).await;
            return Err(NotStarted::Server(e));
        }
        server.lease = Some(lease);
        let events = server.sender.clone();
        let changed = move || {
            let _ = events.send(ServerEvent::Reach);
        };
        tokio::spawn(keeper.clone().watch(lease, BLOCK_LOOK, changed));
        Ok(server)
    }
}

/// What a server knows of one client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    /// An address and port while connected; for servers without connections, the address alone.
    pub address: String,
    pub state: PeerState,
    /// The last thing it did.
    pub last: String,
    /// When, in seconds since 1970.
    pub seen: i64,
    /// How many things it has done.
    pub times: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerState {
    Connected,
    /// Was connected.
    Gone,
    /// Asked, and was answered.
    Answered,
    /// Asked, and got no answer.
    Unanswered,
    /// Sent something that wants no answer (syslog).
    Heard,
}

/// The clients a server remembers: the newest first, and only so many.
#[derive(Clone, Default)]
struct Peers(Arc<std::sync::Mutex<Vec<Peer>>>);

impl Peers {
    const MOST: usize = 200;

    fn note(&self, address: String, state: Option<PeerState>, what: Option<String>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut p = match all.iter().position(|p| p.address == address) {
            Some(i) => all.remove(i),
            None => Peer { address, state: PeerState::Heard, last: String::new(), seen: now, times: 0 },
        };
        p.seen = now;
        if let Some(state) = state {
            p.state = state;
        }
        if let Some(what) = what {
            p.last = what;
            p.times = p.times.saturating_add(1);
        }
        all.insert(0, p);
        all.truncate(Self::MOST);
    }
    fn list(&self) -> Vec<Peer> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

/// A server's whole life; dropping it ends the server and every client task.
type Life = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Start a server, or say why not. Needs a running Tokio runtime.
pub async fn start(config: ServerConfig, guard: ServerGuard) -> Result<ServerHandle> {
    guard.check(&config)?;
    if config.password.as_ref().is_some_and(Secret::is_empty) {
        return Err(Error::Invalid("the password is empty".into()));
    }
    if config.kind == ServerKind::Http && config.user.as_deref().is_some_and(|user| user.contains(':')) {
        return Err(Error::Invalid("an HTTP user name cannot contain a colon".into()));
    }
    let root = if config.kind.uses_root() { Root::open(&config.root)? } else { Root::nowhere() };
    let claim = Claim::take(&config, root.path())?;
    let (sender, events) = broadcast::channel(256);
    let config = Arc::new(config);
    let peers = Peers::default();
    let ctx = Ctx {
        root,
        events: sender.clone(),
        config: config.clone(),
        wrong: Arc::default(),
        peers: peers.clone(),
        dhcp: dhcp::Shared::default(),
    };
    let leases = ctx.dhcp.clone();
    let (addr, fingerprint, life) = prepare(&ctx).await?;

    let (stop, mut stopping) = watch::channel(false);
    let (finished, done) = watch::channel(false);
    ctx.emit(ServerEvent::Started { kind: config.kind, addr });
    for warning in config.warnings() {
        ctx.warn(warning);
    }
    tokio::spawn(async move {
        let timer = async {
            match config.auto_stop_secs {
                Some(seconds) => tokio::time::sleep(Duration::from_secs(seconds)).await,
                None => std::future::pending().await,
            }
        };
        // Whichever ends first drops the others.
        tokio::select! {
            () = life => {}
            () = timer => {}
            _ = stopping.wait_for(|stop| *stop) => {}
        }
        ctx.emit(ServerEvent::Stopped);
        // Its folder was spoken for until now.
        drop(claim);
        finished.send_replace(true);
    });
    Ok(ServerHandle { addr, fingerprint, stop, done, sender, peers, leases, lease: None, events })
}

/// Check what this kind of server needs and claim its port.
async fn prepare(ctx: &Ctx) -> Result<(SocketAddr, Option<String>, Life)> {
    let config = &ctx.config;
    let at = SocketAddr::new(config.bind, config.port);
    let busy = |e: std::io::Error| cannot_listen(at, &e, false);
    let mut fingerprint = None;
    let (addr, life): (SocketAddr, Life) = match config.kind {
        ServerKind::Tftp => {
            let socket = UdpSocket::bind(at).await.map_err(busy)?;
            (socket.local_addr()?, Box::pin(tftp::serve(socket, ctx.clone())))
        }
        ServerKind::Dns => {
            let zone = dns::Zone::new(&config.hosts)?;
            let socket = UdpSocket::bind(at).await.map_err(busy)?;
            (socket.local_addr()?, Box::pin(dns::serve(socket, zone, ctx.clone())))
        }
        ServerKind::Ntp => {
            if !NTP_STRATA.contains(&config.stratum) {
                return Err(Error::Invalid(format!(
                    "an NTP stratum is from 1 to 15, not {}",
                    config.stratum
                )));
            }
            let socket = UdpSocket::bind(at).await.map_err(busy)?;
            (socket.local_addr()?, Box::pin(ntp::serve(socket, ctx.clone())))
        }
        ServerKind::Syslog => {
            let socket = UdpSocket::bind(at).await.map_err(busy)?;
            (socket.local_addr()?, Box::pin(syslog::serve(socket, ctx.clone())))
        }
        ServerKind::Dhcp => {
            let Some(range) = config.dhcp.clone() else {
                return Err(Error::Invalid("choose the addresses to hand out".into()));
            };
            range.check()?;
            // It must be one of our own addresses: on another network it would disturb that one.
            if UdpSocket::bind(SocketAddr::from((range.server, 0))).await.is_err() {
                return Err(Error::Invalid(format!("{} isn't an address of this computer", range.server)));
            }
            // Linux only hears everyone's questions when listening everywhere.
            let at = if cfg!(windows) { at } else { SocketAddr::from((Ipv4Addr::UNSPECIFIED, config.port)) };
            let socket = UdpSocket::bind(at).await.map_err(|e| cannot_listen(at, &e, true))?;
            socket.set_broadcast(true)?;
            // Listening everywhere hears every network card: keep to the one on the chosen network.
            #[cfg(target_os = "linux")]
            {
                let routes = tokio::fs::read_to_string("/proc/net/route").await.unwrap_or_default();
                let card = dhcp::card_for(&routes, &range);
                if !card.as_ref().is_some_and(|c| socket.bind_device(Some(c.as_bytes())).is_ok()) {
                    ctx.warn(format!(
                        "DHCP hears every network card here; it answers only devices on {}'s network",
                        range.server
                    ));
                }
            }
            // macOS has no way here to keep to one card: said as Linux says it when it can't.
            #[cfg(target_os = "macos")]
            ctx.warn(format!(
                "DHCP hears every network card here; it answers only devices on {}'s network",
                range.server
            ));
            ctx.dhcp.set_reservations(config.reservations.clone());
            (socket.local_addr()?, Box::pin(dhcp::serve(socket, range, ctx.dhcp.clone(), ctx.clone())))
        }
        ServerKind::Cron => {
            let jobs = parse_crontab(&config.crontab)?;
            let Some(runner) = config.runner.clone() else {
                return Err(Error::Invalid("scheduled commands need something to run them".into()));
            };
            (SocketAddr::new(config.bind, 0), Box::pin(cron::serve(jobs, runner, ctx.clone())))
        }
        ServerKind::Http | ServerKind::Ftp | ServerKind::Iperf | ServerKind::Telnet | ServerKind::Ssh => {
            let needs_password = matches!(config.kind, ServerKind::Telnet | ServerKind::Ssh);
            if needs_password && config.password.is_none() {
                return Err(Error::Invalid(format!("the {} server needs a password", config.kind.name())));
            }
            if config.kind == ServerKind::Telnet && config.shell.is_none() {
                return Err(Error::Invalid("the Telnet server needs a shell to offer".into()));
            }
            let listener = TcpListener::bind(at).await.map_err(busy)?;
            let addr = listener.local_addr()?;
            let ctx = ctx.clone();
            let life: Life = match config.kind {
                ServerKind::Http => Box::pin(serve_tcp(listener, ctx, http::client)),
                ServerKind::Ftp => Box::pin(serve_tcp(listener, ctx, ftp::client)),
                ServerKind::Telnet => Box::pin(serve_tcp(listener, ctx, telnet::client)),
                ServerKind::Ssh => {
                    let host = ssh::Host::new()?;
                    fingerprint = Some(host.fingerprint());
                    let client = move |stream, peer, ctx| ssh::client(host.clone(), stream, peer, ctx);
                    Box::pin(serve_tcp(listener, ctx, client))
                }
                ServerKind::Iperf => Box::pin(serve_tcp(listener, ctx, iperf::client)),
                // Named one by one, never `_`: a new kind must choose its own way here.
                ServerKind::Tftp
                | ServerKind::Dns
                | ServerKind::Dhcp
                | ServerKind::Cron
                | ServerKind::Ntp
                | ServerKind::Syslog => {
                    return Err(Error::Invalid(format!("{} isn't a TCP server", config.kind.name())));
                }
            };
            (addr, life)
        }
    };
    Ok((addr, fingerprint, life))
}

/// `10.0.0.7:5353` becomes `10.0.0.7`; a name such as a device's hardware address stays as it is.
fn without_port(peer: &str) -> String {
    match peer.parse::<SocketAddr>() {
        Ok(a) => a.ip().to_canonical().to_string(),
        Err(_) => peer.to_string(),
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

/// Accept clients until dropped; each gets a task that ends with the server.
async fn serve_tcp<F, Fut>(listener: TcpListener, ctx: Ctx, client: F)
where
    F: Fn(TcpStream, SocketAddr, Ctx) -> Fut,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    let mut clients = JoinSet::new();
    let shares = Shares::default();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            // Each client's place is given back by its task, however that ended.
            Some(_) = clients.join_next() => continue,
        };
        match accepted {
            Ok((_, peer)) if clients.len() >= MAX_CLIENTS => {
                ctx.warn(format!("turned {peer} away: too many clients"));
            }
            Ok((stream, peer)) => {
                let Some(place) = shares.admit(peer.ip()) else {
                    ctx.warn(format!("turned {peer} away: too many clients from that address"));
                    continue;
                };
                ctx.connected(peer, true);
                let task = client(stream, peer, ctx.clone());
                let ctx = ctx.clone();
                clients.spawn(async move {
                    // Dropped when the task ends, even when it panics.
                    let _place = place;
                    if let Err(e) = task.await {
                        ctx.client(peer, format!("disconnected: {e}"));
                    }
                    ctx.connected(peer, false);
                });
            }
            Err(e) => {
                ctx.emit(ServerEvent::Error(format!("could not accept a client: {e}")));
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// How many clients each address (or IPv6 network) has now, so one can't take every place.
#[derive(Clone, Default)]
struct Shares(Arc<Mutex<HashMap<IpAddr, usize>>>);

/// One client's place in its address's share; given back when dropped.
struct Slot {
    shares: Shares,
    /// `None` for this computer, which isn't counted.
    network: Option<IpAddr>,
}

impl Shares {
    /// Count a new client from `ip`, or say it already has its share. Everything on this computer comes
    /// from one address, so only others are held to a share.
    fn admit(&self, ip: IpAddr) -> Option<Slot> {
        if is_loopback(ip) {
            return Some(Slot { shares: self.clone(), network: None });
        }
        let network = network_of(ip);
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let n = all.entry(network).or_insert(0);
        if *n >= PER_ADDRESS {
            return None;
        }
        *n += 1;
        Some(Slot { shares: self.clone(), network: Some(network) })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let Some(network) = self.network else { return };
        let mut all = self.shares.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = all.get_mut(&network) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                all.remove(&network);
            }
        }
    }
}

/// Whom a wrong password counts against. One IPv6 network has more addresses than could ever be counted.
fn network_of(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            std::net::Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).into()
        }
        v4 => v4,
    }
}

/// What every part of a running server shares.
#[derive(Clone)]
struct Ctx {
    config: Arc<ServerConfig>,
    root: Root,
    events: broadcast::Sender<ServerEvent>,
    wrong: Arc<std::sync::Mutex<std::collections::HashMap<IpAddr, (u32, std::time::Instant)>>>,
    peers: Peers,
    dhcp: dhcp::Shared,
}

impl Ctx {
    fn emit(&self, event: ServerEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }

    fn warn(&self, text: impl Into<String>) {
        self.emit(ServerEvent::Warning(text.into()));
    }

    /// Report what a client did. Its own text is made safe to show and cut short.
    fn client(&self, peer: impl ToString, what: impl AsRef<str>) {
        let what = clean(what.as_ref());
        let peer = peer.to_string();
        // Without connections, a client is its address: it asks from another port each time.
        if self.config.kind != ServerKind::Cron {
            let (address, state) = match self.config.kind.has_connections() {
                true => (peer.clone(), None),
                false => (without_port(&peer), Some(PeerState::Answered)),
            };
            self.peers.note(address, state, Some(what.clone()));
        }
        self.emit(ServerEvent::Client { peer, what });
    }
    /// Tell the log what a client did, without counting it among its clients again (after [`Ctx::asked`]).
    fn tell(&self, peer: impl ToString, what: &str) {
        self.emit(ServerEvent::Client { peer: peer.to_string(), what: clean_to(what, MAX_TOLD) });
    }
    /// A question that was answered or not, or a message that wants no answer, without telling the log
    /// about each one.
    fn asked(&self, peer: SocketAddr, what: &str, state: PeerState) {
        self.peers.note(peer.ip().to_canonical().to_string(), Some(state), Some(clean(what)));
    }
    fn connected(&self, peer: SocketAddr, on: bool) {
        let (state, what) = if on { (PeerState::Connected, "connected") } else { (PeerState::Gone, "left") };
        self.peers.note(peer.to_string(), Some(state), Some(what.into()));
    }

    fn writable(&self) -> Result<()> {
        match self.config.read_only {
            true => Err(Error::Denied("this server is read-only".into())),
            false => Ok(()),
        }
    }

    /// Check a user name and password without showing, through timing, how much of them matched.
    fn login_ok(&self, peer: SocketAddr, user: &str, password: &str) -> bool {
        let now = std::time::Instant::now();
        let ip = network_of(peer.ip());
        let mut wrong = self.wrong.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        wrong.retain(|_, (_, at)| now.duration_since(*at) < WRONG_WAIT);
        if wrong.get(&ip).is_some_and(|(n, _)| *n >= MAX_WRONG) {
            return false;
        }
        let ok = self.matches(user, password);
        if ok {
            wrong.remove(&ip);
        } else {
            let seen = wrong.entry(ip).or_insert((0, now));
            *seen = (seen.0.saturating_add(1), now);
        }
        ok
    }

    fn matches(&self, user: &str, password: &str) -> bool {
        let user_ok = self.config.user.as_deref().is_none_or(|wanted| same(wanted, user));
        let password_ok = self.config.password.as_ref().is_none_or(|wanted| same(wanted.expose(), password));
        user_ok & password_ok
    }
}

/// How much of what a client said is kept with it.
const MAX_SAID: usize = 300;
/// How much of it the log is told (a device's whole log line).
const MAX_TOLD: usize = 2000;

/// Text from a client on the network, made safe to show: control characters become `?`, and nothing that
/// hides or turns text around is kept. Cut short.
fn clean(text: &str) -> String {
    clean_to(text, MAX_SAID)
}

fn clean_to(text: &str, most: usize) -> String {
    text.chars()
        .filter(|c| !crate::session::is_deceptive(*c))
        .map(|c| if c.is_control() { '?' } else { c })
        .take(most)
        .collect()
}

/// Constant-time equality: compares digests, so not even the length shows.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    let difference = a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(difference) == 0
}

/// One running server's folder, and what it lets happen there.
struct Use {
    id: u64,
    kind: ServerKind,
    root: PathBuf,
    /// Others can put files there.
    changes_files: bool,
    /// Commands start there.
    runs_commands: bool,
}

/// The folders of every running server in this process.
static IN_USE: Mutex<Vec<Use>> = Mutex::new(Vec::new());

/// A server's hold on its folder: a server that runs commands there (Cron, or a shell) must not share it
/// with one that lets others change files, or anyone could leave a program behind that the next command
/// picks up. Let go when dropped.
struct Claim(Option<u64>);

impl Claim {
    fn take(config: &ServerConfig, root: &Path) -> Result<Self> {
        if root.as_os_str().is_empty() {
            return Ok(Self(None));
        }
        let changes_files = !config.read_only
            && matches!(config.kind, ServerKind::Http | ServerKind::Ftp | ServerKind::Tftp | ServerKind::Ssh);
        let runs_commands = config.kind == ServerKind::Cron || config.shell.is_some();
        if !changes_files && !runs_commands {
            return Ok(Self(None));
        }
        let mut all = IN_USE.lock().unwrap_or_else(PoisonError::into_inner);
        let overlaps = |other: &Path| other.starts_with(root) || root.starts_with(other);
        let clash = all.iter().find(|u| {
            overlaps(&u.root) && ((runs_commands && u.changes_files) || (changes_files && u.runs_commands))
        });
        if let Some(other) = clash {
            let (runner, writer) = if runs_commands && other.changes_files {
                (config.kind, other.kind)
            } else {
                (other.kind, config.kind)
            };
            return Err(Error::Denied(format!(
                "{} runs commands in {}, and the {} server lets others change files there: they could leave a \
                 program behind that a command then runs. Use another folder, or make the {} server read-only",
                runner.name(),
                root.display(),
                writer.name(),
                writer.name()
            )));
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        all.push(Use { id, kind: config.kind, root: root.to_path_buf(), changes_files, runs_commands });
        Ok(Self(Some(id)))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            IN_USE.lock().unwrap_or_else(PoisonError::into_inner).retain(|u| u.id != id);
        }
    }
}

/// How often one address (or IPv6 network) may ask, so a server can't be used to flood someone else
/// with answers to questions sent in their name.
struct Rate {
    /// Questions per second, kept up over time.
    per_second: u64,
    /// How many may come at once.
    burst: u64,
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Seen {
    /// Thousandths of a question each address has left, and when that was worked out.
    left: HashMap<IpAddr, (u64, Instant)>,
    /// When the addresses refilled to the full were last forgotten.
    swept: Option<Instant>,
}

impl Rate {
    /// Addresses remembered at once; past that those refilled to the full are forgotten.
    const MOST: usize = 4096;

    fn new(per_second: u64, burst: u64) -> Self {
        Self { per_second, burst, seen: Mutex::default() }
    }

    /// Whether this question may be answered now.
    fn allow(&self, ip: IpAddr, now: Instant) -> bool {
        let full = self.burst.saturating_mul(1000);
        let network = network_of(ip);
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let Seen { left, swept } = &mut *seen;
        if left.len() >= Self::MOST && !left.contains_key(&network) {
            let refill = Duration::from_millis(self.burst.saturating_mul(1000) / self.per_second.max(1));
            // A flood of new addresses must not sweep the whole table for each one: once a refill at most.
            if swept.is_some_and(|at| now.saturating_duration_since(at) < refill) {
                return false;
            }
            *swept = Some(now);
            left.retain(|_, (_, at)| now.saturating_duration_since(*at) < refill);
            if left.len() >= Self::MOST {
                return false;
            }
        }
        let (tokens, at) = left.entry(network).or_insert((full, now));
        let earned = u64::try_from(now.saturating_duration_since(*at).as_millis())
            .unwrap_or(u64::MAX)
            .saturating_mul(self.per_second);
        *tokens = tokens.saturating_add(earned).min(full);
        *at = now;
        match tokens.checked_sub(1000) {
            Some(rest) => {
                *tokens = rest;
                true
            }
            None => false,
        }
    }
}

/// Why a port can't be listened on, in words a person can act on. `fixed` when the port can't be changed.
pub(crate) fn cannot_listen(at: SocketAddr, e: &std::io::Error, fixed: bool) -> Error {
    use std::io::ErrorKind;
    let port = at.port();
    let text = match e.kind() {
        ErrorKind::AddrInUse => format!("port {port} is already in use by another program"),
        ErrorKind::AddrNotAvailable => format!("{} isn't an address of this computer", at.ip()),
        // macOS has neither command below: there only another port helps.
        ErrorKind::PermissionDenied if cfg!(target_os = "macos") && port < 1024 => {
            let other = if fixed { "" } else { ". Choose a port above 1023" };
            format!("only the system may listen on ports below 1024 such as {port}{other}")
        }
        ErrorKind::PermissionDenied if cfg!(not(windows)) && port < 1024 => {
            let program = std::env::current_exe()
                .ok()
                .map_or_else(|| "/usr/bin/shellglow".to_string(), |p| p.display().to_string());
            let other = if fixed { String::new() } else { ", or choose a port above 1023".to_string() };
            format!(
                "only the system may listen on ports below 1024 such as {port}. Allow this program once with \
                 `sudo setcap cap_net_bind_service=+ep {program}`, or allow every program with \
                 `sudo sysctl net.ipv4.ip_unprivileged_port_start={port}`{other}"
            )
        }
        ErrorKind::PermissionDenied if fixed => {
            format!("the system or another program keeps port {port} for itself")
        }
        ErrorKind::PermissionDenied => {
            format!("the system or another program keeps port {port} for itself; choose another port")
        }
        _ => format!("{e}"),
    };
    Error::Connect(format!("can't listen on {at}: {text}"))
}

/// Wait for `work`, but not forever: a silent client must not hold a slot.
async fn within<T>(limit: Duration, work: impl Future<Output = std::io::Result<T>>) -> Result<T> {
    match tokio::time::timeout(limit, work).await {
        Ok(done) => Ok(done?),
        Err(_) => Err(Error::Connect("timed out".into())),
    }
}
