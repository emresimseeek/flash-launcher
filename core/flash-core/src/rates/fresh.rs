//! Pure freshness, publication schedule, backoff, and date-label calculations for rates and IP.

use std::fmt::Write as _;

use crate::clock::{CivilDate, days_from_civil, days_in_month};

/// Seconds per day.
pub const SECONDS_PER_DAY: i64 = 86_400;
/// UTC minute of day when the ECB daily table is expected (15:30 UTC, after 16:00 CET/CEST).
pub const ECB_DUE_UTC_MINUTES: i64 = 930;
/// Recheck interval in seconds when an ECB fetch returns the same date (2 hours).
pub const ECB_RECHECK_S: i64 = 2 * 3600;
/// Freshness window for Frankfurter fiat tables in seconds (12 hours).
pub const FRANKFURTER_MAX_AGE_S: i64 = 12 * 3600;
/// Freshness window for a `CoinGecko` crypto quote in seconds (5 minutes).
pub const CRYPTO_MAX_AGE_S: i64 = 300;
/// Maximum age in seconds for displaying a cached crypto quote (1 hour).
pub const CRYPTO_SHOW_MAX_AGE_S: i64 = 3600;
/// Freshness window for the public IP answer in seconds (60 seconds).
pub const PUBLIC_IP_MAX_AGE_S: i64 = 60;
/// Minimum retry gap after a failed fetch in seconds (60 seconds).
pub const RETRY_GAP_S: i64 = 60;
/// Upper cap on `Retry-After` delta-seconds (1 hour).
pub const RETRY_AFTER_MAX_S: i64 = 3600;

const SHORT_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parses a strict `YYYY-MM-DD` date string and validates it on the Gregorian calendar.
#[must_use]
pub fn parse_iso_date(text: &str) -> Option<CivilDate> {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let max_day = days_in_month(year, month);
    if day == 0 || day > max_day {
        return None;
    }
    Some(CivilDate { year, month, day })
}

/// Formats `date` as `YYYY-MM-DD`.
#[must_use]
pub fn format_iso_date(date: CivilDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

/// Ordered key for comparing [`CivilDate`] values chronologically.
#[must_use]
pub const fn date_key(date: CivilDate) -> (i32, u32, u32) {
    (date.year, date.month, date.day)
}

/// Returns the earlier of two [`CivilDate`] values.
#[must_use]
pub const fn min_date(a: CivilDate, b: CivilDate) -> CivilDate {
    if a.year < b.year
        || (a.year == b.year && (a.month < b.month || (a.month == b.month && a.day <= b.day)))
    {
        a
    } else {
        b
    }
}

/// Returns the later of two [`CivilDate`] values.
#[must_use]
pub const fn max_date(a: CivilDate, b: CivilDate) -> CivilDate {
    if a.year > b.year
        || (a.year == b.year && (a.month > b.month || (a.month == b.month && a.day >= b.day)))
    {
        a
    } else {
        b
    }
}

/// Returns Unix seconds at 00:00:00 UTC for `date`.
#[must_use]
pub fn date_to_unix_s(date: CivilDate) -> i64 {
    days_from_civil(date.year, date.month, date.day) * SECONDS_PER_DAY
}

/// Returns the UTC day of week for `days_since_epoch`: `0 = Monday ..= 6 = Sunday`.
#[must_use]
pub const fn weekday_mon0(days_since_epoch: i64) -> i64 {
    // 1970-01-01 was a Thursday (index 3 when Monday = 0).
    (days_since_epoch + 3).rem_euclid(7)
}

/// Returns the Unix timestamp (seconds) of 15:30 UTC on `days_since_epoch`.
#[must_use]
const fn ecb_pub_at_day(days_since_epoch: i64) -> i64 {
    days_since_epoch * SECONDS_PER_DAY + ECB_DUE_UTC_MINUTES * 60
}

/// Advances `days_since_epoch` to the next weekday (Monday if Saturday or Sunday).
#[must_use]
const fn next_weekday(days_since_epoch: i64) -> i64 {
    let mut d = days_since_epoch + 1;
    while weekday_mon0(d) >= 5 {
        d += 1;
    }
    d
}

/// Computes `next_due` (Unix seconds) for an ECB table dated `table_date`.
///
/// Normally `15:30 UTC` on the first weekday after `table_date`. When `unchanged` is true (a
/// check returned the same date, such as a TARGET closing day or late publication), `next_due` is
/// pushed at least `ECB_RECHECK_S` past `checked_at_s`, skipping weekends to Monday 15:30 UTC.
#[must_use]
pub fn ecb_next_due(table_date: CivilDate, checked_at_s: i64, unchanged: bool) -> i64 {
    let base_day = days_from_civil(table_date.year, table_date.month, table_date.day);
    let base_due = ecb_pub_at_day(next_weekday(base_day));
    if !unchanged {
        return base_due;
    }
    let recheck = checked_at_s.saturating_add(ECB_RECHECK_S);
    let candidate = base_due.max(recheck);
    let day = candidate.div_euclid(SECONDS_PER_DAY);
    if weekday_mon0(day) >= 5 {
        // Move to Monday 15:30 UTC so weekends never trigger rechecks.
        let mut monday = day + 1;
        while weekday_mon0(monday) != 0 {
            monday += 1;
        }
        ecb_pub_at_day(monday)
    } else {
        candidate
    }
}

/// Returns the date of the most recent expected ECB publication at `now_s` (Unix seconds).
///
/// Used by test seeding so a seeded fixture stays fresh relative to the core clock.
#[must_use]
pub fn last_expected_ecb_date(now_s: i64) -> CivilDate {
    let mut day = now_s.div_euclid(SECONDS_PER_DAY);
    let time_of_day = now_s.rem_euclid(SECONDS_PER_DAY);
    if weekday_mon0(day) < 5 && time_of_day < ECB_DUE_UTC_MINUTES * 60 {
        day -= 1;
    }
    while weekday_mon0(day) >= 5 {
        day -= 1;
    }
    let (year, month, day_num) = flash_plugin_host::civil_from_days(day);
    CivilDate {
        year,
        month,
        day: day_num,
    }
}

/// Computes `next_due` (Unix seconds) for a Frankfurter table fetched at `fetched_at_s`.
#[must_use]
pub const fn frankfurter_next_due(fetched_at_s: i64) -> i64 {
    fetched_at_s.saturating_add(FRANKFURTER_MAX_AGE_S)
}

/// Whether a crypto quote fetched at `fetched_at_s` is fresh (no refresh needed).
#[must_use]
pub const fn is_crypto_fresh(fetched_at_s: i64, now_s: i64) -> bool {
    now_s.saturating_sub(fetched_at_s) < CRYPTO_MAX_AGE_S
}

/// Whether a crypto quote fetched at `fetched_at_s` is still recent enough to display.
#[must_use]
pub const fn is_crypto_showable(fetched_at_s: i64, now_s: i64) -> bool {
    now_s.saturating_sub(fetched_at_s) < CRYPTO_SHOW_MAX_AGE_S
}

/// Whether a public IP answer checked at `checked_at_s` is fresh.
#[must_use]
pub const fn is_public_ip_fresh(checked_at_s: i64, now_s: i64) -> bool {
    now_s.saturating_sub(checked_at_s) < PUBLIC_IP_MAX_AGE_S
}

/// Parses an HTTP `Retry-After` header in delta-seconds, capped at [`RETRY_AFTER_MAX_S`].
/// HTTP-date values are ignored and return `None`.
#[must_use]
pub fn parse_retry_after(header: Option<&str>) -> Option<i64> {
    let raw = header?.trim();
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs: i64 = raw.parse().ok()?;
    Some(secs.clamp(0, RETRY_AFTER_MAX_S))
}

/// Computes the retry deadline after a failure at `now_s`, honoring an optional `Retry-After`.
#[must_use]
pub fn retry_deadline(now_s: i64, retry_after_header: Option<&str>) -> i64 {
    let gap = parse_retry_after(retry_after_header).map_or(RETRY_GAP_S, |ra| ra.max(RETRY_GAP_S));
    now_s.saturating_add(gap)
}

/// Formats a fiat rate's date label: `"27 Nov"` in the current year, `"27 Nov 2025"` otherwise.
pub fn format_rate_date(date: CivilDate, now_s: i64, out: &mut String) {
    out.clear();
    let now_day = now_s.div_euclid(SECONDS_PER_DAY);
    let (now_year, _, _) = flash_plugin_host::civil_from_days(now_day);
    let month_idx = date.month.saturating_sub(1) as usize;
    let month_name = SHORT_MONTHS.get(month_idx).copied().unwrap_or("Jan");
    if date.year == now_year {
        let _ = write!(out, "{} {month_name}", date.day);
    } else {
        let _ = write!(out, "{} {month_name} {}", date.day, date.year);
    }
}
