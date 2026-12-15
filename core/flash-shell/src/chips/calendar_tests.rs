use super::*;

#[test]
fn known_weekdays_match_the_calendar() {
    // 15 December 2026 is a Tuesday; 1 January 2000 a Saturday; 29 February 2028 a Tuesday.
    assert_eq!(weekday(2026, 12, 15), 2);
    assert_eq!(weekday(2000, 1, 1), 6);
    assert_eq!(weekday(2028, 2, 29), 2);
}

#[test]
fn leap_years_follow_the_gregorian_rule() {
    assert!(leap(2028));
    assert!(leap(2000));
    assert!(!leap(1900));
    assert!(!leap(2026));
    assert_eq!(days_in(2028, 2), 29);
    assert_eq!(days_in(2026, 2), 28);
    assert_eq!(days_in(2026, 4), 30);
    assert_eq!(days_in(2026, 12), 31);
}

#[test]
fn paging_wraps_across_years() {
    assert_eq!(shifted(2026, 12, 1), (2027, 1));
    assert_eq!(shifted(2026, 1, -1), (2025, 12));
    assert_eq!(shifted(2026, 6, -18), (2024, 12));
    assert_eq!(shifted(2026, 6, 0), (2026, 6));
}

#[test]
fn december_2026_starts_on_a_tuesday_column() {
    let m = Month::around(2026, 12, 15, 0);
    assert_eq!((m.year, m.month, m.days, m.lead), (2026, 12, 31, 1));
    assert_eq!(m.today, Some(15));
    assert_eq!(m.day_at(0), None);
    assert_eq!(m.day_at(1), Some(1));
    assert_eq!(m.day_at(31), Some(31));
    assert_eq!(m.day_at(32), None);
    assert_eq!(m.title(), "December 2026");
}

#[test]
fn another_month_marks_no_today_and_a_sunday_start_fills_the_last_column() {
    // 1 February 2026 is a Sunday: the last column of the first week.
    let m = Month::around(2026, 1, 20, 1);
    assert_eq!((m.year, m.month, m.lead, m.today), (2026, 2, 6, None));
    // Every month fits in six weeks.
    for shift in -30..30 {
        let m = Month::around(2026, 12, 15, shift);
        assert!(u32::from(m.lead) + u32::from(m.days) <= 42);
    }
}

#[test]
fn the_long_date_reads_in_full() {
    assert_eq!(long_date(2, 15, 12, 2026), "Tuesday, 15 December 2026");
}
