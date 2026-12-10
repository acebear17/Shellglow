// SPDX-License-Identifier: GPL-3.0-only
//! How long a web server takes to answer, step by step. Plain HTTP; for `https://` only connecting is timed.

use super::portscan::resolve;
use crate::{Error, Result};
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl std::str::FromStr for Address {
    type Err = Error;
    /// `http://host:8080/path`, `https://host`, or just `host`.
    fn from_str(s: &str) -> Result<Self> {
        let bad = || Error::Invalid(format!("\"{s}\" is not a web address"));
        let s = s.trim();
        if s.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(bad());
        }
        let (secure, rest) = match s.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (false, rest),
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (true, rest),
            Some(_) => return Err(bad()),
            None => (false, s),
        };
        let rest = rest.split('#').next().unwrap_or_default();
        let cut = rest.find(['/', '?']).unwrap_or(rest.len());
        let (place, path) = rest.split_at_checked(cut).ok_or_else(bad)?;
        // Sign-in details in an address are never sent.
        let place = place.rsplit('@').next().unwrap_or_default();
        let usual = if secure { 443 } else { 80 };
        let (host, port) = match place.strip_prefix('[') {
            Some(v6) => {
                let (host, after) = v6.split_once(']').ok_or_else(bad)?;
                (host, after.strip_prefix(':'))
            }
            None => place.split_once(':').map_or((place, None), |(h, p)| (h, Some(p))),
        };
        let port = match port {
            Some(p) => p.parse().ok().filter(|p| *p > 0).ok_or_else(bad)?,
            None => usual,
        };
        if host.is_empty() {
            return Err(bad());
        }
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        Ok(Self { secure, host: host.to_string(), port, path })
    }
}

impl Address {
    fn host_header(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == if self.secure { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    pub lookup: Duration,
    pub connect: Duration,
    /// From sending the request to the first byte of the answer.
    pub first_byte: Option<Duration>,
    pub total: Duration,
    pub status: Option<u16>,
    /// Bytes of answer received (reading stops at 16 MiB).
    pub bytes: u64,
}

const MOST_BYTES: u64 = 16 << 20;

/// Time one request.
pub async fn measure(address: &Address, timeout: Duration) -> Result<Timing> {
    tokio::time::timeout(timeout, request(address))
        .await
        .map_err(|_| Error::Connect(format!("{} took too long", address.host)))?
}

async fn request(address: &Address) -> Result<Timing> {
    let start = Instant::now();
    let ip = resolve(&address.host).await?;
    let mut timing = Timing { lookup: start.elapsed(), ..Timing::default() };
    let step = Instant::now();
    let stream = TcpStream::connect(SocketAddr::new(ip, address.port)).await;
    let mut stream = stream.map_err(|e| Error::Connect(format!("{}: {e}", address.host)))?;
    timing.connect = step.elapsed();
    if !address.secure {
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: shellglow\r\nAccept: */*\r\nConnection: close\r\n\r\n",
            address.path,
            address.host_header()
        );
        let step = Instant::now();
        stream.write_all(request.as_bytes()).await?;
        let mut head = Vec::new();
        let mut buffer = vec![0; 16 * 1024];
        while timing.bytes < MOST_BYTES {
            let size = match stream.read(&mut buffer).await {
                Ok(0) => break,
                Ok(size) => size,
                // Some servers hang up without saying goodbye.
                Err(_) if timing.bytes > 0 => break,
                Err(e) => return Err(e.into()),
            };
            timing.first_byte.get_or_insert_with(|| step.elapsed());
            timing.bytes += size as u64;
            if head.len() < 64 {
                head.extend(buffer.iter().take(size).take(64));
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let status = head.strip_prefix("HTTP/").and_then(|h| h.split_whitespace().nth(1)?.parse().ok());
        timing.status = Some(status.ok_or_else(|| Error::Protocol("that is not a web server".into()))?);
    }
    timing.total = start.elapsed();
    Ok(timing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn web_addresses_parse() {
        let a: Address = "http://user:pw@example.test:8080/a?b=1#frag".parse().unwrap();
        assert_eq!((a.host.as_str(), a.port, a.path.as_str()), ("example.test", 8080, "/a?b=1"));
        let a: Address = "https://example.test".parse().unwrap();
        assert!(a.secure && a.port == 443 && a.path == "/");
        let a: Address = "example.test?q=1".parse().unwrap();
        assert_eq!((a.port, a.path.as_str()), (80, "/?q=1"));
        let a: Address = "http://[::1]:81/x".parse().unwrap();
        assert_eq!((a.host.as_str(), a.port, a.host_header().as_str()), ("::1", 81, "[::1]:81"));
        for bad in ["", "ftp://x", "http://", "http://x:0", "http://x:99999", "a b", "x/\r\nHost: y", "[::1"]
        {
            assert!(bad.parse::<Address>().is_err(), "{bad:?}");
        }
    }

    async fn server(answer: &'static [u8]) -> Address {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0; 1024];
                let n = stream.read(&mut buffer).await.unwrap();
                assert!(buffer[..n].starts_with(b"GET /ok HTTP/1.1\r\nHost: 127.0.0.1:"));
                stream.write_all(answer).await.unwrap();
            }
        });
        format!("http://127.0.0.1:{port}/ok").parse().unwrap()
    }

    #[tokio::test]
    async fn a_request_is_timed() {
        let address = server(b"HTTP/1.1 204 No Content\r\n\r\n").await;
        let timing = measure(&address, Duration::from_secs(10)).await.unwrap();
        assert_eq!((timing.status, timing.bytes), (Some(204), 27));
        assert!(timing.first_byte.unwrap() <= timing.total);
    }

    #[tokio::test]
    async fn something_that_is_not_a_web_server_is_reported() {
        let address = server(b"SSH-2.0-nope\r\n").await;
        assert!(matches!(measure(&address, Duration::from_secs(10)).await, Err(Error::Protocol(_))));
    }
}
