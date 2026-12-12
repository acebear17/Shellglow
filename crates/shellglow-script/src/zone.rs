// SPDX-License-Identifier: GPL-3.0-only
//! Local time: the computer's own time-zone rules, on any day of the year.

/// Time-zone rules. Tests give their own.
pub trait Zone: Send + Sync {
    /// Seconds east of UTC at this moment (seconds since 1970).
    fn offset_at(&self, unix: i64) -> i32;
}

/// The computer's zone, as it is set now.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalZone;

#[cfg(windows)]
impl Zone for LocalZone {
    fn offset_at(&self, unix: i64) -> i32 {
        time::OffsetDateTime::from_unix_timestamp(unix)
            .ok()
            .and_then(|t| time::UtcOffset::local_offset_at(t).ok())
            .map_or(0, time::UtcOffset::whole_seconds)
    }
}

/// Not the `time` crate here: on Unix it refuses to look once a process has more than one thread. The rules are
/// files, so they are kept for a minute; a change of zone is noticed after that.
#[cfg(unix)]
impl Zone for LocalZone {
    fn offset_at(&self, unix: i64) -> i32 {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        static RULES: Mutex<Option<(Instant, Option<tz::TimeZone>)>> = Mutex::new(None);
        let mut r = crate::error::lock(&RULES);
        if r.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(60)) {
            *r = Some((Instant::now(), tz::TimeZone::local().ok()));
        }
        let zone = r.as_ref().and_then(|(_, z)| z.as_ref());
        zone.and_then(|z| z.find_local_time_type(unix).ok()).map_or(0, |t| t.ut_offset())
    }
}

/// The moment a wall clock in this zone shows `local` (seconds since 1970 as if it were UTC).
///
/// Skipped by a clock change (02:30 when 02:00 becomes 03:00): the first moment after the gap. Shown twice: the
/// first time, so what is planned for it happens once.
pub fn to_unix(zone: &dyn Zone, local: i64) -> i64 {
    const HOUR: i64 = 3600;
    let offset = |t: i64| i64::from(zone.offset_at(t));
    // Every offset in force within a day either way, which is further than any zone is from UTC. Looking each
    // hour also finds one that came and went in between.
    let hours: Vec<(i64, i64)> = (-24..=24).map(|h| local + h * HOUR).map(|t| (t, offset(t))).collect();
    let fits = hours.iter().map(|(_, o)| local - o).filter(|t| t + offset(*t) == local).min();
    if let Some(t) = fits {
        return t;
    }
    // In a gap: the change whose old offset shows a time before it and whose new one shows a time after it.
    for w in hours.windows(2) {
        let [(mut lo, old), (mut hi, new)] = *w else { continue };
        if old == new {
            continue;
        }
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if offset(mid) == old { lo = mid } else { hi = mid }
        }
        if (hi + old..hi + new).contains(&local) {
            return hi;
        }
    }
    // Rules no clock follows: the nearest there is.
    local - offset(local)
}
