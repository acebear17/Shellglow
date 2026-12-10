// SPDX-License-Identifier: GPL-3.0-only
//! Wake-on-LAN: wake a sleeping computer by its hardware address.

use crate::{Error, Result};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use tokio::net::UdpSocket;

/// A hardware (MAC) address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mac(pub [u8; 6]);

impl std::str::FromStr for Mac {
    type Err = Error;
    /// Accepts `00:11:22:aa:bb:cc`, `00-11-22-AA-BB-CC`, `0011.22aa.bbcc` and `001122aabbcc`.
    fn from_str(s: &str) -> Result<Self> {
        let bad = || Error::Invalid(format!("\"{s}\" is not a hardware (MAC) address"));
        let text = s.trim();
        let digits: String = if text.contains([':', '-']) {
            // Some systems print `0:1c:42:0:0:8`, without leading zeros.
            let parts: Vec<&str> = text.split([':', '-']).collect();
            if parts.len() != 6 || parts.iter().any(|p| p.is_empty() || p.len() > 2) {
                return Err(bad());
            }
            parts.iter().map(|p| format!("{p:0>2}")).collect()
        } else {
            let parts: Vec<&str> = text.split('.').collect();
            if parts.len() != 1 && (parts.len() != 3 || parts.iter().any(|p| p.len() != 4)) {
                return Err(bad());
            }
            parts.concat()
        };
        if digits.len() != 12 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let value = u64::from_str_radix(&digits, 16).map_err(|_| bad())?;
        let [_, _, mac @ ..] = value.to_be_bytes();
        Ok(Self(mac))
    }
}

impl std::fmt::Display for Mac {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

/// Six `ff` bytes, the address sixteen times, then the SecureOn password if there is one.
pub fn magic_packet(mac: Mac, secure_on: Option<Mac>) -> Vec<u8> {
    let mut packet = vec![0xff; 6];
    for _ in 0..16 {
        packet.extend_from_slice(&mac.0);
    }
    if let Some(password) = secure_on {
        packet.extend_from_slice(&password.0);
    }
    packet
}

/// The usual destination: everyone on the local network, port 9.
pub const EVERYONE: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::BROADCAST), 9);

/// Send the packet to `to` (normally [`EVERYONE`] or a subnet's broadcast address).
pub async fn wake(mac: Mac, secure_on: Option<Mac>, to: SocketAddr) -> Result<()> {
    let from: SocketAddr = match to {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(from).await?;
    if to.is_ipv4() {
        socket.set_broadcast(true)?;
    }
    socket.send_to(&magic_packet(mac, secure_on), to).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_addresses_parse_in_every_common_style() {
        let want = Mac([0x00, 0x11, 0x22, 0xaa, 0xbb, 0xcc]);
        for text in
            ["00:11:22:aa:bb:cc", "00-11-22-AA-BB-CC", "0011.22aa.bbcc", "001122AABBCC", "0:11:22:aa:bb:cc"]
        {
            assert_eq!(text.parse::<Mac>().unwrap(), want, "{text}");
        }
        assert_eq!(want.to_string(), "00:11:22:aa:bb:cc");
        for bad in [
            "",
            "00:11:22:33:44",
            "00:11:22:33:44:gg",
            "0011.22aa",
            "00112233445",
            "+01122334455",
            "0:1:2:3:4:",
        ] {
            assert!(bad.parse::<Mac>().is_err(), "{bad}");
        }
    }

    #[test]
    fn packet_has_the_right_shape() {
        let mac = Mac([1, 2, 3, 4, 5, 6]);
        let packet = magic_packet(mac, None);
        assert_eq!(packet.len(), 102);
        assert_eq!(&packet[..6], &[0xff; 6]);
        assert!(packet[6..].chunks(6).all(|c| c == mac.0));
        assert_eq!(magic_packet(mac, Some(Mac([9; 6])))[102..], [9; 6]);
    }

    #[tokio::test]
    async fn packet_arrives_over_udp() {
        let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mac = Mac([1, 2, 3, 4, 5, 6]);
        wake(mac, None, listener.local_addr().unwrap()).await.unwrap();
        let mut buffer = [0u8; 256];
        let (n, _) = listener.recv_from(&mut buffer).await.unwrap();
        assert_eq!(buffer[..n], magic_packet(mac, None));
    }
}
