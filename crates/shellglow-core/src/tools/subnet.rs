// SPDX-License-Identifier: GPL-3.0-only
//! Subnet calculator for IPv4 and IPv6.

use crate::{Error, Result};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// A network such as `192.168.1.0/24`, remembering the address it was asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subnet {
    pub address: IpAddr,
    pub prefix: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubnetInfo {
    pub network: IpAddr,
    /// The last address. For IPv4 networks larger than /31 it means "everyone".
    pub last: IpAddr,
    pub mask: IpAddr,
    pub wildcard: IpAddr,
    pub first_host: IpAddr,
    pub last_host: IpAddr,
    pub usable_hosts: u128,
    pub scope: &'static str,
}

impl std::str::FromStr for Subnet {
    type Err = Error;
    /// Accepts `10.0.0.5/24`, `10.0.0.5/255.255.255.0`, `10.0.0.5 255.255.255.0`, `fd00::1/64` and a bare address.
    fn from_str(s: &str) -> Result<Self> {
        let bad = || Error::Invalid(format!("\"{s}\" is not a network, such as 192.168.1.0/24"));
        let s = s.trim();
        let (address, size) = match s.split_once(['/', ' ']) {
            Some((address, size)) => (address, Some(size.trim())),
            None => (s, None),
        };
        let address: IpAddr = address.parse().map_err(|_| bad())?;
        let most = if address.is_ipv4() { 32 } else { 128 };
        let prefix = match size {
            None => most,
            Some(size) => match size.parse::<Ipv4Addr>() {
                Ok(mask) if address.is_ipv4() => prefix_of(mask).ok_or_else(bad)?,
                _ => size.parse::<u8>().ok().filter(|p| *p <= most).ok_or_else(bad)?,
            },
        };
        Ok(Self { address, prefix })
    }
}

impl std::fmt::Display for Subnet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.network(), self.prefix)
    }
}

/// The mask of an address written with its network size, such as "10.0.0.0/22".
pub fn mask_of(text: &str) -> Option<String> {
    let s: Subnet = text.trim().parse().ok().filter(|_| text.contains('/'))?;
    Some(s.info().mask.to_string())
}

/// An address with its size behind it, or with a mask beside it.
pub fn parse_with_mask(address: &str, mask: &str) -> Result<Subnet> {
    let (address, mask) = (address.trim(), mask.trim().trim_start_matches('/'));
    if address.contains('/') {
        return address.parse();
    }
    if mask.is_empty() {
        return Err(Error::Invalid("add a size, such as /24, or a subnet mask".into()));
    }
    format!("{address}/{mask}").parse()
}

/// The lines a person reads. Very small networks have no network or broadcast address of their own.
pub fn lines(s: &Subnet) -> Vec<(&'static str, String)> {
    let i = s.info();
    let v4 = s.address.is_ipv4();
    let mut out = vec![("CIDR", s.to_string()), ("Subnet Mask", i.mask.to_string())];
    let single = i.usable_hosts == 1;
    // A pair (/31 and /127) and a single address use every address they have.
    let small = single || i.usable_hosts == 2 && i.first_host == i.network;
    if single {
        out.push(("Address", i.network.to_string()));
    } else {
        if !small {
            out.push(("Network Address", i.network.to_string()));
        }
        out.push(("First Usable Address", i.first_host.to_string()));
        out.push(("Last Usable Address", i.last_host.to_string()));
        if v4 && !small {
            out.push(("Broadcast Address", i.last.to_string()));
        }
    }
    out.push(("Usable Addresses", i.usable_hosts.to_string()));
    out
}

fn prefix_of(mask: Ipv4Addr) -> Option<u8> {
    let bits = u32::from(mask);
    let ones = bits.leading_ones();
    (ones + bits.trailing_zeros() >= 32 || bits == 0).then_some(ones as u8)
}

impl Subnet {
    fn width(&self) -> u32 {
        if self.address.is_ipv4() { 32 } else { 128 }
    }
    fn number(ip: IpAddr) -> u128 {
        match ip {
            IpAddr::V4(ip) => u32::from(ip).into(),
            IpAddr::V6(ip) => ip.into(),
        }
    }
    fn ip(&self, number: u128) -> IpAddr {
        match self.address {
            IpAddr::V4(_) => Ipv4Addr::from(number as u32).into(),
            IpAddr::V6(_) => Ipv6Addr::from(number).into(),
        }
    }
    /// The bits that tell hosts apart.
    fn host_bits(&self) -> u128 {
        let bits = self.width() - u32::from(self.prefix);
        1u128.checked_shl(bits).map_or(u128::MAX, |size| size - 1)
    }
    pub fn network(&self) -> IpAddr {
        self.ip(Self::number(self.address) & !self.host_bits())
    }
    pub fn last(&self) -> IpAddr {
        self.ip(Self::number(self.address) | self.host_bits())
    }
    pub fn contains(&self, ip: IpAddr) -> bool {
        ip.is_ipv4() == self.address.is_ipv4()
            && Self::number(ip) & !self.host_bits() == Self::number(self.network())
    }

    pub fn info(&self) -> SubnetInfo {
        let hosts = self.host_bits();
        let all = if self.address.is_ipv4() { u128::from(u32::MAX) } else { u128::MAX };
        let (network, last) = (Self::number(self.network()), Self::number(self.last()));
        // Only IPv4 sets aside its first and last address, and not when there are just one or two.
        let aside = u128::from(self.address.is_ipv4() && hosts > 1);
        SubnetInfo {
            network: self.ip(network),
            last: self.ip(last),
            mask: self.ip(all & !hosts),
            wildcard: self.ip(hosts),
            first_host: self.ip(network + aside),
            last_host: self.ip(last - aside),
            usable_hosts: (hosts - aside * 2).saturating_add(1),
            scope: scope(self.address),
        }
    }

    /// Cut into equal parts of `prefix` bits (at most 4096 parts).
    pub fn split(&self, prefix: u8) -> Result<Vec<Subnet>> {
        if prefix < self.prefix || u32::from(prefix) > self.width() || prefix - self.prefix > 12 {
            return Err(Error::Invalid(format!("cannot split {self} into /{prefix} networks")));
        }
        let part = Subnet { address: self.network(), prefix };
        let size = part.host_bits().saturating_add(1);
        let start = Self::number(part.address);
        let count = 1u128 << (prefix - self.prefix);
        Ok((0..count).map(|n| Subnet { address: self.ip(start + n.saturating_mul(size)), prefix }).collect())
    }
}

/// What kind of address this is.
pub fn scope(ip: IpAddr) -> &'static str {
    match ip {
        _ if ip.is_loopback() => "this computer",
        _ if ip.is_unspecified() => "unspecified",
        _ if ip.is_multicast() => "multicast",
        IpAddr::V4(ip) if ip.is_private() => "private",
        IpAddr::V4(ip) if ip.is_link_local() => "link-local",
        IpAddr::V4(ip) if ip.is_documentation() => "documentation",
        IpAddr::V4(ip) if ip.is_broadcast() => "broadcast",
        IpAddr::V4(ip) if matches!(ip.octets(), [100, 64..=127, _, _]) => "carrier private",
        IpAddr::V6(ip) if ip.is_unique_local() => "private",
        IpAddr::V6(ip) if ip.is_unicast_link_local() => "link-local",
        IpAddr::V6(ip) if matches!(ip.segments(), [0x2001, 0xdb8, ..]) => "documentation",
        _ => "public",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_networks_have_no_network_or_broadcast_address() {
        let names = |t: &str| lines(&t.parse().unwrap()).into_iter().map(|l| l.0).collect::<Vec<_>>();
        let value = |t: &str, n: &str| {
            lines(&t.parse().unwrap()).into_iter().find(|l| l.0 == n).map(|l| l.1).unwrap_or_default()
        };
        assert_eq!(value("10.0.1.9/22", "Network Address"), "10.0.0.0");
        assert_eq!(value("10.0.1.9/22", "First Usable Address"), "10.0.0.1");
        assert_eq!(value("10.0.1.9/22", "Last Usable Address"), "10.0.3.254");
        assert_eq!(value("10.0.1.9/22", "Broadcast Address"), "10.0.3.255");
        assert_eq!(value("10.0.0.1/30", "Broadcast Address"), "10.0.0.3");
        assert!(!names("10.0.0.0/31").contains(&"Broadcast Address"));
        assert!(!names("10.0.0.0/31").contains(&"Network Address"));
        assert_eq!(value("10.0.0.0/31", "Last Usable Address"), "10.0.0.1");
        assert_eq!(value("10.0.0.7/32", "Address"), "10.0.0.7");
        assert!(!names("2001:db8::/64").contains(&"Broadcast Address"));
        assert_eq!(mask_of("10.0.0.0/22").as_deref(), Some("255.255.252.0"));
        assert_eq!(mask_of("10.0.0.0"), None);
        assert_eq!(parse_with_mask("10.0.0.5", "255.255.255.0").unwrap().to_string(), "10.0.0.0/24");
        assert_eq!(parse_with_mask("10.0.0.5", "/24").unwrap().to_string(), "10.0.0.0/24");
        assert!(
            parse_with_mask("10.0.0.5", "").is_err() && parse_with_mask("10.0.0.5", "255.0.255.0").is_err()
        );
    }

    fn info(text: &str) -> SubnetInfo {
        text.parse::<Subnet>().unwrap().info()
    }
    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_home_network() {
        let i = info("192.168.1.77/24");
        assert_eq!((i.network, i.last), (ip("192.168.1.0"), ip("192.168.1.255")));
        assert_eq!((i.mask, i.wildcard), (ip("255.255.255.0"), ip("0.0.0.255")));
        assert_eq!((i.first_host, i.last_host), (ip("192.168.1.1"), ip("192.168.1.254")));
        assert_eq!((i.usable_hosts, i.scope), (254, "private"));
    }

    #[test]
    fn the_smallest_and_largest_networks() {
        assert_eq!(info("10.0.0.0/31").usable_hosts, 2);
        assert_eq!(info("10.0.0.0/32").usable_hosts, 1);
        assert_eq!(info("10.0.0.9").first_host, ip("10.0.0.9"));
        assert_eq!(info("0.0.0.0/0").usable_hosts, (1 << 32) - 2);
        assert_eq!(info("::/0").usable_hosts, u128::MAX);
        assert_eq!(info("fd00::1/64").usable_hosts, 1 << 64);
        assert_eq!(info("fd00::1/64").last, ip("fd00::ffff:ffff:ffff:ffff"));
    }

    #[test]
    fn masks_and_mistakes() {
        assert_eq!("10.1.2.3/255.255.0.0".parse::<Subnet>().unwrap().to_string(), "10.1.0.0/16");
        assert_eq!("10.1.2.3 255.255.255.252".parse::<Subnet>().unwrap().to_string(), "10.1.2.0/30");
        assert_eq!("10.1.2.3/0.0.0.0".parse::<Subnet>().unwrap().prefix, 0);
        for bad in ["", "10.0.0.0/33", "fd00::/129", "10.0.0.0/255.0.255.0", "fd00::/255.0.0.0", "x/8"] {
            assert!(bad.parse::<Subnet>().is_err(), "{bad}");
        }
    }

    #[test]
    fn contains_and_split() {
        let net: Subnet = "10.0.0.0/22".parse().unwrap();
        assert!(net.contains(ip("10.0.3.255")) && !net.contains(ip("10.0.4.0")) && !net.contains(ip("::1")));
        let parts = net.split(24).unwrap();
        assert_eq!(
            parts.iter().map(Subnet::to_string).collect::<Vec<_>>(),
            ["10.0.0.0/24", "10.0.1.0/24", "10.0.2.0/24", "10.0.3.0/24"]
        );
        assert_eq!(
            "fd00::/48".parse::<Subnet>().unwrap().split(52).unwrap()[15].to_string(),
            "fd00:0:0:f000::/52"
        );
        assert!(net.split(8).is_err() && net.split(33).is_err());
        assert!("10.0.0.0/8".parse::<Subnet>().unwrap().split(32).is_err());
    }

    #[test]
    fn scopes() {
        assert_eq!(scope(ip("127.0.0.1")), "this computer");
        assert_eq!(scope(ip("100.64.1.1")), "carrier private");
        assert_eq!(scope(ip("8.8.8.8")), "public");
        assert_eq!(scope(ip("fe80::1")), "link-local");
        assert_eq!(scope(ip("fd12::1")), "private");
    }
}
