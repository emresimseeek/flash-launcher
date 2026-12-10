//! Time, time-zone conversion, and Unix timestamp query forms for the calculator.

use std::fmt::Write as _;

use crate::clock::{CivilDate, days_from_civil, days_in_month, weekday_sunday_zero};

use super::locale::HourCycle;
use super::places::lookup_place;
use super::zones::{self, Zone};

/// Evaluated time or timestamp calculation ready to format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TimeValue {
    /// A specific instant displayed in a resolved UTC offset.
    Zoned {
        unix_secs: i64,
        offset_s: i32,
        ref_year: i32,
        hour_cycle: HourCycle,
        show_seconds: bool,
    },
    /// A Unix timestamp in seconds (ungrouped integer for title and copy).
    UnixSeconds(i64),
}

const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Evaluates time, time-zone, and timestamp forms. Returns `None` if `text` is not a recognized
/// complete form or requires a local zone that is not set.
pub(super) fn evaluate_time_form(
    text: &str,
    now_ms: i64,
    local_zone: Option<&Zone>,
    hour_cycle: HourCycle,
) -> Option<TimeValue> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let now_secs = now_ms.div_euclid(1_000);
    let ref_year = reference_year(now_secs, local_zone);

    if let Some(val) = try_unix_now(trimmed, now_secs) {
        return Some(val);
    }
    if let Some(val) = try_iso_timestamp(trimmed, local_zone, ref_year, hour_cycle) {
        return Some(val);
    }
    if let Some(val) = try_unix_timestamp_conv(trimmed, local_zone, ref_year, hour_cycle) {
        return Some(val);
    }
    if let Some(val) = try_time_at_place(trimmed, now_secs, ref_year, hour_cycle) {
        return Some(val);
    }
    if let Some(val) = try_relative_now(trimmed, now_secs, local_zone, ref_year, hour_cycle) {
        return Some(val);
    }
    try_clock_conversion(trimmed, now_secs, local_zone, ref_year, hour_cycle)
}

/// Formats `value` into `copy` and `shown`.
pub(super) fn write_time_result(value: TimeValue, copy: &mut String, shown: &mut String) {
    match value {
        TimeValue::UnixSeconds(secs) => {
            let _ = write!(copy, "{secs}");
            let _ = write!(shown, "{secs}");
        }
        TimeValue::Zoned {
            unix_secs,
            offset_s,
            ref_year,
            hour_cycle,
            show_seconds,
        } => {
            let local_secs = unix_secs.saturating_add(i64::from(offset_s));
            let days = local_secs.div_euclid(86_400);
            let rem = local_secs.rem_euclid(86_400);
            let (year, month, day) = flash_plugin_host::civil_from_days(days);
            let hour = rem / 3_600;
            let minute = (rem % 3_600) / 60;
            let second = rem % 60;

            let copy_start = copy.len();
            write_clock(hour, minute, second, hour_cycle, show_seconds, copy);
            shown.push_str(&copy[copy_start..]);

            let wkd = WEEKDAY_SHORT[weekday_sunday_zero(days)];
            let mon = MONTH_SHORT[month.saturating_sub(1).min(11) as usize];
            if year == ref_year {
                let _ = write!(shown, ", {wkd} {day} {mon} (");
            } else {
                let _ = write!(shown, ", {wkd} {day} {mon} {year} (");
            }
            write_utc_offset(offset_s, shown);
            shown.push(')');
        }
    }
}

fn write_clock(
    hour: i64,
    minute: i64,
    second: i64,
    hour_cycle: HourCycle,
    show_seconds: bool,
    out: &mut String,
) {
    if hour_cycle.is_twelve() {
        let (h12, suffix) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        if show_seconds {
            let _ = write!(out, "{h12}:{minute:02}:{second:02} {suffix}");
        } else {
            let _ = write!(out, "{h12}:{minute:02} {suffix}");
        }
    } else if show_seconds {
        let _ = write!(out, "{hour:02}:{minute:02}:{second:02}");
    } else {
        let _ = write!(out, "{hour:02}:{minute:02}");
    }
}

fn write_utc_offset(offset_s: i32, out: &mut String) {
    if offset_s == 0 {
        out.push_str("UTC");
        return;
    }
    let sign = if offset_s > 0 { '+' } else { '-' };
    let abs = offset_s.unsigned_abs();
    let hours = abs / 3_600;
    let mins = (abs % 3_600) / 60;
    if mins == 0 {
        let _ = write!(out, "UTC{sign}{hours}");
    } else {
        let _ = write!(out, "UTC{sign}{hours}:{mins:02}");
    }
}

pub(super) fn reference_year(now_secs: i64, local_zone: Option<&Zone>) -> i32 {
    let offset = local_zone
        .and_then(|z| zones::offset_at(z, now_secs))
        .unwrap_or(0);
    let days = now_secs
        .saturating_add(i64::from(offset))
        .div_euclid(86_400);
    flash_plugin_host::civil_from_days(days).0
}

pub(super) fn local_civil_date(now_secs: i64, zone: &Zone) -> Option<CivilDate> {
    let offset = zones::offset_at(zone, now_secs)?;
    let days = now_secs.checked_add(i64::from(offset))?.div_euclid(86_400);
    let (year, month, day) = flash_plugin_host::civil_from_days(days);
    Some(CivilDate { year, month, day })
}

fn zoned_at(
    zone: &Zone,
    unix_secs: i64,
    ref_year: i32,
    hour_cycle: HourCycle,
    show_seconds: bool,
) -> Option<TimeValue> {
    let offset_s = zones::offset_at(zone, unix_secs)?;
    Some(TimeValue::Zoned {
        unix_secs,
        offset_s,
        ref_year,
        hour_cycle,
        show_seconds,
    })
}

fn try_unix_now(trimmed: &str, now_secs: i64) -> Option<TimeValue> {
    let mut words = trimmed.split_whitespace();
    let matched = match (words.next(), words.next(), words.next(), words.next()) {
        (Some(a), Some(b), None, None) => {
            a.eq_ignore_ascii_case("unix")
                && (b.eq_ignore_ascii_case("time") || b.eq_ignore_ascii_case("now"))
        }
        (Some(a), Some(b), Some(c), None) => {
            a.eq_ignore_ascii_case("now")
                && (b.eq_ignore_ascii_case("in") || b.eq_ignore_ascii_case("to"))
                && c.eq_ignore_ascii_case("unix")
        }
        _ => false,
    };
    matched.then_some(TimeValue::UnixSeconds(now_secs))
}

fn try_time_at_place(
    trimmed: &str,
    now_secs: i64,
    ref_year: i32,
    hour_cycle: HourCycle,
) -> Option<TimeValue> {
    // `time in <place>`, `time <place>`, `now in <place>`
    if let Some((first, rest)) = split_first_word(trimmed) {
        if first.eq_ignore_ascii_case("time") {
            let place_str = strip_leading_word(rest, "in").unwrap_or(rest);
            if let Some(zone) = lookup_place(place_str) {
                return zoned_at(&zone, now_secs, ref_year, hour_cycle, false);
            }
        } else if first.eq_ignore_ascii_case("now")
            && let Some(place_str) = strip_leading_word(rest, "in")
            && let Some(zone) = lookup_place(place_str)
        {
            return zoned_at(&zone, now_secs, ref_year, hour_cycle, false);
        }
    }
    // `<place> time`, `<place> now`
    if let Some((init, last)) = split_last_word(trimmed)
        && (last.eq_ignore_ascii_case("time") || last.eq_ignore_ascii_case("now"))
        && let Some(zone) = lookup_place(init)
    {
        return zoned_at(&zone, now_secs, ref_year, hour_cycle, false);
    }
    None
}

fn try_relative_now(
    trimmed: &str,
    now_secs: i64,
    local_zone: Option<&Zone>,
    ref_year: i32,
    hour_cycle: HourCycle,
) -> Option<TimeValue> {
    let local = local_zone?;
    // `time in <duration>`
    if let Some((first, rest)) = split_first_word(trimmed) {
        if first.eq_ignore_ascii_case("time")
            && let Some(dur_str) = strip_leading_word(rest, "in")
            && let Some(delta) = parse_time_duration_secs(dur_str)
        {
            return zoned_at(
                local,
                now_secs.checked_add(delta)?,
                ref_year,
                hour_cycle,
                false,
            );
        }
        // `now + <duration>` / `now - <duration>`
        if first.eq_ignore_ascii_case("now") {
            let rest = rest.trim_start();
            let (sign, dur_str) = if let Some(r) = rest.strip_prefix('+') {
                (1_i64, r)
            } else {
                let r = rest.strip_prefix('-')?;
                (-1_i64, r)
            };
            let delta = parse_time_duration_secs(dur_str)?;
            return zoned_at(
                local,
                now_secs.checked_add(sign.checked_mul(delta)?)?,
                ref_year,
                hour_cycle,
                false,
            );
        }
    }
    None
}

fn try_unix_timestamp_conv(
    trimmed: &str,
    local_zone: Option<&Zone>,
    ref_year: i32,
    hour_cycle: HourCycle,
) -> Option<TimeValue> {
    let (first, rest) = split_first_word(trimmed)?;
    let unix_secs = parse_unix_digits(first)?;
    let (conv, target) = split_first_word(rest)?;
    if conv.eq_ignore_ascii_case("to") && target.eq_ignore_ascii_case("date") {
        let local = local_zone?;
        return zoned_at(local, unix_secs, ref_year, hour_cycle, true);
    }
    if conv.eq_ignore_ascii_case("in") || conv.eq_ignore_ascii_case("to") {
        let zone = lookup_place(target)?;
        return zoned_at(&zone, unix_secs, ref_year, hour_cycle, true);
    }
    None
}

/// Parses a 10-digit Unix seconds or 13-digit Unix milliseconds integer (optional leading `-`).
fn parse_unix_digits(word: &str) -> Option<i64> {
    let (neg, digits) = match word.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, word),
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let val: i64 = digits.parse().ok()?;
    let signed = if neg { val.checked_neg()? } else { val };
    match digits.len() {
        10 => Some(signed),
        13 => Some(signed.div_euclid(1_000)),
        _ => None,
    }
}

/// Parses `<clock> [<place>] in|to <place>`.
fn try_clock_conversion(
    trimmed: &str,
    now_secs: i64,
    local_zone: Option<&Zone>,
    ref_year: i32,
    hour_cycle: HourCycle,
) -> Option<TimeValue> {
    let (hour, minute, rest) = parse_leading_clock(trimmed)?;
    let (src_place_str, dst_place_str) = split_on_conv_word(rest)?;
    let dst_zone = lookup_place(dst_place_str)?;
    let src_zone = if src_place_str.is_empty() {
        local_zone?.clone()
    } else {
        lookup_place(src_place_str)?
    };
    let src_today = local_civil_date(now_secs, &src_zone)?;
    let instant = zones::instant_of(
        &src_zone,
        src_today.year,
        src_today.month,
        src_today.day,
        hour,
        minute,
        0,
    )?;
    zoned_at(&dst_zone, instant, ref_year, hour_cycle, false)
}

/// Parses a leading clock (`5pm`, `5:30pm`, `5:30 pm`, `17:00`, `9:00`) and returns
/// `(hour_24, minute, remaining_trimmed)`.
fn parse_leading_clock(s: &str) -> Option<(u32, u32, &str)> {
    let bytes = s.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut i = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i == 0 || i > 2 {
        return None;
    }
    let hour_raw: u32 = s[..i].parse().ok()?;
    let (minute, has_colon) = if bytes.get(i) == Some(&b':') {
        i += 1;
        let m_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i - m_start != 2 {
            return None;
        }
        (s[m_start..i].parse::<u32>().ok()?, true)
    } else {
        (0, false)
    };
    if minute >= 60 {
        return None;
    }

    let after_digits = &s[i..];
    // Check optional `am`/`pm` attached or separated by whitespace.
    let after_ws = after_digits.trim_start();
    if let Some(prefix) = after_ws.as_bytes().get(..2)
        && (prefix.eq_ignore_ascii_case(b"am") || prefix.eq_ignore_ascii_case(b"pm"))
    {
        let boundary_ok = after_ws
            .as_bytes()
            .get(2)
            .is_none_or(u8::is_ascii_whitespace);
        if boundary_ok {
            if hour_raw == 0 || hour_raw > 12 {
                return None;
            }
            let is_pm = prefix.eq_ignore_ascii_case(b"pm");
            let hour_24 = match (hour_raw, is_pm) {
                (12, false) => 0,
                (12, true) => 12,
                (h, false) => h,
                (h, true) => h + 12,
            };
            let rest = after_ws[2..].trim_start();
            return (!rest.is_empty()).then_some((hour_24, minute, rest));
        }
    }

    // Without am/pm, require `HH:MM` (a colon) and whitespace after.
    if !has_colon || hour_raw > 23 || !after_digits.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = after_digits.trim_start();
    (!rest.is_empty()).then_some((hour_raw, minute, rest))
}

/// Splits `s` on the last `in` or `to` word so `<src_place> in|to <dst_place>` splits cleanly.
fn split_on_conv_word(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let word = &s[start..i];
        if word.eq_ignore_ascii_case("in") || word.eq_ignore_ascii_case("to") {
            best = Some((start, i));
        }
    }
    let (start, end) = best?;
    let before = s[..start].trim();
    let after = s[end..].trim();
    (!after.is_empty()).then_some((before, after))
}

/// Parses an ISO 8601 timestamp with explicit zone (`YYYY-MM-DDTHH:MM[:SS][.frac](Z|±HH:MM)`).
fn try_iso_timestamp(
    s: &str,
    local_zone: Option<&Zone>,
    ref_year: i32,
    hour_cycle: HourCycle,
) -> Option<TimeValue> {
    if s.len() < 17 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(b'T' | b't'))
    {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    if month == 0 || month > 12 || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let time_and_tz = s.get(11..)?;
    if time_and_tz.len() < 6 || time_and_tz.as_bytes().get(2) != Some(&b':') {
        return None;
    }
    let hour: u32 = time_and_tz.get(0..2)?.parse().ok()?;
    let minute: u32 = time_and_tz.get(3..5)?.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    let mut pos = 5;
    let (second, show_seconds) = if time_and_tz.as_bytes().get(pos) == Some(&b':') {
        let sec: u32 = time_and_tz.get(pos + 1..pos + 3)?.parse().ok()?;
        if sec > 59 {
            return None;
        }
        pos += 3;
        (sec, true)
    } else {
        (0, false)
    };
    // Optional fractional seconds `.123...`
    if time_and_tz.as_bytes().get(pos) == Some(&b'.') {
        pos += 1;
        let frac_start = pos;
        while time_and_tz
            .as_bytes()
            .get(pos)
            .is_some_and(u8::is_ascii_digit)
        {
            pos += 1;
        }
        if pos == frac_start {
            return None;
        }
    }
    let tz_part = time_and_tz.get(pos..)?;
    let input_offset = parse_iso_zone_offset(tz_part)?;
    let local = local_zone?;

    let days = days_from_civil(year, month, day);
    let wall_secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))?;
    let unix_secs = wall_secs.checked_sub(i64::from(input_offset))?;
    zoned_at(local, unix_secs, ref_year, hour_cycle, show_seconds)
}

fn parse_iso_zone_offset(s: &str) -> Option<i32> {
    if s.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let (sign, rest) = match s.as_bytes().first() {
        Some(b'+') => (1_i32, &s[1..]),
        Some(b'-') => (-1_i32, &s[1..]),
        _ => return None,
    };
    if !rest.is_ascii() {
        return None;
    }
    let (h_str, m_str) = match rest.len() {
        5 if rest.as_bytes()[2] == b':' => (&rest[0..2], &rest[3..5]),
        4 => (&rest[0..2], &rest[2..4]),
        _ => return None,
    };
    if !h_str.bytes().all(|b| b.is_ascii_digit()) || !m_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = h_str.parse().ok()?;
    let mins: i32 = m_str.parse().ok()?;
    if hours > 23 || mins >= 60 {
        return None;
    }
    Some(sign * (hours * 3_600 + mins * 60))
}

/// Parses one or more `<number> <duration_unit>` groups into total seconds.
fn parse_time_duration_secs(s: &str) -> Option<i64> {
    let mut rest = s.trim();
    if rest.is_empty() {
        return None;
    }
    let mut total_secs = 0.0_f64;
    let mut count = 0_u32;
    while !rest.is_empty() {
        let (num, after_num) = take_duration_number(rest)?;
        let (unit_word, after_unit) = take_word(after_num)?;
        let factor = duration_unit_seconds(unit_word)?;
        total_secs += num * factor;
        if !total_secs.is_finite() {
            return None;
        }
        count += 1;
        rest = after_unit.trim_start();
        if let Some(after_and) = strip_leading_word(rest, "and") {
            rest = after_and;
        }
    }
    if count == 0 {
        return None;
    }
    let rounded = total_secs.round();
    if rounded.abs() > 1e15 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "bounded to |rounded| <= 1e15, well within i64 range"
    )]
    Some(rounded as i64)
}

fn take_duration_number(s: &str) -> Option<(f64, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        let dot = i;
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == dot + 1 {
            return None;
        }
    }
    if i == 0 {
        return None;
    }
    let val: f64 = s[..i].parse().ok()?;
    val.is_finite().then_some((val, s[i..].trim_start()))
}

fn take_word(s: &str) -> Option<(&str, &str)> {
    let end = s
        .bytes()
        .position(|b| !b.is_ascii_alphabetic())
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    Some((&s[..end], &s[end..]))
}

fn duration_unit_seconds(unit: &str) -> Option<f64> {
    if unit.eq_ignore_ascii_case("ms")
        || unit.eq_ignore_ascii_case("millisecond")
        || unit.eq_ignore_ascii_case("milliseconds")
    {
        return Some(0.001);
    }
    if unit.eq_ignore_ascii_case("s")
        || unit.eq_ignore_ascii_case("sec")
        || unit.eq_ignore_ascii_case("secs")
        || unit.eq_ignore_ascii_case("second")
        || unit.eq_ignore_ascii_case("seconds")
    {
        return Some(1.0);
    }
    if unit.eq_ignore_ascii_case("m")
        || unit.eq_ignore_ascii_case("min")
        || unit.eq_ignore_ascii_case("mins")
        || unit.eq_ignore_ascii_case("minute")
        || unit.eq_ignore_ascii_case("minutes")
    {
        return Some(60.0);
    }
    if unit.eq_ignore_ascii_case("h")
        || unit.eq_ignore_ascii_case("hr")
        || unit.eq_ignore_ascii_case("hrs")
        || unit.eq_ignore_ascii_case("hour")
        || unit.eq_ignore_ascii_case("hours")
    {
        return Some(3_600.0);
    }
    if unit.eq_ignore_ascii_case("d")
        || unit.eq_ignore_ascii_case("day")
        || unit.eq_ignore_ascii_case("days")
    {
        return Some(86_400.0);
    }
    if unit.eq_ignore_ascii_case("w")
        || unit.eq_ignore_ascii_case("wk")
        || unit.eq_ignore_ascii_case("wks")
        || unit.eq_ignore_ascii_case("week")
        || unit.eq_ignore_ascii_case("weeks")
    {
        return Some(7.0 * 86_400.0);
    }
    if unit.eq_ignore_ascii_case("fortnight") || unit.eq_ignore_ascii_case("fortnights") {
        return Some(14.0 * 86_400.0);
    }
    None
}

pub(super) fn split_first_word(s: &str) -> Option<(&str, &str)> {
    let trimmed = s.trim();
    let end = trimmed.bytes().position(|b| b.is_ascii_whitespace())?;
    let rest = trimmed[end..].trim_start();
    (!rest.is_empty()).then_some((&trimmed[..end], rest))
}

fn split_last_word(s: &str) -> Option<(&str, &str)> {
    let trimmed = s.trim();
    let last_ws = trimmed.bytes().rposition(|b| b.is_ascii_whitespace())?;
    let init = trimmed[..last_ws].trim_end();
    let last = &trimmed[last_ws + 1..];
    (!init.is_empty() && !last.is_empty()).then_some((init, last))
}

pub(super) fn strip_leading_word<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    let (first, rest) = split_first_word(s)?;
    first.eq_ignore_ascii_case(kw).then_some(rest)
}
