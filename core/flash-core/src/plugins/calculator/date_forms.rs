//! Calendar date, day-count, ISO week, and date-to-unix query forms for the calculator.

use std::fmt::Write as _;

use crate::clock::{
    CivilDate, add_months_clamped, days_between, days_from_civil, days_in_month, iso_week_bounds,
    iso_week_date, iso_weekday, weekday_sunday_zero,
};

use super::clock_forms::{local_civil_date, split_first_word, strip_leading_word};
use super::zones::{self, Zone};

/// Evaluated calendar/date calculation ready to format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DateValue {
    /// A single calendar date (`Thursday, 31 December 2026`, copies `2026-12-31`).
    Date(CivilDate),
    /// A whole-day count (`24 days` / `1 day`, copies `24`).
    DayCount(i64),
    /// Today's ISO week (`Week 49`, copies `49`).
    WeekNumber(u32),
    /// A specific date's ISO week (`Week 52 of 2026`, copies `52`).
    WeekOf { week: u32, iso_year: i32 },
    /// Monday-to-Sunday bounds of an ISO week.
    WeekRange { mon: CivilDate, sun: CivilDate },
    /// Local midnight as Unix seconds (`<date> to unix`).
    UnixSeconds(i64),
}

const WEEKDAY_LONG: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

const MONTH_LONG: [&str; 12] = [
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

/// Evaluates date, day-count, ISO week, and `<date> to unix` forms.
pub(super) fn evaluate_date_form(
    text: &str,
    now_ms: i64,
    local_zone: Option<&Zone>,
) -> Option<DateValue> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let now_secs = now_ms.div_euclid(1_000);
    let today = local_zone.and_then(|z| local_civil_date(now_secs, z));

    if let Some(val) = try_days_until_since(trimmed, today) {
        return Some(val);
    }
    if let Some(val) = try_week_form(trimmed, today) {
        return Some(val);
    }
    if let Some(val) = try_date_to_unix(trimmed, today, local_zone) {
        return Some(val);
    }
    try_date_arithmetic(trimmed, today)
}

/// Formats `value` into `copy` and `shown`.
pub(super) fn write_date_result(value: DateValue, copy: &mut String, shown: &mut String) {
    match value {
        DateValue::Date(d) => {
            let _ = write!(copy, "{:04}-{:02}-{:02}", d.year, d.month, d.day);
            write_long_date(d, true, shown);
        }
        DateValue::DayCount(n) => {
            let _ = write!(copy, "{n}");
            if n.abs() == 1 {
                let _ = write!(shown, "{n} day");
            } else {
                let _ = write!(shown, "{n} days");
            }
        }
        DateValue::WeekNumber(w) => {
            let _ = write!(copy, "{w}");
            let _ = write!(shown, "Week {w}");
        }
        DateValue::WeekOf { week, iso_year } => {
            let _ = write!(copy, "{week}");
            let _ = write!(shown, "Week {week} of {iso_year}");
        }
        DateValue::WeekRange { mon, sun } => {
            let _ = write!(
                copy,
                "{:04}-{:02}-{:02} \u{2013} {:04}-{:02}-{:02}",
                mon.year, mon.month, mon.day, sun.year, sun.month, sun.day
            );
            write_long_date(mon, mon.year != sun.year, shown);
            shown.push_str(" \u{2013} ");
            write_long_date(sun, true, shown);
        }
        DateValue::UnixSeconds(secs) => {
            let _ = write!(copy, "{secs}");
            let _ = write!(shown, "{secs}");
        }
    }
}

fn write_long_date(d: CivilDate, include_year: bool, out: &mut String) {
    let days = days_from_civil(d.year, d.month, d.day);
    let wkd = WEEKDAY_LONG[weekday_sunday_zero(days)];
    let mon = MONTH_LONG[d.month.saturating_sub(1).min(11) as usize];
    if include_year {
        let _ = write!(out, "{wkd}, {} {mon} {}", d.day, d.year);
    } else {
        let _ = write!(out, "{wkd}, {} {mon}", d.day);
    }
}

#[derive(Clone, Copy)]
enum YearInfer {
    NextOnOrAfter,
    LastOnOrBefore,
}

fn try_days_until_since(trimmed: &str, today: Option<CivilDate>) -> Option<DateValue> {
    let (first, rest) = split_first_word(trimmed)?;
    if !first.eq_ignore_ascii_case("days") {
        return None;
    }
    let today = today?;
    let (prep, date_str) = split_first_word(rest)?;
    if prep.eq_ignore_ascii_case("until")
        || prep.eq_ignore_ascii_case("till")
        || prep.eq_ignore_ascii_case("to")
    {
        let target = parse_date_expr(date_str, Some(today), YearInfer::NextOnOrAfter)?;
        return Some(DateValue::DayCount(days_between(today, target)));
    }
    if prep.eq_ignore_ascii_case("since") {
        let target = parse_date_expr(date_str, Some(today), YearInfer::LastOnOrBefore)?;
        return Some(DateValue::DayCount(days_between(target, today)));
    }
    None
}

fn try_week_form(trimmed: &str, today: Option<CivilDate>) -> Option<DateValue> {
    let (first, rest) = split_first_word(trimmed)?;
    if !first.eq_ignore_ascii_case("week") {
        return None;
    }
    if rest.eq_ignore_ascii_case("number") {
        let t = today?;
        return Some(DateValue::WeekNumber(
            iso_week_date(t.year, t.month, t.day).1,
        ));
    }
    if let Some(date_str) = strip_leading_word(rest, "of") {
        let d = parse_date_expr(date_str, today, YearInfer::NextOnOrAfter)?;
        let (iso_year, week) = iso_week_date(d.year, d.month, d.day);
        return Some(DateValue::WeekOf { week, iso_year });
    }
    // `week <N> [<YYYY>]`
    let mut parts = rest.split_whitespace();
    let w_str = parts.next()?;
    let week: u32 = w_str.parse().ok()?;
    let year: i32 = match parts.next() {
        Some(y_str) => {
            if parts.next().is_some() || y_str.len() != 4 {
                return None;
            }
            y_str.parse().ok()?
        }
        None => today?.year,
    };
    let (mon, sun) = iso_week_bounds(year, week)?;
    Some(DateValue::WeekRange { mon, sun })
}

fn try_date_to_unix(
    trimmed: &str,
    today: Option<CivilDate>,
    local_zone: Option<&Zone>,
) -> Option<DateValue> {
    let local = local_zone?;
    // `<date> to unix` or `<date> in unix`
    let last_ws = trimmed.bytes().rposition(|b| b.is_ascii_whitespace())?;
    let last = &trimmed[last_ws + 1..];
    if !last.eq_ignore_ascii_case("unix") {
        return None;
    }
    let before_unix = trimmed[..last_ws].trim_end();
    let prev_ws = before_unix.bytes().rposition(|b| b.is_ascii_whitespace())?;
    let conv = &before_unix[prev_ws + 1..];
    if !conv.eq_ignore_ascii_case("to") && !conv.eq_ignore_ascii_case("in") {
        return None;
    }
    let date_str = before_unix[..prev_ws].trim();
    if date_str.eq_ignore_ascii_case("now") {
        return None;
    }
    let d = parse_date_expr(date_str, today, YearInfer::NextOnOrAfter)?;
    let secs = zones::instant_of(local, d.year, d.month, d.day, 0, 0, 0)?;
    Some(DateValue::UnixSeconds(secs))
}

fn try_date_arithmetic(trimmed: &str, today: Option<CivilDate>) -> Option<DateValue> {
    // Find a `+` or `-` that separates `<date>` and `<duration>` (skipping `-` inside `YYYY-MM-DD`).
    let (date_str, sign, dur_str) = split_date_and_duration(trimmed)?;
    let base = parse_date_expr(date_str, today, YearInfer::NextOnOrAfter)?;
    let (months, days) = parse_date_duration(dur_str)?;
    let shifted = add_months_clamped(base.year, base.month, base.day, sign.checked_mul(months)?)?;
    let final_days = days_from_civil(shifted.year, shifted.month, shifted.day)
        .checked_add(sign.checked_mul(days)?)?;
    let (year, month, day) = flash_plugin_host::civil_from_days(final_days);
    if !(1..=9999).contains(&year) {
        return None;
    }
    Some(DateValue::Date(CivilDate { year, month, day }))
}

fn split_date_and_duration(s: &str) -> Option<(&str, i64, &str)> {
    let bytes = s.as_bytes();
    // Start searching after an ISO date's `YYYY-MM-DD` (10 bytes) if present.
    let start_at = if s.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        10
    } else {
        1
    };
    for i in start_at..bytes.len() {
        let sign = match bytes[i] {
            b'+' => 1_i64,
            b'-' => -1_i64,
            _ => continue,
        };
        let left = s[..i].trim();
        let right = s[i + 1..].trim();
        if !left.is_empty() && !right.is_empty() {
            return Some((left, sign, right));
        }
    }
    None
}

fn parse_date_duration(s: &str) -> Option<(i64, i64)> {
    let mut rest = s.trim();
    if rest.is_empty() {
        return None;
    }
    let mut months: i64 = 0;
    let mut days: i64 = 0;
    let mut count = 0_u32;
    while !rest.is_empty() {
        let num_end = rest
            .bytes()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(rest.len());
        if num_end == 0 {
            return None;
        }
        let n: i64 = rest[..num_end].parse().ok()?;
        let after_num = rest[num_end..].trim_start();
        let word_end = after_num
            .bytes()
            .position(|b| !b.is_ascii_alphabetic())
            .unwrap_or(after_num.len());
        if word_end == 0 {
            return None;
        }
        let unit = &after_num[..word_end];
        if unit.eq_ignore_ascii_case("d")
            || unit.eq_ignore_ascii_case("day")
            || unit.eq_ignore_ascii_case("days")
        {
            days = days.checked_add(n)?;
        } else if unit.eq_ignore_ascii_case("w")
            || unit.eq_ignore_ascii_case("wk")
            || unit.eq_ignore_ascii_case("wks")
            || unit.eq_ignore_ascii_case("week")
            || unit.eq_ignore_ascii_case("weeks")
        {
            days = days.checked_add(n.checked_mul(7)?)?;
        } else if unit.eq_ignore_ascii_case("fortnight") || unit.eq_ignore_ascii_case("fortnights")
        {
            days = days.checked_add(n.checked_mul(14)?)?;
        } else if unit.eq_ignore_ascii_case("mo")
            || unit.eq_ignore_ascii_case("mos")
            || unit.eq_ignore_ascii_case("month")
            || unit.eq_ignore_ascii_case("months")
        {
            months = months.checked_add(n)?;
        } else if unit.eq_ignore_ascii_case("y")
            || unit.eq_ignore_ascii_case("yr")
            || unit.eq_ignore_ascii_case("yrs")
            || unit.eq_ignore_ascii_case("year")
            || unit.eq_ignore_ascii_case("years")
        {
            months = months.checked_add(n.checked_mul(12)?)?;
        } else {
            return None;
        }
        count += 1;
        rest = after_num[word_end..].trim_start();
        if let Some(after_and) = strip_leading_word(rest, "and") {
            rest = after_and;
        }
    }
    (count > 0).then_some((months, days))
}

fn parse_date_expr(s: &str, today: Option<CivilDate>, infer: YearInfer) -> Option<CivilDate> {
    let trimmed = s.trim();
    if trimmed.eq_ignore_ascii_case("today") {
        return today;
    }
    if trimmed.eq_ignore_ascii_case("tomorrow") {
        return shift_days(today?, 1);
    }
    if trimmed.eq_ignore_ascii_case("yesterday") {
        return shift_days(today?, -1);
    }
    if let Some(d) = parse_iso_date(trimmed) {
        return Some(d);
    }
    if let Some(d) = parse_relative_weekday(trimmed, today) {
        return Some(d);
    }
    parse_month_day_date(trimmed, today, infer)
}

fn shift_days(d: CivilDate, delta: i64) -> Option<CivilDate> {
    let days = days_from_civil(d.year, d.month, d.day).checked_add(delta)?;
    let (year, month, day) = flash_plugin_host::civil_from_days(days);
    Some(CivilDate { year, month, day })
}

fn parse_iso_date(s: &str) -> Option<CivilDate> {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i32 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    validate_date(year, month, day)
}

fn parse_relative_weekday(s: &str, today: Option<CivilDate>) -> Option<CivilDate> {
    let (qual, wd_str) = split_first_word(s)?;
    let target_iso = parse_weekday_iso(wd_str)?;
    let t = today?;
    let today_days = days_from_civil(t.year, t.month, t.day);
    let today_iso = iso_weekday(today_days);
    let delta = if qual.eq_ignore_ascii_case("next") {
        let diff = (i64::from(target_iso) - i64::from(today_iso)).rem_euclid(7);
        if diff == 0 { 7 } else { diff }
    } else if qual.eq_ignore_ascii_case("last") {
        let diff = (i64::from(today_iso) - i64::from(target_iso)).rem_euclid(7);
        -if diff == 0 { 7 } else { diff }
    } else if qual.eq_ignore_ascii_case("this") {
        i64::from(target_iso) - i64::from(today_iso)
    } else {
        return None;
    };
    shift_days(t, delta)
}

fn parse_month_day_date(s: &str, today: Option<CivilDate>, infer: YearInfer) -> Option<CivilDate> {
    let mut parts = s.split_whitespace();
    let p0 = parts.next()?;
    let p1 = parts.next()?;
    let p2 = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let (month, day, year_opt) = if let Some(m) = parse_month(p0) {
        // `month D[,] [YYYY]`
        let day_token = p1.strip_suffix(',').unwrap_or(p1);
        let day: u32 = day_token.parse().ok()?;
        let year = match p2 {
            Some(y) if y.len() == 4 => Some(y.parse::<i32>().ok()?),
            Some(_) => return None,
            None => None,
        };
        (m, day, year)
    } else {
        let m = parse_month(p1)?;
        // `D month [YYYY]`
        let day: u32 = p0.parse().ok()?;
        let year = match p2 {
            Some(y) if y.len() == 4 => Some(y.parse::<i32>().ok()?),
            Some(_) => return None,
            None => None,
        };
        (m, day, year)
    };

    if let Some(year) = year_opt {
        return validate_date(year, month, day);
    }
    let t = today?;
    infer_year_for_month_day(t, month, day, infer)
}

fn infer_year_for_month_day(
    today: CivilDate,
    month: u32,
    day: u32,
    infer: YearInfer,
) -> Option<CivilDate> {
    if month == 0 || month > 12 || day == 0 || day > 31 {
        return None;
    }
    // Search up to 8 years (covers leap-year Feb 29 across century boundaries like 2096 -> 2104).
    let step: i32 = match infer {
        YearInfer::NextOnOrAfter => 1,
        YearInfer::LastOnOrBefore => -1,
    };
    for offset in 0..=8 {
        let y = today.year + offset * step;
        if let Some(cand) = validate_date(y, month, day) {
            let diff = days_between(today, cand);
            let ok = match infer {
                YearInfer::NextOnOrAfter => diff >= 0,
                YearInfer::LastOnOrBefore => diff <= 0,
            };
            if ok {
                return Some(cand);
            }
        }
    }
    None
}

fn validate_date(year: i32, month: u32, day: u32) -> Option<CivilDate> {
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
    {
        return None;
    }
    Some(CivilDate { year, month, day })
}

fn parse_month(word: &str) -> Option<u32> {
    if word.eq_ignore_ascii_case("jan") || word.eq_ignore_ascii_case("january") {
        Some(1)
    } else if word.eq_ignore_ascii_case("feb") || word.eq_ignore_ascii_case("february") {
        Some(2)
    } else if word.eq_ignore_ascii_case("mar") || word.eq_ignore_ascii_case("march") {
        Some(3)
    } else if word.eq_ignore_ascii_case("apr") || word.eq_ignore_ascii_case("april") {
        Some(4)
    } else if word.eq_ignore_ascii_case("may") {
        Some(5)
    } else if word.eq_ignore_ascii_case("jun") || word.eq_ignore_ascii_case("june") {
        Some(6)
    } else if word.eq_ignore_ascii_case("jul") || word.eq_ignore_ascii_case("july") {
        Some(7)
    } else if word.eq_ignore_ascii_case("aug") || word.eq_ignore_ascii_case("august") {
        Some(8)
    } else if word.eq_ignore_ascii_case("sep") || word.eq_ignore_ascii_case("september") {
        Some(9)
    } else if word.eq_ignore_ascii_case("oct") || word.eq_ignore_ascii_case("october") {
        Some(10)
    } else if word.eq_ignore_ascii_case("nov") || word.eq_ignore_ascii_case("november") {
        Some(11)
    } else if word.eq_ignore_ascii_case("dec") || word.eq_ignore_ascii_case("december") {
        Some(12)
    } else {
        None
    }
}

fn parse_weekday_iso(word: &str) -> Option<u32> {
    if word.eq_ignore_ascii_case("mon") || word.eq_ignore_ascii_case("monday") {
        Some(1)
    } else if word.eq_ignore_ascii_case("tue") || word.eq_ignore_ascii_case("tuesday") {
        Some(2)
    } else if word.eq_ignore_ascii_case("wed") || word.eq_ignore_ascii_case("wednesday") {
        Some(3)
    } else if word.eq_ignore_ascii_case("thu") || word.eq_ignore_ascii_case("thursday") {
        Some(4)
    } else if word.eq_ignore_ascii_case("fri") || word.eq_ignore_ascii_case("friday") {
        Some(5)
    } else if word.eq_ignore_ascii_case("sat") || word.eq_ignore_ascii_case("saturday") {
        Some(6)
    } else if word.eq_ignore_ascii_case("sun") || word.eq_ignore_ascii_case("sunday") {
        Some(7)
    } else {
        None
    }
}
