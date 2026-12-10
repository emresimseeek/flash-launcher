//! Unit tests for date, time-zone, timestamp, ISO week, and place-table calculator forms.

use super::bases::lookup_base_name;
use super::places::{ZONES, all_places, is_known_place, lookup_place};
use super::units::lookup_unit;
use super::zones;
use super::{DEFAULT_REM_PX, DecimalSeparator, HourCycle, Locale, evaluate_at, precheck};

const DOT: DecimalSeparator = DecimalSeparator::Dot;

// Tuesday, 2026-12-01 05:32:00 UTC
const DEC_1_2026_0532_UTC_MS: i64 = 1_796_103_120_000;

fn istanbul_24() -> Locale {
    Locale {
        time_zone: Some("Europe/Istanbul".to_owned()),
        hour_cycle: HourCycle::TwentyFour,
        currency: None,
    }
}

fn istanbul_12() -> Locale {
    Locale {
        time_zone: Some("Europe/Istanbul".to_owned()),
        hour_cycle: HourCycle::Twelve,
        currency: None,
    }
}

fn unknown_locale() -> Locale {
    Locale {
        time_zone: None,
        hour_cycle: HourCycle::Unknown,
        currency: None,
    }
}

fn eval(query: &str, locale: &Locale) -> Option<(String, String)> {
    let ev = evaluate_at(query, DOT, DEFAULT_REM_PX, DEC_1_2026_0532_UTC_MS, locale)?;
    Some((ev.shown, ev.copy))
}

#[test]
fn time_in_places_and_aliases() {
    let loc = istanbul_24();
    assert_eq!(
        eval("time in Tokyo", &loc),
        Some(("14:32, Tue 1 Dec (UTC+9)".to_owned(), "14:32".to_owned()))
    );
    assert_eq!(
        eval("time tokyo", &loc),
        Some(("14:32, Tue 1 Dec (UTC+9)".to_owned(), "14:32".to_owned()))
    );
    assert_eq!(
        eval("now in tokyo", &loc),
        Some(("14:32, Tue 1 Dec (UTC+9)".to_owned(), "14:32".to_owned()))
    );
    assert_eq!(
        eval("tokyo time", &loc),
        Some(("14:32, Tue 1 Dec (UTC+9)".to_owned(), "14:32".to_owned()))
    );
    assert_eq!(
        eval("tokyo now", &loc),
        Some(("14:32, Tue 1 Dec (UTC+9)".to_owned(), "14:32".to_owned()))
    );
    assert_eq!(
        eval("time in amsterdam", &loc),
        Some(("06:32, Tue 1 Dec (UTC+1)".to_owned(), "06:32".to_owned()))
    );
    assert_eq!(
        eval("time in germany", &loc),
        Some(("06:32, Tue 1 Dec (UTC+1)".to_owned(), "06:32".to_owned()))
    );
    assert_eq!(
        eval("time in utc", &loc),
        Some(("05:32, Tue 1 Dec (UTC)".to_owned(), "05:32".to_owned()))
    );
    assert_eq!(
        eval("time in UTC+5:45", &loc),
        Some(("11:17, Tue 1 Dec (UTC+5:45)".to_owned(), "11:17".to_owned()))
    );
    // Works even without a local zone set (24-hour default).
    assert_eq!(
        eval("time in Tokyo", &unknown_locale()),
        Some(("14:32, Tue 1 Dec (UTC+9)".to_owned(), "14:32".to_owned()))
    );
    // 12-hour cycle formatting.
    assert_eq!(
        eval("time in Tokyo", &istanbul_12()),
        Some((
            "2:32 PM, Tue 1 Dec (UTC+9)".to_owned(),
            "2:32 PM".to_owned()
        ))
    );
}

#[test]
fn clock_conversions_between_places_and_local() {
    let loc = istanbul_24();
    assert_eq!(
        eval("5pm ldn in sf", &loc),
        Some(("09:00, Tue 1 Dec (UTC-8)".to_owned(), "09:00".to_owned()))
    );
    assert_eq!(
        eval("5pm ldn in sf", &istanbul_12()),
        Some((
            "9:00 AM, Tue 1 Dec (UTC-8)".to_owned(),
            "9:00 AM".to_owned()
        ))
    );
    // Implicit source place uses local zone (Istanbul UTC+3 -> Tokyo UTC+9 is +6h).
    assert_eq!(
        eval("17:00 in tokyo", &loc),
        Some(("23:00, Tue 1 Dec (UTC+9)".to_owned(), "23:00".to_owned()))
    );
    assert_eq!(eval("17:00 in tokyo", &unknown_locale()), None);
    // Explicit source place works without local zone.
    assert_eq!(
        eval("5pm ldn in sf", &unknown_locale()),
        Some(("09:00, Tue 1 Dec (UTC-8)".to_owned(), "09:00".to_owned()))
    );
    // Clock words `noon` and `midnight` are not accepted.
    assert_eq!(eval("noon in tokyo", &loc), None);
    assert_eq!(eval("midnight in tokyo", &loc), None);
    assert_eq!(
        eval("12pm in tokyo", &loc),
        Some(("18:00, Tue 1 Dec (UTC+9)".to_owned(), "18:00".to_owned()))
    );
    assert_eq!(
        eval("00:00 in tokyo", &loc),
        Some(("06:00, Tue 1 Dec (UTC+9)".to_owned(), "06:00".to_owned()))
    );
}

#[test]
fn relative_time_and_iso_timestamps() {
    let loc = istanbul_24();
    // Now in Istanbul is 08:32 Tue 1 Dec 2026 (UTC+3).
    assert_eq!(
        eval("time in 2 hours 30 min", &loc),
        Some(("11:02, Tue 1 Dec (UTC+3)".to_owned(), "11:02".to_owned()))
    );
    assert_eq!(
        eval("now + 2 hours", &loc),
        Some(("10:32, Tue 1 Dec (UTC+3)".to_owned(), "10:32".to_owned()))
    );
    assert_eq!(
        eval("now - 30 min", &loc),
        Some(("08:02, Tue 1 Dec (UTC+3)".to_owned(), "08:02".to_owned()))
    );
    assert_eq!(eval("time in 2 hours", &unknown_locale()), None);
    assert_eq!(eval("now + 2 hours", &unknown_locale()), None);

    // ISO 8601 timestamp with zone (different year -> year is shown).
    assert_eq!(
        eval("2024-03-15T14:30:00Z", &loc),
        Some((
            "17:30:00, Fri 15 Mar 2024 (UTC+3)".to_owned(),
            "17:30:00".to_owned()
        ))
    );
    assert_eq!(eval("2024-03-15T14:30:00Z", &unknown_locale()), None);
}

#[test]
fn unix_timestamps_and_length_rules() {
    let loc = istanbul_24();
    assert_eq!(
        eval("unix time", &loc),
        Some(("1796103120".to_owned(), "1796103120".to_owned()))
    );
    assert_eq!(
        eval("unix now", &unknown_locale()),
        Some(("1796103120".to_owned(), "1796103120".to_owned()))
    );
    assert_eq!(
        eval("now in unix", &unknown_locale()),
        Some(("1796103120".to_owned(), "1796103120".to_owned()))
    );
    assert_eq!(
        eval("1700000000 to date", &loc),
        Some((
            "01:13:20, Wed 15 Nov 2023 (UTC+3)".to_owned(),
            "01:13:20".to_owned()
        ))
    );
    // 13-digit milliseconds
    assert_eq!(
        eval("1700000000000 to date", &loc),
        Some((
            "01:13:20, Wed 15 Nov 2023 (UTC+3)".to_owned(),
            "01:13:20".to_owned()
        ))
    );
    // 10-digit timestamp to explicit place works without local zone.
    assert_eq!(
        eval("1700000000 in tokyo", &unknown_locale()),
        Some((
            "07:13:20, Wed 15 Nov 2023 (UTC+9)".to_owned(),
            "07:13:20".to_owned()
        ))
    );
    assert_eq!(eval("1700000000 to date", &unknown_locale()), None);
    // Lengths other than 10 and 13 are rejected.
    assert_eq!(eval("170000000 to date", &loc), None);
    assert_eq!(eval("17000000000 to date", &loc), None);
    assert_eq!(eval("17000000000000 to date", &loc), None);
}

#[test]
fn date_counts_arithmetic_and_year_inference() {
    let loc = istanbul_24();
    // Today in Istanbul is 2026-12-01.
    assert_eq!(
        eval("days until 2026-12-25", &loc),
        Some(("24 days".to_owned(), "24".to_owned()))
    );
    assert_eq!(
        eval("days until dec 25", &loc),
        Some(("24 days".to_owned(), "24".to_owned()))
    );
    assert_eq!(
        eval("days till 2 dec", &loc),
        Some(("1 day".to_owned(), "1".to_owned()))
    );
    assert_eq!(
        eval("days until today", &loc),
        Some(("0 days".to_owned(), "0".to_owned()))
    );
    // Year inference: jan 15 is after Dec 1 -> 2027-01-15 (45 days).
    assert_eq!(
        eval("days until jan 15", &loc),
        Some(("45 days".to_owned(), "45".to_owned()))
    );
    // `since` infers last occurrence on or before today: nov 25 -> 2026-11-25 (6 days).
    assert_eq!(
        eval("days since nov 25", &loc),
        Some(("6 days".to_owned(), "6".to_owned()))
    );
    // `since dec 25` infers 2025-12-25 (341 days).
    assert_eq!(
        eval("days since dec 25", &loc),
        Some(("341 days".to_owned(), "341".to_owned()))
    );
    // Month alone is rejected.
    assert_eq!(eval("days until december", &loc), None);

    // Date arithmetic & month-end clamping.
    assert_eq!(
        eval("today + 30 days", &loc),
        Some((
            "Thursday, 31 December 2026".to_owned(),
            "2026-12-31".to_owned()
        ))
    );
    assert_eq!(
        eval("2026-01-31 + 1 month", &loc),
        Some((
            "Saturday, 28 February 2026".to_owned(),
            "2026-02-28".to_owned()
        ))
    );
    assert_eq!(
        eval("2024-01-31 + 1 month", &loc),
        Some((
            "Thursday, 29 February 2024".to_owned(),
            "2024-02-29".to_owned()
        ))
    );
    assert_eq!(
        eval("25 dec - 2 weeks", &loc),
        Some((
            "Friday, 11 December 2026".to_owned(),
            "2026-12-11".to_owned()
        ))
    );
    // Bare ISO date stays arithmetic (2026 - 12 - 25 = 1989).
    assert_eq!(
        eval("2026-12-25", &loc),
        Some(("1,989".to_owned(), "1989".to_owned()))
    );
    // Date to unix (local midnight 2026-12-01 00:00:00 UTC+3 = 2026-11-30 21:00:00 UTC).
    assert_eq!(
        eval("2026-12-01 to unix", &loc),
        Some(("1796072400".to_owned(), "1796072400".to_owned()))
    );
    assert_eq!(eval("today + 30 days", &unknown_locale()), None);
    assert_eq!(eval("days until 2026-12-25", &unknown_locale()), None);
    assert_eq!(eval("2026-12-01 to unix", &unknown_locale()), None);
}

#[test]
fn iso_week_forms() {
    let loc = istanbul_24();
    assert_eq!(
        eval("week number", &loc),
        Some(("Week 49".to_owned(), "49".to_owned()))
    );
    assert_eq!(eval("week number", &unknown_locale()), None);
    assert_eq!(
        eval("week of 2026-12-28", &loc),
        Some(("Week 53 of 2026".to_owned(), "53".to_owned()))
    );
    assert_eq!(
        eval("week of 2027-01-01", &loc),
        Some(("Week 53 of 2026".to_owned(), "53".to_owned()))
    );
    assert_eq!(
        eval("week of 2020-12-31", &loc),
        Some(("Week 53 of 2020".to_owned(), "53".to_owned()))
    );
    assert_eq!(
        eval("week 44 2026", &loc),
        Some((
            "Monday, 26 October \u{2013} Sunday, 1 November 2026".to_owned(),
            "2026-10-26 \u{2013} 2026-11-01".to_owned()
        ))
    );
}

#[test]
fn bare_words_and_non_calc_queries_rejected() {
    let loc = istanbul_24();
    for query in [
        "time",
        "now",
        "today",
        "tomorrow",
        "yesterday",
        "week",
        "days",
        "unix",
        "time machine",
        "days gone",
        "1password",
        "3d",
        "7 days to die",
        "12x7",
    ] {
        if query == "12x7" {
            // `12x7` is multiplication, not a time.
            continue;
        }
        assert_eq!(eval(query, &loc), None, "unexpected result for {query:?}");
    }
    // Precheck rejects bare words immediately.
    for bare in [
        "time",
        "now",
        "today",
        "tomorrow",
        "yesterday",
        "week",
        "days",
        "unix",
    ] {
        assert!(!precheck(bare, DOT), "precheck should reject bare {bare:?}");
    }
}

#[test]
fn non_ascii_inputs_never_panic_on_byte_slicing() {
    let loc = istanbul_24();
    for query in [
        "5 \u{20ba} in eur",
        "5 \u{20ac} in usd",
        "2024-03-15T14:30:00+a\u{00e9}a",
        "time in ab\u{00f6}",
        "time in pa\u{0159}\u{00ed}\u{017e}",
    ] {
        assert_eq!(eval(query, &loc), None, "unexpected result for {query:?}");
    }
    assert_eq!(
        eval("today + 2 fortnights", &loc),
        Some((
            "Tuesday, 29 December 2026".to_owned(),
            "2026-12-29".to_owned()
        ))
    );
}

#[test]
fn places_table_integrity_and_invariants() {
    // Every zone referenced by PLACES exists in the bundled tzdb.
    for &zone_id in ZONES {
        assert!(
            zones::zone_by_id(zone_id).is_some(),
            "zone `{zone_id}` missing from bundled tzdb"
        );
    }
    // PLACES is strictly sorted with unique folded keys.
    let places = all_places();
    for win in places.windows(2) {
        assert!(
            win[0].0 < win[1].0,
            "PLACES not strictly sorted: {:?} vs {:?}",
            win[0].0,
            win[1].0
        );
    }
    // No place name collides with a unit name or base name.
    for &(name, _) in &places {
        assert!(
            lookup_unit(name).is_none(),
            "place `{name}` collides with a unit name"
        );
        assert!(
            lookup_base_name(name).is_none(),
            "place `{name}` collides with a base name"
        );
    }
    // Accented spelling resolves to the same zone as ASCII folded spelling.
    assert_eq!(lookup_place("São Paulo"), lookup_place("sao paulo"));
    assert!(lookup_place("São Paulo").is_some());
    assert_eq!(lookup_place("Zürich"), lookup_place("zurich"));
    // Ambiguous abbreviations are excluded.
    for ambig in ["cst", "ist", "ast"] {
        assert!(
            !is_known_place(ambig),
            "ambiguous `{ambig}` must be excluded"
        );
    }
    // A place name that overflows the 64-byte stack buffer returns None cleanly.
    let huge = "a".repeat(100);
    assert_eq!(lookup_place(&huge), None);
}
