// SPDX-License-Identifier: GPL-3.0-only
//! A simple speed test between two Shellglows. It is its own small protocol and does NOT work with
//! the iperf or iperf3 programs:
//!
//! 1. the client sends the 8 bytes `SHYSPD1\n`, then as much data as it can, then closes its side;
//! 2. the server answers with the bytes it received and the microseconds that took (two
//!    big-endian 64-bit numbers) and closes.

use super::{Ctx, within};
use crate::{Error, Result};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const MAGIC: &[u8; 8] = b"SHYSPD1\n";
/// The longest a test may take.
const MAX_TEST: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(10);

/// What a speed test measured, as the receiving side saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Throughput {
    pub bytes: u64,
    pub elapsed: Duration,
}

impl Throughput {
    pub fn mbit_per_s(&self) -> f64 {
        self.bytes as f64 * 8.0 / 1e6 / self.elapsed.as_secs_f64().max(1e-6)
    }
}

pub(super) async fn client(mut stream: TcpStream, peer: SocketAddr, ctx: Ctx) -> Result<()> {
    let mut magic = [0u8; 8];
    within(PATIENCE, stream.read_exact(&mut magic)).await?;
    if &magic != MAGIC {
        return Err(Error::Protocol("not a speed test client".into()));
    }
    let start = Instant::now();
    let mut bytes = 0u64;
    let mut buffer = vec![0u8; 256 * 1024];
    while start.elapsed() < MAX_TEST {
        match within(PATIENCE, stream.read(&mut buffer)).await? {
            0 => break,
            n => bytes += n as u64,
        }
    }
    let measured = Throughput { bytes, elapsed: start.elapsed() };
    let micros = u64::try_from(measured.elapsed.as_micros()).unwrap_or(u64::MAX);
    let reply: Vec<u8> = [bytes, micros].into_iter().flat_map(u64::to_be_bytes).collect();
    within(PATIENCE, stream.write_all(&reply)).await?;
    ctx.client(peer, format!("{:.1} Mbit/s", measured.mbit_per_s()));
    Ok(())
}

/// Measure to another Shellglow's speed test, by name: `host` or `host:port`.
pub async fn measure_to(target: &str, duration: Duration) -> Result<Throughput> {
    let target = target.trim();
    let found = within(PATIENCE, tokio::net::lookup_host(with_port(target).as_str())).await?.next();
    let addr = found.ok_or_else(|| crate::Error::NotFound(target.to_string()))?;
    measure_throughput(addr, duration).await
}

/// `host`, `host:port`, an address, `[address]` or `[address]:port`, as something to look up with a port. An IPv6
/// address's last part (`::1`, `fe80::1`) is never taken for a port.
fn with_port(target: &str) -> String {
    let port = super::ServerKind::Iperf.usual_port();
    let bare = target.trim_matches(['[', ']']);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        SocketAddr::new(ip, port).to_string()
    } else if target.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) {
        target.to_string()
    } else {
        format!("{bare}:{port}")
    }
}

/// Measure how fast data gets from here to a speed test server, sending for `duration`.
pub async fn measure_throughput(server: SocketAddr, duration: Duration) -> Result<Throughput> {
    let mut stream = within(PATIENCE, TcpStream::connect(server)).await?;
    within(PATIENCE, stream.write_all(MAGIC)).await?;
    let chunk = vec![0x5Au8; 256 * 1024];
    let start = Instant::now();
    while start.elapsed() < duration.min(MAX_TEST) {
        within(PATIENCE, stream.write_all(&chunk)).await?;
    }
    stream.shutdown().await?;
    let mut reply = [0u8; 16];
    within(MAX_TEST, stream.read_exact(&mut reply)).await?;
    let both = u128::from_be_bytes(reply);
    let (bytes, micros) = ((both >> 64) as u64, both as u64);
    Ok(Throughput { bytes, elapsed: Duration::from_micros(micros) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv6_address_is_never_split_at_its_last_colon() {
        let port = super::super::ServerKind::Iperf.usual_port();
        for (target, want) in [
            ("::1", format!("[::1]:{port}")),
            ("fe80::1", format!("[fe80::1]:{port}")),
            ("[::1]", format!("[::1]:{port}")),
            ("[::1]:9000", "[::1]:9000".to_string()),
            ("10.0.0.7", format!("10.0.0.7:{port}")),
            ("10.0.0.7:9000", "10.0.0.7:9000".to_string()),
            ("box.lan", format!("box.lan:{port}")),
            ("box.lan:9000", "box.lan:9000".to_string()),
        ] {
            assert_eq!(with_port(target), want, "{target}");
        }
    }
}
