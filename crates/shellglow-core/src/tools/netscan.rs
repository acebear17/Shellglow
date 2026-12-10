// SPDX-License-Identifier: GPL-3.0-only
//! Find the computers on a network by knocking on common ports and reading the neighbour (ARP) table.

use super::portscan::{PortState, probe};
use super::wol::Mac;
use super::{Cancel, CommandRunner, Platform, in_parallel};
use crate::fs::BoxFuture;
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

/// The most addresses one sweep may cover.
pub const MAX_TARGETS: u64 = 65_536;

/// Read `10.0.0.0/24`, `10.0.0.1-10.0.0.50`, `10.0.0.1-50` or one address; several may be joined by commas.
/// A `/24` leaves out its network and broadcast addresses.
pub fn parse_targets(spec: &str) -> Result<Vec<Ipv4Addr>> {
    let mut all = BTreeSet::new();
    for part in spec.split([',', ' ']).filter(|p| !p.is_empty()) {
        let (first, last) = range(part)
            .ok_or_else(|| Error::Invalid(format!("\"{part}\" is not an address or a range of addresses")))?;
        if u64::from(last - first) + all.len() as u64 >= MAX_TARGETS {
            return Err(Error::Invalid(format!("at most {MAX_TARGETS} addresses at a time")));
        }
        all.extend(first..=last);
    }
    if all.is_empty() {
        return Err(Error::Invalid("no addresses given".into()));
    }
    Ok(all.into_iter().map(Ipv4Addr::from).collect())
}

fn range(part: &str) -> Option<(u32, u32)> {
    if let Some((address, bits)) = part.split_once('/') {
        let bits = bits.parse::<u32>().ok().filter(|b| *b <= 32)?;
        let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
        let first = u32::from(address.parse::<Ipv4Addr>().ok()?) & mask;
        let last = first | !mask;
        return Some(if bits < 31 { (first + 1, last - 1) } else { (first, last) });
    }
    if let Some((from, to)) = part.split_once('-') {
        let from: Ipv4Addr = from.parse().ok()?;
        let to = match to.parse::<Ipv4Addr>() {
            Ok(to) => to,
            Err(_) => {
                let [a, b, c, _] = from.octets();
                Ipv4Addr::new(a, b, c, to.parse().ok()?)
            }
        };
        return Some((from.into(), to.into())).filter(|(a, b)| a <= b);
    }
    let one = u32::from(part.parse::<Ipv4Addr>().ok()?);
    Some((one, one))
}

/// Read what `arp -a` prints on Windows. Rows for "everyone" addresses are left out.
pub fn parse_arp_windows(text: &str) -> BTreeMap<Ipv4Addr, Mac> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
        })
        .filter(|(_, mac)| is_one_device(*mac))
        .collect()
}

/// Read `/proc/net/arp`. Unanswered rows are left out.
pub fn parse_arp_linux(text: &str) -> BTreeMap<Ipv4Addr, Mac> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.parse().ok()?, parts.nth(2)?.parse().ok()?))
        })
        .filter(|(_, mac)| is_one_device(*mac))
        .collect()
}

fn is_one_device(mac: Mac) -> bool {
    let [first, ..] = mac.0;
    mac.0 != [0; 6] && first & 1 == 0
}

/// Reads the neighbour table.
pub trait ArpTable: Send + Sync {
    fn read(&self) -> BoxFuture<'_, Result<BTreeMap<Ipv4Addr, Mac>>>;
}

/// The neighbour table of the system `runner` reaches.
pub struct SystemArp {
    pub runner: Arc<dyn CommandRunner>,
    pub platform: Platform,
}

impl ArpTable for SystemArp {
    fn read(&self) -> BoxFuture<'_, Result<BTreeMap<Ipv4Addr, Mac>>> {
        Box::pin(async move {
            Ok(match self.platform {
                Platform::Windows => parse_arp_windows(&self.runner.run("arp", &["-a"]).await?),
                Platform::Linux => parse_arp_linux(&self.runner.run("cat", &["/proc/net/arp"]).await?),
            })
        })
    }
}

/// Finds the name that belongs to an address. [`super::dns::Resolver`] is one.
pub trait ReverseNames: Send + Sync {
    fn name(&self, ip: IpAddr) -> BoxFuture<'_, Option<String>>;
}

/// An answer to a ping: the host is there. `ttl` is the time-to-live its answer arrived with, when known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EchoReply {
    pub ttl: Option<u8>,
}

/// Asks a host whether it is there with a ping (ICMP echo), which needs no open port.
pub trait Echo: Send + Sync {
    fn echo(&self, ip: Ipv4Addr) -> BoxFuture<'_, Option<EchoReply>>;
}

/// The system's own `ping` program, which may send ICMP where Shellglow itself can't (no raw sockets).
pub struct SystemPing {
    pub runner: Arc<dyn CommandRunner>,
    pub platform: Platform,
}

impl Echo for SystemPing {
    fn echo(&self, ip: Ipv4Addr) -> BoxFuture<'_, Option<EchoReply>> {
        Box::pin(async move {
            let ip = ip.to_string();
            let args: [&str; 6] = match self.platform {
                Platform::Windows => ["-n", "1", "-w", "1000", "-4", &ip],
                Platform::Linux => ["-c", "1", "-W", "1", "-n", &ip],
            };
            // No answer makes `ping` fail, which is the same as silence.
            parse_echo(&self.runner.run("ping", &args).await.ok()?)
        })
    }
}

/// What `ping` printed, read as an answer. Only a line with a time-to-live is one: Windows also prints
/// "Destination host unreachable" with success when a router answers for the host.
pub fn parse_echo(text: &str) -> Option<EchoReply> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find("ttl=")?;
    let digits: String = lower.get(at + 4..)?.chars().take_while(char::is_ascii_digit).collect();
    Some(EchoReply { ttl: digits.parse().ok() })
}

#[derive(Clone, Debug)]
pub struct SweepOptions {
    /// Ports to knock on; a host that answers on any of them, even with "closed", is there.
    pub ports: Vec<u16>,
    pub timeout: Duration,
    /// Hosts checked at the same time.
    pub parallel: usize,
}

impl Default for SweepOptions {
    fn default() -> Self {
        Self {
            ports: vec![22, 80, 443, 445, 3389, 139, 53, 8080, 5900, 631],
            timeout: Duration::from_millis(800),
            parallel: 64,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundHost {
    pub ip: Ipv4Addr,
    pub open: Vec<u16>,
    /// Fastest answer; None when only the neighbour table knows the host.
    pub latency: Option<Duration>,
    pub mac: Option<Mac>,
    pub vendor: Option<&'static str>,
    pub name: Option<String>,
    /// The time-to-live of its answer to a ping, a hint at its system.
    pub ttl: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SweepEvent {
    Found(FoundHost),
    Progress { done: usize, total: usize },
}

/// Sweep `targets`. Hosts are sent to `events` as they answer; the result adds names and hardware addresses.
pub async fn sweep(
    targets: &[Ipv4Addr],
    options: &SweepOptions,
    arp: Option<&dyn ArpTable>,
    names: Option<Arc<dyn ReverseNames>>,
    cancel: &Cancel,
    events: Option<UnboundedSender<SweepEvent>>,
) -> Result<Vec<FoundHost>> {
    let mut tell = |event: SweepEvent| {
        if let Some(events) = &events {
            let _ = events.send(event);
        }
    };
    sweep_with(targets, options, None, arp, names, cancel, &mut tell).await
}

/// [`sweep`], also asking each address with `echo` (a ping) at the same time, and telling `tell` as it goes.
pub async fn sweep_with(
    targets: &[Ipv4Addr],
    options: &SweepOptions,
    echo: Option<Arc<dyn Echo>>,
    arp: Option<&dyn ArpTable>,
    names: Option<Arc<dyn ReverseNames>>,
    cancel: &Cancel,
    tell: &mut (dyn FnMut(SweepEvent) + Send),
) -> Result<Vec<FoundHost>> {
    let total = targets.len();
    let mut done = 0;
    let mut found = BTreeMap::new();
    let ports: Arc<[u16]> = options.ports.clone().into();
    let timeout = options.timeout;
    // One limit on the connections open at once, shared by every address being checked.
    let sockets = Arc::new(tokio::sync::Semaphore::new(SOCKETS_AT_ONCE));
    in_parallel(
        targets.iter().copied(),
        options.parallel.clamp(1, 256),
        cancel,
        |ip| check(ip, ports.clone(), timeout, echo.clone(), sockets.clone()),
        |(ip, host): (Ipv4Addr, Option<FoundHost>)| {
            done += 1;
            if let Some(host) = host {
                tell(SweepEvent::Found(host.clone()));
                found.insert(ip, host);
            }
            tell(SweepEvent::Progress { done, total });
        },
    )
    .await?;
    if let Some(arp) = arp {
        // The knocking above made the system ask for every neighbour's address, so the table is fresh.
        let table = cancel.guard(arp.read()).await?.unwrap_or_default();
        let wanted: BTreeSet<_> = targets.iter().collect();
        for (ip, mac) in table.into_iter().filter(|(ip, _)| wanted.contains(ip)) {
            let host = found.entry(ip).or_insert_with(|| blank(ip));
            host.mac = Some(mac);
            host.vendor = vendor(mac);
        }
    }
    if let Some(names) = names {
        let hosts: Vec<_> = found.keys().copied().collect();
        in_parallel(
            hosts,
            16,
            cancel,
            |ip| {
                let names = names.clone();
                async move { (ip, names.name(ip.into()).await) }
            },
            |(ip, name)| {
                if let Some(host) = found.get_mut(&ip) {
                    host.name = name;
                }
            },
        )
        .await?;
    }
    Ok(found.into_values().collect())
}

/// The most connections a sweep opens at once, whatever the addresses and ports asked for.
const SOCKETS_AT_ONCE: usize = 256;

fn blank(ip: Ipv4Addr) -> FoundHost {
    FoundHost { ip, open: Vec::new(), latency: None, mac: None, vendor: None, name: None, ttl: None }
}

async fn check(
    ip: Ipv4Addr,
    ports: Arc<[u16]>,
    timeout: Duration,
    echo: Option<Arc<dyn Echo>>,
    sockets: Arc<tokio::sync::Semaphore>,
) -> (Ipv4Addr, Option<FoundHost>) {
    let mut host = blank(ip);
    let mut knocks = tokio::task::JoinSet::new();
    for &port in ports.iter() {
        let sockets = sockets.clone();
        knocks.spawn(async move {
            // The limit is never closed; were it, the knock would go ahead rather than be lost.
            let _slot = sockets.acquire_owned().await.ok();
            (port, probe(SocketAddr::new(ip.into(), port), timeout).await)
        });
    }
    let ping = async {
        match &echo {
            Some(echo) => echo.echo(ip).await,
            None => None,
        }
    };
    let knocking = async {
        while let Some(knock) = knocks.join_next().await {
            // A port this computer could not try says nothing about the host.
            let Ok((port, Ok((state, latency)))) = knock else { continue };
            if state == PortState::Open {
                host.open.push(port);
            }
            if state != PortState::Filtered {
                host.latency = Some(host.latency.map_or(latency, |best| best.min(latency)));
            }
        }
    };
    let (reply, ()) = tokio::join!(ping, knocking);
    host.open.sort_unstable();
    host.ttl = reply.and_then(|r| r.ttl);
    let there = host.latency.is_some() || reply.is_some();
    (ip, there.then_some(host))
}

/// Who made the device with this hardware address.
pub fn vendor(mac: Mac) -> Option<&'static str> {
    let [a, b, c, ..] = mac.0;
    let prefix = u32::from_be_bytes([0, a, b, c]);
    let known = VENDORS.iter().find(|(_, prefixes)| prefixes.contains(&prefix)).map(|(name, _)| *name);
    match known {
        None if (a, b) == (0x02, 0x42) => Some("Docker"),
        None if a & 2 != 0 => Some("Private address"),
        known => known,
    }
}

const VENDORS: &[(&str, &[u32])] = &[
    ("Amazon", &[0x44650d, 0xf0272d, 0x6837e9]),
    ("Apple", &[0x000393, 0x000a95, 0x000d93, 0x001b63, 0x0026bb, 0x3c0754, 0xa483e7, 0xf01898]),
    ("Aruba", &[0x000b86, 0x24dec6]),
    ("ASUS", &[0x001fc6, 0x049226]),
    ("Axis", &[0x00408c, 0xaccc8e]),
    ("Broadcom", &[0x001018]),
    ("Brother", &[0x008077]),
    ("Canon", &[0x000085]),
    ("Cisco", &[0x00000c, 0x001aa1, 0x0025b5, 0x00602f, 0x5897bd]),
    ("Cisco Aironet", &[0x004096]),
    ("Cisco Meraki", &[0x00180a]),
    ("D-Link", &[0x00055d, 0x001b11]),
    ("Dell", &[0x001422, 0x00219b, 0xb8ca3a, 0xf8bc12]),
    ("Epson", &[0x000048]),
    ("Espressif", &[0x18fe34, 0x240ac4, 0x30aea4, 0x84cca8]),
    ("Extreme Networks", &[0x00e02b]),
    ("Fortinet", &[0x00090f]),
    ("Google", &[0x3c5ab4, 0x546009, 0xf4f5d8]),
    ("HP", &[0x0017a4, 0x001a4b, 0x3cd92b, 0x9c8e99]),
    ("Huawei", &[0x001882, 0x00e0fc]),
    ("IBM", &[0x0004ac, 0x001a64, 0x5cf3fc]),
    ("Intel", &[0x0002b3, 0x001b21, 0x001e67]),
    ("Juniper", &[0x000585]),
    ("Linksys", &[0x000625, 0x001217, 0x0014bf]),
    ("Microsoft", &[0x0050f2, 0x7c1e52]),
    ("Microsoft Hyper-V", &[0x00155d]),
    ("MikroTik", &[0x000c42, 0x4c5e0c, 0x64d154, 0xd4ca6d]),
    ("MSI", &[0x00d861]),
    ("NetApp", &[0x00a098]),
    ("Netgear", &[0x00095b, 0x00146c, 0x204e7f]),
    ("Nintendo", &[0x001f32]),
    ("NVIDIA", &[0x00044b]),
    ("Palo Alto Networks", &[0x001b17]),
    ("Parallels", &[0x001c42]),
    ("Philips Hue", &[0x001788]),
    ("Proxmox", &[0xbc2411]),
    ("QEMU/KVM", &[0x525400]),
    ("QNAP", &[0x00089b, 0x245ebe]),
    ("Raspberry Pi", &[0x28cdc1, 0x2ccf67, 0xb827eb, 0xd83add, 0xdca632, 0xe45f01]),
    ("Realtek", &[0x00e04c]),
    ("Samsung", &[0x0012fb, 0x001632, 0x5c0a5b]),
    ("Sonos", &[0x000e58, 0x5caafd]),
    ("Sony", &[0x0013a9, 0x00d9d1]),
    ("Sun", &[0x080020, 0x00144f]),
    ("Supermicro", &[0x002590, 0x0cc47a, 0xac1f6b]),
    ("Synology", &[0x001132]),
    ("TP-Link", &[0x001d0f, 0x50c7bf, 0xf4f26d]),
    ("Ubiquiti", &[0x002722, 0x0418d6, 0x24a43c, 0x788a20, 0xfcecda]),
    ("VirtualBox", &[0x080027]),
    ("VMware", &[0x000569, 0x000c29, 0x001c14, 0x005056]),
    ("Western Digital", &[0x0090a9]),
    ("Xen", &[0x00163e]),
    ("Xerox", &[0x0000aa]),
    ("Xiaomi", &[0x286c07, 0x640980]),
    ("Zebra", &[0x00074d]),
    ("ZyXEL", &[0x00a0c5, 0x001349]),
];

#[cfg(test)]
mod tests {
    use super::super::testing::Recorded;
    use super::*;
    use tokio::net::TcpListener;

    fn ip(text: &str) -> Ipv4Addr {
        text.parse().unwrap()
    }

    #[test]
    fn targets_parse_every_style() {
        let net = parse_targets("192.168.1.77/24").unwrap();
        assert_eq!((net.len(), net[0], net[253]), (254, ip("192.168.1.1"), ip("192.168.1.254")));
        assert_eq!(parse_targets("10.0.0.4/31").unwrap(), [ip("10.0.0.4"), ip("10.0.0.5")]);
        assert_eq!(parse_targets("10.0.0.4/32").unwrap(), [ip("10.0.0.4")]);
        assert_eq!(parse_targets("10.0.0.1-3").unwrap().len(), 3);
        assert_eq!(parse_targets("10.0.0.254-10.0.1.1").unwrap().len(), 4);
        assert_eq!(parse_targets("10.0.0.9, 10.0.0.1,10.0.0.1").unwrap(), [ip("10.0.0.1"), ip("10.0.0.9")]);
        assert_eq!(parse_targets("10.0.0.0/16").unwrap().len(), 65534);
        for bad in ["", "10.0.0.0/33", "10.0.0.9-3", "10.0.0.0/8", "0.0.0.0/0", "host", "10.0.0.1-300"] {
            assert!(parse_targets(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn neighbour_tables_parse() {
        let windows = "\r\nInterface: 192.168.1.5 --- 0x4\r\n  Internet Address      Physical Address      Type\r\n  192.168.1.1           b8-27-eb-01-02-03     dynamic\r\n  192.168.1.255         ff-ff-ff-ff-ff-ff     static\r\n  224.0.0.22            01-00-5e-00-00-16     static\r\n";
        let table = parse_arp_windows(windows);
        assert_eq!(table.len(), 1);
        assert_eq!(vendor(table[&ip("192.168.1.1")]), Some("Raspberry Pi"));
        let linux = "IP address       HW type     Flags       HW address            Mask     Device\n10.0.0.2         0x1         0x2         00:0c:29:aa:bb:cc     *        eth0\n10.0.0.3         0x1         0x0         00:00:00:00:00:00     *        eth0\n";
        let table = parse_arp_linux(linux);
        assert_eq!(table.len(), 1);
        assert_eq!(vendor(table[&ip("10.0.0.2")]), Some("VMware"));
    }

    #[test]
    fn vendors_are_looked_up_by_prefix() {
        assert!(VENDORS.len() >= 50);
        let look = |text: &str| vendor(text.parse().unwrap());
        assert_eq!(look("08:00:27:00:00:01"), Some("VirtualBox"));
        assert_eq!(look("52:54:00:00:00:01"), Some("QEMU/KVM"));
        assert_eq!(look("02:42:ac:11:00:02"), Some("Docker"));
        assert_eq!(look("da:a1:19:00:00:01"), Some("Private address"));
        assert_eq!(look("00:ff:fe:00:00:01"), None);
        let mut all: Vec<_> = VENDORS.iter().flat_map(|(_, p)| p.iter()).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count, "a prefix belongs to one maker");
    }

    struct Names;
    impl ReverseNames for Names {
        fn name(&self, ip: IpAddr) -> BoxFuture<'_, Option<String>> {
            Box::pin(async move { Some(format!("host-{ip}")) })
        }
    }

    #[tokio::test]
    async fn a_knock_waits_for_a_free_connection_slot() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let ports: Arc<[u16]> = vec![port].into();
        let none = Arc::new(tokio::sync::Semaphore::new(0));
        let waiting = check(ip("127.0.0.1"), ports.clone(), Duration::from_millis(400), None, none.clone());
        assert!(
            tokio::time::timeout(Duration::from_millis(600), waiting).await.is_err(),
            "no slot, no knock"
        );
        none.add_permits(1);
        let (_, found) = check(ip("127.0.0.1"), ports, Duration::from_millis(400), None, none).await;
        assert_eq!(found.unwrap().open, [port]);
    }

    #[tokio::test]
    async fn sweep_combines_knocking_neighbours_and_names() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let options = SweepOptions { ports: vec![port], timeout: Duration::from_millis(400), parallel: 4 };
        let arp = SystemArp {
            runner: Arc::new(Recorded::new(&[(
                "arp -a",
                "127.0.0.1 b8-27-eb-01-02-03 dynamic\n127.0.0.9 00-0c-29-01-02-03 dynamic\n10.9.9.9 00-0c-29-01-02-04 dynamic\n",
            )])),
            platform: Platform::Windows,
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let targets = [ip("127.0.0.1"), ip("127.0.0.9")];
        let found = sweep(&targets, &options, Some(&arp), Some(Arc::new(Names)), &Cancel::new(), Some(tx))
            .await
            .unwrap();
        assert_eq!(found.iter().map(|h| h.ip).collect::<Vec<_>>(), targets);
        assert_eq!(found[0].open, [port]);
        assert!(found[0].latency.is_some());
        assert_eq!(found[0].vendor, Some("Raspberry Pi"));
        assert_eq!(found[0].name.as_deref(), Some("host-127.0.0.1"));
        assert_eq!(found[1].vendor, Some("VMware"));
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            events.push(event);
        }
        assert!(events.iter().any(|e| matches!(e, SweepEvent::Found(h) if h.ip == targets[0])));
        assert_eq!(events.last(), Some(&SweepEvent::Progress { done: 2, total: 2 }));
    }

    #[test]
    fn only_a_ping_answer_with_a_time_to_live_counts() {
        let windows = "\r\nPinging 10.0.0.5 with 32 bytes of data:\r\nReply from 10.0.0.5: bytes=32 time<1ms TTL=128\r\n";
        assert_eq!(parse_echo(windows), Some(EchoReply { ttl: Some(128) }));
        let linux = "64 bytes from 10.0.0.6: icmp_seq=1 ttl=64 time=0.31 ms\n";
        assert_eq!(parse_echo(linux), Some(EchoReply { ttl: Some(64) }));
        let router = "Reply from 10.0.0.1: Destination host unreachable.\r\n";
        assert_eq!(parse_echo(router), None, "a router answering for the host is not the host");
        assert_eq!(parse_echo("Request timed out."), None);
    }

    /// Answers every ping from the addresses it holds.
    struct Pings(Vec<Ipv4Addr>);
    impl Echo for Pings {
        fn echo(&self, ip: Ipv4Addr) -> BoxFuture<'_, Option<EchoReply>> {
            let there = self.0.contains(&ip);
            Box::pin(async move { there.then_some(EchoReply { ttl: Some(64) }) })
        }
    }

    #[tokio::test]
    async fn a_host_that_only_answers_a_ping_is_found() {
        // A documentation address: nothing there answers a knock.
        let quiet = ip("192.0.2.7");
        let options = SweepOptions { ports: vec![9], timeout: Duration::from_millis(150), parallel: 4 };
        let echo: Arc<dyn Echo> = Arc::new(Pings(vec![quiet]));
        let found = sweep_with(
            &[quiet, ip("192.0.2.8")],
            &options,
            Some(echo),
            None,
            None,
            &Cancel::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].ip, found[0].ttl), (quiet, Some(64)));
    }

    #[tokio::test]
    async fn a_cancelled_sweep_stops() {
        let cancel = Cancel::new();
        cancel.cancel();
        let result = sweep(&[ip("127.0.0.1")], &SweepOptions::default(), None, None, &cancel, None).await;
        assert!(matches!(result, Err(Error::Cancelled)));
    }
}
