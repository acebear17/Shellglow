// SPDX-License-Identifier: GPL-3.0-only
//! A simple speed test between two Shellglows. It is its own small protocol and does NOT work with
//! the iperf or iperf3 programs:
//!
//! 1. the client sends the 8 bytes `SHYSPD1\n`, then as much data as it can, then closes its side;
//! 2. the server answers with the bytes it received and the microseconds that took (two
//!    big-endian 64-bit numbers) and closes.

use super::{Ctx, within};
use crate::{Error, Result};
use std::net::SocketAddr;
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
    let with_port =
        if target.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) && !target.ends_with(']') {
            target.to_string()
        } else {
            format!("{}:{}", target.trim_matches(['[', ']']), super::ServerKind::Iperf.usual_port())
        };
    let found = within(PATIENCE, tokio::net::lookup_host(with_port.as_str())).await?.next();
    let addr = found.ok_or_else(|| crate::Error::NotFound(target.to_string()))?;
    measure_throughput(addr, duration).await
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
