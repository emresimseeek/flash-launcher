//! The core's only source of time. Frecency stamps are days since the Unix epoch as
//! `f64`; every other timestamp is `i64` Unix milliseconds.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use flash_store::CivilDate;

/// Milliseconds in one 24-hour day.
pub const MS_PER_DAY: i64 = 86_400_000;

/// The system clock with a fixed fake override for tests.
///
/// One `CoreClock` can be shared by several cores (`CoreConfig::clock`), so a test or the replay
/// runner keeps its fake time across restarts.
#[derive(Debug, Default)]
pub struct CoreClock {
    // 0 means "use the system clock"; the epoch itself is never a useful fake time.
    fake_ms: AtomicI64,
}

impl CoreClock {
    /// A clock that follows the system time.
    #[must_use]
    pub fn system() -> CoreClock {
        CoreClock::default()
    }

    /// A clock fixed at `now_ms` (> 0).
    #[must_use]
    pub fn fixed(now_ms: i64) -> CoreClock {
        let clock = CoreClock::default();
        clock.set_fake(now_ms);
        clock
    }

    /// Fixes the clock at `now_ms` when > 0, or returns it to the system clock for 0. Callers
    /// reject negative values before calling.
    pub fn set_fake(&self, now_ms: i64) {
        self.fake_ms.store(now_ms.max(0), Ordering::Release);
    }

    /// Now, in Unix milliseconds.
    #[must_use]
    pub fn now_ms(&self) -> i64 {
        match self.fake_ms.load(Ordering::Acquire) {
            0 => system_ms(),
            fake => fake,
        }
    }
}

/// Hands out clipboard use stamps (`last_used_at`), each later than every one before it.
///
/// The RAM mirror breaks a tie between equal stamps by hash and the disk by row id, so two clips
/// used in the same millisecond would list in different orders before and after a restart. A
/// stamp is `max(now, previous + 1)`: never shared, and a clock set back never moves a clip
/// behind one used before it.
#[derive(Debug)]
pub(crate) struct UseClock {
    clock: Arc<CoreClock>,
    last: AtomicI64,
}

impl UseClock {
    /// Stamps that start past `newest_stored`, the largest `last_used_at` already on disk.
    pub(crate) fn new(clock: Arc<CoreClock>, newest_stored: i64) -> UseClock {
        UseClock {
            clock,
            last: AtomicI64::new(newest_stored),
        }
    }

    /// The next use stamp, in Unix milliseconds.
    pub(crate) fn next(&self) -> i64 {
        let now = self.clock.now_ms();
        let stamp = |last: i64| now.max(last.saturating_add(1));
        stamp(self.last.update(Ordering::AcqRel, Ordering::Acquire, stamp))
    }
}

fn system_ms() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        // A clock set before 1970 counts backwards.
        Err(before) => i64::try_from(before.duration().as_millis()).map_or(i64::MIN, |ms| -ms),
    }
}

/// Unix milliseconds as days since the epoch, the unit of frecency stamps.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "f64 holds every millisecond exactly for ±285 000 years around 1970"
)]
pub fn days(ms: i64) -> f64 {
    ms as f64 / MS_PER_DAY as f64
}

/// How long ago `used_ms` was at `now_ms`: `"Just now"`, `"N min ago"`, `"N h ago"`,
/// `"Yesterday"`, or `"N days ago"`, by elapsed time. Shared by clipboard, calculator history,
/// and screenshots.
pub(crate) fn age_of(now_ms: i64, used_ms: i64, out: &mut String) {
    use std::fmt::Write as _;
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    out.clear();
    let ago = now_ms.saturating_sub(used_ms).max(0);
    let _ = match ago {
        a if a < MINUTE => write!(out, "Just now"),
        a if a < HOUR => write!(out, "{} min ago", a / MINUTE),
        a if a < DAY => write!(out, "{} h ago", a / HOUR),
        a if a < 2 * DAY => write!(out, "Yesterday"),
        a => write!(out, "{} days ago", a / DAY),
    };
}

/// The UTC calendar date of `ms`, delegating to the host's days-to-date function.
#[must_use]
pub fn civil_date(ms: i64) -> CivilDate {
    let (year, month, day) = flash_plugin_host::civil_from_days(ms.div_euclid(MS_PER_DAY));
    CivilDate { year, month, day }
}

/// Whether `year` is a leap year on the proleptic Gregorian calendar.
#[must_use]
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Number of days in `(year, month)` (`month` in `1..=12`) on the proleptic Gregorian calendar.
#[must_use]
pub const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// 1-based day of year (`1..=366`) for a valid `(year, month, day)`.
#[must_use]
pub const fn day_of_year(year: i32, month: u32, day: u32) -> u32 {
    const BEFORE_MONTH: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let idx = month.saturating_sub(1) as usize;
    let base = if idx < 12 { BEFORE_MONTH[idx] } else { 0 };
    let leap = if month > 2 && is_leap_year(year) {
        1
    } else {
        0
    };
    base + leap + day
}

/// Days since 1970-01-01 for `(year, month, day)` on the proleptic Gregorian calendar
/// (Hinnant's `days_from_civil`).
#[must_use]
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Day of week (`0` = Sunday .. `6` = Saturday) for `days_since_epoch` (1970-01-01 was Thursday = 4).
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "rem_euclid(7) is always in 0..=6"
)]
pub const fn weekday_sunday_zero(days_since_epoch: i64) -> usize {
    (days_since_epoch + 4).rem_euclid(7) as usize
}

/// ISO 8601 weekday (`1` = Monday .. `7` = Sunday) for `days_since_epoch`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "rem_euclid(7) + 1 is always in 1..=7"
)]
pub const fn iso_weekday(days_since_epoch: i64) -> u32 {
    ((days_since_epoch + 3).rem_euclid(7) + 1) as u32
}

/// Adds `delta_months` to `(year, month, day)`, clamping the day to the target month's length
/// (e.g. Jan 31 + 1 month -> Feb 28 or Feb 29).
#[must_use]
pub fn add_months_clamped(year: i32, month: u32, day: u32, delta_months: i64) -> Option<CivilDate> {
    let base_months = i64::from(year)
        .checked_mul(12)?
        .checked_add(i64::from(month).checked_sub(1)?)?;
    let shifted_months = base_months.checked_add(delta_months)?;
    let shifted_year = i32::try_from(shifted_months.div_euclid(12)).ok()?;
    let shifted_month = u32::try_from(shifted_months.rem_euclid(12) + 1).ok()?;
    let clamped_day = day.min(days_in_month(shifted_year, shifted_month));
    Some(CivilDate {
        year: shifted_year,
        month: shifted_month,
        day: clamped_day,
    })
}

/// Whole calendar days from `from` to `to` (`to - from`).
#[must_use]
pub fn days_between(from: CivilDate, to: CivilDate) -> i64 {
    days_from_civil(to.year, to.month, to.day) - days_from_civil(from.year, from.month, from.day)
}

/// ISO 8601 week-numbering year and week number (`1..=53`) for `(year, month, day)`.
///
/// Week 1 is the week containing the year's first Thursday (equivalently January 4).
#[must_use]
pub fn iso_week_date(year: i32, month: u32, day: u32) -> (i32, u32) {
    let days = days_from_civil(year, month, day);
    let dow = iso_weekday(days);
    // Shift to the Thursday of this ISO week; its Gregorian year is the ISO week-numbering year.
    let thursday = days + (4 - i64::from(dow));
    let (iso_year, _, _) = flash_plugin_host::civil_from_days(thursday);
    let jan4 = days_from_civil(iso_year, 1, 4);
    let week1_mon = jan4 - i64::from(iso_weekday(jan4) - 1);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "days >= week1_mon and week number is always in 1..=53"
    )]
    let week = ((days - week1_mon) / 7 + 1) as u32;
    (iso_year, week)
}

/// Monday and Sunday calendar dates for ISO 8601 `(iso_year, week)`. Returns `None` when `week`
/// is outside `1..=weeks_in_iso_year(iso_year)`.
#[must_use]
pub fn iso_week_bounds(iso_year: i32, week: u32) -> Option<(CivilDate, CivilDate)> {
    if week == 0 || week > 53 {
        return None;
    }
    let jan4 = days_from_civil(iso_year, 1, 4);
    let week1_mon = jan4 - i64::from(iso_weekday(jan4) - 1);
    let mon_days = week1_mon + i64::from(week - 1) * 7;
    let sun_days = mon_days + 6;
    let (my, mm, md) = flash_plugin_host::civil_from_days(mon_days);
    if week == 53 && iso_week_date(my, mm, md) != (iso_year, 53) {
        return None;
    }
    let (sy, sm, sd) = flash_plugin_host::civil_from_days(sun_days);
    Some((
        CivilDate {
            year: my,
            month: mm,
            day: md,
        },
        CivilDate {
            year: sy,
            month: sm,
            day: sd,
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{CivilDate, CoreClock, UseClock, civil_date, days};

    fn date(year: i32, month: u32, day: u32) -> CivilDate {
        CivilDate { year, month, day }
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_date(0), date(1970, 1, 1));
        assert_eq!(civil_date(86_399_999), date(1970, 1, 1));
        // 2000-02-29T12:00:00Z
        assert_eq!(civil_date(951_825_600_000), date(2000, 2, 29));
        // 2026-11-25T08:00:00Z
        assert_eq!(civil_date(1_795_593_600_000), date(2026, 11, 25));
        // 1969-12-31T23:59:59.999Z and 1900-03-01T00:00:00Z
        assert_eq!(civil_date(-1), date(1969, 12, 31));
        assert_eq!(civil_date(-2_203_891_200_000), date(1900, 3, 1));
    }

    #[test]
    fn days_are_fractional() {
        assert!((days(86_400_000) - 1.0).abs() < 1e-12);
        assert!((days(43_200_000) - 0.5).abs() < 1e-12);
        assert!((days(-86_400_000) + 1.0).abs() < 1e-12);
    }

    #[test]
    fn use_stamps_never_repeat_within_one_millisecond() {
        let stamps = UseClock::new(Arc::new(CoreClock::fixed(1_000)), 0);
        assert_eq!(
            [stamps.next(), stamps.next(), stamps.next()],
            [1_000, 1_001, 1_002]
        );
    }

    #[test]
    fn use_stamps_follow_the_clock_when_it_moves_on() {
        let clock = Arc::new(CoreClock::fixed(1_000));
        let stamps = UseClock::new(Arc::clone(&clock), 0);
        assert_eq!(stamps.next(), 1_000);
        clock.set_fake(5_000);
        assert_eq!(stamps.next(), 5_000);
    }

    #[test]
    fn a_clock_set_back_never_reorders_use_stamps() {
        let clock = Arc::new(CoreClock::fixed(5_000));
        let stamps = UseClock::new(Arc::clone(&clock), 0);
        assert_eq!(stamps.next(), 5_000);
        clock.set_fake(1_000);
        assert_eq!([stamps.next(), stamps.next()], [5_001, 5_002]);
    }

    #[test]
    fn use_stamps_start_past_the_newest_stored_one() {
        // After a restart the clock may read the same millisecond as, or an earlier one than, the
        // newest stamp already on disk.
        let stamps = UseClock::new(Arc::new(CoreClock::fixed(1_000)), 5_000);
        assert_eq!(stamps.next(), 5_001);
        let stamps = UseClock::new(Arc::new(CoreClock::fixed(9_000)), 5_000);
        assert_eq!(stamps.next(), 9_000);
    }

    #[test]
    fn fake_time_and_back_to_the_system() {
        let clock = CoreClock::fixed(1_000);
        assert_eq!(clock.now_ms(), 1_000);
        clock.set_fake(5_000);
        assert_eq!(clock.now_ms(), 5_000);
        clock.set_fake(0);
        // The system clock is well past 2026-01-01.
        assert!(clock.now_ms() > 1_767_225_600_000);
    }

    #[test]
    fn iso_weeks_at_year_edges_and_bounds() {
        assert_eq!(super::iso_week_date(2026, 12, 1), (2026, 49));
        assert_eq!(super::iso_week_date(2026, 12, 28), (2026, 53));
        assert_eq!(super::iso_week_date(2026, 12, 31), (2026, 53));
        assert_eq!(super::iso_week_date(2027, 1, 1), (2026, 53));
        assert_eq!(super::iso_week_date(2027, 1, 3), (2026, 53));
        assert_eq!(super::iso_week_date(2027, 1, 4), (2027, 1));
        assert_eq!(super::iso_week_date(2020, 12, 31), (2020, 53));
        assert_eq!(super::iso_week_date(2021, 1, 1), (2020, 53));
        assert_eq!(super::iso_week_date(2025, 1, 1), (2025, 1));

        assert_eq!(
            super::iso_week_bounds(2026, 44),
            Some((date(2026, 10, 26), date(2026, 11, 1)))
        );
        assert_eq!(
            super::iso_week_bounds(2026, 53),
            Some((date(2026, 12, 28), date(2027, 1, 3)))
        );
        assert_eq!(super::iso_week_bounds(2025, 53), None);
        assert_eq!(super::iso_week_bounds(2026, 0), None);
        assert_eq!(super::iso_week_bounds(2026, 54), None);
    }

    #[test]
    fn month_clamping_and_days_between() {
        assert_eq!(
            super::add_months_clamped(2026, 1, 31, 1),
            Some(date(2026, 2, 28))
        );
        assert_eq!(
            super::add_months_clamped(2024, 1, 31, 1),
            Some(date(2024, 2, 29))
        );
        assert_eq!(
            super::add_months_clamped(2026, 3, 31, -1),
            Some(date(2026, 2, 28))
        );
        assert_eq!(
            super::add_months_clamped(2024, 2, 29, 12),
            Some(date(2025, 2, 28))
        );
        assert_eq!(
            super::days_between(date(2026, 12, 1), date(2026, 12, 25)),
            24
        );
        assert_eq!(super::days_between(date(2026, 12, 1), date(2026, 12, 1)), 0);
        assert_eq!(
            super::days_between(date(2026, 12, 25), date(2026, 12, 1)),
            -24
        );
    }
}
