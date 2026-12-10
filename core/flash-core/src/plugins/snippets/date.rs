//! Date and time formatting for snippet placeholders.
//!
//! Formats local wall-clock times on the proleptic Gregorian calendar using Unicode TR35 pattern
//! letters and locale words supplied by the host app (or built-in English words).

use std::fmt::Write;

use crate::clock::{MS_PER_DAY, day_of_year, days_from_civil, days_in_month, weekday_sunday_zero};
use crate::error::Error;

/// Total LF-separated lines in a caller-supplied `date_words` table.
pub const DATE_WORDS_LINE_COUNT: usize = 67;
/// Maximum UTF-8 byte length of a `date_words` payload.
pub const MAX_DATE_WORDS_BYTES: usize = 16_384;
/// Maximum UTF-8 byte length of one line in `date_words`.
pub const MAX_DATE_WORD_LINE_BYTES: usize = 256;
/// Maximum absolute value of `utc_offset_s` (just under 24 hours).
pub const MAX_UTC_OFFSET_S: i32 = 86_399;

const MIN_DATE_YEAR: i32 = 1;
const MAX_DATE_YEAR: i32 = 9999;
const MAX_OFFSET_DIGITS: usize = 6;
const MS_PER_HOUR: i64 = 3_600_000;
const MS_PER_MINUTE: i64 = 60_000;
const MS_PER_SECOND: i64 = 1_000;

const BUILTIN_MONTHS_WIDE: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const BUILTIN_MONTHS_ABBREV: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const BUILTIN_WEEKDAYS_WIDE: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const BUILTIN_WEEKDAYS_ABBREV: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// Locale patterns and names used to format `{date}`, `{time}`, `{datetime}` and `{day}`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DateWords<'a> {
    pub(crate) date_pattern: &'a str,
    pub(crate) time_pattern: &'a str,
    pub(crate) datetime_pattern: &'a str,
    months_wide: [&'a str; 12],
    months_abbrev: [&'a str; 12],
    standalone_months_wide: [&'a str; 12],
    standalone_months_abbrev: [&'a str; 12],
    weekdays_wide: [&'a str; 7],
    weekdays_abbrev: [&'a str; 7],
    am: &'a str,
    pm: &'a str,
}

impl<'a> DateWords<'a> {
    /// Built-in English words and patterns used when `date_words` is empty.
    #[must_use]
    pub(crate) const fn builtin() -> DateWords<'static> {
        DateWords {
            date_pattern: "d MMM y",
            time_pattern: "HH:mm",
            datetime_pattern: "d MMM y HH:mm",
            months_wide: BUILTIN_MONTHS_WIDE,
            months_abbrev: BUILTIN_MONTHS_ABBREV,
            standalone_months_wide: BUILTIN_MONTHS_WIDE,
            standalone_months_abbrev: BUILTIN_MONTHS_ABBREV,
            weekdays_wide: BUILTIN_WEEKDAYS_WIDE,
            weekdays_abbrev: BUILTIN_WEEKDAYS_ABBREV,
            am: "AM",
            pm: "PM",
        }
    }

    /// Parses and validates a caller-supplied `date_words` string; empty returns built-in English.
    pub(crate) fn parse(raw: &'a str) -> Result<Self, Error> {
        if raw.is_empty() {
            return Ok(Self::builtin());
        }
        let bad = || Error::InvalidArgument {
            what: "snippet date words",
        };
        if raw.len() > MAX_DATE_WORDS_BYTES {
            return Err(bad());
        }
        let mut lines = [""; DATE_WORDS_LINE_COUNT];
        let mut count = 0usize;
        for line in raw.split('\n') {
            if count >= DATE_WORDS_LINE_COUNT
                || line.is_empty()
                || line.len() > MAX_DATE_WORD_LINE_BYTES
                || line.chars().any(char::is_control)
            {
                return Err(bad());
            }
            lines[count] = line;
            count += 1;
        }
        if count != DATE_WORDS_LINE_COUNT {
            return Err(bad());
        }
        if !is_valid_pattern(lines[0]) || !is_valid_pattern(lines[1]) || !is_valid_pattern(lines[2])
        {
            return Err(bad());
        }
        Ok(Self {
            date_pattern: lines[0],
            time_pattern: lines[1],
            datetime_pattern: lines[2],
            months_wide: slice_12(&lines[3..15]),
            months_abbrev: slice_12(&lines[15..27]),
            standalone_months_wide: slice_12(&lines[27..39]),
            standalone_months_abbrev: slice_12(&lines[39..51]),
            weekdays_wide: slice_7(&lines[51..58]),
            weekdays_abbrev: slice_7(&lines[58..65]),
            am: lines[65],
            pm: lines[66],
        })
    }
}

fn slice_12<'a>(s: &[&'a str]) -> [&'a str; 12] {
    let mut out = [""; 12];
    out.copy_from_slice(s);
    out
}

fn slice_7<'a>(s: &[&'a str]) -> [&'a str; 7] {
    let mut out = [""; 7];
    out.copy_from_slice(s);
    out
}

/// Summed date/time offset terms parsed from `offset="..."`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DateOffset {
    years: i64,
    months: i64,
    days: i64,
    hours: i64,
    minutes: i64,
}

impl DateOffset {
    /// Parses one or more space-separated `[+-]<1..=6 digits><y|M|d|h|m>` terms.
    pub(crate) fn parse(input: &str) -> Option<Self> {
        if input.is_empty() {
            return None;
        }
        let mut out = Self::default();
        let mut terms = 0usize;
        for term in input.split(' ') {
            if term.is_empty() {
                return None;
            }
            let bytes = term.as_bytes();
            if bytes.len() < 3 {
                return None;
            }
            let sign: i64 = match bytes[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let unit = bytes[bytes.len() - 1];
            let digits = &bytes[1..bytes.len() - 1];
            if digits.is_empty()
                || digits.len() > MAX_OFFSET_DIGITS
                || !digits.iter().all(u8::is_ascii_digit)
            {
                return None;
            }
            let magnitude: i64 = std::str::from_utf8(digits).ok()?.parse().ok()?;
            let signed = magnitude.checked_mul(sign)?;
            match unit {
                b'y' => out.years = out.years.checked_add(signed)?,
                b'M' => out.months = out.months.checked_add(signed)?,
                b'd' => out.days = out.days.checked_add(signed)?,
                b'h' => out.hours = out.hours.checked_add(signed)?,
                b'm' => out.minutes = out.minutes.checked_add(signed)?,
                _ => return None,
            }
            terms += 1;
        }
        (terms > 0).then_some(out)
    }
}

/// Wall-clock local date/time components ready for pattern formatting.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LocalDateTime {
    year: i32,
    month: u32,
    day: u32,
    day_of_year: u32,
    weekday_sun0: usize,
    hour: u32,
    minute: u32,
    second: u32,
    millis: u32,
    utc_offset_s: i32,
}

impl LocalDateTime {
    /// Computes local wall time from UTC `now_ms`, `utc_offset_s`, and `offset`.
    /// Returns `None` on arithmetic overflow or if the resulting year is outside `1..=9999`.
    pub(crate) fn from_utc_ms(now_ms: i64, utc_offset_s: i32, offset: DateOffset) -> Option<Self> {
        let offset_ms = i64::from(utc_offset_s).checked_mul(MS_PER_SECOND)?;
        let local_ms = now_ms.checked_add(offset_ms)?;
        let days = local_ms.div_euclid(MS_PER_DAY);
        let rem_ms = local_ms.rem_euclid(MS_PER_DAY);
        let (year, month, day) = flash_plugin_host::civil_from_days(days);

        // Apply years and months first on the calendar, clamping the day to the target month.
        let base_months = i64::from(year)
            .checked_mul(12)?
            .checked_add(i64::from(month) - 1)?;
        let delta_months = offset.years.checked_mul(12)?.checked_add(offset.months)?;
        let shifted_months = base_months.checked_add(delta_months)?;
        let shifted_year = i32::try_from(shifted_months.div_euclid(12)).ok()?;
        let shifted_month = u32::try_from(shifted_months.rem_euclid(12) + 1).ok()?;
        let clamped_day = day.min(days_in_month(shifted_year, shifted_month));

        // Apply days, hours, and minutes on the wall clock.
        let shifted_days = days_from_civil(shifted_year, shifted_month, clamped_day);
        let delta_ms = offset
            .days
            .checked_mul(MS_PER_DAY)?
            .checked_add(offset.hours.checked_mul(MS_PER_HOUR)?)?
            .checked_add(offset.minutes.checked_mul(MS_PER_MINUTE)?)?;
        let final_ms = shifted_days
            .checked_mul(MS_PER_DAY)?
            .checked_add(rem_ms)?
            .checked_add(delta_ms)?;

        let final_days = final_ms.div_euclid(MS_PER_DAY);
        let final_rem = final_ms.rem_euclid(MS_PER_DAY);
        let (final_year, final_month, final_day) = flash_plugin_host::civil_from_days(final_days);
        if !(MIN_DATE_YEAR..=MAX_DATE_YEAR).contains(&final_year) {
            return None;
        }
        let hour = u32::try_from(final_rem / MS_PER_HOUR).ok()?;
        let minute = u32::try_from((final_rem % MS_PER_HOUR) / MS_PER_MINUTE).ok()?;
        let second = u32::try_from((final_rem % MS_PER_MINUTE) / MS_PER_SECOND).ok()?;
        let millis = u32::try_from(final_rem % MS_PER_SECOND).ok()?;
        Some(Self {
            year: final_year,
            month: final_month,
            day: final_day,
            day_of_year: day_of_year(final_year, final_month, final_day),
            weekday_sun0: weekday_sunday_zero(final_days),
            hour,
            minute,
            second,
            millis,
            utc_offset_s,
        })
    }
}

/// Returns `true` when `pattern` uses only supported TR35 field letters, widths, and balanced quotes.
#[must_use]
pub(crate) fn is_valid_pattern(pattern: &str) -> bool {
    let mut chars = pattern.chars().peekable();
    let mut in_quote = false;
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.peek() == Some(&'\'') {
                let _ = chars.next();
            } else {
                in_quote = !in_quote;
            }
            continue;
        }
        if in_quote || !c.is_ascii_alphabetic() {
            continue;
        }
        let mut count = 1usize;
        while chars.peek() == Some(&c) {
            let _ = chars.next();
            count += 1;
        }
        if !is_supported_field(c, count) {
            return false;
        }
    }
    !in_quote
}

const fn is_supported_field(letter: char, count: usize) -> bool {
    match letter {
        'y' => count >= 1,
        'M' | 'L' | 'E' => count >= 1 && count <= 4,
        'd' | 'h' | 'H' | 'K' | 'k' | 'm' | 's' => count == 1 || count == 2,
        'D' | 'a' | 'S' => count >= 1 && count <= 3,
        'Z' => (count >= 1 && count <= 3) || count == 5,
        _ => false,
    }
}

/// Formats `dt` using a validated TR35 `pattern` and `words`, appending to `out`.
pub(crate) fn format_date(
    pattern: &str,
    dt: &LocalDateTime,
    words: &DateWords<'_>,
    out: &mut String,
) {
    let mut chars = pattern.chars().peekable();
    let mut in_quote = false;
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.peek() == Some(&'\'') {
                let _ = chars.next();
                out.push('\'');
            } else {
                in_quote = !in_quote;
            }
            continue;
        }
        if in_quote || !c.is_ascii_alphabetic() {
            out.push(c);
            continue;
        }
        let mut count = 1usize;
        while chars.peek() == Some(&c) {
            let _ = chars.next();
            count += 1;
        }
        write_field(c, count, dt, words, out);
    }
}

fn write_field(
    letter: char,
    count: usize,
    dt: &LocalDateTime,
    words: &DateWords<'_>,
    out: &mut String,
) {
    match letter {
        'y' => {
            if count == 2 {
                let _ = write!(out, "{:02}", dt.year % 100);
            } else {
                let _ = write!(out, "{:0width$}", dt.year, width = count);
            }
        }
        'M' => write_month(
            count,
            dt.month,
            &words.months_abbrev,
            &words.months_wide,
            out,
        ),
        'L' => write_month(
            count,
            dt.month,
            &words.standalone_months_abbrev,
            &words.standalone_months_wide,
            out,
        ),
        'd' => write_padded(dt.day, count, out),
        'D' => write_padded(dt.day_of_year, count, out),
        'E' => {
            let name = if count == 4 {
                words.weekdays_wide[dt.weekday_sun0]
            } else {
                words.weekdays_abbrev[dt.weekday_sun0]
            };
            out.push_str(name);
        }
        'a' => out.push_str(if dt.hour < 12 { words.am } else { words.pm }),
        'h' => {
            let h12 = match dt.hour % 12 {
                0 => 12,
                h => h,
            };
            write_padded(h12, count, out);
        }
        'H' => write_padded(dt.hour, count, out),
        'K' => write_padded(dt.hour % 12, count, out),
        'k' => {
            let h24 = if dt.hour == 0 { 24 } else { dt.hour };
            write_padded(h24, count, out);
        }
        'm' => write_padded(dt.minute, count, out),
        's' => write_padded(dt.second, count, out),
        'S' => {
            let frac = match count {
                1 => dt.millis / 100,
                2 => dt.millis / 10,
                _ => dt.millis,
            };
            write_padded(frac, count, out);
        }
        'Z' => write_zone_offset(count, dt.utc_offset_s, out),
        _ => {}
    }
}

fn write_month(count: usize, month: u32, abbrev: &[&str; 12], wide: &[&str; 12], out: &mut String) {
    let idx = month.saturating_sub(1) as usize;
    match count {
        1 | 2 => write_padded(month, count, out),
        3 => out.push_str(abbrev[idx]),
        _ => out.push_str(wide[idx]),
    }
}

fn write_padded(value: u32, width: usize, out: &mut String) {
    let _ = write!(out, "{value:0width$}");
}

fn write_zone_offset(count: usize, offset_s: i32, out: &mut String) {
    if count == 5 && offset_s == 0 {
        out.push('Z');
        return;
    }
    let sign = if offset_s < 0 { '-' } else { '+' };
    let abs = offset_s.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    let seconds = abs % 60;
    if count == 5 {
        if seconds != 0 {
            let _ = write!(out, "{sign}{hours:02}:{minutes:02}:{seconds:02}");
        } else {
            let _ = write!(out, "{sign}{hours:02}:{minutes:02}");
        }
    } else {
        let _ = write!(out, "{sign}{hours:02}{minutes:02}");
    }
}
