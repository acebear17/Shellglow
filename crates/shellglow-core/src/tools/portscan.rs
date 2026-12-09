// SPDX-License-Identifier: GPL-3.0-only
//! TCP port scanner: tries to connect to each port and reports which answer.

use super::{Cancel, in_parallel};
use crate::{Error, Result};
use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortState {
    /// Something accepted the connection.
    Open,
    /// The host answered that nothing listens there.
    Closed,
    /// No answer, usually a firewall.
    Filtered,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortResult {
    pub port: u16,
    pub state: PortState,
    pub service: Option<&'static str>,
    pub latency: Duration,
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub ports: Vec<u16>,
    /// Connections tried at the same time (1 to 1024).
    pub parallel: usize,
    /// How long to wait for each port.
    pub timeout: Duration,
}

impl Default for ScanOptions {
    /// Every port with a known service.
    fn default() -> Self {
        Self {
            ports: SERVICES.iter().map(|(p, _)| *p).collect(),
            parallel: 128,
            timeout: Duration::from_millis(1500),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanEvent {
    Open(PortResult),
    Progress { done: usize, total: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanReport {
    pub address: IpAddr,
    /// Open ports, lowest first.
    pub open: Vec<PortResult>,
    pub closed: usize,
    pub filtered: usize,
    /// Ports this computer could not try (no free sockets, not allowed...), and the first reason.
    pub untried: usize,
    pub trouble: Option<String>,
    pub elapsed: Duration,
}

/// Read a list such as `22,80,8000-8100`. The result is sorted and has no repeats.
pub fn parse_ports(spec: &str) -> Result<Vec<u16>> {
    let bad = |part: &str| Error::Invalid(format!("\"{part}\" is not a port or a range of ports"));
    let mut ports = BTreeSet::new();
    for part in spec.split([',', ' ', ';']).filter(|p| !p.is_empty()) {
        let read = |s: &str| s.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| bad(part));
        match part.split_once('-') {
            None => {
                ports.insert(read(part)?);
            }
            Some((from, to)) => {
                let from = if from.is_empty() { 1 } else { read(from)? };
                let to = if to.is_empty() { u16::MAX } else { read(to)? };
                if from > to || part == "-" {
                    return Err(bad(part));
                }
                ports.extend(from..=to);
            }
        }
    }
    if ports.is_empty() {
        return Err(Error::Invalid("no ports given".into()));
    }
    Ok(ports.into_iter().collect())
}

/// The usual service on a port.
pub fn service_name(port: u16) -> Option<&'static str> {
    SERVICES.binary_search_by_key(&port, |(p, _)| *p).ok().and_then(|i| SERVICES.get(i)).map(|(_, n)| *n)
}

/// Try one port. An error means this computer could not try (no free sockets, no route of its
/// own, not allowed), which says nothing about the port.
pub(crate) async fn probe(address: SocketAddr, timeout: Duration) -> std::io::Result<(PortState, Duration)> {
    let start = Instant::now();
    let tried = tokio::time::timeout(timeout, TcpStream::connect(address)).await.ok();
    Ok((state_of(tried.map(|t| t.map(drop)))?, start.elapsed()))
}

/// What a connection attempt says about a port: `None` when nothing answered in time.
fn state_of(tried: Option<std::io::Result<()>>) -> std::io::Result<PortState> {
    use std::io::ErrorKind::*;
    match tried {
        None => Ok(PortState::Filtered),
        Some(Ok(())) => Ok(PortState::Open),
        Some(Err(e)) => match e.kind() {
            ConnectionRefused | ConnectionReset => Ok(PortState::Closed),
            // A router on the way said so, or nothing ever came back.
            TimedOut | HostUnreachable | NetworkUnreachable => Ok(PortState::Filtered),
            _ => Err(e),
        },
    }
}

/// The address of a host given as a name or an address. IPv4 is preferred when there are both.
pub(crate) async fn resolve(host: &str) -> Result<IpAddr> {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let found = tokio::net::lookup_host((host, 0)).await;
    let found: Vec<_> = found.map_err(|e| Error::NotFound(format!("{host}: {e}")))?.map(|a| a.ip()).collect();
    found
        .iter()
        .find(|ip| ip.is_ipv4())
        .or(found.first())
        .copied()
        .ok_or_else(|| Error::NotFound(format!("{host} has no address")))
}

/// Scan `host`. Open ports and progress are sent to `events` as they are found.
pub async fn scan(
    host: &str,
    options: &ScanOptions,
    cancel: &Cancel,
    events: Option<UnboundedSender<ScanEvent>>,
) -> Result<ScanReport> {
    let start = Instant::now();
    let address = cancel.guard(resolve(host)).await??;
    let (total, timeout) = (options.ports.len(), options.timeout);
    let (mut done, mut closed, mut filtered) = (0, 0, 0);
    let mut open = Vec::new();
    let (mut trouble, mut untried) = (None, 0);
    let tell = |event| {
        if let Some(events) = &events {
            let _ = events.send(event);
        }
    };
    in_parallel(
        options.ports.iter().copied(),
        options.parallel.clamp(1, 1024),
        cancel,
        |port| async move { (port, probe(SocketAddr::new(address, port), timeout).await) },
        |(port, tried)| {
            done += 1;
            let (state, latency) = match tried {
                Ok(found) => found,
                Err(e) => {
                    untried += 1;
                    trouble.get_or_insert_with(|| format!("port {port} could not be tried: {e}"));
                    tell(ScanEvent::Progress { done, total });
                    return;
                }
            };
            match state {
                PortState::Closed => closed += 1,
                PortState::Filtered => filtered += 1,
                PortState::Open => {
                    let result = PortResult { port, state, service: service_name(port), latency };
                    tell(ScanEvent::Open(result.clone()));
                    open.push(result);
                }
            }
            tell(ScanEvent::Progress { done, total });
        },
    )
    .await?;
    open.sort_by_key(|r| r.port);
    Ok(ScanReport { address, open, closed, filtered, untried, trouble, elapsed: start.elapsed() })
}

/// Sorted by port.
const SERVICES: &[(u16, &str)] = &[
    (7, "echo"),
    (20, "ftp-data"),
    (21, "ftp"),
    (22, "ssh"),
    (23, "telnet"),
    (25, "smtp"),
    (37, "time"),
    (43, "whois"),
    (53, "dns"),
    (69, "tftp"),
    (79, "finger"),
    (80, "http"),
    (88, "kerberos"),
    (110, "pop3"),
    (111, "rpcbind"),
    (113, "ident"),
    (119, "nntp"),
    (123, "ntp"),
    (135, "msrpc"),
    (139, "netbios"),
    (143, "imap"),
    (161, "snmp"),
    (179, "bgp"),
    (389, "ldap"),
    (443, "https"),
    (445, "smb"),
    (465, "smtps"),
    (512, "rexec"),
    (513, "rlogin"),
    (514, "rsh"),
    (515, "printer"),
    (548, "afp"),
    (554, "rtsp"),
    (587, "submission"),
    (631, "ipp"),
    (636, "ldaps"),
    (873, "rsync"),
    (902, "vmware"),
    (989, "ftps-data"),
    (990, "ftps"),
    (993, "imaps"),
    (995, "pop3s"),
    (1080, "socks"),
    (1194, "openvpn"),
    (1433, "mssql"),
    (1521, "oracle"),
    (1723, "pptp"),
    (1883, "mqtt"),
    (2049, "nfs"),
    (2181, "zookeeper"),
    (2375, "docker"),
    (2376, "docker-tls"),
    (2379, "etcd"),
    (3000, "dev-http"),
    (3128, "squid"),
    (3268, "ldap-gc"),
    (3306, "mysql"),
    (3389, "rdp"),
    (4369, "epmd"),
    (5000, "upnp"),
    (5060, "sip"),
    (5222, "xmpp"),
    (5432, "postgresql"),
    (5601, "kibana"),
    (5672, "amqp"),
    (5900, "vnc"),
    (5901, "vnc"),
    (5984, "couchdb"),
    (5985, "winrm"),
    (5986, "winrm-tls"),
    (6000, "x11"),
    (6379, "redis"),
    (6443, "kubernetes"),
    (6667, "irc"),
    (8000, "http-alt"),
    (8006, "proxmox"),
    (8080, "http-proxy"),
    (8086, "influxdb"),
    (8123, "clickhouse"),
    (8443, "https-alt"),
    (8883, "mqtt-tls"),
    (8888, "http-alt"),
    (9000, "http-alt"),
    (9090, "prometheus"),
    (9092, "kafka"),
    (9100, "jetdirect"),
    (9200, "elasticsearch"),
    (9418, "git"),
    (10000, "webmin"),
    (10250, "kubelet"),
    (11211, "memcached"),
    (15672, "rabbitmq"),
    (25565, "minecraft"),
    (27017, "mongodb"),
    (32400, "plex"),
    (51820, "wireguard"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn port_lists_are_sorted_and_merged() {
        assert_eq!(parse_ports("80, 22,8000-8003,80").unwrap(), [22, 80, 8000, 8001, 8002, 8003]);
        assert_eq!(parse_ports("-3").unwrap(), [1, 2, 3]);
        assert_eq!(parse_ports("65533-").unwrap(), [65533, 65534, 65535]);
        for bad in ["", " , ", "0", "70000", "90-80", "ssh", "-", "1-2-3"] {
            assert!(matches!(parse_ports(bad), Err(Error::Invalid(_))), "{bad}");
        }
    }

    #[test]
    fn services_are_sorted_so_lookups_work() {
        assert!(SERVICES.is_sorted_by(|a, b| a.0 < b.0));
        assert_eq!(service_name(22), Some("ssh"));
        assert_eq!(service_name(51820), Some("wireguard"));
        assert_eq!(service_name(4), None);
    }

    #[tokio::test]
    async fn finds_open_ports_and_reports_progress() {
        let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut want = [a.local_addr().unwrap().port(), b.local_addr().unwrap().port()];
        want.sort_unstable();
        let shut = free.local_addr().unwrap().port();
        drop(free);
        let options = ScanOptions {
            ports: vec![shut, want[1], want[0]],
            parallel: 2,
            timeout: Duration::from_millis(400),
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let report = scan("127.0.0.1", &options, &Cancel::new(), Some(tx)).await.unwrap();
        assert_eq!(report.open.iter().map(|r| r.port).collect::<Vec<_>>(), want);
        assert_eq!(report.closed + report.filtered, 1);
        let mut last = None;
        let mut open = 0;
        while let Some(event) = rx.recv().await {
            match event {
                ScanEvent::Open(_) => open += 1,
                ScanEvent::Progress { .. } => last = Some(event),
            }
        }
        assert_eq!(open, 2);
        assert_eq!(last, Some(ScanEvent::Progress { done: 3, total: 3 }));
    }

    #[test]
    fn trouble_on_this_computer_is_not_a_firewall() {
        use std::io::{Error as IoError, ErrorKind};
        assert_eq!(state_of(None).unwrap(), PortState::Filtered, "no answer in time");
        assert_eq!(state_of(Some(Ok(()))).unwrap(), PortState::Open);
        let said = |kind| state_of(Some(Err(IoError::from(kind))));
        assert_eq!(said(ErrorKind::ConnectionRefused).unwrap(), PortState::Closed);
        assert_eq!(said(ErrorKind::TimedOut).unwrap(), PortState::Filtered);
        assert_eq!(said(ErrorKind::HostUnreachable).unwrap(), PortState::Filtered);
        for local in [ErrorKind::PermissionDenied, ErrorKind::AddrNotAvailable, ErrorKind::OutOfMemory] {
            assert!(said(local).is_err(), "{local:?}");
        }
    }

    #[tokio::test]
    async fn a_cancelled_scan_stops() {
        let cancel = Cancel::new();
        cancel.cancel();
        let result = scan("127.0.0.1", &ScanOptions::default(), &cancel, None).await;
        assert!(matches!(result, Err(Error::Cancelled)));
    }
}
