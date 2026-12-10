// SPDX-License-Identifier: GPL-3.0-only
//! Ping by timing TCP connections. Needs no administrator rights and works where ICMP is blocked.

use super::Cancel;
use super::portscan::{PortState, probe, resolve};
use crate::{Error, Result};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Debug)]
pub struct PingOptions {
    pub port: u16,
    /// How many times; 0 means until cancelled.
    pub count: usize,
    pub interval: Duration,
    pub timeout: Duration,
}

impl Default for PingOptions {
    fn default() -> Self {
        Self { port: 22, count: 4, interval: Duration::from_secs(1), timeout: Duration::from_secs(3) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub sequence: usize,
    /// None means no answer. A refused connection is an answer: the host is there.
    pub time: Option<Duration>,
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub sent: usize,
    pub received: usize,
    pub min: Duration,
    pub average: Duration,
    pub max: Duration,
    /// How much the time changes from one answer to the next, on average.
    pub jitter: Duration,
}

impl Stats {
    pub fn new(times: &[Option<Duration>]) -> Self {
        let got: Vec<Duration> = times.iter().flatten().copied().collect();
        let mean = |all: &mut dyn Iterator<Item = Duration>| {
            let (sum, n) = all.fold((Duration::ZERO, 0u32), |(sum, n), t| (sum + t, n + 1));
            sum.checked_div(n).unwrap_or_default()
        };
        Self {
            sent: times.len(),
            received: got.len(),
            min: got.iter().min().copied().unwrap_or_default(),
            average: mean(&mut got.iter().copied()),
            max: got.iter().max().copied().unwrap_or_default(),
            jitter: mean(&mut got.iter().zip(got.iter().skip(1)).map(|(a, b)| a.abs_diff(*b))),
        }
    }
    /// Percent of pings that got no answer.
    pub fn loss(&self) -> f32 {
        if self.sent == 0 { 0.0 } else { (self.sent - self.received) as f32 * 100.0 / self.sent as f32 }
    }
}

/// Ping `host`. Cancelling is the normal way to end an endless ping, so it returns the numbers so far.
pub async fn ping(
    host: &str,
    options: &PingOptions,
    cancel: &Cancel,
    events: Option<UnboundedSender<Reply>>,
) -> Result<(IpAddr, Stats)> {
    let ip = cancel.guard(resolve(host)).await??;
    let mut times = Vec::new();
    for sequence in 0.. {
        if options.count != 0 && sequence >= options.count {
            break;
        }
        let work = async {
            if sequence > 0 {
                tokio::time::sleep(options.interval).await;
            }
            probe(SocketAddr::new(ip, options.port), options.timeout).await
        };
        let (state, time) = match cancel.guard(work).await {
            Ok(Ok(result)) => result,
            // This computer could not knock at all; that is no lost reply.
            Ok(Err(e)) => return Err(e.into()),
            Err(Error::Cancelled) => break,
            Err(e) => return Err(e),
        };
        let time = (state != PortState::Filtered).then_some(time);
        times.push(time);
        if let Some(events) = &events {
            let _ = events.send(Reply { sequence, time, open: state == PortState::Open });
        }
    }
    Ok((ip, Stats::new(&times)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn stats_summarise() {
        let ms = Duration::from_millis;
        let stats = Stats::new(&[Some(ms(10)), None, Some(ms(30)), Some(ms(20))]);
        assert_eq!((stats.sent, stats.received), (4, 3));
        assert_eq!((stats.min, stats.average, stats.max), (ms(10), ms(20), ms(30)));
        assert_eq!((stats.jitter, stats.loss()), (ms(15), 25.0));
        assert_eq!(Stats::new(&[]), Stats::default());
        assert_eq!(Stats::default().loss(), 0.0);
    }

    #[tokio::test]
    async fn pings_a_listening_port() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let options = PingOptions {
            port: listener.local_addr().unwrap().port(),
            count: 3,
            interval: Duration::from_millis(1),
            ..PingOptions::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (ip, stats) = ping("127.0.0.1", &options, &Cancel::new(), Some(tx)).await.unwrap();
        assert!(ip.is_loopback());
        assert_eq!((stats.sent, stats.received), (3, 3));
        for want in 0..3 {
            let reply = rx.recv().await.unwrap();
            assert_eq!((reply.sequence, reply.open), (want, true));
        }
    }

    #[tokio::test]
    async fn an_endless_ping_ends_with_its_numbers() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let options = PingOptions {
            port: listener.local_addr().unwrap().port(),
            count: 0,
            interval: Duration::from_secs(60),
            ..PingOptions::default()
        };
        let cancel = Cancel::new();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let stop = cancel.clone();
        tokio::spawn(async move {
            rx.recv().await;
            stop.cancel();
        });
        let (_, stats) = ping("127.0.0.1", &options, &cancel, Some(tx)).await.unwrap();
        assert_eq!(stats.received, 1);
    }
}
