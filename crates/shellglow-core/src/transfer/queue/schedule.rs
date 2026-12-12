// SPDX-License-Identifier: GPL-3.0-only
//! When a queued transfer may start (ADR 0053). Only while Shellglow runs: nothing is installed in the system
//! and nothing is handed to a server to run later.

use super::JobId;
use serde::{Deserialize, Serialize};

/// How far past its time a start may be and still count as on time (the app was asleep for a moment).
const GRACE: i64 = 5 * 60;
const DAY: i64 = 24 * 60 * 60;

/// When a job starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    #[default]
    Now,
    /// At this moment, in seconds since 1970.
    At(i64),
    /// When this job is over, however it ended.
    After(JobId),
    /// When every job that was in the queue when this one was added is over.
    AfterQueue,
}

/// What to do with a start time that passed while Shellglow was closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Missed {
    /// Start as soon as it can.
    #[default]
    RunLate,
    /// Leave it out, and say why.
    Skip,
}

/// A time of day, on some days of the week, when transfers stay still.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietPeriod {
    /// Minutes after midnight where the person is, and the end; an end before the start runs past midnight.
    pub from: u16,
    pub to: u16,
    /// Monday first.
    pub days: [bool; 7],
    /// The person's time zone then, in minutes east of UTC.
    pub offset_minutes: i32,
}

impl QuietPeriod {
    /// Whether `now` (seconds since 1970) is inside, and when it ends if so.
    pub fn ends(&self, now: i64) -> Option<i64> {
        let (from, to) = (i64::from(self.from % 1440) * 60, i64::from(self.to % 1440) * 60);
        if from == to {
            return None;
        }
        // Wider than the clock, so no time it can show, however odd, runs past the end.
        let (from, to, day_long) = (i128::from(from), i128::from(to), i128::from(DAY));
        let offset = i128::from(self.offset_minutes) * 60;
        let local = i128::from(now) + offset;
        let midnight = local.div_euclid(day_long) * day_long;
        // It may have begun yesterday and run past midnight.
        [midnight - day_long, midnight].into_iter().find_map(|day| {
            let start = day + from;
            let end = if to > from { day + to } else { day + day_long + to };
            let weekday = (day.div_euclid(day_long) + 3).rem_euclid(7);
            let on = usize::try_from(weekday).ok().and_then(|d| self.days.get(d)).copied().unwrap_or(false);
            (on && (start..end).contains(&local))
                .then(|| i64::try_from(end - offset).unwrap_or(if end > 0 { i64::MAX } else { i64::MIN }))
        })
    }
}

/// When the last of these quiet periods that hold `now` ends; `None` outside all of them.
pub fn quiet_until(periods: &[QuietPeriod], now: i64) -> Option<i64> {
    periods.iter().filter_map(|p| p.ends(now)).max()
}

/// What a job waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    /// It may start now.
    Nothing,
    /// Until this moment.
    Until(i64),
    /// Until other jobs are over.
    Jobs,
    /// Its time passed while Shellglow was closed, and it was asked to be left out then.
    Missed,
}

/// What a job waits for at `now`. `started_late` is how long ago it could have started, when it was put back
/// after a restart; `others_over` says whether the jobs it waits for are done.
pub fn waits(start: &Start, missed: Missed, now: i64, others_over: bool) -> Waits {
    match start {
        Start::Now => Waits::Nothing,
        Start::At(t) if *t > now => Waits::Until(*t),
        Start::At(t) if missed == Missed::Skip && now.saturating_sub(*t) > GRACE => Waits::Missed,
        Start::At(_) => Waits::Nothing,
        Start::After(_) | Start::AfterQueue if others_over => Waits::Nothing,
        Start::After(_) | Start::AfterQueue => Waits::Jobs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2024-01-01 00:00 UTC, a Monday.
    const MONDAY: i64 = 1_704_067_200;
    const EVERY_DAY: [bool; 7] = [true; 7];

    #[test]
    fn quiet_periods_run_past_midnight_and_follow_the_days() {
        let night = QuietPeriod { from: 22 * 60, to: 6 * 60, days: EVERY_DAY, offset_minutes: 0 };
        assert_eq!(night.ends(MONDAY + 23 * 3600), Some(MONDAY + DAY + 6 * 3600));
        assert_eq!(night.ends(MONDAY + 5 * 3600), Some(MONDAY + 6 * 3600), "began yesterday");
        assert_eq!(night.ends(MONDAY + 12 * 3600), None);
        let weekdays = QuietPeriod {
            from: 9 * 60,
            to: 17 * 60,
            days: [true, true, true, true, true, false, false],
            offset_minutes: 0,
        };
        assert_eq!(weekdays.ends(MONDAY + 10 * 3600), Some(MONDAY + 17 * 3600));
        let saturday = MONDAY + 5 * DAY;
        assert_eq!(weekdays.ends(saturday + 10 * 3600), None);
        // Two hours east: 9:00 there is 7:00 UTC.
        let east = QuietPeriod { offset_minutes: 120, ..weekdays };
        assert_eq!(east.ends(MONDAY + 7 * 3600), Some(MONDAY + 15 * 3600));
        assert_eq!(quiet_until(&[night, weekdays], MONDAY + 10 * 3600), Some(MONDAY + 17 * 3600));
        assert_eq!(quiet_until(&[], MONDAY), None);
        // A clock far off its time is no reason to fall over.
        for now in [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX] {
            for offset_minutes in [i32::MIN, -600, 600, i32::MAX] {
                let _ = QuietPeriod { offset_minutes, ..night }.ends(now);
            }
        }
    }

    #[test]
    fn starts_wait_for_their_time_and_missed_ones_can_be_left_out() {
        assert_eq!(waits(&Start::Now, Missed::Skip, 100, false), Waits::Nothing);
        assert_eq!(waits(&Start::At(200), Missed::RunLate, 100, false), Waits::Until(200));
        assert_eq!(waits(&Start::At(50), Missed::RunLate, 10_000, false), Waits::Nothing);
        assert_eq!(waits(&Start::At(50), Missed::Skip, 60, false), Waits::Nothing, "a moment late is fine");
        assert_eq!(waits(&Start::At(50), Missed::Skip, 10_000, false), Waits::Missed);
        assert_eq!(waits(&Start::After(3), Missed::RunLate, 0, false), Waits::Jobs);
        assert_eq!(waits(&Start::AfterQueue, Missed::RunLate, 0, true), Waits::Nothing);
    }
}
