//! Monotonic and UTC wall-clock implementation for the host and CLI, plus the shared
//! days-to-calendar-date function.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::api::{HostClock, UtcNow};

const SECS_PER_DAY: i64 = 86_400;

/// Converts days since 1970-01-01 (may be negative) to `(year, month, day)` using Howard Hinnant's
/// `civil_from_days` algorithm.
#[must_use]
pub fn civil_from_days(days_since_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        i32::try_from(y).unwrap_or(i32::MAX),
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// Converts a [`SystemTime`] to [`UtcNow`].
#[must_use]
pub fn utc_now_from_system_time(now: SystemTime) -> UtcNow {
    let (secs, sub_millis) = match now.duration_since(UNIX_EPOCH) {
        Ok(since) => (
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
            since.subsec_millis(),
        ),
        Err(before) => {
            let d = before.duration();
            let s = i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
            if d.subsec_millis() == 0 {
                (-s, 0)
            } else {
                (-s - 1, 1000 - d.subsec_millis())
            }
        }
    };
    let days = secs.div_euclid(SECS_PER_DAY);
    let sec_of_day = u32::try_from(secs.rem_euclid(SECS_PER_DAY)).unwrap_or(0);
    let (year, month, day) = civil_from_days(days);
    UtcNow {
        year,
        month,
        day,
        millis: sec_of_day * 1000 + sub_millis,
    }
}

/// Production [`HostClock`] backed by [`Instant`] and [`SystemTime`].
#[derive(Debug, Clone)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// Creates a new clock anchored at the current instant.
    #[must_use]
    pub fn new() -> SystemClock {
        SystemClock {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> SystemClock {
        SystemClock::new()
    }
}

impl HostClock for SystemClock {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    fn utc_now(&self) -> UtcNow {
        utc_now_from_system_time(SystemTime::now())
    }

    fn real_wait(&self, until: Option<Duration>) -> Option<Duration> {
        until.map(|target| target.saturating_sub(self.now()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_is_monotonic_and_past_wait_is_zero() {
        let clock = SystemClock::new();
        let a = clock.now();
        let b = clock.now();
        assert!(b >= a);
        assert_eq!(clock.real_wait(Some(Duration::ZERO)), Some(Duration::ZERO));
        assert_eq!(clock.real_wait(None), None);
    }

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(10_957), (2000, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
    }
}
