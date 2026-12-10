//! Pure-Rust standard 5-field cron expression parser, plain-English explainer, and next-run
//! timestamp solver powered by `jiff`.

use jiff::civil::{Date, DateTime};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp};

/// Upcoming scheduled run instant paired with its resolved local civil date/time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CronRun {
    /// Resolved UTC timestamp of the scheduled run.
    pub timestamp: Timestamp,
    /// Local wall-clock date/time in the queried timezone.
    pub datetime: DateTime,
}

/// Maximum upcoming days to search for a matching date (~4 years covering a full leap cycle).
const MAX_SEARCH_DAYS: i64 = 4 * 366;

const WEEKDAY_LONG: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Bitmask representation of one parsed cron field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CronField {
    mask: u64,
    is_wildcard: bool,
    min: u32,
    max: u32,
}

impl CronField {
    /// Returns true when `value` matches this field.
    #[inline]
    #[must_use]
    pub fn contains(self, value: u32) -> bool {
        value >= self.min && value <= self.max && (self.mask & (1_u64 << value)) != 0
    }

    /// Number of permitted integer values in this field.
    #[must_use]
    pub fn count(self) -> u32 {
        self.mask.count_ones()
    }

    /// Smallest permitted value in this field.
    #[must_use]
    pub fn first(self) -> Option<u32> {
        (self.min..=self.max).find(|&v| self.contains(v))
    }

    /// Smallest permitted value greater than or equal to `start`.
    #[must_use]
    pub fn next_from(self, start: u32) -> Option<u32> {
        (start..=self.max).find(|&v| self.contains(v))
    }

    /// All permitted values in ascending order.
    #[must_use]
    pub fn values(self) -> Vec<u32> {
        (self.min..=self.max)
            .filter(|&v| self.contains(v))
            .collect()
    }
}

/// Parsed 5-field standard cron expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CronSchedule {
    /// Minute field (`0..=59`).
    pub minute: CronField,
    /// Hour field (`0..=23`).
    pub hour: CronField,
    /// Day-of-month field (`1..=31`).
    pub dom: CronField,
    /// Month field (`1..=12`).
    pub month: CronField,
    /// Normalized day-of-week field (`0..=6`, Sunday = `0`).
    pub dow: CronField,
}

/// Cron parsing diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronError {
    /// Human-readable parse error explanation.
    pub message: String,
}

impl CronSchedule {
    /// Parses standard 5-field expressions and `@daily`/`@hourly`/`@weekly`/`@monthly`/`@yearly`.
    pub fn parse(raw: &str) -> Result<Self, CronError> {
        let trimmed = raw.trim();
        let expanded = expand_macro(trimmed).unwrap_or(trimmed);
        let parts: Vec<&str> = expanded.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(CronError {
                message: format!(
                    "expected 5 cron fields (min hour dom month dow), found {}",
                    parts.len()
                ),
            });
        }
        Ok(Self {
            minute: parse_field(parts[0], 0, 59, "minute", None)?,
            hour: parse_field(parts[1], 0, 23, "hour", None)?,
            dom: parse_field(parts[2], 1, 31, "day-of-month", None)?,
            month: parse_field(parts[3], 1, 12, "month", Some(parse_month_name))?,
            dow: parse_field(parts[4], 0, 7, "day-of-week", Some(parse_dow_name))
                .map(normalize_sunday)?,
        })
    }

    fn matches_date(&self, date: Date) -> bool {
        let month = u32::try_from(date.month()).unwrap_or(0);
        if !self.month.contains(month) {
            return false;
        }
        let dom = u32::try_from(date.day()).unwrap_or(0);
        let dow = u32::try_from(date.weekday().to_sunday_zero_offset()).unwrap_or(0);
        match (self.dom.is_wildcard, self.dow.is_wildcard) {
            (true, true) => true,
            (false, true) => self.dom.contains(dom),
            (true, false) => self.dow.contains(dow),
            (false, false) => self.dom.contains(dom) || self.dow.contains(dow),
        }
    }

    /// Computes up to `limit` next fire instants after `now_ms` in `tz`.
    #[must_use]
    pub fn next_runs(&self, now_ms: i64, tz: &TimeZone, limit: usize) -> Vec<CronRun> {
        let Ok(ts) = Timestamp::from_millisecond(now_ms) else {
            return Vec::new();
        };
        let mut cursor_dt = tz.to_datetime(ts);
        // Advance strictly to next minute with zero seconds.
        let sec_rem = i64::from(cursor_dt.second());
        let sub_rem = i64::from(cursor_dt.subsec_nanosecond());
        let add_secs = if sec_rem == 0 && sub_rem == 0 {
            60
        } else {
            60 - sec_rem
        };
        let Ok(next_min_ts) = Timestamp::from_second(ts.as_second() + add_secs) else {
            return Vec::new();
        };
        cursor_dt = tz.to_datetime(next_min_ts);

        let start_date = cursor_dt.date();
        let mut out: Vec<CronRun> = Vec::with_capacity(limit);

        for day_offset in 0..=MAX_SEARCH_DAYS {
            let Ok(date) = start_date.checked_add(SignedDuration::from_hours(day_offset * 24))
            else {
                break;
            };
            if !self.matches_date(date) {
                continue;
            }
            let min_hour = if day_offset == 0 {
                u32::try_from(cursor_dt.hour()).unwrap_or(0)
            } else {
                0
            };
            for hour in min_hour..=23 {
                if !self.hour.contains(hour) {
                    continue;
                }
                let start_minute =
                    if day_offset == 0 && hour == u32::try_from(cursor_dt.hour()).unwrap_or(0) {
                        u32::try_from(cursor_dt.minute()).unwrap_or(0)
                    } else {
                        0
                    };
                for minute in start_minute..=59 {
                    if !self.minute.contains(minute) {
                        continue;
                    }
                    let Ok(dt) = DateTime::new(
                        date.year(),
                        date.month(),
                        date.day(),
                        i8::try_from(hour).unwrap_or(0),
                        i8::try_from(minute).unwrap_or(0),
                        0,
                        0,
                    ) else {
                        continue;
                    };
                    let resolved_ts = match tz.to_ambiguous_timestamp(dt).offset() {
                        AmbiguousOffset::Unambiguous { offset } => {
                            let Ok(t) = offset.to_timestamp(dt) else {
                                continue;
                            };
                            t
                        }
                        AmbiguousOffset::Fold { before, after } => {
                            let Ok(early) = before.to_timestamp(dt) else {
                                continue;
                            };
                            if early >= next_min_ts {
                                early
                            } else {
                                let Ok(late) = after.to_timestamp(dt) else {
                                    continue;
                                };
                                late
                            }
                        }
                        AmbiguousOffset::Gap { .. } => continue,
                    };
                    if resolved_ts < next_min_ts
                        || out.last().is_some_and(|prev| prev.timestamp >= resolved_ts)
                    {
                        continue;
                    }
                    out.push(CronRun {
                        timestamp: resolved_ts,
                        datetime: tz.to_datetime(resolved_ts),
                    });
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// Plain-English description of this cron schedule.
    #[must_use]
    pub fn explain(&self) -> String {
        let mut clauses = Vec::new();
        clauses.push(explain_time(self.minute, self.hour));
        if let Some(day_clause) = explain_days(self.dom, self.dow) {
            clauses.push(day_clause);
        }
        if !self.month.is_wildcard {
            clauses.push(format!("in {}", format_month_list(self.month)));
        }
        clauses.join(", ")
    }
}

fn expand_macro(raw: &str) -> Option<&'static str> {
    match raw.to_ascii_lowercase().as_str() {
        "@yearly" | "@annually" => Some("0 0 1 1 *"),
        "@monthly" => Some("0 0 1 * *"),
        "@weekly" => Some("0 0 * * 0"),
        "@daily" | "@midnight" => Some("0 0 * * *"),
        "@hourly" => Some("0 * * * *"),
        _ => None,
    }
}

fn normalize_sunday(mut field: CronField) -> CronField {
    if field.mask & (1_u64 << 7) != 0 {
        field.mask |= 1_u64 << 0;
        field.mask &= !(1_u64 << 7);
    }
    field.max = 6;
    field
}

fn parse_field(
    token: &str,
    min: u32,
    max: u32,
    label: &str,
    named: Option<fn(&str) -> Option<u32>>,
) -> Result<CronField, CronError> {
    let mut mask = 0_u64;
    let mut is_wildcard = false;
    for part in token.split(',') {
        if part.is_empty() {
            return Err(CronError {
                message: format!("empty item in {label} field '{token}'"),
            });
        }
        let (range_part, step) = if let Some((lhs, rhs)) = part.split_once('/') {
            let step: u32 = rhs.parse().map_err(|_| CronError {
                message: format!("invalid step '{rhs}' in {label}"),
            })?;
            if step == 0 {
                return Err(CronError {
                    message: format!("step cannot be 0 in {label}"),
                });
            }
            (lhs, step)
        } else {
            (part, 1)
        };
        let (start, end) = if range_part == "*" {
            if step == 1 {
                is_wildcard = true;
            }
            (min, max)
        } else if let Some((lo_s, hi_s)) = range_part.split_once('-') {
            let lo = parse_val(lo_s, min, max, label, named)?;
            let hi = parse_val(hi_s, min, max, label, named)?;
            if lo > hi {
                return Err(CronError {
                    message: format!("range {lo}-{hi} out of order in {label}"),
                });
            }
            (lo, hi)
        } else {
            let v = parse_val(range_part, min, max, label, named)?;
            if part.contains('/') { (v, max) } else { (v, v) }
        };
        let mut cur = start;
        while cur <= end {
            mask |= 1_u64 << cur;
            let Some(next) = cur.checked_add(step) else {
                break;
            };
            cur = next;
        }
    }
    Ok(CronField {
        mask,
        is_wildcard,
        min,
        max,
    })
}

fn parse_val(
    s: &str,
    min: u32,
    max: u32,
    label: &str,
    named: Option<fn(&str) -> Option<u32>>,
) -> Result<u32, CronError> {
    let val = if let Ok(n) = s.parse::<u32>() {
        n
    } else if let Some(lookup) = named {
        lookup(s).ok_or_else(|| CronError {
            message: format!("invalid {label} token '{s}'"),
        })?
    } else {
        return Err(CronError {
            message: format!("invalid {label} value '{s}'"),
        });
    };
    if val < min || val > max {
        return Err(CronError {
            message: format!("{label} value {val} out of range ({min}..={max})"),
        });
    }
    Ok(val)
}

fn parse_month_name(s: &str) -> Option<u32> {
    match s.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_dow_name(s: &str) -> Option<u32> {
    match s.to_ascii_lowercase().as_str() {
        "sun" => Some(0),
        "mon" => Some(1),
        "tue" => Some(2),
        "wed" => Some(3),
        "thu" => Some(4),
        "fri" => Some(5),
        "sat" => Some(6),
        _ => None,
    }
}

fn detect_step(values: &[u32], expected_start: u32, expected_max: u32) -> Option<u32> {
    if values.len() < 2 || values[0] != expected_start {
        return None;
    }
    let step = values[1] - values[0];
    if step <= 1 {
        return None;
    }
    let count = ((expected_max - expected_start) / step) + 1;
    if values.len() != count as usize {
        return None;
    }
    for (i, &v) in values.iter().enumerate() {
        if v != expected_start + u32::try_from(i).unwrap_or(0) * step {
            return None;
        }
    }
    Some(step)
}

fn detect_contiguous(values: &[u32]) -> Option<(u32, u32)> {
    if values.len() < 2 {
        return None;
    }
    let lo = *values.first()?;
    let hi = *values.last()?;
    if usize::try_from(hi - lo + 1).ok() == Some(values.len()) {
        Some((lo, hi))
    } else {
        None
    }
}

fn explain_time(minute: CronField, hour: CronField) -> String {
    let min_vals = minute.values();
    let hour_vals = hour.values();

    if minute.is_wildcard && hour.is_wildcard {
        return "Every minute".to_owned();
    }
    if minute.count() == 1 && hour.is_wildcard {
        let m = minute.first().unwrap_or(0);
        return if m == 0 {
            "Every hour".to_owned()
        } else {
            format!("Every hour at :{m:02}")
        };
    }
    if minute.count() == 1 && hour.count() == 1 {
        let h = hour.first().unwrap_or(0);
        let m = minute.first().unwrap_or(0);
        return format!("At {h:02}:{m:02}");
    }
    let min_part = if minute.is_wildcard {
        "Every minute".to_owned()
    } else if let Some(step) = detect_step(&min_vals, 0, 59) {
        format!("Every {step} minutes")
    } else {
        let listed: Vec<String> = min_vals.iter().map(|m| format!("{m:02}")).collect();
        format!("At minute {}", listed.join(", "))
    };
    if hour.is_wildcard {
        return min_part;
    }
    let hour_part = if let Some((lo, hi)) = detect_contiguous(&hour_vals) {
        format!("{lo:02}:00\u{2013}{hi:02}:59")
    } else {
        let listed: Vec<String> = hour_vals.iter().map(|h| format!("{h:02}:00")).collect();
        format!("hours {}", listed.join(", "))
    };
    format!("{min_part}, {hour_part}")
}

fn explain_days(dom: CronField, dow: CronField) -> Option<String> {
    let month_day_clause = (!dom.is_wildcard).then(|| {
        let vals = dom.values();
        let listed: Vec<String> = vals.iter().map(u32::to_string).collect();
        format!("day {} of the month", listed.join(", "))
    });
    let weekday_clause = (!dow.is_wildcard).then(|| format_dow_list(dow));
    match (month_day_clause, weekday_clause) {
        (None, None) => None,
        (Some(d), None) => Some(format!("on {d}")),
        (None, Some(w)) => Some(w),
        (Some(d), Some(w)) => Some(format!("on {d} or {w}")),
    }
}

fn format_dow_list(dow: CronField) -> String {
    let vals = dow.values();
    if vals.len() == 1 {
        let d = usize::try_from(vals[0]).unwrap_or(0) % 7;
        return WEEKDAY_LONG[d].to_owned();
    }
    if let Some((lo, hi)) = detect_contiguous(&vals) {
        let a = WEEKDAY_SHORT[usize::try_from(lo).unwrap_or(0) % 7];
        let b = WEEKDAY_SHORT[usize::try_from(hi).unwrap_or(0) % 7];
        return format!("{a}\u{2013}{b}");
    }
    let listed: Vec<&str> = vals
        .iter()
        .map(|&d| WEEKDAY_SHORT[usize::try_from(d).unwrap_or(0) % 7])
        .collect();
    listed.join(", ")
}

fn format_month_list(month: CronField) -> String {
    let vals = month.values();
    if let Some((lo, hi)) = detect_contiguous(&vals) {
        let a = MONTH_SHORT[usize::try_from(lo - 1).unwrap_or(0)];
        let b = MONTH_SHORT[usize::try_from(hi - 1).unwrap_or(0)];
        return format!("{a}\u{2013}{b}");
    }
    let listed: Vec<&str> = vals
        .iter()
        .map(|&m| MONTH_SHORT[usize::try_from(m.saturating_sub(1)).unwrap_or(0)])
        .collect();
    listed.join(", ")
}

/// Formats one future timestamp for row titles (`"2026-12-07 09:00 (Mon)"`).
#[must_use]
pub fn format_run_timestamp(run: &CronRun) -> String {
    let dt = run.datetime;
    let wday = WEEKDAY_SHORT[usize::try_from(dt.weekday().to_sunday_zero_offset()).unwrap_or(0)];
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} ({wday})",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
    )
}

/// Formats relative lead time from `now_ms` to `target` (e.g. `"in 2h 15m"`).
#[must_use]
pub fn format_relative(now_ms: i64, target: &CronRun) -> String {
    let delta_secs = (target.timestamp.as_second() - now_ms / 1_000).max(0);
    let mins = delta_secs / 60;
    let days = mins / (24 * 60);
    let hours = (mins % (24 * 60)) / 60;
    let rem_mins = mins % 60;
    if days > 0 {
        if hours > 0 {
            format!("in {days}d {hours}h")
        } else {
            format!("in {days}d")
        }
    } else if hours > 0 {
        if rem_mins > 0 {
            format!("in {hours}h {rem_mins}m")
        } else {
            format!("in {hours}h")
        }
    } else {
        format!("in {rem_mins}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_expressions_explain_and_compute_next_runs() {
        let sched = CronSchedule::parse("*/15 9-17 * * 1-5").unwrap();
        assert_eq!(
            sched.explain(),
            "Every 15 minutes, 09:00\u{2013}17:59, Mon\u{2013}Fri"
        );

        // 2026-12-07 08:50:00Z is a Monday.
        let now_ms = Timestamp::from_second(1_796_633_400)
            .unwrap()
            .as_millisecond();
        let runs = sched.next_runs(now_ms, &TimeZone::UTC, 5);
        assert_eq!(runs.len(), 5);
        assert_eq!(format_run_timestamp(&runs[0]), "2026-12-07 09:00 (Mon)");
        assert_eq!(format_run_timestamp(&runs[1]), "2026-12-07 09:15 (Mon)");
    }

    #[test]
    fn impossible_feb_30_returns_empty_without_hanging() {
        let sched = CronSchedule::parse("0 0 30 2 *").unwrap();
        let now_ms = Timestamp::from_second(1_796_633_400)
            .unwrap()
            .as_millisecond();
        let runs = sched.next_runs(now_ms, &TimeZone::UTC, 5);
        assert_eq!(runs, []);
    }

    #[test]
    fn macros_parse_cleanly() {
        assert_eq!(CronSchedule::parse("@daily").unwrap().explain(), "At 00:00");
        assert_eq!(
            CronSchedule::parse("@hourly").unwrap().explain(),
            "Every hour"
        );
        assert!(CronSchedule::parse("* * *").is_err());
    }

    #[test]
    fn huge_step_does_not_overflow_or_wrap() {
        let sched = CronSchedule::parse("*/4294967295 * * * *").unwrap();
        assert_eq!(sched.minute.values(), vec![0]);
    }

    #[test]
    fn dst_fallback_and_spring_forward_never_emit_past_or_duplicate_runs() {
        let ny = TimeZone::get("America/New_York").unwrap();

        // 2026-11-01 01:30:00 EST (-05:00), after the fall-back fold.
        let after_fold: Timestamp = "2026-11-01T01:30:00-05:00".parse().unwrap();
        let sched_later = CronSchedule::parse("45 1 * * *").unwrap();
        let runs_later = sched_later.next_runs(after_fold.as_millisecond(), &ny, 2);
        assert_eq!(runs_later.len(), 2);
        assert!(runs_later[0].timestamp > after_fold);
        assert_eq!(
            runs_later[0].timestamp,
            "2026-11-01T01:45:00-05:00".parse::<Timestamp>().unwrap()
        );

        let sched_past = CronSchedule::parse("15 1 * * *").unwrap();
        let runs_past = sched_past.next_runs(after_fold.as_millisecond(), &ny, 2);
        assert!(runs_past[0].timestamp > after_fold);
        assert_eq!(
            runs_past[0].timestamp,
            "2026-11-02T01:15:00-05:00".parse::<Timestamp>().unwrap()
        );

        // 2026-03-08 spring-forward: 02:30 does not exist; 30 2,3 must not emit 03:30 twice.
        let before_spring: Timestamp = "2026-03-08T01:00:00-05:00".parse().unwrap();
        let sched_spring = CronSchedule::parse("30 2,3 * * *").unwrap();
        let runs_spring = sched_spring.next_runs(before_spring.as_millisecond(), &ny, 3);
        assert_eq!(runs_spring.len(), 3);
        assert_eq!(
            runs_spring[0].timestamp,
            "2026-03-08T03:30:00-04:00".parse::<Timestamp>().unwrap()
        );
        assert_eq!(
            runs_spring[1].timestamp,
            "2026-03-09T02:30:00-04:00".parse::<Timestamp>().unwrap()
        );
        assert!(runs_spring[0].timestamp < runs_spring[1].timestamp);
        assert!(runs_spring[1].timestamp < runs_spring[2].timestamp);
    }

    #[test]
    fn dow_zero_to_six_uses_or_semantics_unlike_wildcard() {
        let now_ms = "2026-12-07T00:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_millisecond();
        let explicit = CronSchedule::parse("0 0 15 * 0-6").unwrap();
        let wildcard = CronSchedule::parse("0 0 15 * *").unwrap();
        assert!(!explicit.dow.is_wildcard);
        assert!(wildcard.dow.is_wildcard);

        let exp_runs = explicit.next_runs(now_ms, &TimeZone::UTC, 2);
        assert_eq!(format_run_timestamp(&exp_runs[0]), "2026-12-08 00:00 (Tue)");
        assert_eq!(format_run_timestamp(&exp_runs[1]), "2026-12-09 00:00 (Wed)");

        let wild_runs = wildcard.next_runs(now_ms, &TimeZone::UTC, 1);
        assert_eq!(
            format_run_timestamp(&wild_runs[0]),
            "2026-12-15 00:00 (Tue)"
        );
    }
}
