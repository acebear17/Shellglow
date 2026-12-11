// SPDX-License-Identifier: GPL-3.0-only
//! How fast bytes may go: limits for everything, for uploads and downloads, for each server and for each job
//! (ADR 0046). Each limit is a token bucket that may run into debt: a piece takes what it needs and the next one
//! waits until the debt is paid, so the average holds however many copies share it and however big the pieces.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// One limit, in bytes per second; 0 is none.
#[derive(Debug)]
pub struct Rate {
    limit: AtomicU64,
    bucket: Mutex<Bucket>,
}

#[derive(Debug)]
struct Bucket {
    /// What may go now; below zero is owed.
    tokens: f64,
    at: Option<Instant>,
}

impl Default for Rate {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Rate {
    pub fn new(bytes_per_second: u64) -> Self {
        Self { limit: AtomicU64::new(bytes_per_second), bucket: Mutex::new(Bucket { tokens: 0.0, at: None }) }
    }

    pub fn set(&self, bytes_per_second: u64) {
        self.limit.store(bytes_per_second, Ordering::Relaxed);
    }

    pub fn get(&self) -> u64 {
        self.limit.load(Ordering::Relaxed)
    }

    /// Takes `bytes` and says how long to wait before they may go.
    fn reserve(&self, bytes: u64, now: Instant) -> Duration {
        let limit = self.get();
        if limit == 0 {
            return Duration::ZERO;
        }
        let rate = limit as f64;
        // A quarter of a second's worth may go at once after a pause, no more.
        let burst = (rate / 4.0).max(1.0);
        let mut b = self.bucket.lock().unwrap_or_else(PoisonError::into_inner);
        let tokens = match b.at {
            None => burst,
            Some(at) => (b.tokens + now.saturating_duration_since(at).as_secs_f64() * rate).min(burst),
        };
        b.tokens = tokens - bytes as f64;
        b.at = Some(now);
        if b.tokens >= 0.0 { Duration::ZERO } else { Duration::from_secs_f64(-b.tokens / rate) }
    }
}

/// Which way the bytes go, as seen from this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// From this computer to a server.
    Upload,
    /// From a server to this computer.
    Download,
    /// From one server to another, through this computer: both a download and an upload.
    Between,
    /// From this computer to itself.
    Local,
}

/// Bytes-per-second limits; 0 is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bandwidth {
    pub total: u64,
    pub upload: u64,
    pub download: u64,
    /// For each server.
    pub per_host: u64,
}

impl Bandwidth {
    /// The tighter of the two for each limit, 0 being none: what policy sets can only be tightened.
    pub fn tightest(self, other: Bandwidth) -> Bandwidth {
        let pick = |a: u64, b: u64| match (a, b) {
            (0, x) | (x, 0) => x,
            (a, b) => a.min(b),
        };
        Bandwidth {
            total: pick(self.total, other.total),
            upload: pick(self.upload, other.upload),
            download: pick(self.download, other.download),
            per_host: pick(self.per_host, other.per_host),
        }
    }
}

/// Every limit the queue applies.
#[derive(Debug, Default)]
pub struct Limits {
    total: Rate,
    upload: Rate,
    download: Rate,
    per_host: AtomicU64,
    hosts: Mutex<HashMap<String, Arc<Rate>>>,
}

impl Limits {
    pub fn set(&self, b: Bandwidth) {
        self.total.set(b.total);
        self.upload.set(b.upload);
        self.download.set(b.download);
        self.per_host.store(b.per_host, Ordering::Relaxed);
        for rate in self.hosts.lock().unwrap_or_else(PoisonError::into_inner).values() {
            rate.set(b.per_host);
        }
    }

    pub fn get(&self) -> Bandwidth {
        Bandwidth {
            total: self.total.get(),
            upload: self.upload.get(),
            download: self.download.get(),
            per_host: self.per_host.load(Ordering::Relaxed),
        }
    }

    fn host(&self, identity: &str) -> Arc<Rate> {
        let mut hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
        let per_host = self.per_host.load(Ordering::Relaxed);
        hosts.entry(identity.to_string()).or_insert_with(|| Arc::new(Rate::new(per_host))).clone()
    }

    /// Waits until `bytes` may go `direction`, to and from these servers, within the job's own limit.
    pub async fn take(&self, bytes: u64, direction: Direction, servers: &[&str], job: Option<&Rate>) {
        let now = Instant::now();
        let mut wait = self.total.reserve(bytes, now);
        if matches!(direction, Direction::Upload | Direction::Between) {
            wait = wait.max(self.upload.reserve(bytes, now));
        }
        if matches!(direction, Direction::Download | Direction::Between) {
            wait = wait.max(self.download.reserve(bytes, now));
        }
        for server in servers {
            wait = wait.max(self.host(server).reserve(bytes, now));
        }
        if let Some(rate) = job {
            wait = wait.max(rate.reserve(bytes, now));
        }
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_limit_holds_on_average_whatever_the_piece_size() {
        let limits = Limits::default();
        limits.set(Bandwidth { total: 100_000, ..Bandwidth::default() });
        let start = Instant::now();
        for _ in 0..20 {
            limits.take(50_000, Direction::Upload, &[], None).await;
        }
        // A million bytes at 100 kB/s: ten seconds, less the first quarter second's burst.
        let took = start.elapsed().as_secs_f64();
        assert!((9.5..=10.1).contains(&took), "{took}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_tightest_of_the_limits_that_apply_counts() {
        let limits = Limits::default();
        limits.set(Bandwidth { total: 0, upload: 0, download: 10_000, per_host: 50_000 });
        let start = Instant::now();
        // Uploads are not held by the download limit.
        for _ in 0..10 {
            limits.take(10_000, Direction::Upload, &["a"], None).await;
        }
        let up = start.elapsed().as_secs_f64();
        assert!((1.5..=2.1).contains(&up), "per server: {up}");
        let start = Instant::now();
        for _ in 0..4 {
            limits.take(10_000, Direction::Download, &["b"], None).await;
        }
        let down = start.elapsed().as_secs_f64();
        assert!((2.5..=4.1).contains(&down), "download: {down}");
        let job = Rate::new(1_000);
        let start = Instant::now();
        limits.take(250, Direction::Local, &[], Some(&job)).await;
        limits.take(2_000, Direction::Local, &[], Some(&job)).await;
        limits.take(1, Direction::Local, &[], Some(&job)).await;
        assert!(start.elapsed() >= Duration::from_secs(2), "per job");
        assert_eq!(
            Bandwidth { total: 5, upload: 0, ..Bandwidth::default() }.tightest(Bandwidth {
                total: 0,
                upload: 7,
                per_host: 3,
                download: 0
            }),
            Bandwidth { total: 5, upload: 7, per_host: 3, download: 0 }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn no_limit_never_waits() {
        let limits = Limits::default();
        let start = Instant::now();
        limits.take(u64::MAX / 2, Direction::Between, &["a", "b"], None).await;
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
