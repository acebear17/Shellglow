// SPDX-License-Identifier: GPL-3.0-only
//! Graphical programs over SSH: finds an X server on this computer and guards it with a fresh cookie.

use crate::{Error, Result};

/// Where the X server is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub host: String,
    pub number: u16,
    /// A Unix socket, when the display is local to this computer.
    pub socket: Option<String>,
}

/// Read a DISPLAY value. Windows programs listen on 127.0.0.1 and need no variable.
pub fn parse(display: &str) -> Option<Display> {
    let (host, rest) = display.rsplit_once(':')?;
    let number: u16 = rest.split('.').next()?.parse().ok()?;
    let local = host.is_empty() || host == "unix";
    Some(Display {
        host: if local { "127.0.0.1".into() } else { host.to_string() },
        number,
        socket: (local && cfg!(unix)).then(|| format!("/tmp/.X11-unix/X{number}")),
    })
}

pub fn from_env() -> Display {
    std::env::var("DISPLAY").ok().and_then(|d| parse(&d)).unwrap_or(Display {
        host: "127.0.0.1".into(),
        number: 0,
        socket: None,
    })
}

/// Whether an X server answers. When none does, the person is shown how to set one up.
pub async fn available(d: &Display) -> bool {
    #[cfg(unix)]
    if let Some(s) = &d.socket {
        return tokio::net::UnixStream::connect(s).await.is_ok();
    }
    let t = std::time::Duration::from_millis(400);
    let Some(port) = port_of(d) else { return false };
    matches!(
        tokio::time::timeout(t, tokio::net::TcpStream::connect((d.host.as_str(), port))).await,
        Ok(Ok(_))
    )
}

/// The port an X server listens on for a display; none for numbers past the last port.
fn port_of(d: &Display) -> Option<u16> {
    6000u16.checked_add(d.number)
}

pub async fn connect(d: &Display) -> Result<super::net::AnyStream> {
    #[cfg(unix)]
    if let Some(s) = &d.socket {
        return Ok(Box::new(tokio::net::UnixStream::connect(s).await?));
    }
    let port = port_of(d).ok_or_else(|| Error::Invalid(format!("display {} has no port", d.number)))?;
    let s = tokio::net::TcpStream::connect((d.host.as_str(), port))
        .await
        .map_err(|e| Error::Connect(format!("no X server is running ({e})")))?;
    Ok(Box::new(s))
}

pub const COOKIE: &str = "MIT-MAGIC-COOKIE-1";

/// A fresh cookie, as hex. The remote side only ever sees this one.
pub fn new_cookie() -> Result<String> {
    let mut b = [0u8; 16];
    // One that can be guessed would guard nothing.
    getrandom::fill(&mut b).map_err(|_| Error::Unsupported("this computer has no random numbers".into()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The X server's own cookie for a display, from this person's `.Xauthority`; none when it needs none.
pub fn real_cookie(d: &Display) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let file = std::env::var_os("XAUTHORITY")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(dirs::home_dir()?.join(".Xauthority")))?;
    let all = zeroize::Zeroizing::new(std::fs::read(file).ok()?);
    cookie_in(&all, d, this_host().as_deref())
}

/// This computer's name, as `.Xauthority` writes it for its own displays.
fn this_host() -> Option<Vec<u8>> {
    #[cfg(unix)]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .ok();
    #[cfg(not(unix))]
    let name = std::env::var("COMPUTERNAME").ok();
    let name = name?.trim().to_string();
    (!name.is_empty()).then(|| name.into_bytes())
}

/// Families of `.Xauthority` entries.
const FAMILY_INTERNET: u16 = 0;
const FAMILY_INTERNET6: u16 = 6;
const FAMILY_LOCAL: u16 = 256;
const FAMILY_WILD: u16 = 65535;

/// Whether an entry of `family` and `address` is for the computer the display is on. `host` is this
/// computer's name, when known.
fn is_for(d: &Display, family: u16, address: &[u8], host: Option<&[u8]>) -> bool {
    let local = d.socket.is_some() || d.host.eq_ignore_ascii_case("localhost") || d.host == "127.0.0.1";
    let ip: Option<std::net::IpAddr> = match d.host.parse() {
        Ok(ip) => Some(ip),
        Err(_) if local => Some(std::net::Ipv4Addr::LOCALHOST.into()),
        Err(_) => None,
    };
    match family {
        FAMILY_WILD => true,
        FAMILY_LOCAL => local && host.is_none_or(|h| h == address),
        FAMILY_INTERNET => matches!(ip, Some(std::net::IpAddr::V4(v4)) if v4.octets() == address),
        FAMILY_INTERNET6 => matches!(ip, Some(std::net::IpAddr::V6(v6)) if v6.octets() == address),
        _ => false,
    }
}

/// Entries of family, address, display number, kind and data; each but the first with its length before it.
/// The first entry for this display, on this host, with a cookie of our kind counts.
fn cookie_in(all: &[u8], d: &Display, host: Option<&[u8]>) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let mut rest = all;
    let number = d.number.to_string();
    while !rest.is_empty() {
        let family = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]);
        rest = rest.get(2..)?;
        let mut parts: [&[u8]; 4] = [&[]; 4];
        for p in &mut parts {
            let len = usize::from(u16::from_be_bytes([*rest.first()?, *rest.get(1)?]));
            *p = rest.get(2..2 + len)?;
            rest = rest.get(2 + len..)?;
        }
        let [address, n, kind, data] = parts;
        if kind == COOKIE.as_bytes()
            && (n.is_empty() || n == number.as_bytes())
            && is_for(d, family, address, host)
        {
            return Some(zeroize::Zeroizing::new(data.to_vec()));
        }
    }
    None
}

/// Read a client's first message and swap our made-up cookie for the real one.
/// `None` means more bytes are needed; an error means the cookie was wrong.
pub fn swap_cookie(first: &[u8], fake_hex: &str, real: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
    let Some(head) = first.get(..12) else { return Ok(None) };
    let big = match head.first() {
        Some(b'B') => true,
        Some(b'l') => false,
        _ => return Err(Error::Protocol("not an X11 connection".into())),
    };
    let num = |a: Option<&u8>, b: Option<&u8>| {
        let v = [a.copied().unwrap_or(0), b.copied().unwrap_or(0)];
        usize::from(if big { u16::from_be_bytes(v) } else { u16::from_le_bytes(v) })
    };
    let (nl, dl) = (num(head.get(6), head.get(7)), num(head.get(8), head.get(9)));
    let pad = |n: usize| n.div_ceil(4) * 4;
    let total = 12 + pad(nl) + pad(dl);
    if first.len() < total {
        return Ok(None);
    }
    let name = first.get(12..12 + nl).unwrap_or_default();
    let data = first.get(12 + pad(nl)..12 + pad(nl) + dl).unwrap_or_default();
    let hex: String = data.iter().map(|x| format!("{x:02x}")).collect();
    let same = hex.len() == fake_hex.len()
        && hex.bytes().zip(fake_hex.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) == 0;
    if name != COOKIE.as_bytes() || !same {
        return Err(Error::Denied("an X11 program showed the wrong cookie".into()));
    }
    let len = |n: usize| if big { (n as u16).to_be_bytes() } else { (n as u16).to_le_bytes() };
    let (rn, rd): (&[u8], &[u8]) = match real {
        Some(r) => (COOKIE.as_bytes(), r),
        None => (&[], &[]),
    };
    let mut out = head.get(..6).unwrap_or_default().to_vec();
    out.extend_from_slice(&len(rn.len()));
    out.extend_from_slice(&len(rd.len()));
    out.extend_from_slice(&[0, 0]);
    for part in [rn, rd] {
        out.extend_from_slice(part);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    out.extend_from_slice(first.get(total..).unwrap_or_default());
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hello(cookie: &[u8; 16]) -> Vec<u8> {
        let mut v = vec![b'l', 0, 11, 0, 0, 0, 18, 0, 16, 0, 0, 0];
        v.extend_from_slice(COOKIE.as_bytes());
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(cookie);
        v
    }
    #[test]
    fn the_made_up_cookie_is_swapped() {
        let fake = "07".repeat(16);
        let h = hello(&[7; 16]);
        assert_eq!(swap_cookie(h.get(..20).unwrap(), &fake, None).unwrap(), None);
        let out = swap_cookie(&h, &fake, Some(&[9; 16])).unwrap().unwrap();
        assert!(out.ends_with(&[9; 16]));
        let none = swap_cookie(&h, &fake, None).unwrap().unwrap();
        assert_eq!(none.len(), 12);
    }
    #[test]
    fn a_wrong_cookie_is_refused() {
        assert!(swap_cookie(&hello(&[8; 16]), &"07".repeat(16), None).is_err());
        assert!(swap_cookie(b"GET / HTTP/1.1", "00", None).is_err());
    }
    /// One `.Xauthority` entry.
    fn entry(family: u16, address: &[u8], number: &str, data: &[u8]) -> Vec<u8> {
        let mut v = family.to_be_bytes().to_vec();
        for part in [address, number.as_bytes(), COOKIE.as_bytes(), data] {
            v.extend(u16::try_from(part.len()).unwrap().to_be_bytes());
            v.extend(part);
        }
        v
    }
    #[test]
    fn the_cookie_is_the_one_for_this_display_and_host() {
        let local = parse(":0").unwrap();
        let far = parse("10.0.0.9:0").unwrap();
        let all = [
            entry(256, b"otherbox", "0", &[1; 16]),
            entry(0, &[10, 0, 0, 8], "0", &[2; 16]),
            entry(256, b"mybox", "1", &[3; 16]),
            entry(256, b"mybox", "0", &[4; 16]),
            entry(0, &[10, 0, 0, 9], "0", &[5; 16]),
        ]
        .concat();
        let pick = |d: &Display| cookie_in(&all, d, Some(b"mybox")).map(|c| c.to_vec());
        assert_eq!(pick(&local), Some(vec![4; 16]));
        assert_eq!(pick(&far), Some(vec![5; 16]));
        assert_eq!(pick(&parse(":7").unwrap()), None);
        // A wild entry fits any host.
        let wild = entry(65535, b"", "7", &[6; 16]);
        assert_eq!(cookie_in(&wild, &parse(":7").unwrap(), None).map(|c| c.to_vec()), Some(vec![6; 16]));
    }
    #[test]
    fn display_numbers_past_the_ports_are_refused() {
        assert_eq!(port_of(&parse(":10").unwrap()), Some(6010));
        assert_eq!(port_of(&parse(":65535").unwrap()), None);
    }
    #[test]
    fn displays_are_understood() {
        assert_eq!(parse("host:10.0").unwrap().number, 10);
        assert_eq!(parse(":0").unwrap().host, "127.0.0.1");
        assert!(parse("nothing").is_none());
    }
}
