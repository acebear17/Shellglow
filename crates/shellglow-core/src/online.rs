// SPDX-License-Identifier: GPL-3.0-only
//! Whether saved hosts answer (ADR 0028): what one check found, and a state that settles before it changes.
//!
//! A check is one TCP connection to the port the host is reached on: the name is looked up, then each address
//! is tried until one answers. Nothing is sent and nobody signs in; the connection is closed at once. A session
//! that becomes ready is proof too. A host is **online** after one answer, and **offline** only after
//! [`FAILS`] checks in a row failed over at least [`SPAN`], so one lost packet never greys it out. Until a
//! host is first checked it is **unknown**. Checks that say nothing about the host (this computer has no
//! network, a name server that doesn't answer) change nothing. Times are the injected clock's monotonic time.

use crate::fs::BoxFuture;
use crate::model::{Host, Id, Options, Protocol};
use std::collections::{HashMap, HashSet};
use std::io;
use std::time::Duration;

/// Failed checks in a row before a host is offline.
pub const FAILS: u32 = 3;
/// The least time from the first of those failures to the one that makes the host offline.
pub const SPAN: Duration = Duration::from_secs(60);
/// Between checks of a host that answers.
pub const EVERY: Duration = Duration::from_secs(120);
/// Between checks while a failure is being confirmed.
pub const CONFIRM: Duration = Duration::from_secs(30);
/// The first wait between checks of an offline host; it doubles up to [`LONGEST`].
pub const OFFLINE_FIRST: Duration = Duration::from_secs(60);
/// The longest wait between checks of an offline host.
pub const LONGEST: Duration = Duration::from_secs(600);
/// Longest wait for one check (the name, then each address).
pub const LIMIT: Duration = Duration::from_secs(5);
/// Checks running at once.
pub const AT_ONCE: usize = 4;
/// Checks started at most each time [`Board::due`] is asked (every 20 seconds).
pub const BATCH: usize = 16;

/// What is known about whether a host answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// Not checked yet, or not settled since it was.
    #[default]
    Unknown,
    Online,
    Offline,
}

/// What one check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Something answered on the port.
    Answered,
    /// The host turned the connection away: nothing listens on the port.
    Refused,
    /// Nothing answered in time.
    Silent,
    /// The name isn't known.
    NoName,
    /// There is no way to the host from here.
    NoRoute,
    /// The check couldn't be made: says nothing about the host.
    Unsure,
}

impl Found {
    /// `Some(true)` for an answer, `Some(false)` for a failure, `None` when it says nothing about the host.
    #[must_use]
    pub fn answered(self) -> Option<bool> {
        match self {
            Self::Answered => Some(true),
            Self::Refused | Self::Silent | Self::NoName | Self::NoRoute => Some(false),
            Self::Unsure => None,
        }
    }
}

/// A failed connection, by what the system said.
#[must_use]
pub fn classify(e: &io::Error) -> Found {
    use io::ErrorKind as K;
    match e.kind() {
        K::ConnectionRefused | K::ConnectionReset | K::ConnectionAborted => Found::Refused,
        K::TimedOut => Found::Silent,
        K::HostUnreachable => Found::NoRoute,
        // No network here (or no way out of it), out of ports, not allowed: about this computer, not the host.
        _ => Found::Unsure,
    }
}

/// A failed name lookup, by the system's code and words. Only a name the name server says doesn't exist
/// counts; a name server that can't be reached says nothing about the host.
#[must_use]
pub fn classify_lookup(code: Option<i32>, words: &str) -> Found {
    // Windows: WSAHOST_NOT_FOUND and WSANO_DATA; WSATRY_AGAIN is a name server that didn't answer.
    if matches!(code, Some(11001 | 11004)) {
        return Found::NoName;
    }
    let w = words.to_ascii_lowercase();
    let gone =
        ["name or service not known", "no address associated", "nodename nor servname", "no such host"];
    if gone.iter().any(|g| w.contains(g)) { Found::NoName } else { Found::Unsure }
}

/// Where a host is checked: its address and port. None for what is never checked: serial ports, this
/// computer's shells, WSL, files and web pages, S3, XDMCP (not TCP), hosts reached through another host
/// or a proxy (checking those would mean signing in to it), and addresses that aren't plain names.
#[must_use]
pub fn target(h: &Host, o: &Options) -> Option<(String, u16)> {
    use Protocol as P;
    if !matches!(h.protocol, P::Ssh | P::Mosh | P::Telnet | P::Rlogin | P::Sftp | P::Ftp | P::Vnc | P::Rdp) {
        return None;
    }
    if o.jump.as_ref().is_some_and(|j| !j.is_empty()) || o.proxy.is_some() {
        return None;
    }
    let address = h.address.trim();
    if !crate::hosts::is_host_name(address) {
        return None;
    }
    let port = o.port.unwrap_or_else(|| h.protocol.default_port());
    (port != 0).then(|| (address.to_string(), port))
}

/// Whether a host on this computer can be opened: a local shell or a WSL system is online when its program
/// (or WSL system) is found, offline when not. Nothing goes over the network. `None` for every other kind,
/// which [`target`] checks, or not at all. `shells` are the shells found (`session::local::shells`), `wsl`
/// the WSL systems installed, and `found` whether a program named by its path or name is there.
#[must_use]
pub fn local_reach(
    h: &Host,
    shells: &[crate::session::local::Program],
    wsl: &[String],
    found: &dyn Fn(&str) -> bool,
) -> Option<Reach> {
    let address = h.address.trim();
    let there = match h.protocol {
        Protocol::Shell if address.is_empty() => !shells.is_empty(),
        Protocol::Shell => shells.iter().any(|s| s.answers_to(address)) || found(address),
        // The plain "WSL" shell, or one system by its name.
        Protocol::Wsl if address.is_empty() => shells.iter().any(|s| s.label == "WSL"),
        Protocol::Wsl => wsl.iter().any(|n| n.eq_ignore_ascii_case(address)),
        _ => return None,
    };
    Some(if there { Reach::Online } else { Reach::Offline })
}

/// The programs saved local shells name, to look for on this computer. One on another computer's share is left
/// out: looking for it would sign in to that computer.
pub fn local_programs(hosts: &[Host]) -> HashSet<String> {
    hosts
        .iter()
        .filter(|h| h.protocol == Protocol::Shell)
        .map(|h| h.address.trim().to_string())
        .filter(|a| !a.is_empty() && !crate::import::is_elsewhere(a))
        .collect()
}

/// One host's checks so far.
#[derive(Clone, Debug)]
struct Watch {
    reach: Reach,
    /// Failed checks in a row, and when the first of them was.
    fails: u32,
    first_fail: Option<Duration>,
    /// What the last telling check found, and when (seconds since 1970).
    last: Option<(Found, i64)>,
    /// When the next check is due.
    next: Duration,
}

/// What is shown about a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub reach: Reach,
    /// What the last telling check found, and when (seconds since 1970).
    pub last: Option<(Found, i64)>,
    /// The last check failed but the host isn't called offline yet.
    pub doubt: bool,
}

/// Every checked host. Pure: the time (the clock's monotonic time) is always given.
#[derive(Default)]
pub struct Board {
    watches: HashMap<Id, Watch>,
    busy: HashSet<Id>,
    /// Earliest `next` across all watched hosts when every target id is watched and none are due yet.
    next_due: Option<Duration>,
}

impl Board {
    /// What is shown about a host; none until it is checked.
    #[must_use]
    pub fn seen(&self, id: &str) -> Option<Seen> {
        self.watches.get(id).map(|w| Seen { reach: w.reach, last: w.last, doubt: w.fails > 0 })
    }
    /// Forget hosts that aren't checked any more. Whether anything was forgotten.
    pub fn keep(&mut self, ids: &HashSet<Id>) -> bool {
        self.keep_if(|id| ids.contains(id))
    }
    /// Forget hosts for which `keep` returns false. Whether anything was forgotten.
    pub fn keep_if(&mut self, keep: impl Fn(&str) -> bool) -> bool {
        self.next_due = None;
        let before = self.watches.len();
        self.watches.retain(|id, _| keep(id));
        before != self.watches.len()
    }
    /// Clear cached earliest-due time when the set of target ids changes.
    pub fn invalidate_due(&mut self) {
        self.next_due = None;
    }
    /// Forget everything. Whether there was anything.
    pub fn clear(&mut self) -> bool {
        self.next_due = None;
        let had = !self.watches.is_empty();
        self.watches.clear();
        had
    }
    /// Which of these hosts to check now: at most `most`, the longest overdue first, none already being
    /// checked. They are marked busy until [`Board::record`] or [`Board::drop_busy`].
    pub fn due(&mut self, ids: &[Id], now: Duration, most: usize) -> Vec<Id> {
        if self.busy.is_empty() && self.watches.len() == ids.len() && self.next_due.is_some_and(|at| now < at)
        {
            return Vec::new();
        }
        let mut due: Vec<(Option<Duration>, &Id)> = Vec::new();
        let mut all_watched = true;
        let mut min_next: Option<Duration> = None;
        for id in ids {
            if self.busy.contains(id) {
                all_watched = false;
                continue;
            }
            match self.watches.get(id) {
                None => {
                    all_watched = false;
                    due.push((None, id));
                }
                Some(w) if w.next <= now => {
                    due.push((Some(w.next), id));
                }
                Some(w) => {
                    min_next = Some(min_next.map_or(w.next, |m| m.min(w.next)));
                }
            }
        }
        if due.is_empty() {
            self.next_due = if all_watched && self.watches.len() == ids.len() { min_next } else { None };
            return Vec::new();
        }
        self.next_due = None;
        // Never checked comes first, then the longest overdue.
        if due.len() > most {
            due.select_nth_unstable_by_key(most, |(at, _)| *at);
            due.truncate(most);
        }
        due.sort_by_key(|(at, _)| *at);
        let out: Vec<Id> = due.into_iter().map(|(_, id)| id.clone()).collect();
        self.busy.extend(out.iter().cloned());
        out
    }
    /// Mark one host as being checked, unless it is already. Whether it was free.
    pub fn take(&mut self, id: &str) -> bool {
        self.next_due = None;
        self.busy.insert(id.to_string())
    }
    /// A check that won't finish (no room, no network task).
    pub fn drop_busy(&mut self, id: &str) {
        self.next_due = None;
        self.busy.remove(id);
    }
    /// What a check found. Whether what is shown changed.
    pub fn record(&mut self, id: &str, found: Found, now: Duration, wall: i64) -> bool {
        self.next_due = None;
        self.busy.remove(id);
        let before = self.seen(id);
        let w = self.watches.entry(id.to_string()).or_insert_with(|| Watch {
            reach: Reach::Unknown,
            fails: 0,
            first_fail: None,
            last: None,
            next: now,
        });
        match found.answered() {
            Some(true) => {
                w.reach = Reach::Online;
                w.fails = 0;
                w.first_fail = None;
                w.last = Some((found, wall));
                w.next = now + EVERY;
            }
            Some(false) => {
                w.fails = w.fails.saturating_add(1);
                let first = *w.first_fail.get_or_insert(now);
                w.last = Some((found, wall));
                if w.fails >= FAILS && now.saturating_sub(first) >= SPAN {
                    w.reach = Reach::Offline;
                }
                w.next = now
                    + if w.reach == Reach::Offline {
                        // Each check of an offline host waits twice as long as the one before.
                        let extra = w.fails.saturating_sub(FAILS).min(8);
                        OFFLINE_FIRST.saturating_mul(1 << extra).min(LONGEST)
                    } else {
                        CONFIRM
                    };
            }
            // Nothing learnt: try again later, as if it had answered.
            None => w.next = now + EVERY,
        }
        before != self.seen(id)
    }
}

/// Makes one check. Injected, so tests never touch a real network.
pub trait Knock: Send + Sync {
    fn knock<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, Found>;
}

/// Most name lookups left running at once. A lookup can't be stopped once started (the system does it on a
/// thread of its own), so one that outlasts [`LIMIT`] still holds its place until it ends.
pub const LOOKUPS: usize = 8;

/// The names being looked up now: a name is never looked up twice at once, nor more than [`LOOKUPS`] in all,
/// so a name server that never answers can't pile up threads.
struct Lookups {
    names: std::sync::Mutex<std::collections::BTreeSet<String>>,
    most: usize,
}

/// A name being looked up; it is free again when this is let go.
struct Looking<'a> {
    of: &'a Lookups,
    name: String,
}

impl Lookups {
    const fn new(most: usize) -> Self {
        Self { names: std::sync::Mutex::new(std::collections::BTreeSet::new()), most }
    }
    /// Room to look `name` up, unless it is being looked up already or there are too many running.
    fn begin(&self, name: &str) -> Option<Looking<'_>> {
        let mut names = crate::live::lock(&self.names);
        if names.len() >= self.most || names.contains(name) {
            return None;
        }
        names.insert(name.to_string());
        Some(Looking { of: self, name: name.to_string() })
    }
}

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        crate::live::lock(&self.of.names).remove(&self.name);
    }
}

static LOOKING: Lookups = Lookups::new(LOOKUPS);

/// The real network.
pub struct Tcp;

impl Knock for Tcp {
    fn knock<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, Found> {
        Box::pin(async move {
            let started = tokio::time::Instant::now();
            let host = host.trim_matches(['[', ']']);
            let addresses: Vec<std::net::SocketAddr> = match host.parse::<std::net::IpAddr>() {
                // An address needs no lookup.
                Ok(ip) => vec![std::net::SocketAddr::new(ip, port)],
                Err(_) => {
                    // The same name still being looked up from before, or too many lookups: nothing learnt.
                    let Some(looking) = LOOKING.begin(host) else { return Found::Unsure };
                    let name = host.to_string();
                    let lookup = tokio::task::spawn_blocking(move || {
                        // Held until the lookup really ends, however long after the check gave up.
                        let _looking = looking;
                        std::net::ToSocketAddrs::to_socket_addrs(&(name.as_str(), port))
                            .map(|a| a.take(4).collect::<Vec<_>>())
                    });
                    match tokio::time::timeout(LIMIT, lookup).await {
                        // A slow name server says nothing about the host.
                        Err(_) | Ok(Err(_)) => return Found::Unsure,
                        Ok(Ok(Err(e))) => return classify_lookup(e.raw_os_error(), &e.to_string()),
                        Ok(Ok(Ok(a))) => a,
                    }
                }
            };
            if addresses.is_empty() {
                return Found::NoName;
            }
            // The most telling failure among the addresses, when none answers.
            let mut found = Found::Unsure;
            for a in addresses {
                let left = LIMIT.saturating_sub(started.elapsed());
                if left.is_zero() {
                    found = worse(found, Found::Silent);
                    break;
                }
                match tokio::time::timeout(left, tokio::net::TcpStream::connect(a)).await {
                    Ok(Ok(_)) => return Found::Answered,
                    Ok(Err(e)) => found = worse(found, classify(&e)),
                    Err(_) => found = worse(found, Found::Silent),
                }
            }
            found
        })
    }
}

/// Of two failures, the one that says more about the host.
fn worse(a: Found, b: Found) -> Found {
    let rank = |f: Found| match f {
        Found::Refused => 4,
        Found::Silent => 3,
        Found::NoRoute => 2,
        Found::NoName => 1,
        Found::Answered | Found::Unsure => 0,
    };
    if rank(b) > rank(a) { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Duration, secs: u64) -> Duration {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_name_is_looked_up_once_at_a_time_and_only_so_many_at_once() {
        let l = Lookups::new(2);
        let a = l.begin("a.example");
        assert!(a.is_some());
        assert!(l.begin("a.example").is_none(), "still being looked up");
        let b = l.begin("b.example");
        assert!(b.is_some());
        assert!(l.begin("c.example").is_none(), "too many at once");
        drop(a);
        assert!(l.begin("a.example").is_some(), "free again once it ended");
        drop(b);
    }

    #[test]
    fn unknown_until_checked_and_online_after_one_answer() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        assert_eq!(b.seen("h"), None);
        assert!(b.record("h", Found::Answered, t, 100));
        let s = b.seen("h").unwrap();
        assert_eq!((s.reach, s.last, s.doubt), (Reach::Online, Some((Found::Answered, 100)), false));
    }

    #[test]
    fn offline_only_after_enough_failures_over_enough_time() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        b.record("h", Found::Answered, t, 0);
        // Failures in quick succession: still online, but in doubt.
        for s in [1, 2, 3, 4, 5] {
            b.record("h", Found::Silent, at(t, s), 0);
        }
        let s = b.seen("h").unwrap();
        assert_eq!((s.reach, s.doubt), (Reach::Online, true));
        // The span from the first failure is reached: now it is offline.
        b.record("h", Found::Silent, at(t, 61), 0);
        assert_eq!(b.seen("h").unwrap().reach, Reach::Offline);
        // Long enough but too few: not offline.
        let mut c = Board::default();
        c.record("h", Found::Refused, t, 0);
        c.record("h", Found::Refused, at(t, 200), 0);
        assert_eq!(c.seen("h").unwrap().reach, Reach::Unknown);
        c.record("h", Found::Refused, at(t, 201), 0);
        assert_eq!(c.seen("h").unwrap().reach, Reach::Offline);
    }

    #[test]
    fn one_answer_ends_offline_and_restarts_the_count() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        for s in [0, 30, 60] {
            b.record("h", Found::NoRoute, at(t, s), 0);
        }
        assert_eq!(b.seen("h").unwrap().reach, Reach::Offline);
        assert!(b.record("h", Found::Answered, at(t, 90), 9));
        assert_eq!(b.seen("h").unwrap().reach, Reach::Online);
        // The old failures don't count any more.
        b.record("h", Found::Silent, at(t, 100), 0);
        b.record("h", Found::Silent, at(t, 200), 0);
        assert_eq!(b.seen("h").unwrap().reach, Reach::Online);
    }

    #[test]
    fn a_check_that_says_nothing_changes_nothing() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        b.record("h", Found::Silent, t, 5);
        b.record("h", Found::Silent, at(t, 30), 6);
        assert!(!b.record("h", Found::Unsure, at(t, 50), 7));
        // The failures before it still count.
        b.record("h", Found::Silent, at(t, 60), 8);
        let s = b.seen("h").unwrap();
        assert_eq!((s.reach, s.last), (Reach::Offline, Some((Found::Silent, 8))));
    }

    #[test]
    fn checks_back_off_while_offline_and_come_again_when_due() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        let ids = vec!["h".to_string()];
        assert_eq!(b.due(&ids, t, 9), ids, "never checked is due at once");
        assert!(b.due(&ids, t, 9).is_empty(), "not twice at once");
        b.record("h", Found::Answered, t, 0);
        assert!(b.due(&ids, at(t, 119), 9).is_empty());
        assert_eq!(b.due(&ids, at(t, 120), 9), ids);
        b.record("h", Found::Silent, at(t, 120), 0);
        assert!(b.due(&ids, at(t, 149), 9).is_empty());
        assert_eq!(b.due(&ids, at(t, 150), 9), ids, "a failure is confirmed sooner");
        b.record("h", Found::Silent, at(t, 150), 0);
        b.record("h", Found::Silent, at(t, 180), 0);
        assert_eq!(b.seen("h").unwrap().reach, Reach::Offline);
        // 60 s, then 120 s, then 240 s... up to 10 minutes.
        assert!(b.due(&ids, at(t, 239), 9).is_empty());
        b.due(&ids, at(t, 240), 9);
        b.record("h", Found::Silent, at(t, 240), 0);
        assert!(b.due(&ids, at(t, 359), 9).is_empty());
        assert_eq!(b.due(&ids, at(t, 360), 9), ids);
        for _ in 0..20 {
            b.record("h", Found::Silent, at(t, 360), 0);
        }
        assert!(b.due(&ids, at(t, 959), 9).is_empty());
        assert_eq!(b.due(&ids, at(t, 960), 9), ids);
    }

    #[test]
    fn a_round_takes_the_longest_waiting_first_and_no_more_than_asked() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        b.record("a", Found::Answered, t, 0);
        b.record("b", Found::Answered, at(t, 10), 0);
        let ids: Vec<Id> = ["b", "a", "new"].map(String::from).to_vec();
        assert_eq!(b.due(&ids, at(t, 500), 2), ["new", "a"]);
        assert_eq!(b.due(&ids, at(t, 500), 2), ["b"]);
        b.drop_busy("b");
        assert!(b.take("b") && !b.take("b"));
    }

    #[test]
    fn forgotten_hosts_go() {
        let mut b = Board::default();
        let t = Duration::from_secs(1000);
        b.record("a", Found::Answered, t, 0);
        b.record("b", Found::Answered, t, 0);
        assert!(b.keep(&["a".to_string()].into()));
        assert!(b.seen("b").is_none() && b.seen("a").is_some());
        assert!(b.clear() && !b.clear());
    }

    #[test]
    fn failures_are_told_apart() {
        let e = |k| io::Error::from(k);
        assert_eq!(classify(&e(io::ErrorKind::ConnectionRefused)), Found::Refused);
        assert_eq!(classify(&e(io::ErrorKind::TimedOut)), Found::Silent);
        assert_eq!(classify(&e(io::ErrorKind::HostUnreachable)), Found::NoRoute);
        // No route out of this computer says nothing about the host.
        assert_eq!(classify(&e(io::ErrorKind::NetworkUnreachable)), Found::Unsure);
        assert_eq!(classify(&e(io::ErrorKind::NetworkDown)), Found::Unsure);
        assert_eq!(classify(&e(io::ErrorKind::PermissionDenied)), Found::Unsure);
        assert_eq!(classify_lookup(Some(11001), "No such host is known."), Found::NoName);
        assert_eq!(classify_lookup(Some(11002), "temporary"), Found::Unsure);
        let unix = "failed to lookup address information: Name or service not known";
        assert_eq!(classify_lookup(None, unix), Found::NoName);
        let later = "failed to lookup address information: Temporary failure in name resolution";
        assert_eq!(classify_lookup(None, later), Found::Unsure);
        assert_eq!(Found::Unsure.answered(), None);
        assert_eq!(Found::NoName.answered(), Some(false));
        assert_eq!(worse(Found::Silent, Found::Refused), Found::Refused);
        assert_eq!(worse(Found::Refused, Found::NoRoute), Found::Refused);
    }

    #[test]
    fn this_computer_s_shells_and_wsl_systems_are_online_when_their_program_is_there() {
        use crate::session::local::Program;
        let host =
            |p: Protocol, address: &str| Host { protocol: p, address: address.into(), ..Host::default() };
        let shell = |label: &str, path: &str| Program {
            label: label.into(),
            path: path.into(),
            ..Program::default()
        };
        let shells = [shell("PowerShell", "powershell.exe"), shell("WSL", "wsl.exe")];
        let wsl = ["Ubuntu".to_string()];
        let found = |p: &str| p == "C:/tools/nu.exe";
        let reach = |h: &Host| local_reach(h, &shells, &wsl, &found);
        assert_eq!(reach(&host(Protocol::Shell, "")), Some(Reach::Online));
        assert_eq!(reach(&host(Protocol::Shell, "PowerShell")), Some(Reach::Online));
        assert_eq!(reach(&host(Protocol::Shell, "powershell.exe")), Some(Reach::Online));
        assert_eq!(reach(&host(Protocol::Shell, "C:/tools/nu.exe")), Some(Reach::Online));
        assert_eq!(reach(&host(Protocol::Shell, "fish")), Some(Reach::Offline), "not on this computer");
        assert_eq!(reach(&host(Protocol::Wsl, "ubuntu")), Some(Reach::Online));
        assert_eq!(reach(&host(Protocol::Wsl, "")), Some(Reach::Online));
        assert_eq!(reach(&host(Protocol::Wsl, "Debian")), Some(Reach::Offline));
        // Without WSL at all, nothing of it opens.
        assert_eq!(local_reach(&host(Protocol::Wsl, ""), &shells[..1], &[], &found), Some(Reach::Offline));
        assert_eq!(local_reach(&host(Protocol::Shell, ""), &[], &[], &found), Some(Reach::Offline));
        // The programs looked for: those local shells name, never one on another computer's share.
        let saved = [
            host(Protocol::Shell, " C:/tools/nu.exe "),
            host(Protocol::Shell, ""),
            host(Protocol::Shell, r"\\server\share\x.exe"),
            host(Protocol::Shell, "//server/share/x"),
            host(Protocol::Wsl, "Ubuntu"),
            host(Protocol::Ssh, "pwsh"),
        ];
        assert_eq!(local_programs(&saved), ["C:/tools/nu.exe".to_string()].into());
        // Everything else is checked over the network, or not at all.
        for p in [Protocol::Ssh, Protocol::Serial, Protocol::Rdp, Protocol::Browser] {
            assert_eq!(reach(&host(p, "PowerShell")), None, "{p:?}");
        }
    }

    #[test]
    fn only_hosts_reached_directly_over_tcp_are_checked() {
        let host =
            |p: Protocol, address: &str| Host { protocol: p, address: address.into(), ..Host::default() };
        let o = Options::default();
        assert_eq!(target(&host(Protocol::Ssh, "web1"), &o), Some(("web1".into(), 22)));
        assert_eq!(target(&host(Protocol::Rdp, " 10.0.0.5 "), &o), Some(("10.0.0.5".into(), 3389)));
        let own = Options { port: Some(2222), ..Options::default() };
        assert_eq!(target(&host(Protocol::Ssh, "web1"), &own), Some(("web1".into(), 2222)));
        for p in [
            Protocol::Serial,
            Protocol::Shell,
            Protocol::Wsl,
            Protocol::File,
            Protocol::Browser,
            Protocol::S3,
            Protocol::WebDav,
            Protocol::AzureBlob,
            Protocol::Gcs,
            Protocol::Xdmcp,
        ] {
            // Not even with a port of its own.
            assert_eq!(target(&host(p, "web1"), &o), None, "{p:?}");
            assert_eq!(target(&host(p, "web1"), &own), None, "{p:?} with a port");
        }
        let jump = Options { jump: Some(vec!["bastion".into()]), ..Options::default() };
        assert_eq!(target(&host(Protocol::Ssh, "web1"), &jump), None);
        let proxy =
            Options { proxy: Some(crate::model::Proxy::Command { command: "x".into() }), ..o.clone() };
        assert_eq!(target(&host(Protocol::Ssh, "web1"), &proxy), None);
        assert_eq!(target(&host(Protocol::Ssh, ""), &o), None);
        assert_eq!(target(&host(Protocol::Ssh, "a;b"), &o), None);
        let none = Options { port: Some(0), ..Options::default() };
        assert_eq!(target(&host(Protocol::Ssh, "web1"), &none), None);
    }

    #[tokio::test]
    async fn the_real_check_tells_an_answer_from_a_refusal() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        assert_eq!(Tcp.knock("127.0.0.1", port).await, Found::Answered);
        drop(l);
        assert_eq!(Tcp.knock("127.0.0.1", port).await, Found::Refused);
    }
}
