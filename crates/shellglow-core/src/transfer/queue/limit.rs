// SPDX-License-Identifier: GPL-3.0-only
//! How fast bytes may go: limits for everything, for uploads and downloads, for each server and for each job
//! (ADR 0051). Each limit is a token bucket that may run into debt: a piece takes what it needs and the next one
//! waits until the debt is paid, so the average holds however many copies share it and however big the pieces.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// One limit, in bytes per second; 0 is none.
#[derive(Debug)]
pub struct Rate {
    bucket: Mutex<Bucket>,
    /// Whoever waits looks again when the limit is changed, or when what was taken is given back.
    changed: Notify,
}

#[derive(Debug)]
struct Bucket {
    limit: u64,
    /// Every byte that was taken, and how many of them the time gone by has paid for. What was paid beyond that
    /// may go at once.
    taken: f64,
    paid: f64,
    at: Option<Instant>,
}

impl Bucket {
    /// Counts the time gone by. `now` may be from before somebody else's look, and never turns the clock back.
    fn pay(&mut self, now: Instant) {
        let rate = self.limit as f64;
        // A quarter of a second's worth may go at once after a pause, no more.
        let most = self.taken + (rate / 4.0).max(1.0);
        match self.at {
            None => self.paid = most,
            Some(at) => {
                let gone = now.saturating_duration_since(at).as_secs_f64();
                self.paid = (self.paid + gone * rate).min(most);
            }
        }
        self.at = Some(self.at.map_or(now, |at| at.max(now)));
    }
}

impl Default for Rate {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Rate {
    pub fn new(bytes_per_second: u64) -> Self {
        let bucket = Bucket { limit: bytes_per_second, taken: 0.0, paid: 0.0, at: None };
        Self { bucket: Mutex::new(bucket), changed: Notify::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Bucket> {
        self.bucket.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the limit. What already waits goes on at the new speed from now.
    pub fn set(&self, bytes_per_second: u64) {
        {
            let mut b = self.lock();
            if b.limit == bytes_per_second {
                return;
            }
            if b.limit > 0 {
                b.pay(Instant::now());
            }
            if bytes_per_second == 0 {
                // Nothing is owed once there is no limit.
                b.at = None;
            }
            b.limit = bytes_per_second;
        }
        self.changed.notify_waiters();
    }

    pub fn get(&self) -> u64 {
        self.lock().limit
    }

    /// Takes `bytes`, which are given back unless they were let go.
    fn take(&self, bytes: u64) -> Taken<'_> {
        let mut b = self.lock();
        if b.limit == 0 {
            return Taken { rate: self, bytes: 0.0, due: 0.0 };
        }
        b.pay(Instant::now());
        let bytes = bytes as f64;
        b.taken += bytes;
        Taken { rate: self, bytes, due: b.taken }
    }

    /// How long until everything taken up to `due` is paid for.
    fn left(&self, due: f64) -> Duration {
        let mut b = self.lock();
        if b.limit == 0 {
            return Duration::ZERO;
        }
        b.pay(Instant::now());
        // Looked at again after a while anyway, so a long wait needs no exact figure.
        Duration::try_from_secs_f64((due - b.paid).max(0.0) / b.limit as f64).unwrap_or(LONG).min(LONG)
    }
}

/// The longest single sleep before looking again.
const LONG: Duration = Duration::from_secs(3600);

/// Bytes taken from one limit. Given back when dropped before they were let go, as when the job is cancelled while
/// it waits: what never goes is not held against the others.
struct Taken<'a> {
    rate: &'a Rate,
    bytes: f64,
    due: f64,
}

impl Taken<'_> {
    /// Waits until these bytes may go, at whatever speed is set by then.
    async fn wait(&self) {
        if self.bytes == 0.0 {
            return;
        }
        loop {
            let changed = self.rate.changed.notified();
            tokio::pin!(changed);
            // Listening before looking, so no change slips by in between.
            changed.as_mut().enable();
            let left = self.rate.left(self.due);
            if left.is_zero() {
                return;
            }
            tokio::select! {
                () = tokio::time::sleep(left) => {}
                () = changed => {}
            }
        }
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        if self.bytes == 0.0 {
            return;
        }
        self.rate.lock().paid += self.bytes;
        self.rate.changed.notify_waiters();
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

    /// Waits until `bytes` may go `direction`, to and from these servers, within the job's own limit. Dropped
    /// while it waits, it takes nothing.
    pub async fn take(&self, bytes: u64, direction: Direction, servers: &[&str], job: Option<&Rate>) {
        let hosts: Vec<Arc<Rate>> = servers.iter().map(|s| self.host(s)).collect();
        let mut rates = vec![&self.total];
        if matches!(direction, Direction::Upload | Direction::Between) {
            rates.push(&self.upload);
        }
        if matches!(direction, Direction::Download | Direction::Between) {
            rates.push(&self.download);
        }
        rates.extend(hosts.iter().map(Arc::as_ref));
        rates.extend(job);
        // Taken from all at once and waited for one after the other: together that is the longest of the waits.
        let mut taken: Vec<Taken<'_>> = rates.into_iter().map(|r| r.take(bytes)).collect();
        for t in &taken {
            t.wait().await;
        }
        for t in &mut taken {
            t.bytes = 0.0;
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

    #[tokio::test(start_paused = true)]
    async fn bytes_that_never_went_are_not_held_against_the_others() {
        let limits = Limits::default();
        limits.set(Bandwidth { total: 1_000, ..Bandwidth::default() });
        let given_up = limits.take(100_000, Direction::Upload, &[], None);
        assert!(tokio::time::timeout(Duration::from_millis(10), given_up).await.is_err());
        let start = Instant::now();
        limits.take(1_000, Direction::Upload, &[], None).await;
        assert!(start.elapsed() <= Duration::from_secs(1), "{:?}", start.elapsed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_limit_counts_for_what_already_waits_and_is_paid_once() {
        let limits = Arc::new(Limits::default());
        limits.set(Bandwidth { total: 100, ..Bandwidth::default() });
        let start = Instant::now();
        let waiting = tokio::spawn({
            let limits = limits.clone();
            async move { limits.take(10_000, Direction::Upload, &[], None).await }
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        limits.set(Bandwidth { total: 10_000, ..Bandwidth::default() });
        waiting.await.unwrap();
        let took = start.elapsed().as_secs_f64();
        assert!((1.9..=2.1).contains(&took), "one second slow, then the rest fast: {took}");
        // Paid for once: the next ones go at the new speed.
        let start = Instant::now();
        limits.take(10_000, Direction::Upload, &[], None).await;
        assert!(start.elapsed() <= Duration::from_millis(1_010), "{:?}", start.elapsed());
        // And none at all lets everything go.
        let waiting = tokio::spawn({
            let limits = limits.clone();
            async move { limits.take(100_000_000, Direction::Upload, &[], None).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        let start = Instant::now();
        limits.set(Bandwidth::default());
        waiting.await.unwrap();
        assert_eq!(start.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn a_look_from_before_never_pays_twice_for_the_same_time() {
        let start = Instant::now();
        let mut b = Bucket { limit: 100, taken: 0.0, paid: 0.0, at: Some(start) };
        b.taken = 10_000.0;
        let (early, late) = (start + Duration::from_secs(1), start + Duration::from_secs(2));
        b.pay(late);
        b.pay(early);
        b.pay(late);
        assert!((b.paid - 200.0).abs() < 1e-6, "{}", b.paid);
    }
}
