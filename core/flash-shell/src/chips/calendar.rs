//! The month grid of the clock's mini calendar: which weekday a month starts on, how many days it
//! has, and paging between months. Pure, tested on every OS.

/// The weekday names a grid column shows, Monday first.
pub const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

/// The month names a grid header shows.
pub const MONTH_NAMES: [&str; 12] = [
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

/// The day names a full date shows, Sunday first (as the system clock counts them).
pub const DAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// One month laid out in six weeks of Monday-first columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Month {
    /// The year.
    pub year: i32,
    /// 1 = January.
    pub month: u8,
    /// How many days the month has.
    pub days: u8,
    /// The column (0 = Monday) of the first day.
    pub lead: u8,
    /// Today's day when today falls in this month.
    pub today: Option<u8>,
}

/// Whether `year` is a leap year in the Gregorian calendar.
#[must_use]
pub fn leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The number of days of `month` (1..=12) in `year`.
#[must_use]
pub fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The weekday of a date, 0 = Sunday (Sakamoto's method; valid for the Gregorian calendar).
#[must_use]
pub fn weekday(year: i32, month: u8, day: u8) -> u8 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = usize::from(month.clamp(1, 12));
    let y = if m < 3 { year - 1 } else { year };
    let w = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + i32::from(day)).rem_euclid(7);
    u8::try_from(w).unwrap_or(0)
}

/// The year and month `shift` months away from `year`/`month`.
#[must_use]
pub fn shifted(year: i32, month: u8, shift: i32) -> (i32, u8) {
    let index = year * 12 + i32::from(month.clamp(1, 12)) - 1 + shift;
    let m = u8::try_from(index.rem_euclid(12) + 1).unwrap_or(1);
    (index.div_euclid(12), m)
}

impl Month {
    /// The month `shift` months from today's (`year`, `month`, `day`), with today marked when it is
    /// in that month.
    #[must_use]
    pub fn around(year: i32, month: u8, day: u8, shift: i32) -> Self {
        let (y, m) = shifted(year, month, shift);
        // Sunday (0) is the last column of a Monday-first week.
        let lead = (weekday(y, m, 1) + 6) % 7;
        Self {
            year: y,
            month: m,
            days: days_in(y, m),
            lead,
            today: (shift == 0).then_some(day),
        }
    }

    /// The day in grid cell `cell` (0..42, row by row), or `None` for a cell outside the month.
    #[must_use]
    pub fn day_at(&self, cell: u8) -> Option<u8> {
        let d = i32::from(cell) - i32::from(self.lead) + 1;
        u8::try_from(d).ok().filter(|d| (1..=self.days).contains(d))
    }

    /// `December 2026`.
    #[must_use]
    pub fn title(&self) -> String {
        let name = MONTH_NAMES
            .get(usize::from(self.month.saturating_sub(1)))
            .copied()
            .unwrap_or("");
        format!("{name} {}", self.year)
    }
}

/// `Tuesday, 15 December 2026` from a 0-based weekday (Sunday 0).
#[must_use]
pub fn long_date(weekday: u16, day: u16, month: u16, year: i32) -> String {
    let wd = DAY_NAMES.get(usize::from(weekday)).copied().unwrap_or("");
    let mo = MONTH_NAMES
        .get(usize::from(month.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    format!("{wd}, {day} {mo} {year}")
}

#[cfg(test)]
#[path = "calendar_tests.rs"]
mod tests;
