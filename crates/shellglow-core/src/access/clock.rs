// SPDX-License-Identifier: GPL-3.0-only
//! Time, injected so tests can move it.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    /// Seconds since 1970.
    fn unix(&self) -> i64;
    /// Time since some fixed moment; never goes backwards.
    fn monotonic(&self) -> Duration;
}

/// The computer's own clock.
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self { start: Instant::now() }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn unix(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }
    fn monotonic(&self) -> Duration {
        self.start.elapsed()
    }
}

/// A clock that only moves when told to.
pub struct ManualClock {
    unix: AtomicI64,
    seconds: AtomicU64,
}

impl ManualClock {
    pub fn new(unix: i64) -> Self {
        Self { unix: AtomicI64::new(unix), seconds: AtomicU64::new(0) }
    }
    /// Move both clocks forward.
    pub fn advance(&self, seconds: u32) {
        self.unix.fetch_add(i64::from(seconds), Ordering::SeqCst);
        self.seconds.fetch_add(u64::from(seconds), Ordering::SeqCst);
    }
    /// Change the wall clock only, as a person changing the date would.
    pub fn set_unix(&self, unix: i64) {
        self.unix.store(unix, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn unix(&self) -> i64 {
        self.unix.load(Ordering::SeqCst)
    }
    fn monotonic(&self) -> Duration {
        Duration::from_secs(self.seconds.load(Ordering::SeqCst))
    }
}
