//! Lightweight RFC 5545 `RRULE` repeat expander used as a fallback when a `CalDAV` server ignores
//! `CALDAV:expand` and returns an unexpanded recurring `VEVENT`.
//!
//! Supports `FREQ` (`DAILY`, `WEEKLY`, `MONTHLY`, `YEARLY`), `INTERVAL`, `COUNT`, `UNTIL`,
//! `BYDAY` (with optional ordinals like `2MO` / `-1FR`), `BYMONTHDAY`, `BYMONTH`, `BYSETPOS`,
//! `WKST`, `EXDATE`, `RDATE`, and `RECURRENCE-ID` overrides over a bounded window.

use std::collections::HashSet;

use crate::clock::{CivilDate, days_from_civil};
use crate::plugins::calculator::zones::{Zone, instant_of, zone_by_id};

use super::ics::{IcsDateTime, parse_ics_datetime_raw};
use super::model::{civil_from_days, unix_to_local_parts};

/// Maximum generated instances per RRULE expansion to guard against pathological rules.
const MAX_RRULE_ITERATIONS: usize = 4096;

/// Recurrence frequency (`FREQ`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// Weekday (`0` = Monday .. `6` = Sunday).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ByDay {
    /// Optional nth occurrence (`1..=53` or `-53..=-1`), e.g. `2MO` or `-1FR`.
    pub ordinal: Option<i32>,
    /// Weekday (`0` = Monday .. `6` = Sunday).
    pub weekday: u8,
}

/// Parsed subset of an RFC 5545 `RRULE` property value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RRule {
    pub freq: Frequency,
    pub interval: u32,
    pub count: Option<u32>,
    pub until_s: Option<i64>,
    pub by_day: Vec<ByDay>,
    pub by_month_day: Vec<i32>,
    pub by_month: Vec<u32>,
    pub by_set_pos: Vec<i32>,
    pub wkst: u8,
}

/// Parses an RFC 5545 `RRULE` property value (e.g. `FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR`).
#[must_use]
pub fn parse_rrule(raw: &str) -> Option<RRule> {
    let mut freq = None;
    let mut interval = 1_u32;
    let mut count = None;
    let mut until_s = None;
    let mut by_day = Vec::new();
    let mut by_month_day = Vec::new();
    let mut by_month = Vec::new();
    let mut by_set_pos = Vec::new();
    let mut wkst = 0_u8; // Monday default per RFC 5545

    for part in raw.trim().split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_uppercase();
        let val = v.trim();
        match key.as_str() {
            "FREQ" => {
                freq = match val.to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Frequency::Daily),
                    "WEEKLY" => Some(Frequency::Weekly),
                    "MONTHLY" => Some(Frequency::Monthly),
                    "YEARLY" => Some(Frequency::Yearly),
                    _ => return None,
                };
            }
            "INTERVAL" => {
                let parsed: u32 = val.parse().ok()?;
                if parsed == 0 {
                    return None;
                }
                interval = parsed;
            }
            "COUNT" => {
                count = Some(val.parse().ok()?);
            }
            "UNTIL" => {
                until_s = match parse_ics_datetime_raw(val, None, None)? {
                    IcsDateTime::Date(d) => {
                        Some(days_from_civil(d.year, d.month, d.day) * 86_400 + 86_399)
                    }
                    IcsDateTime::DateTime { unix_s, .. } => Some(unix_s),
                };
            }
            "BYDAY" => {
                for tok in val.split(',') {
                    by_day.push(parse_by_day(tok.trim())?);
                }
            }
            "BYMONTHDAY" => {
                for tok in val.split(',') {
                    let n: i32 = tok.trim().parse().ok()?;
                    if n == 0 || !(-31..=31).contains(&n) {
                        return None;
                    }
                    by_month_day.push(n);
                }
            }
            "BYMONTH" => {
                for tok in val.split(',') {
                    let m: u32 = tok.trim().parse().ok()?;
                    if !(1..=12).contains(&m) {
                        return None;
                    }
                    by_month.push(m);
                }
            }
            "BYSETPOS" => {
                for tok in val.split(',') {
                    let p: i32 = tok.trim().parse().ok()?;
                    if p == 0 {
                        return None;
                    }
                    by_set_pos.push(p);
                }
            }
            "WKST" => {
                wkst = parse_weekday(val)?;
            }
            _ => {}
        }
    }
    Some(RRule {
        freq: freq?,
        interval,
        count,
        until_s,
        by_day,
        by_month_day,
        by_month,
        by_set_pos,
        wkst,
    })
}

/// Expands a recurring timed event starting at `dtstart_s` (with optional IANA `tzid`) into
/// instance start timestamps in `[window_start_s, window_end_s)`, excluding `exdates` and
/// `override_starts` and adding any extra `rdates` in the window.
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "RFC 5545 timed expansion requires rule, dtstart, tzid, window bounds, exdates, rdates, and overrides"
)]
pub fn expand_timed_rrule(
    rrule: &RRule,
    dtstart_s: i64,
    tzid: Option<&str>,
    window_start_s: i64,
    window_end_s: i64,
    exdates: &HashSet<i64>,
    rdates: &[i64],
    override_starts: &HashSet<i64>,
) -> Vec<i64> {
    let zone: Option<Zone> = tzid.and_then(zone_by_id);
    let (sy, sm, sd, sh, smin) = unix_to_local_parts(dtstart_s, zone.as_ref());
    let start_sec = u32::try_from(dtstart_s.rem_euclid(60)).unwrap_or(0);
    let start_date = CivilDate {
        year: sy,
        month: sm,
        day: sd,
    };

    let (wy, wm, wd, _, _) = unix_to_local_parts(window_start_s, zone.as_ref());
    let win_start_date = CivilDate {
        year: wy,
        month: wm,
        day: wd,
    };
    let start_period = initial_period_skip(rrule, start_date, win_start_date);

    let mut out = Vec::new();
    let mut emitted_total = 0_u32;
    let step = i64::from(rrule.interval);

    'outer: for step_idx in 0..MAX_RRULE_ITERATIONS {
        let period_i64 = start_period.saturating_add(i64::try_from(step_idx).unwrap_or(i64::MAX));
        let candidates = period_dates(rrule, start_date, period_i64.saturating_mul(step));
        let filtered = apply_bysetpos(&candidates, &rrule.by_set_pos);
        for d in filtered {
            let inst_s = date_time_to_unix(d, sh, smin, start_sec, zone.as_ref());
            if inst_s < dtstart_s {
                continue;
            }
            if let Some(until) = rrule.until_s
                && inst_s > until
            {
                break 'outer;
            }
            if inst_s >= window_end_s {
                break 'outer;
            }
            emitted_total = emitted_total.saturating_add(1);
            if inst_s >= window_start_s
                && !exdates.contains(&inst_s)
                && !override_starts.contains(&inst_s)
            {
                out.push(inst_s);
            }
            if let Some(max_count) = rrule.count
                && emitted_total >= max_count
            {
                break 'outer;
            }
        }
    }

    for &rd in rdates {
        if rd >= window_start_s
            && rd < window_end_s
            && !exdates.contains(&rd)
            && !override_starts.contains(&rd)
            && !out.contains(&rd)
        {
            out.push(rd);
        }
    }
    out.sort_unstable();
    out
}

/// Expands a recurring all-day event starting on `start_date` into `CivilDate` starts within
/// `[window_start, window_end)`.
#[must_use]
pub fn expand_all_day_rrule(
    rrule: &RRule,
    start_date: CivilDate,
    window_start: CivilDate,
    window_end: CivilDate,
    exdates: &HashSet<CivilDate>,
    override_dates: &HashSet<CivilDate>,
) -> Vec<CivilDate> {
    let start_days = days_from_civil(start_date.year, start_date.month, start_date.day);
    let win_start_days = days_from_civil(window_start.year, window_start.month, window_start.day);
    let win_end_days = days_from_civil(window_end.year, window_end.month, window_end.day);
    let until_days = rrule.until_s.map(|s| s.div_euclid(86_400));

    let start_period = initial_period_skip(rrule, start_date, window_start);

    let mut out = Vec::new();
    let mut emitted_total = 0_u32;
    let step = i64::from(rrule.interval);

    'outer: for step_idx in 0..MAX_RRULE_ITERATIONS {
        let period_i64 = start_period.saturating_add(i64::try_from(step_idx).unwrap_or(i64::MAX));
        let candidates = period_dates(rrule, start_date, period_i64.saturating_mul(step));
        let filtered = apply_bysetpos(&candidates, &rrule.by_set_pos);
        for d in filtered {
            let d_days = days_from_civil(d.year, d.month, d.day);
            if d_days < start_days {
                continue;
            }
            if let Some(u_days) = until_days
                && d_days > u_days
            {
                break 'outer;
            }
            if d_days >= win_end_days {
                break 'outer;
            }
            emitted_total = emitted_total.saturating_add(1);
            if d_days >= win_start_days && !exdates.contains(&d) && !override_dates.contains(&d) {
                out.push(d);
            }
            if let Some(max_count) = rrule.count
                && emitted_total >= max_count
            {
                break 'outer;
            }
        }
    }
    out
}

/// Computes a conservative starting period index near `window_start` for rules without `COUNT`,
/// preserving the `INTERVAL` phase while letting rules started decades ago reach the current window.
fn initial_period_skip(rrule: &RRule, start: CivilDate, window_start: CivilDate) -> i64 {
    if rrule.count.is_some() {
        return 0;
    }
    let start_days = days_from_civil(start.year, start.month, start.day);
    let win_days = days_from_civil(window_start.year, window_start.month, window_start.day);
    let delta_days = win_days.saturating_sub(start_days);
    if delta_days <= 0 {
        return 0;
    }
    let step = i64::from(rrule.interval.max(1));
    let raw_periods = match rrule.freq {
        Frequency::Daily => delta_days / step,
        Frequency::Weekly => (delta_days / 7) / step,
        Frequency::Monthly => {
            let start_m = i64::from(start.year) * 12 + i64::from(start.month - 1);
            let win_m = i64::from(window_start.year) * 12 + i64::from(window_start.month - 1);
            win_m.saturating_sub(start_m).max(0) / step
        }
        Frequency::Yearly => (i64::from(window_start.year) - i64::from(start.year)).max(0) / step,
    };
    raw_periods.saturating_sub(2).max(0)
}

fn period_dates(rrule: &RRule, start: CivilDate, offset: i64) -> Vec<CivilDate> {
    match rrule.freq {
        Frequency::Daily => {
            let base_days = days_from_civil(start.year, start.month, start.day);
            let d = civil_from_days(base_days.saturating_add(offset));
            if matches_month_and_day(rrule, d) {
                vec![d]
            } else {
                Vec::new()
            }
        }
        Frequency::Weekly => {
            let start_days = days_from_civil(start.year, start.month, start.day);
            let start_wd = weekday_of_days(start_days);
            let back = i64::from((start_wd + 7 - rrule.wkst) % 7);
            let week_start = start_days - back + offset * 7;
            let wanted: Vec<u8> = if rrule.by_day.is_empty() {
                vec![start_wd]
            } else {
                rrule.by_day.iter().map(|b| b.weekday).collect()
            };
            let mut out = Vec::new();
            for day_off in 0..7 {
                let d_days = week_start + day_off;
                let wd = weekday_of_days(d_days);
                if wanted.contains(&wd) {
                    let d = civil_from_days(d_days);
                    if rrule.by_month.is_empty() || rrule.by_month.contains(&d.month) {
                        out.push(d);
                    }
                }
            }
            out
        }
        Frequency::Monthly => {
            let total_months = i64::from(start.year) * 12 + i64::from(start.month - 1) + offset;
            let year = i32::try_from(total_months.div_euclid(12)).unwrap_or(start.year);
            let month = u32::try_from(total_months.rem_euclid(12) + 1).unwrap_or(1);
            if !rrule.by_month.is_empty() && !rrule.by_month.contains(&month) {
                return Vec::new();
            }
            expand_month_days(rrule, year, month, start.day)
        }
        Frequency::Yearly => {
            let year = start
                .year
                .saturating_add(i32::try_from(offset).unwrap_or(0));
            let months: Vec<u32> = if rrule.by_month.is_empty() {
                vec![start.month]
            } else {
                rrule.by_month.clone()
            };
            let mut out = Vec::new();
            for m in months {
                out.extend(expand_month_days(rrule, year, m, start.day));
            }
            out
        }
    }
}

fn expand_month_days(rrule: &RRule, year: i32, month: u32, fallback_day: u32) -> Vec<CivilDate> {
    let dim = days_in_month(year, month);
    if !rrule.by_day.is_empty() {
        let mut out = Vec::new();
        for bd in &rrule.by_day {
            let mut matches = Vec::new();
            for day in 1..=dim {
                let d = CivilDate { year, month, day };
                if weekday_of_days(days_from_civil(year, month, day)) == bd.weekday {
                    matches.push(d);
                }
            }
            match bd.ordinal {
                None => out.extend(matches),
                Some(ord) if ord > 0 => {
                    if let Some(&d) = matches.get(usize::try_from(ord - 1).unwrap_or(usize::MAX)) {
                        out.push(d);
                    }
                }
                Some(ord) => {
                    let rev = usize::try_from(-ord).unwrap_or(usize::MAX);
                    if rev > 0 && rev <= matches.len() {
                        out.push(matches[matches.len() - rev]);
                    }
                }
            }
        }
        out.sort_by_key(|d| (d.year, d.month, d.day));
        out.dedup();
        return out;
    }
    let wanted_days: Vec<i32> = if rrule.by_month_day.is_empty() {
        vec![i32::try_from(fallback_day).unwrap_or(1)]
    } else {
        rrule.by_month_day.clone()
    };
    let mut out = Vec::new();
    let dim_i32 = i32::try_from(dim).unwrap_or(31);
    for md in wanted_days {
        let resolved = if md > 0 { md } else { dim_i32 + 1 + md };
        if (1..=dim_i32).contains(&resolved) {
            out.push(CivilDate {
                year,
                month,
                day: u32::try_from(resolved).unwrap_or(1),
            });
        }
    }
    out.sort_by_key(|d| (d.year, d.month, d.day));
    out.dedup();
    out
}

fn matches_month_and_day(rrule: &RRule, d: CivilDate) -> bool {
    if !rrule.by_month.is_empty() && !rrule.by_month.contains(&d.month) {
        return false;
    }
    if !rrule.by_day.is_empty() {
        let wd = weekday_of_days(days_from_civil(d.year, d.month, d.day));
        if !rrule.by_day.iter().any(|b| b.weekday == wd) {
            return false;
        }
    }
    true
}

fn apply_bysetpos(candidates: &[CivilDate], pos_list: &[i32]) -> Vec<CivilDate> {
    if pos_list.is_empty() {
        return candidates.to_vec();
    }
    let len = candidates.len();
    let mut out = Vec::new();
    for &p in pos_list {
        let idx = if p > 0 {
            usize::try_from(p - 1).ok()
        } else {
            let neg = usize::try_from(-p).unwrap_or(usize::MAX);
            len.checked_sub(neg)
        };
        if let Some(i) = idx
            && let Some(&d) = candidates.get(i)
            && !out.contains(&d)
        {
            out.push(d);
        }
    }
    out.sort_by_key(|d| (d.year, d.month, d.day));
    out
}

fn date_time_to_unix(
    d: CivilDate,
    hour: u32,
    minute: u32,
    second: u32,
    zone: Option<&Zone>,
) -> i64 {
    if let Some(z) = zone
        && let Some(ts) = instant_of(z, d.year, d.month, d.day, hour, minute, second)
    {
        return ts;
    }
    days_from_civil(d.year, d.month, d.day) * 86_400
        + i64::from(hour) * 3_600
        + i64::from(minute) * 60
        + i64::from(second)
}

/// Returns `0` = Monday .. `6` = Sunday for days since 1970-01-01 (Thursday = 3).
fn weekday_of_days(days: i64) -> u8 {
    u8::try_from((days + 3).rem_euclid(7)).unwrap_or(0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next_start = if month == 12 {
        days_from_civil(year + 1, 1, 1)
    } else {
        days_from_civil(year, month + 1, 1)
    };
    let this_start = days_from_civil(year, month, 1);
    u32::try_from(next_start - this_start).unwrap_or(30)
}

fn parse_by_day(tok: &str) -> Option<ByDay> {
    if tok.len() < 2 {
        return None;
    }
    let (ord_str, wd_str) = tok.split_at_checked(tok.len() - 2)?;
    let weekday = parse_weekday(wd_str)?;
    let ordinal = if ord_str.is_empty() {
        None
    } else {
        let n: i32 = ord_str.parse().ok()?;
        if n == 0 || !(-53..=53).contains(&n) {
            return None;
        }
        Some(n)
    };
    Some(ByDay { ordinal, weekday })
}

fn parse_weekday(s: &str) -> Option<u8> {
    match s.to_ascii_uppercase().as_str() {
        "MO" => Some(0),
        "TU" => Some(1),
        "WE" => Some(2),
        "TH" => Some(3),
        "FR" => Some(4),
        "SA" => Some(5),
        "SU" => Some(6),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::parse_rrule;

    #[test]
    fn byday_whose_weekday_cut_splits_a_letter_is_refused() {
        // The weekday is the last two bytes, and byte 1 of "şa" is inside the "ş".
        assert_eq!(parse_rrule("FREQ=WEEKLY;BYDAY=MO,şa"), None);
    }
}
