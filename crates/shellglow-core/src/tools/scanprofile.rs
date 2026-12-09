// SPDX-License-Identifier: GPL-3.0-only
//! The kinds of network scan: a ping scan that only finds who is there, and fast, regular and intense scans
//! that also try ports. Everything uses ordinary connections and the system's `ping`, never raw sockets
//! (ADR 0030).

use super::netscan::{ArpTable, Echo, FoundHost, SweepEvent, SweepOptions, sweep_with};
use super::portscan::{PortState, probe, service_name};
use super::{Cancel, in_parallel, topports};
use crate::{Error, Result};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::mpsc::UnboundedSender;

/// A kind of network scan, in the order they are offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// Who is there, and nothing else.
    Ping,
    /// The 100 most useful TCP ports, quickly.
    Fast,
    /// 1000 TCP ports at a normal pace.
    #[default]
    Regular,
    /// Every TCP port, common UDP ports, what answers on each open port, and a guess at the system.
    Intense,
}

impl Profile {
    /// Every kind, in the order the person sees them.
    pub const ALL: [Profile; 4] = [Profile::Ping, Profile::Fast, Profile::Regular, Profile::Intense];

    /// The name a front end passes in.
    pub fn id(self) -> &'static str {
        match self {
            Profile::Ping => "ping",
            Profile::Fast => "fast",
            Profile::Regular => "regular",
            Profile::Intense => "intense",
        }
    }

    /// Read a name given by [`Profile::id`]; nothing means [`Profile::Regular`].
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self::default());
        }
        Self::ALL
            .into_iter()
            .find(|p| p.id().eq_ignore_ascii_case(text))
            .ok_or_else(|| Error::Invalid(format!("\"{text}\" is not a kind of scan")))
    }

    /// Whether it can take a long time, so the person is warned before starting it.
    pub fn is_slow(self) -> bool {
        self == Profile::Intense
    }

    fn title(self) -> &'static str {
        match self {
            Profile::Ping => "Ping scan",
            Profile::Fast => "Fast scan",
            Profile::Regular => "Regular scan",
            Profile::Intense => "Intense scan",
        }
    }
}

/// What a kind of scan does, in numbers.
#[derive(Clone, Debug)]
pub struct Plan {
    /// How hosts are found: knocking on a few ports (and a ping, when one is given).
    pub discovery: SweepOptions,
    /// TCP ports tried on every host that was found; none for a ping scan.
    pub tcp: Vec<u16>,
    /// How long to wait for each TCP port.
    pub tcp_timeout: Duration,
    /// TCP connections tried at the same time, over all hosts.
    pub tcp_parallel: usize,
    /// UDP ports asked on every host found (each with a message it answers).
    pub udp: Vec<u16>,
    /// How long to wait for a UDP answer; the question is sent twice.
    pub udp_wait: Duration,
    /// Read what each open TCP port says (or answers a web request with), and guess the system.
    pub services: bool,
}

impl Plan {
    pub fn of(profile: Profile) -> Self {
        // A careful pace (nmap's "normal" timing) and an aggressive one ("-T4"), for connections.
        let (normal, aggressive) = ((Duration::from_millis(1000), 128), (Duration::from_millis(500), 512));
        let ((tcp_timeout, tcp_parallel), tcp) = match profile {
            Profile::Ping => (normal, Vec::new()),
            Profile::Fast => (aggressive, topports::FAST.to_vec()),
            Profile::Regular => (normal, topports::regular()),
            Profile::Intense => (aggressive, (1..=u16::MAX).collect()),
        };
        let intense = profile == Profile::Intense;
        Self {
            discovery: SweepOptions::default(),
            tcp,
            tcp_timeout,
            tcp_parallel,
            udp: if intense { UDP.iter().map(|(p, _)| *p).collect() } else { Vec::new() },
            udp_wait: Duration::from_millis(1000),
            services: intense,
        }
    }
}

/// UDP ports asked in an intense scan, each with the service it is known for. A full sweep of every UDP
/// port can't be told apart from silence without raw sockets, so only ports with a question they answer
/// are asked.
pub const UDP: &[(u16, &str)] = &[
    (53, "dns"),
    (111, "rpcbind"),
    (123, "ntp"),
    (137, "netbios-ns"),
    (161, "snmp"),
    (623, "ipmi"),
    (1434, "mssql-browser"),
    (1900, "ssdp"),
    (3478, "stun"),
    (5060, "sip"),
    (5351, "nat-pmp"),
    (5353, "mdns"),
    (5683, "coap"),
];

/// The question sent to a UDP port: one its service answers, so an answer proves it is open.
pub fn udp_question(port: u16) -> Vec<u8> {
    match port {
        // A DNS query for the root's name servers.
        53 => vec![0x53, 0x47, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1],
        // An RPC call to the port mapper (program 100000, version 2), procedure 0, which does nothing.
        111 => {
            let words: [u32; 10] = [0x5347_0001, 0, 2, 100_000, 2, 0, 0, 0, 0, 0];
            words.iter().flat_map(|w| w.to_be_bytes()).collect()
        }
        // An NTP client request (version 3, mode 3).
        123 => {
            let mut q = vec![0u8; 48];
            if let Some(first) = q.first_mut() {
                *first = 0x1b;
            }
            q
        }
        // A NetBIOS status request for the name "*".
        137 => {
            let mut q = vec![0x53, 0x47, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20, b'C', b'K'];
            q.extend(std::iter::repeat_n(b'A', 30));
            q.extend([0, 0, 0x21, 0, 1]);
            q
        }
        // An SNMP v1 request for the system's description, with the usual read-only community.
        161 => vec![
            0x30, 0x26, 0x02, 0x01, 0x00, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xa0, 0x19, 0x02, 0x01,
            0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x0e, 0x30, 0x0c, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x02,
            0x01, 0x01, 0x01, 0x00, 0x05, 0x00,
        ],
        // An RMCP presence ping.
        623 => vec![0x06, 0x00, 0xff, 0x06, 0x00, 0x00, 0x11, 0xbe, 0x80, 0x00, 0x00, 0x00],
        // The SQL Server browser's list request.
        1434 => vec![0x02],
        1900 => b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n".to_vec(),
        // A STUN binding request.
        3478 => {
            let mut q = vec![0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xa4, 0x42];
            q.extend(b"shellglowsg1");
            q
        }
        5060 => b"OPTIONS sip:shellglow SIP/2.0\r\nVia: SIP/2.0/UDP shellglow;branch=z9hG4bK-shellglow\r\nFrom: <sip:shellglow@shellglow>;tag=shellglow\r\nTo: <sip:shellglow@shellglow>\r\nCall-ID: shellglow\r\nCSeq: 1 OPTIONS\r\nMax-Forwards: 70\r\nContent-Length: 0\r\n\r\n".to_vec(),
        // NAT-PMP: what is the outside address?
        5351 => vec![0, 0],
        // A one-off mDNS question for the services it offers.
        5353 => {
            let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            for label in ["_services", "_dns-sd", "_udp", "local"] {
                q.push(label.len() as u8);
                q.extend(label.as_bytes());
            }
            q.extend([0, 0, 12, 0, 1]);
            q
        }
        // CoAP: GET /.well-known/core.
        5683 => {
            let mut q = vec![0x40, 0x01, 0x53, 0x47, 0xbb];
            q.extend(b".well-known");
            q.push(0x04);
            q.extend(b"core");
            q
        }
        // Any other port: an empty datagram, which some services answer.
        _ => Vec::new(),
    }
}

/// What asking a UDP port found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UdpState {
    /// It answered.
    Open,
    /// The host said nothing listens there (an ICMP "port unreachable" came back).
    Closed,
    /// No answer: open but not answering this question, or a firewall dropped it.
    OpenFiltered,
}

/// What one try at a UDP port says: an answer, a refusal, or (`Ok(None)`) nothing yet. Other errors mean this
/// computer could not try, which says nothing about the port.
pub fn udp_state_of(tried: Option<std::io::Result<usize>>) -> std::io::Result<Option<UdpState>> {
    use std::io::ErrorKind::*;
    match tried {
        None => Ok(None),
        Some(Ok(_)) => Ok(Some(UdpState::Open)),
        // Linux reports the ICMP refusal as refused; Windows as a reset.
        Some(Err(e)) => match e.kind() {
            ConnectionRefused | ConnectionReset => Ok(Some(UdpState::Closed)),
            _ => Err(e),
        },
    }
}

/// Ask one UDP port, twice at most.
async fn ask_udp(ip: Ipv4Addr, port: u16, wait: Duration) -> std::io::Result<UdpState> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.connect((ip, port)).await?;
    let question = udp_question(port);
    let mut answer = [0u8; 1500];
    for _ in 0..2 {
        // A refusal to an earlier try can surface when sending.
        let sent = socket.send(&question).await.err().map(Err);
        if let Some(state) = udp_state_of(sent)? {
            return Ok(state);
        }
        let heard = tokio::time::timeout(wait, socket.recv(&mut answer)).await.ok();
        if let Some(state) = udp_state_of(heard)? {
            return Ok(state);
        }
    }
    Ok(UdpState::OpenFiltered)
}

/// The ports usually spoken to as web servers, in plain text.
fn is_web(port: u16) -> bool {
    matches!(
        port,
        80 | 81 | 591 | 3000 | 5000 | 8000 | 8008 | 8080 | 8081 | 8088 | 8888 | 9000 | 9090 | 10000
    ) || service_name(port).is_some_and(|s| s.starts_with("http") && !s.starts_with("https"))
}

/// The first line a service printed, kept to plain characters, or a web server's `Server:` header.
pub fn describe_banner(text: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(text);
    let pick = |line: &str| -> Option<String> {
        let plain: String = line.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(80).collect();
        let plain = plain.trim().to_string();
        (!plain.is_empty()).then_some(plain)
    };
    if text.starts_with("HTTP/") {
        let server = text.lines().find_map(|l| {
            let (name, value) = l.split_once(':')?;
            name.trim().eq_ignore_ascii_case("server").then(|| value.trim().to_string())
        });
        if let Some(server) = server.and_then(|s| pick(&s)) {
            return Some(format!("web server: {server}"));
        }
    }
    text.lines().find_map(pick)
}

/// What an open TCP port says about itself: what it prints first or, for a web port, its answer to a request.
async fn banner(address: SocketAddr, wait: Duration) -> Option<String> {
    let mut stream = tokio::time::timeout(wait, TcpStream::connect(address)).await.ok()?.ok()?;
    let mut heard = [0u8; 512];
    if is_web(address.port()) {
        let ask = format!("HEAD / HTTP/1.0\r\nHost: {}\r\n\r\n", address.ip());
        tokio::time::timeout(wait, stream.write_all(ask.as_bytes())).await.ok()?.ok()?;
    }
    let n = tokio::time::timeout(wait, stream.read(&mut heard)).await.ok()?.ok()?;
    describe_banner(heard.get(..n)?)
}

/// A guess at a host's system: from the time-to-live of its ping answer (64 for Linux, macOS and most
/// Unix-like systems, 128 for Windows, 255 for many routers and printers), else from ports only Windows opens.
pub fn os_hint(ttl: Option<u8>, open: &[u16]) -> Option<&'static str> {
    match ttl {
        Some(0..=64) => Some("Linux, macOS or another Unix-like system (from its ping answer)"),
        Some(65..=128) => Some("Windows (from its ping answer)"),
        Some(_) => Some("a router, printer or other network device (from its ping answer)"),
        None if open.iter().any(|p| matches!(p, 135 | 3389 | 5985)) => {
            Some("probably Windows (from its open ports)")
        }
        None => None,
    }
}

/// A part of a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Looking for who is there.
    Hosts,
    Tcp,
    Udp,
    /// Reading what open ports say.
    Services,
}

/// How far a scan has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub stage: Stage,
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPort {
    pub port: u16,
    pub service: Option<&'static str>,
    pub banner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostReport {
    pub host: FoundHost,
    /// Open TCP ports, lowest first (from the port scan, not the knocks that found the host).
    pub tcp: Vec<OpenPort>,
    pub closed: usize,
    pub silent: usize,
    /// UDP ports asked, lowest first.
    pub udp: Vec<(u16, UdpState)>,
    pub os: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkReport {
    pub profile: Profile,
    pub targets: usize,
    /// Hosts that answered, lowest address first.
    pub hosts: Vec<HostReport>,
    pub tcp_ports: usize,
    /// Probes this computer could not send (no free sockets, not allowed...), and the first reason.
    pub untried: usize,
    pub trouble: Option<String>,
    pub elapsed: Duration,
}

/// Counts progress and tells about it now and then: often enough to move, not once per port.
struct Meter<'a> {
    stage: Stage,
    done: usize,
    total: usize,
    every: usize,
    events: &'a Option<UnboundedSender<Step>>,
}

impl<'a> Meter<'a> {
    fn new(stage: Stage, total: usize, events: &'a Option<UnboundedSender<Step>>) -> Self {
        let meter = Self { stage, done: 0, total, every: (total / 500).max(1), events };
        meter.tell();
        meter
    }
    fn tick(&mut self) {
        self.done += 1;
        if self.done == self.total || self.done.is_multiple_of(self.every) {
            self.tell();
        }
    }
    fn tell(&self) {
        if let Some(events) = self.events {
            let _ = events.send(Step { stage: self.stage, done: self.done, total: self.total });
        }
    }
}

/// Every host with every port, one pair at a time (an iterator of its own, not closures, so the scan's future
/// stays `Send` for any caller).
struct Pairs<'a> {
    ips: &'a [Ipv4Addr],
    ports: &'a [u16],
    at: usize,
}

impl Iterator for Pairs<'_> {
    type Item = (Ipv4Addr, u16);
    fn next(&mut self) -> Option<Self::Item> {
        let count = self.ports.len().max(1);
        let pair = (*self.ips.get(self.at / count)?, *self.ports.get(self.at % count)?);
        self.at += 1;
        Some(pair)
    }
}

fn pairs<'a>(ips: &'a [Ipv4Addr], ports: &'a [u16]) -> Pairs<'a> {
    Pairs { ips, ports, at: 0 }
}

/// Scan `targets` as `plan` says. `echo` pings (the system's `ping` in the app), `arp` reads the neighbour
/// table; progress goes to `events`.
pub async fn scan_network(
    targets: &[Ipv4Addr],
    profile: Profile,
    plan: &Plan,
    echo: Option<Arc<dyn Echo>>,
    arp: Option<&dyn ArpTable>,
    cancel: &Cancel,
    events: Option<UnboundedSender<Step>>,
) -> Result<NetworkReport> {
    let start = Instant::now();
    let mut meter = Meter::new(Stage::Hosts, targets.len(), &events);
    let found = sweep_with(targets, &plan.discovery, echo, arp, None, cancel, &mut |e| {
        if let SweepEvent::Progress { .. } = e {
            meter.tick();
        }
    })
    .await?;
    let mut hosts: BTreeMap<Ipv4Addr, HostReport> = found
        .into_iter()
        .map(|host| {
            let report =
                HostReport { host, tcp: Vec::new(), closed: 0, silent: 0, udp: Vec::new(), os: None };
            (report.host.ip, report)
        })
        .collect();
    let ips: Vec<Ipv4Addr> = hosts.keys().copied().collect();
    let (mut untried, mut trouble) = (0, None);
    let mut failed = |what: String| {
        untried += 1;
        trouble.get_or_insert(what);
    };

    if !plan.tcp.is_empty() && !ips.is_empty() {
        let mut meter = Meter::new(Stage::Tcp, ips.len() * plan.tcp.len(), &events);
        let timeout = plan.tcp_timeout;
        in_parallel(
            pairs(&ips, &plan.tcp),
            plan.tcp_parallel.clamp(1, 1024),
            cancel,
            |(ip, port)| async move { (ip, port, probe(SocketAddr::new(ip.into(), port), timeout).await) },
            |(ip, port, tried)| {
                meter.tick();
                let Some(report) = hosts.get_mut(&ip) else { return };
                match tried {
                    Ok((PortState::Open, _)) => {
                        report.tcp.push(OpenPort { port, service: service_name(port), banner: None })
                    }
                    Ok((PortState::Closed, _)) => report.closed += 1,
                    Ok((PortState::Filtered, _)) => report.silent += 1,
                    Err(e) => failed(format!("{ip} port {port} could not be tried: {e}")),
                }
            },
        )
        .await?;
    }

    if !plan.udp.is_empty() && !ips.is_empty() {
        let mut meter = Meter::new(Stage::Udp, ips.len() * plan.udp.len(), &events);
        let wait = plan.udp_wait;
        in_parallel(
            pairs(&ips, &plan.udp),
            64,
            cancel,
            |(ip, port)| async move { (ip, port, ask_udp(ip, port, wait).await) },
            |(ip, port, asked)| {
                meter.tick();
                match (hosts.get_mut(&ip), asked) {
                    (Some(report), Ok(state)) => report.udp.push((port, state)),
                    (_, Err(e)) => failed(format!("{ip} UDP port {port} could not be asked: {e}")),
                    (None, Ok(_)) => {}
                }
            },
        )
        .await?;
    }

    if plan.services {
        let open: Vec<SocketAddr> = hosts
            .values()
            .flat_map(|r| r.tcp.iter().map(|p| SocketAddr::new(r.host.ip.into(), p.port)))
            .collect();
        let mut meter = Meter::new(Stage::Services, open.len(), &events);
        let wait = Duration::from_secs(2);
        in_parallel(
            open,
            32,
            cancel,
            |address| async move { (address, banner(address, wait).await) },
            |(address, said)| {
                meter.tick();
                let std::net::IpAddr::V4(ip) = address.ip() else { return };
                let port =
                    hosts.get_mut(&ip).and_then(|r| r.tcp.iter_mut().find(|p| p.port == address.port()));
                if let Some(port) = port {
                    port.banner = said;
                }
            },
        )
        .await?;
        for report in hosts.values_mut() {
            let open: Vec<u16> = report.tcp.iter().map(|p| p.port).collect();
            report.os = os_hint(report.host.ttl, &open);
        }
    }

    let mut hosts: Vec<HostReport> = hosts.into_values().collect();
    for report in &mut hosts {
        report.tcp.sort_by_key(|p| p.port);
        report.udp.sort_by_key(|(p, _)| *p);
    }
    Ok(NetworkReport {
        profile,
        targets: targets.len(),
        hosts,
        tcp_ports: plan.tcp.len(),
        untried,
        trouble,
        elapsed: start.elapsed(),
    })
}

/// The report as text a person reads. A ping scan says only which hosts are there.
pub fn describe(r: &NetworkReport) -> String {
    let mut out = String::new();
    // Writing to a String can't fail, so results of `write!` are dropped on purpose.
    let secs = r.elapsed.as_secs_f32();
    let _ =
        writeln!(out, "{}: {} of {} answered  ({secs:.1} s)", r.profile.title(), r.hosts.len(), r.targets);
    if r.tcp_ports > 0 {
        let _ = writeln!(out, "{} TCP ports tried on each", r.tcp_ports);
    }
    if let Some(trouble) = &r.trouble {
        let _ = writeln!(out, "{} not tried: {trouble}", r.untried);
    }
    if r.hosts.is_empty() {
        let _ = writeln!(out, "\nNo host answered.");
    }
    for report in &r.hosts {
        let h = &report.host;
        let mac = h.mac.map(|m| m.to_string()).unwrap_or_default();
        let _ = writeln!(out);
        let _ = writeln!(out, "{:<16} up  {:<18} {}", h.ip, mac, h.vendor.unwrap_or(""));
        if r.profile == Profile::Ping {
            continue;
        }
        for p in &report.tcp {
            let banner = p.banner.as_deref().unwrap_or("");
            let _ =
                writeln!(out, "  {:>5}/tcp  open           {:<16} {banner}", p.port, p.service.unwrap_or(""));
        }
        let _ = writeln!(out, "  {} TCP ports closed, {} silent", report.closed, report.silent);
        let quiet: Vec<String> = report
            .udp
            .iter()
            .filter(|(_, s)| *s == UdpState::OpenFiltered)
            .map(|(p, _)| p.to_string())
            .collect();
        for (port, state) in &report.udp {
            if *state == UdpState::Open {
                let service = UDP.iter().find(|(p, _)| p == port).map_or("", |(_, s)| *s);
                let _ = writeln!(out, "  {port:>5}/udp  open           {service}");
            }
        }
        if !quiet.is_empty() {
            let _ = writeln!(out, "  UDP open|filtered (no answer): {}", quiet.join(", "));
        }
        if let Some(os) = report.os {
            let _ = writeln!(out, "  System: {os}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_kinds_are_offered_in_order_with_regular_first_chosen() {
        let ids: Vec<_> = Profile::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(ids, ["ping", "fast", "regular", "intense"]);
        assert_eq!(Profile::default(), Profile::Regular);
        assert_eq!(Profile::parse("").unwrap(), Profile::Regular);
        for p in Profile::ALL {
            assert_eq!(Profile::parse(p.id()).unwrap(), p);
        }
        assert_eq!(Profile::parse(" Intense ").unwrap(), Profile::Intense);
        assert!(matches!(Profile::parse("stealth"), Err(Error::Invalid(_))));
    }

    #[test]
    fn only_the_intense_scan_warns_that_it_is_slow() {
        let slow: Vec<_> = Profile::ALL.into_iter().filter(|p| p.is_slow()).collect();
        assert_eq!(slow, [Profile::Intense]);
    }

    #[test]
    fn each_kind_tries_its_own_ports_at_its_own_pace() {
        let ping = Plan::of(Profile::Ping);
        assert!(ping.tcp.is_empty() && ping.udp.is_empty() && !ping.services, "a ping scan tries no ports");
        let fast = Plan::of(Profile::Fast);
        assert_eq!(fast.tcp, topports::FAST);
        assert_eq!((fast.tcp_timeout, fast.tcp_parallel), (Duration::from_millis(500), 512));
        assert!(fast.udp.is_empty() && !fast.services);
        let regular = Plan::of(Profile::Regular);
        assert_eq!(regular.tcp.len(), 1000);
        assert_eq!((regular.tcp_timeout, regular.tcp_parallel), (Duration::from_millis(1000), 128));
        assert!(regular.udp.is_empty() && !regular.services);
        let intense = Plan::of(Profile::Intense);
        assert_eq!(intense.tcp.len(), 65_535);
        assert_eq!(intense.tcp.iter().collect::<BTreeSet<_>>().len(), 65_535);
        assert_eq!((intense.tcp_timeout, intense.tcp_parallel), (Duration::from_millis(500), 512));
        assert_eq!(intense.udp, UDP.iter().map(|(p, _)| *p).collect::<Vec<_>>());
        assert!(intense.services);
        for p in Profile::ALL {
            assert_eq!(
                Plan::of(p).discovery.ports,
                SweepOptions::default().ports,
                "every kind finds hosts alike"
            );
        }
    }

    #[test]
    fn every_udp_port_asked_has_its_own_question() {
        assert!(UDP.is_sorted_by(|a, b| a.0 < b.0));
        for (port, _) in UDP {
            assert!(!udp_question(*port).is_empty(), "{port}");
        }
        assert_eq!(udp_question(123).len(), 48);
        assert_eq!(udp_question(137).len(), 50);
        // The SNMP message says how long it is: everything after its first two bytes.
        let snmp = udp_question(161);
        assert_eq!(usize::from(snmp[1]), snmp.len() - 2);
    }

    #[test]
    fn a_udp_port_is_open_only_when_it_answers() {
        use std::io::{Error as IoError, ErrorKind};
        assert_eq!(udp_state_of(None).unwrap(), None, "silence proves nothing yet");
        assert_eq!(udp_state_of(Some(Ok(0))).unwrap(), Some(UdpState::Open), "even an empty answer");
        assert_eq!(udp_state_of(Some(Ok(40))).unwrap(), Some(UdpState::Open));
        let said = |kind| udp_state_of(Some(Err(IoError::from(kind))));
        assert_eq!(said(ErrorKind::ConnectionRefused).unwrap(), Some(UdpState::Closed));
        assert_eq!(said(ErrorKind::ConnectionReset).unwrap(), Some(UdpState::Closed));
        for local in [ErrorKind::PermissionDenied, ErrorKind::AddrNotAvailable, ErrorKind::TimedOut] {
            assert!(said(local).is_err(), "{local:?}");
        }
    }

    #[tokio::test]
    async fn a_udp_port_that_answers_is_open_and_one_that_does_not_is_not() {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut buf = [0u8; 1500];
            if let Ok((_, from)) = server.recv_from(&mut buf).await {
                let _ = server.send_to(b"hi", from).await;
            }
        });
        let wait = Duration::from_millis(300);
        assert_eq!(ask_udp(Ipv4Addr::LOCALHOST, port, wait).await.unwrap(), UdpState::Open);
        let gone = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let shut = gone.local_addr().unwrap().port();
        drop(gone);
        assert_ne!(ask_udp(Ipv4Addr::LOCALHOST, shut, wait).await.unwrap(), UdpState::Open);
    }

    #[test]
    fn banners_are_read_plainly() {
        assert_eq!(describe_banner(b"SSH-2.0-OpenSSH_9.6\r\n").as_deref(), Some("SSH-2.0-OpenSSH_9.6"));
        let web = b"HTTP/1.1 200 OK\r\nDate: x\r\nServer: nginx/1.24\r\n\r\n";
        assert_eq!(describe_banner(web).as_deref(), Some("web server: nginx/1.24"));
        assert_eq!(describe_banner(b"\x00\x01220 ready\x07\r\n").as_deref(), Some("220 ready"));
        assert_eq!(describe_banner(b"\x00\x01\r\n").as_deref(), None);
        assert!(is_web(80) && is_web(8080) && !is_web(443) && !is_web(8443) && !is_web(22));
    }

    #[test]
    fn the_system_is_guessed_from_the_ping_answer() {
        assert!(os_hint(Some(64), &[]).unwrap().starts_with("Linux"));
        assert!(os_hint(Some(118), &[]).unwrap().starts_with("Windows"));
        assert!(os_hint(Some(250), &[]).unwrap().starts_with("a router"));
        assert!(os_hint(None, &[22, 3389]).unwrap().starts_with("probably Windows"));
        assert_eq!(os_hint(None, &[22, 80]), None);
    }

    #[test]
    fn every_host_is_paired_with_every_port() {
        let ips = [Ipv4Addr::new(10, 0, 0, 1), Ipv4Addr::new(10, 0, 0, 2)];
        let all: Vec<_> = pairs(&ips, &[22, 80]).collect();
        assert_eq!(all, [(ips[0], 22), (ips[0], 80), (ips[1], 22), (ips[1], 80)]);
        assert_eq!(pairs(&ips, &[]).count(), 0);
        assert_eq!(pairs(&[], &[22]).count(), 0);
    }

    fn found(ip: Ipv4Addr) -> FoundHost {
        FoundHost { ip, open: vec![22], latency: None, mac: None, vendor: None, name: None, ttl: None }
    }

    #[tokio::test]
    async fn a_ping_scan_tries_no_ports() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut plan = Plan::of(Profile::Ping);
        plan.discovery = SweepOptions { ports: vec![port], timeout: Duration::from_millis(300), parallel: 4 };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let r =
            scan_network(&[Ipv4Addr::LOCALHOST], Profile::Ping, &plan, None, None, &Cancel::new(), Some(tx))
                .await
                .unwrap();
        assert_eq!(r.hosts.len(), 1, "the host is found");
        assert!(r.hosts[0].tcp.is_empty() && r.hosts[0].closed + r.hosts[0].silent == 0);
        let mut stages = BTreeSet::new();
        while let Some(step) = rx.recv().await {
            stages.insert(format!("{:?}", step.stage));
        }
        assert_eq!(stages, BTreeSet::from(["Hosts".to_string()]), "no port scan at all");
        let text = describe(&r);
        assert!(text.contains("127.0.0.1") && text.contains("up"), "{text}");
        assert!(!text.contains("/tcp") && !text.contains("closed"), "only who is there: {text}");
    }

    #[tokio::test]
    async fn a_port_scan_lists_what_each_found_host_offers() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let _ = s.write_all(b"SSH-2.0-Test\r\n").await;
            }
        });
        let plan = Plan {
            discovery: SweepOptions { ports: vec![port], timeout: Duration::from_millis(300), parallel: 4 },
            tcp: vec![port],
            tcp_timeout: Duration::from_millis(300),
            tcp_parallel: 4,
            udp: Vec::new(),
            udp_wait: Duration::from_millis(100),
            services: true,
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let r = scan_network(
            &[Ipv4Addr::LOCALHOST],
            Profile::Intense,
            &plan,
            None,
            None,
            &Cancel::new(),
            Some(tx),
        )
        .await
        .unwrap();
        assert_eq!(r.hosts[0].tcp.len(), 1);
        assert_eq!(r.hosts[0].tcp[0].banner.as_deref(), Some("SSH-2.0-Test"));
        let mut last = BTreeMap::new();
        while let Some(step) = rx.recv().await {
            last.insert(format!("{:?}", step.stage), (step.done, step.total));
        }
        assert_eq!(last.get("Tcp"), Some(&(1, 1)), "progress reaches the end");
        assert_eq!(last.get("Services"), Some(&(1, 1)));
        let text = describe(&r);
        assert!(text.contains(&format!("{port}/tcp")) && text.contains("SSH-2.0-Test"), "{text}");
    }

    #[test]
    fn the_report_says_what_udp_found_honestly() {
        let report = NetworkReport {
            profile: Profile::Intense,
            targets: 1,
            hosts: vec![HostReport {
                host: found(Ipv4Addr::new(10, 0, 0, 2)),
                tcp: Vec::new(),
                closed: 3,
                silent: 0,
                udp: vec![(53, UdpState::Open), (123, UdpState::OpenFiltered), (161, UdpState::Closed)],
                os: Some("Windows (from its ping answer)"),
            }],
            tcp_ports: 65_535,
            untried: 0,
            trouble: None,
            elapsed: Duration::from_secs(1),
        };
        let text = describe(&report);
        assert!(text.contains("53/udp  open") && text.contains("dns"), "{text}");
        assert!(text.contains("open|filtered (no answer): 123"), "{text}");
        assert!(!text.contains("161"), "closed UDP ports are only counted out: {text}");
        assert!(text.contains("System: Windows"), "{text}");
    }

    #[tokio::test]
    async fn a_cancelled_scan_stops() {
        let cancel = Cancel::new();
        cancel.cancel();
        let plan = Plan::of(Profile::Intense);
        let r =
            scan_network(&[Ipv4Addr::LOCALHOST], Profile::Intense, &plan, None, None, &cancel, None).await;
        assert!(matches!(r, Err(Error::Cancelled)));
    }
}
