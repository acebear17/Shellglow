// SPDX-License-Identifier: GPL-3.0-only
//! Which ports are in use, and by whom.
//!
//! Windows: `netstat -ano`. Linux: `/proc/net/*`, plus `/proc/*/fd` to learn which process owns a socket.

use super::{CommandRunner, Platform};
use crate::Result;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Proto {
    Tcp,
    Tcp6,
    Udp,
    Udp6,
}

impl Proto {
    pub fn is_tcp(self) -> bool {
        matches!(self, Self::Tcp | Self::Tcp6)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketState {
    Listening,
    Established,
    SynSent,
    SynReceived,
    FinWait1,
    FinWait2,
    TimeWait,
    CloseWait,
    LastAck,
    Closing,
    Closed,
    /// UDP sockets have no state; unknown names are kept as they are.
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Socket {
    pub proto: Proto,
    pub local: SocketAddr,
    /// None when nobody is connected.
    pub remote: Option<SocketAddr>,
    pub state: Option<SocketState>,
    pub pid: Option<u32>,
    /// Linux: ties the socket to the process that owns it.
    pub inode: Option<u64>,
}

/// Read what `netstat -ano` prints. Works whatever language Windows speaks.
pub fn parse_netstat(text: &str) -> Vec<Socket> {
    text.lines().filter_map(netstat_line).collect()
}

fn netstat_line(line: &str) -> Option<Socket> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let local = address(parts.get(1)?)?;
    let proto = match (parts.first()?.to_ascii_uppercase().as_str(), local.is_ipv4()) {
        ("TCP", true) => Proto::Tcp,
        ("TCP", false) => Proto::Tcp6,
        ("UDP", true) => Proto::Udp,
        ("UDP", false) => Proto::Udp6,
        _ => return None,
    };
    let remote = address(parts.get(2)?).filter(|a| a.port() != 0);
    let pid = parts.last()?.parse().ok();
    let state = proto.is_tcp().then(|| {
        let word = parts.get(3).copied().unwrap_or_default();
        match state_by_name(word) {
            // State names are translated, but only a listening socket has no remote port.
            SocketState::Other(_) if remote.is_none() => SocketState::Listening,
            state => state,
        }
    });
    Some(Socket { proto, local, remote, state, pid, inode: None })
}

/// `1.2.3.4:80`, `[::1]:80` or `[fe80::1%4]:80`; `*:*` is nothing.
fn address(text: &str) -> Option<SocketAddr> {
    let (host, port) = text.rsplit_once(':')?;
    let port = port.parse().ok()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = host.split('%').next()?;
    Some(SocketAddr::new(host.parse().ok()?, port))
}

fn state_by_name(word: &str) -> SocketState {
    match word.to_ascii_uppercase().as_str() {
        "LISTENING" | "LISTEN" => SocketState::Listening,
        "ESTABLISHED" => SocketState::Established,
        "SYN_SENT" => SocketState::SynSent,
        "SYN_RECEIVED" | "SYN_RECV" => SocketState::SynReceived,
        "FIN_WAIT_1" => SocketState::FinWait1,
        "FIN_WAIT_2" => SocketState::FinWait2,
        "TIME_WAIT" => SocketState::TimeWait,
        "CLOSE_WAIT" => SocketState::CloseWait,
        "LAST_ACK" => SocketState::LastAck,
        "CLOSING" => SocketState::Closing,
        "CLOSED" => SocketState::Closed,
        _ => SocketState::Other(word.to_string()),
    }
}

/// Read one of `/proc/net/tcp`, `tcp6`, `udp` or `udp6`.
pub fn parse_proc_net(proto: Proto, text: &str) -> Vec<Socket> {
    text.lines().filter_map(|line| proc_line(proto, line)).collect()
}

fn proc_line(proto: Proto, line: &str) -> Option<Socket> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if !parts.first()?.ends_with(':') {
        return None;
    }
    let local = hex_address(parts.get(1)?)?;
    let remote = hex_address(parts.get(2)?).filter(|a| a.port() != 0);
    let state = proto.is_tcp().then(|| {
        let code = parts.get(3).copied().unwrap_or_default();
        match u8::from_str_radix(code, 16) {
            Ok(1) => SocketState::Established,
            Ok(2) => SocketState::SynSent,
            Ok(3) | Ok(12) => SocketState::SynReceived,
            Ok(4) => SocketState::FinWait1,
            Ok(5) => SocketState::FinWait2,
            Ok(6) => SocketState::TimeWait,
            Ok(7) => SocketState::Closed,
            Ok(8) => SocketState::CloseWait,
            Ok(9) => SocketState::LastAck,
            Ok(10) => SocketState::Listening,
            Ok(11) => SocketState::Closing,
            _ => SocketState::Other(code.to_string()),
        }
    });
    let inode = parts.get(9).and_then(|i| i.parse().ok()).filter(|i| *i != 0);
    Some(Socket { proto, local, remote, state, pid: None, inode })
}

/// The kernel prints addresses as 32-bit words in the machine's own (little-endian) byte order.
fn hex_address(text: &str) -> Option<SocketAddr> {
    let (host, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let word = |at: usize| {
        let part = host.get(at * 8..at * 8 + 8)?;
        Some(u32::from_str_radix(part, 16).ok()?.swap_bytes())
    };
    let ip: IpAddr = match host.len() {
        8 => Ipv4Addr::from(word(0)?).into(),
        32 => {
            let bits = (0..4).try_fold(0u128, |all, at| Some(all << 32 | u128::from(word(at)?)))?;
            Ipv6Addr::from(bits).into()
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// Read `ls -l /proc/<pid>/fd`: which process has which socket open.
pub fn parse_fd_listing(text: &str) -> HashMap<u64, u32> {
    let mut owners = HashMap::new();
    let mut pid = None;
    for line in text.lines() {
        if let Some(folder) = line.strip_prefix("/proc/") {
            pid = folder.split('/').next().and_then(|p| p.parse().ok());
        } else if let Some((_, rest)) = line.rsplit_once("socket:[")
            && let (Some(pid), Ok(inode)) = (pid, rest.trim_end().trim_end_matches(']').parse())
        {
            owners.entry(inode).or_insert(pid);
        }
    }
    owners
}

/// Every TCP and UDP socket on the system `runner` reaches, listening ones first.
pub async fn list(runner: &dyn CommandRunner, platform: Platform) -> Result<Vec<Socket>> {
    let mut sockets = match platform {
        Platform::Windows => parse_netstat(&runner.run("netstat", &["-ano"]).await?),
        Platform::Linux => {
            let mut all = parse_proc_net(Proto::Tcp, &runner.run("cat", &["/proc/net/tcp"]).await?);
            for (proto, path) in [
                (Proto::Tcp6, "/proc/net/tcp6"),
                (Proto::Udp, "/proc/net/udp"),
                (Proto::Udp6, "/proc/net/udp6"),
            ] {
                // A system with IPv6 turned off has no tcp6 or udp6.
                if let Ok(text) = runner.run("cat", &[path]).await {
                    all.extend(parse_proc_net(proto, &text));
                }
            }
            // Other people's processes are unreadable without root, so this may only fill some in.
            if let Ok(text) = runner.run("sh", &["-c", FD_COMMAND]).await {
                let owners = parse_fd_listing(&text);
                for socket in &mut all {
                    socket.pid = socket.inode.and_then(|i| owners.get(&i)).copied();
                }
            }
            all
        }
    };
    sockets.sort_by_key(|s| (s.state != Some(SocketState::Listening), s.proto, s.local.port()));
    Ok(sockets)
}

const FD_COMMAND: &str = "ls -l /proc/[0-9]*/fd 2>/dev/null; true";

#[cfg(test)]
mod tests {
    use super::super::testing::Recorded;
    use super::*;

    const NETSTAT: &str = "\r\nActive Connections\r\n\r\n  Proto  Local Address          Foreign Address        State           PID\r\n  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1204\r\n  TCP    192.168.1.5:50123      140.82.112.3:443       ESTABLISHED     8812\r\n  TCP    [::1]:8080             [::]:0                 ABH\u{d6}REN         4\r\n  UDP    0.0.0.0:5353           *:*                                    2960\r\n  UDP    [fe80::1%4]:1900       *:*                                    77\r\n";

    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:0CEA 00000000:0000 0A 00000000:00000000 00:00000000 00000000   112        0 24001 1 0 100 0 0 10 0\n   1: 0501A8C0:D431 0370528C:01BB 01 00000000:00000000 02:000A 00000000  1000        0 31337 2 0 20 4 30 10 -1\n";
    const TCP6: &str = "  sl  local_address remote_address st tx_queue\n   0: 00000000000000000000000001000000:0016 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 555 1\n";

    #[test]
    fn netstat_rows_parse_in_any_language() {
        let rows = parse_netstat(NETSTAT);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].state, Some(SocketState::Listening));
        assert_eq!((rows[0].proto, rows[0].pid, rows[0].remote), (Proto::Tcp, Some(1204), None));
        assert_eq!(rows[1].remote, Some("140.82.112.3:443".parse().unwrap()));
        assert_eq!(rows[1].state, Some(SocketState::Established));
        assert_eq!((rows[2].proto, rows[2].state.clone()), (Proto::Tcp6, Some(SocketState::Listening)));
        assert_eq!((rows[3].proto, rows[3].state.clone(), rows[3].pid), (Proto::Udp, None, Some(2960)));
        assert_eq!(rows[4].local, "[fe80::1]:1900".parse().unwrap());
    }

    #[test]
    fn proc_rows_parse_both_address_families() {
        let rows = parse_proc_net(Proto::Tcp, TCP);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].local, "127.0.0.1:3306".parse().unwrap());
        assert_eq!((rows[0].state.clone(), rows[0].inode), (Some(SocketState::Listening), Some(24001)));
        assert_eq!(rows[1].local, "192.168.1.5:54321".parse().unwrap());
        assert_eq!(rows[1].remote, Some("140.82.112.3:443".parse().unwrap()));
        let rows = parse_proc_net(Proto::Tcp6, TCP6);
        assert_eq!(rows[0].local, "[::1]:22".parse().unwrap());
    }

    #[test]
    fn broken_rows_are_skipped() {
        assert!(parse_netstat("TCP\nTCP x y z\n").is_empty());
        assert!(parse_proc_net(Proto::Tcp, "0: 01:02\n 1: 0100007F 0A\n").is_empty());
    }

    #[tokio::test]
    async fn linux_listing_names_the_owning_process() {
        let fds = "/proc/10/fd:\ntotal 0\nlrwx------ 1 me me 64 Jan 1 00:00 3 -> socket:[555]\n\n/proc/77/fd:\nlrwx------ 1 me me 64 Jan 1 00:00 4 -> socket:[31337]\nl-wx------ 1 me me 64 Jan 1 00:00 5 -> /dev/null\n";
        let runner = Recorded::new(&[
            ("cat /proc/net/tcp", TCP),
            ("cat /proc/net/tcp6", TCP6),
            (&format!("sh -c {FD_COMMAND}"), fds),
        ]);
        let rows = list(&runner, Platform::Linux).await.unwrap();
        assert_eq!(rows.iter().map(|r| r.local.port()).collect::<Vec<_>>(), [3306, 22, 54321]);
        assert_eq!(rows.iter().map(|r| r.pid).collect::<Vec<_>>(), [None, Some(10), Some(77)]);
    }

    #[tokio::test]
    async fn windows_listing_puts_listening_ports_first() {
        let rows = list(&Recorded::new(&[("netstat -ano", NETSTAT)]), Platform::Windows).await.unwrap();
        assert_eq!(rows.iter().map(|r| r.local.port()).collect::<Vec<_>>(), [135, 8080, 50123, 5353, 1900]);
    }
}
