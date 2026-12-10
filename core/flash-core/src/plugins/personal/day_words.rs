//! Human-readable relative day and time formatting shared by personal Apple data plugins.
//!
//! Dates arrive from the host app as local civil day numbers (days since 1970-01-01 in the user's
//! current calendar and time zone) plus an optional minute of day (`0..=1439`). Keeping time-zone
//! resolution in the host lets the core compute due and age subtitles with pure arithmetic across
//! platforms.

use std::fmt::Write as _;

use crate::clock::weekday_sunday_zero;

/// Sentinel day value indicating the item has no date.
pub const NO_LOCAL_DAY: i32 = i32::MIN;

/// Sentinel minute value indicating a date has no time of day.
pub const NO_LOCAL_MINUTE: u16 = 0xFFFF;

/// Same sentinel widened to `u32` for C ABI structs such as `FlashReminderFeed`.
pub const NO_LOCAL_MINUTE_U32: u32 = 0xFFFF;

/// Maximum positive day offset (`today + 2 ..= today + 6`) rendered as a short weekday name;
/// offsets from `+7` onward render as `<day> <Mon>` so dates a week or more out stay unambiguous.
pub const DAYS_FOR_WEEKDAY_NAMES: i64 = 6;

const MINUTES_PER_DAY: u16 = 24 * 60;

const WEEKDAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn push_hh_mm(minute: u16, out: &mut String) {
    let hour = minute / 60;
    let min = minute % 60;
    let _ = write!(out, "{hour:02}:{min:02}");
}

fn push_day_month(days_since_epoch: i64, out: &mut String) {
    let (_, month, mday) = flash_plugin_host::civil_from_days(days_since_epoch);
    let idx = usize::try_from(month).unwrap_or(1).saturating_sub(1);
    let mon = MONTHS_SHORT.get(idx).copied().unwrap_or("Jan");
    let _ = write!(out, "{mday} {mon}");
}

/// Appends the reminder due-date wording for `due_day` / `due_minute` relative to `today` /
/// `now_minute` into `out`. Does nothing when `due_day == NO_LOCAL_DAY`.
pub fn push_due_words(
    due_day: i32,
    due_minute: u16,
    today: i32,
    now_minute: u16,
    out: &mut String,
) {
    if due_day == NO_LOCAL_DAY {
        return;
    }
    let delta = i64::from(due_day) - i64::from(today);
    if delta < 0 {
        out.push_str("Overdue");
    } else if delta == 0 {
        if due_minute < MINUTES_PER_DAY {
            if due_minute < now_minute {
                out.push_str("Overdue \u{00B7} ");
            } else {
                out.push_str("Today ");
            }
            push_hh_mm(due_minute, out);
        } else {
            out.push_str("Today");
        }
    } else if delta == 1 {
        out.push_str("Tomorrow");
        if due_minute < MINUTES_PER_DAY {
            out.push(' ');
            push_hh_mm(due_minute, out);
        }
    } else if delta <= DAYS_FOR_WEEKDAY_NAMES {
        out.push_str(WEEKDAYS_SHORT[weekday_sunday_zero(i64::from(due_day))]);
    } else {
        push_day_month(i64::from(due_day), out);
    }
}

/// Formats reminder due-date wording relative to `today` and `now_minute`.
#[must_use]
pub fn due_words(due_day: i32, due_minute: u16, today: i32, now_minute: u16) -> String {
    let mut out = String::new();
    push_due_words(due_day, due_minute, today, now_minute, &mut out);
    out
}

/// Appends relative age wording (`Today HH:MM`, `Yesterday`, or `<d> <Mon>`) for `day` / `minute`
/// relative to `today` into `out`. Does nothing when `day == NO_LOCAL_DAY`.
pub fn push_age_words(day: i32, minute: u16, today: i32, out: &mut String) {
    if day == NO_LOCAL_DAY {
        return;
    }
    let delta = i64::from(day) - i64::from(today);
    if delta == 0 {
        out.push_str("Today");
        if minute < MINUTES_PER_DAY {
            out.push(' ');
            push_hh_mm(minute, out);
        }
    } else if delta == -1 {
        out.push_str("Yesterday");
    } else {
        push_day_month(i64::from(day), out);
    }
}

/// Formats relative age wording (`Today HH:MM`, `Yesterday`, or `<d> <Mon>`) relative to `today`.
#[must_use]
pub fn age_words(day: i32, minute: u16, today: i32) -> String {
    let mut out = String::new();
    push_age_words(day, minute, today, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // 1970-01-01 is day 0 and was a Thursday.
    const THURSDAY_EPOCH: i32 = 0;

    #[test]
    fn due_words_cover_every_boundary() {
        assert_eq!(
            due_words(NO_LOCAL_DAY, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            ""
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH - 2, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Overdue"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH - 1, 800, THURSDAY_EPOCH, 600),
            "Overdue"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH, 599, THURSDAY_EPOCH, 600),
            "Overdue \u{00B7} 09:59"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH, 0, THURSDAY_EPOCH, 1),
            "Overdue \u{00B7} 00:00"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH, 600, THURSDAY_EPOCH, 600),
            "Today 10:00"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH, 1020, THURSDAY_EPOCH, 600),
            "Today 17:00"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Today"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 1, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Tomorrow"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 1, 545, THURSDAY_EPOCH, 600),
            "Tomorrow 09:05"
        );
        // From Thursday day 0: +2 Sat, +3 Sun, +4 Mon, +5 Tue, +6 Wed; +7 becomes numeric date.
        assert_eq!(
            due_words(THURSDAY_EPOCH + 2, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Sat"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 3, 900, THURSDAY_EPOCH, 600),
            "Sun"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 4, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Mon"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 5, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Tue"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 6, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "Wed"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 7, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "8 Jan"
        );
        assert_eq!(
            due_words(THURSDAY_EPOCH + 31, NO_LOCAL_MINUTE, THURSDAY_EPOCH, 600),
            "1 Feb"
        );
    }

    #[test]
    fn age_words_cover_every_boundary() {
        assert_eq!(age_words(NO_LOCAL_DAY, NO_LOCAL_MINUTE, THURSDAY_EPOCH), "");
        assert_eq!(age_words(THURSDAY_EPOCH, 0, THURSDAY_EPOCH), "Today 00:00");
        assert_eq!(
            age_words(THURSDAY_EPOCH, 905, THURSDAY_EPOCH),
            "Today 15:05"
        );
        assert_eq!(
            age_words(THURSDAY_EPOCH, NO_LOCAL_MINUTE, THURSDAY_EPOCH),
            "Today"
        );
        assert_eq!(
            age_words(THURSDAY_EPOCH - 1, 1200, THURSDAY_EPOCH),
            "Yesterday"
        );
        assert_eq!(
            age_words(THURSDAY_EPOCH - 1, NO_LOCAL_MINUTE, THURSDAY_EPOCH),
            "Yesterday"
        );
        assert_eq!(
            age_words(THURSDAY_EPOCH - 2, 1200, THURSDAY_EPOCH),
            "30 Dec"
        );
        // Future note dates read their calendar date.
        assert_eq!(age_words(THURSDAY_EPOCH + 1, 500, THURSDAY_EPOCH), "2 Jan");
        assert_eq!(
            age_words(THURSDAY_EPOCH + 7, NO_LOCAL_MINUTE, THURSDAY_EPOCH),
            "8 Jan"
        );
    }
}
