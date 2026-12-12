// SPDX-License-Identifier: GPL-3.0-only
//! From what a person filled in to a server that can be started.

use super::{DhcpRange, PlatformRunner, PlatformShell, ServerConfig, ServerGuard, ServerKind};
use crate::secret::Secret;
use crate::settings::Settings;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::Arc;

/// What was filled in, as text.
#[derive(Default)]
pub struct Wanted {
    pub folder: String,
    pub password: Secret,
    pub port: String,
    /// Whether others may change files.
    pub writes: bool,
    /// Jobs for the scheduler, names for DNS.
    pub list: String,
    /// NTP: the stratum to give, 1 to 15; the usual one when empty.
    pub stratum: String,
    pub dhcp: WantedRange,
    pub reservations: Vec<super::Reservation>,
}

#[derive(Default)]
pub struct WantedRange {
    pub server: String,
    pub first: String,
    pub last: String,
    pub mask: String,
    pub router: String,
    pub dns: String,
    pub minutes: String,
}

/// What still has to be put right first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Folder,
    Port,
    /// It is only for other computers, and those may not connect.
    Network,
    Address,
    /// An NTP stratum outside 1 to 15.
    Stratum,
}

/// The setting that allows each kind.
pub const KINDS: [(ServerKind, &str); 11] = [
    (ServerKind::Http, "servers.http"),
    (ServerKind::Ftp, "servers.ftp"),
    (ServerKind::Tftp, "servers.tftp"),
    (ServerKind::Ssh, "servers.ssh"),
    (ServerKind::Telnet, "servers.telnet"),
    (ServerKind::Cron, "servers.cron"),
    (ServerKind::Dns, "servers.dns"),
    (ServerKind::Dhcp, "servers.dhcp"),
    (ServerKind::Iperf, "servers.iperf"),
    (ServerKind::Ntp, "servers.ntp"),
    (ServerKind::Syslog, "servers.syslog"),
];

/// The port a server starts on when none is typed. Linux keeps the low ones for the administrator.
pub fn usual_port(kind: ServerKind) -> u16 {
    match kind.usual_port() {
        p if p < 1024 && !cfg!(windows) && kind != ServerKind::Dhcp => p + 8000,
        p => p,
    }
}

/// This computer's address on the network it uses. Nothing is sent to find out.
pub fn own_address() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(a) if !a.is_unspecified() => Some(a),
        _ => None,
    }
}

impl WantedRange {
    fn range(&self) -> Option<DhcpRange> {
        let ip = |t: &str| t.trim().parse::<Ipv4Addr>().ok();
        let router = self.router.trim();
        Some(DhcpRange {
            server: ip(&self.server)?,
            first: ip(&self.first)?,
            last: ip(&self.last)?,
            mask: ip(&self.mask)?,
            router: if router.is_empty() { None } else { Some(ip(router)?) },
            dns: self.dns.split([',', ' ']).filter(|w| !w.is_empty()).map(ip).collect::<Option<Vec<_>>>()?,
            lease_secs: self.minutes.trim().parse::<u32>().ok()?.checked_mul(60)?,
        })
    }
}

/// What the settings allow.
pub fn guard(set: &Settings) -> ServerGuard {
    ServerGuard {
        enabled: set.bool("servers.enabled"),
        allow_non_loopback: set.bool("servers.allow_non_loopback"),
        allowed: KINDS.iter().filter(|(_, key)| set.bool(key)).map(|(kind, _)| *kind).collect(),
    }
}

/// The server as it would be started.
pub fn prepare(
    kind: ServerKind,
    wanted: Wanted,
    guard: &ServerGuard,
) -> std::result::Result<ServerConfig, Problem> {
    let folder = wanted.folder.trim();
    if kind.uses_root() && !std::path::Path::new(folder).is_dir() {
        return Err(Problem::Folder);
    }
    let mut cfg = ServerConfig::new(kind, folder);
    cfg.port = match wanted.port.trim() {
        "" => usual_port(kind),
        p => p.parse().map_err(|_| Problem::Port)?,
    };
    cfg.read_only = !wanted.writes;
    let network = guard.allow_non_loopback;
    // "Any free port" is only known once the server listens, which for other computers would be before the
    // firewall is asked: on Windows nothing would keep Public networks out until then (ADR 0024).
    if network && cfg.port == 0 {
        return Err(Problem::Port);
    }
    if network {
        cfg.bind = Ipv4Addr::UNSPECIFIED.into();
    }
    match kind {
        ServerKind::Cron => {
            // Typed by the person, never read from a folder that others may write to.
            cfg.crontab = wanted.list;
            cfg.runner = Some(Arc::new(PlatformRunner::default()));
        }
        // The same shape as a system's hosts file: an address, then its names.
        ServerKind::Dns => {
            for line in wanted.list.lines() {
                let mut words = line.split('#').next().unwrap_or("").split_whitespace();
                if let Some(ip) = words.next().and_then(|w| w.parse().ok()) {
                    cfg.hosts.extend(words.map(|n| (n.to_string(), ip)));
                }
            }
        }
        ServerKind::Telnet => cfg.shell = Some(Arc::new(PlatformShell::default())),
        ServerKind::Ntp => {
            cfg.stratum = match wanted.stratum.trim() {
                "" => super::NTP_STRATUM,
                s => s.parse().ok().filter(|s| super::NTP_STRATA.contains(s)).ok_or(Problem::Stratum)?,
            };
        }
        ServerKind::Dhcp => {
            // Devices are other computers, so it makes no sense without them.
            if !network {
                return Err(Problem::Network);
            }
            let range = wanted.dhcp.range().ok_or(Problem::Address)?;
            cfg.bind = range.server.into();
            cfg.dhcp = Some(range);
            cfg.reservations = wanted.reservations;
        }
        _ => {}
    }
    if !wanted.password.is_empty() {
        cfg.user = Some("shellglow".into());
        cfg.password = Some(wanted.password);
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard(network: bool) -> ServerGuard {
        ServerGuard {
            enabled: true,
            allow_non_loopback: network,
            allowed: ServerKind::ALL.into_iter().collect(),
        }
    }
    fn wanted() -> Wanted {
        Wanted { folder: std::env::temp_dir().to_string_lossy().into_owned(), ..Wanted::default() }
    }

    #[test]
    fn what_is_wrong_is_named() {
        let no_folder = Wanted::default();
        assert_eq!(prepare(ServerKind::Http, no_folder, &guard(false)).err(), Some(Problem::Folder));
        let port = Wanted { port: "99999".into(), ..wanted() };
        assert_eq!(prepare(ServerKind::Http, port, &guard(false)).err(), Some(Problem::Port));
        let any = || Wanted { port: "0".into(), ..wanted() };
        assert_eq!(prepare(ServerKind::Http, any(), &guard(true)).err(), Some(Problem::Port));
        assert_eq!(prepare(ServerKind::Http, any(), &guard(false)).unwrap().port, 0);
        assert_eq!(prepare(ServerKind::Dhcp, wanted(), &guard(false)).err(), Some(Problem::Network));
        assert_eq!(prepare(ServerKind::Dhcp, wanted(), &guard(true)).err(), Some(Problem::Address));
        for bad in ["0", "16", "-1", "ten", "300"] {
            let w = Wanted { stratum: bad.into(), ..wanted() };
            assert_eq!(prepare(ServerKind::Ntp, w, &guard(false)).err(), Some(Problem::Stratum), "{bad}");
        }
    }

    #[test]
    fn ntp_takes_the_stratum_typed_or_the_usual_one() {
        let typed =
            |s: &str| prepare(ServerKind::Ntp, Wanted { stratum: s.into(), ..wanted() }, &guard(false));
        assert_eq!(typed("").unwrap().stratum, super::super::NTP_STRATUM);
        assert_eq!(typed(" 1 ").unwrap().stratum, 1);
        assert_eq!(typed("15").unwrap().stratum, 15);
    }

    #[test]
    fn servers_stay_on_this_computer_and_read_only_unless_asked() {
        let cfg = prepare(ServerKind::Http, wanted(), &guard(false)).unwrap();
        assert!(cfg.bind.is_loopback() && cfg.read_only && cfg.password.is_none());
        let list = Wanted { list: "10.0.0.5 nas files # the shelf\nbad line\n".into(), ..wanted() };
        let cfg = prepare(ServerKind::Dns, list, &guard(false)).unwrap();
        assert_eq!(cfg.hosts.len(), 2);
    }
}
