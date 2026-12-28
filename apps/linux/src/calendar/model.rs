//! Pure date math, view modes, mini-month grid, and event overlap/cascade layout for Calendar.
//! Mirrors `CalendarWindowModel.swift` and `CalendarChrome.swift`.

use crate::calendar::decode::CalEvent;

/// Active grid mode (`CalendarViewMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarViewMode {
    Day,
    FiveDays,
    #[default]
    Week,
}

impl CalendarViewMode {
    pub const ALL: &[Self] = &[Self::Day, Self::FiveDays, Self::Week];

    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "day" | "1" => Self::Day,
            "5days" | "five" | "5" => Self::FiveDays,
            _ => Self::Week,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::FiveDays => "5 Days",
            Self::Week => "Week",
        }
    }

    pub const fn day_count(self) -> i64 {
        match self {
            Self::Day => 1,
            Self::FiveDays => 5,
            Self::Week => 7,
        }
    }
}

/// Civil calendar date `(year, month 1..=12, day 1..=31)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DayDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl DayDate {
    pub const fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }

    pub fn to_days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    pub fn from_days(days: i64) -> Self {
        civil_from_days(days)
    }

    pub fn add_days(self, delta: i64) -> Self {
        Self::from_days(self.to_days() + delta)
    }

    /// ISO weekday: 0 = Monday ..= 6 = Sunday.
    pub fn weekday_mon0(self) -> i64 {
        (self.to_days() + 3).rem_euclid(7)
    }

    pub fn week_start_monday(self) -> Self {
        self.add_days(-self.weekday_mon0())
    }

    pub fn is_weekend(self) -> bool {
        self.weekday_mon0() >= 5
    }

    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    #[allow(dead_code)]
    pub fn parse_iso(s: &str) -> Option<Self> {
        let mut it = s.trim().split('-');
        let y: i32 = it.next()?.parse().ok()?;
        let m: u32 = it.next()?.parse().ok()?;
        let d: u32 = it.next()?.parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        Some(Self::new(y, m, d))
    }

    pub fn shift_months(self, delta: i32) -> Self {
        let total = (self.year * 12 + (self.month as i32 - 1)) + delta;
        let y = total.div_euclid(12);
        let m = (total.rem_euclid(12) + 1) as u32;
        Self::new(y, m, 1)
    }

    pub fn iso_week_number(self) -> u32 {
        let thu = self.add_days(3 - self.weekday_mon0());
        let jan1 = Self::new(thu.year, 1, 1);
        ((thu.to_days() - jan1.to_days()) / 7 + 1) as u32
    }

    pub const fn month_name(self) -> &'static str {
        match self.month {
            1 => "January",
            2 => "February",
            3 => "March",
            4 => "April",
            5 => "May",
            6 => "June",
            7 => "July",
            8 => "August",
            9 => "September",
            10 => "October",
            11 => "November",
            _ => "December",
        }
    }

    pub fn weekday_short(self) -> &'static str {
        match self.weekday_mon0() {
            0 => "Mon",
            1 => "Tue",
            2 => "Wed",
            3 => "Thu",
            4 => "Fri",
            5 => "Sat",
            _ => "Sun",
        }
    }
}

/// One cell of the sidebar mini month grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiniCell {
    pub date: DayDate,
    pub in_month: bool,
}

/// Builds 6 rows of 7 days (42 cells) starting Monday for the month of `month_anchor`.
pub fn mini_month_grid(month_anchor: DayDate) -> [[MiniCell; 7]; 6] {
    let first = DayDate::new(month_anchor.year, month_anchor.month, 1);
    let start = first.week_start_monday();
    let mut rows = [[MiniCell {
        date: start,
        in_month: false,
    }; 7]; 6];
    for (r, row) in rows.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            let d = start.add_days((r * 7 + c) as i64);
            *cell = MiniCell {
                date: d,
                in_month: d.month == month_anchor.month && d.year == month_anchor.year,
            };
        }
    }
    rows
}

/// Returns the visible day columns for `mode` anchored at `anchor`.
pub fn visible_days(anchor: DayDate, mode: CalendarViewMode) -> Vec<DayDate> {
    let start = match mode {
        CalendarViewMode::Day => anchor,
        CalendarViewMode::FiveDays | CalendarViewMode::Week => anchor.week_start_monday(),
    };
    (0..mode.day_count()).map(|i| start.add_days(i)).collect()
}

/// Current local UTC offset in seconds.
pub fn local_utc_offset_secs() -> i64 {
    i64::from(crate::locale_feed::utc_offset_secs())
}

/// Returns current local `(DayDate, minutes_since_midnight)`.
pub fn now_local() -> (DayDate, i64) {
    if let Ok(dt) = gtk4::glib::DateTime::now_local() {
        let d = DayDate::new(dt.year(), dt.month() as u32, dt.day_of_month() as u32);
        let mins = i64::from(dt.hour()) * 60 + i64::from(dt.minute());
        return (d, mins);
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    unix_to_day_mins(secs, 0)
}

pub fn unix_to_day_mins(unix_s: i64, offset_s: i64) -> (DayDate, i64) {
    let local = unix_s + offset_s;
    let days = local.div_euclid(86_400);
    let secs_in_day = local.rem_euclid(86_400);
    (DayDate::from_days(days), secs_in_day / 60)
}

pub fn day_mins_to_unix(date: DayDate, mins: i64, offset_s: i64) -> i64 {
    date.to_days() * 86_400 + mins * 60 - offset_s
}

pub fn format_hm(mins: i64) -> String {
    let m = mins.clamp(0, 24 * 60);
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn format_tz_label(offset_s: i64) -> String {
    if offset_s == 0 {
        return "UTC".to_owned();
    }
    let sign = if offset_s < 0 { '-' } else { '+' };
    let abs = offset_s.unsigned_abs();
    let h = abs / 3600;
    let m = (abs % 3600) / 60;
    if m == 0 {
        format!("GMT{sign}{h}")
    } else {
        format!("GMT{sign}{h}:{m:02}")
    }
}

/// Positioned event card in one day column (normalized horizontal fraction `0.0..=1.0`).
#[derive(Debug, Clone)]
pub struct PositionedEvent<'a> {
    pub event: &'a CalEvent,
    pub start_min: f64,
    pub end_min: f64,
    pub x_frac: f64,
    pub w_frac: f64,
    pub cascaded: bool,
}

/// Places timed events for a single day column using the macOS cascade rule
/// (`CalendarChrome.swift`: `cardCascadeShare = 0.24`, `cascadeMinStartGapMinutes = 30`).
pub fn layout_day_events<'a>(
    events: &[&'a CalEvent],
    day: DayDate,
    offset_s: i64,
) -> Vec<PositionedEvent<'a>> {
    let day_start_s = day_mins_to_unix(day, 0, offset_s);
    let day_end_s = day_start_s + 86_400;
    let mut items: Vec<(&CalEvent, f64, f64)> = events
        .iter()
        .filter(|e| !e.is_all_day() && e.end_s > day_start_s && e.start_s < day_end_s)
        .map(|e| {
            let s = ((e.start_s.max(day_start_s) - day_start_s) as f64 / 60.0).clamp(0.0, 1440.0);
            let raw_e = ((e.end_s.min(day_end_s) - day_start_s) as f64 / 60.0).clamp(0.0, 1440.0);
            let end = raw_e.max(s + 20.0).min(1440.0);
            (*e, s, end)
        })
        .collect();
    items.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.2.total_cmp(&a.2)));

    let mut out: Vec<PositionedEvent<'a>> = Vec::with_capacity(items.len());
    let mut i = 0;
    while i < items.len() {
        let mut group_end = items[i].2;
        let mut j = i + 1;
        while j < items.len() && items[j].1 < group_end {
            group_end = group_end.max(items[j].2);
            j += 1;
        }
        let group = &items[i..j];
        if group.len() == 1 {
            let (ev, s, e) = group[0];
            out.push(PositionedEvent {
                event: ev,
                start_min: s,
                end_min: e,
                x_frac: 0.0,
                w_frac: 1.0,
                cascaded: false,
            });
        } else if group.len() == 2 && (group[1].1 - group[0].1) >= 30.0 {
            let (ev0, s0, e0) = group[0];
            let (ev1, s1, e1) = group[1];
            out.push(PositionedEvent {
                event: ev0,
                start_min: s0,
                end_min: e0,
                x_frac: 0.0,
                w_frac: 1.0,
                cascaded: false,
            });
            out.push(PositionedEvent {
                event: ev1,
                start_min: s1,
                end_min: e1,
                x_frac: 0.24,
                w_frac: 0.76,
                cascaded: true,
            });
        } else {
            let cols = group.len();
            let w = 1.0 / cols as f64;
            for (k, &(ev, s, e)) in group.iter().enumerate() {
                out.push(PositionedEvent {
                    event: ev,
                    start_min: s,
                    end_min: e,
                    x_frac: k as f64 * w,
                    w_frac: w,
                    cascaded: false,
                });
            }
        }
        i = j;
    }
    out
}

/// Filters events matching search text across title, location, calendar name, and notes.
#[allow(dead_code)]
pub fn filter_events<'a>(events: &'a [CalEvent], query: &str) -> Vec<&'a CalEvent> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return events.iter().collect();
    }
    events
        .iter()
        .filter(|e| {
            e.title.to_ascii_lowercase().contains(&needle)
                || e.location.to_ascii_lowercase().contains(&needle)
                || e.calendar_name.to_ascii_lowercase().contains(&needle)
                || e.notes.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

/// Matches a video meeting service name for the inspector's join button.
pub fn meeting_service_title(url: &str) -> &'static str {
    let lower = url.to_ascii_lowercase();
    if lower.contains("meet.google.com") {
        "Join Google Meet"
    } else if lower.contains("zoom.us") {
        "Join Zoom Meeting"
    } else if lower.contains("teams.microsoft.com") {
        "Join Microsoft Teams"
    } else if lower.contains("webex.com") {
        "Join Webex Meeting"
    } else {
        "Join Meeting"
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400).cast_unsigned();
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe.cast_signed() - 719_468
}

fn civil_from_days(z: i64) -> DayDate {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097).cast_unsigned();
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    DayDate::new(year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_event(key: &str, title: &str, start_s: i64, end_s: i64) -> CalEvent {
        CalEvent {
            account_id: 1,
            calendar_id: 1,
            start_s,
            end_s,
            flags: 0,
            response: 0,
            item_key: key.to_owned(),
            title: title.to_owned(),
            calendar_name: "Work".to_owned(),
            color_hex: "#4A86E8".to_owned(),
            location: String::new(),
            notes: String::new(),
            join_url: String::new(),
            web_url: String::new(),
            start_date: String::new(),
            end_date: String::new(),
        }
    }

    #[test]
    fn weekday_week_number_and_mini_month_grid() {
        let fri = DayDate::new(2026, 12, 11);
        assert_eq!(fri.weekday_mon0(), 4);
        assert_eq!(fri.week_start_monday(), DayDate::new(2026, 12, 7));
        assert_eq!(fri.iso_week_number(), 50);
        let grid = mini_month_grid(fri);
        assert_eq!(grid[0][0].date, DayDate::new(2026, 11, 30));
        assert!(!grid[0][0].in_month);
        assert_eq!(grid[0][1].date, DayDate::new(2026, 12, 1));
        assert!(grid[0][1].in_month);
    }

    #[test]
    fn cascades_overlapping_events_starting_30_min_apart() {
        let day = DayDate::new(2026, 12, 9);
        let e1 = mk_event(
            "1",
            "Design Critique",
            day_mins_to_unix(day, 600, 0),
            day_mins_to_unix(day, 690, 0),
        );
        let e2 = mk_event(
            "2",
            "Copy Review",
            day_mins_to_unix(day, 630, 0),
            day_mins_to_unix(day, 690, 0),
        );
        let refs = vec![&e1, &e2];
        let laid = layout_day_events(&refs, day, 0);
        assert_eq!(laid.len(), 2);
        assert_eq!(laid[0].x_frac, 0.0);
        assert_eq!(laid[1].x_frac, 0.24);
        assert!(laid[1].cascaded);
    }

    #[test]
    fn splits_overlapping_events_with_same_start() {
        let day = DayDate::new(2026, 12, 9);
        let e1 = mk_event(
            "1",
            "A",
            day_mins_to_unix(day, 540, 0),
            day_mins_to_unix(day, 600, 0),
        );
        let e2 = mk_event(
            "2",
            "B",
            day_mins_to_unix(day, 540, 0),
            day_mins_to_unix(day, 570, 0),
        );
        let refs = vec![&e1, &e2];
        let laid = layout_day_events(&refs, day, 0);
        assert_eq!(laid.len(), 2);
        assert!((laid[0].w_frac - 0.5).abs() < 0.001);
        assert!((laid[1].x_frac - 0.5).abs() < 0.001);
    }
}
