//! Readers for the `VEVENT` properties a `CalDAV` event is built from: attendees and their
//! replies, the event length, and the `EXDATE`/`RDATE` lists.

use std::collections::HashSet;

use crate::clock::{CivilDate, days_from_civil};

use super::ics::{
    IcsComponent, IcsDateTime, parse_ics_datetime, parse_ics_datetime_raw, parse_ics_duration_secs,
};
use super::model::{
    AttendeeResponse, CALENDAR_ATTENDEES_MAX, CALENDAR_TITLE_BYTES, CalendarAttendee, sanitize_text,
};

pub(super) fn extract_vevent_attendees(
    vev: &IcsComponent,
    account_address: &str,
) -> (Vec<CalendarAttendee>, AttendeeResponse) {
    let mut response = AttendeeResponse::Accepted;
    let mut attendees = Vec::new();
    for att in vev.props_named("ATTENDEE").take(CALENDAR_ATTENDEES_MAX) {
        let addr = strip_mailto(&att.value);
        if addr.is_empty() {
            continue;
        }
        let resp = map_partstat(att.param("PARTSTAT"));
        if !account_address.is_empty() && addr.eq_ignore_ascii_case(account_address) {
            response = resp;
        }
        attendees.push(CalendarAttendee {
            address: sanitize_text(addr, CALENDAR_TITLE_BYTES),
            name: att
                .param("CN")
                .map_or_default(|s| sanitize_text(s, CALENDAR_TITLE_BYTES)),
            response: resp,
        });
    }
    (attendees, response)
}

pub(super) fn compute_timed_duration(vev: &IcsComponent, start_s: i64) -> i64 {
    if let Some(dtend) = vev.prop("DTEND")
        && let Some(IcsDateTime::DateTime { unix_s: end_s, .. }) = parse_ics_datetime(dtend, None)
    {
        return (end_s - start_s).max(0);
    }
    if let Some(dur) = vev.prop("DURATION")
        && let Some(secs) = parse_ics_duration_secs(&dur.value)
    {
        return secs.max(0);
    }
    0
}

pub(super) fn compute_all_day_span(vev: &IcsComponent, start_d: CivilDate) -> i64 {
    if let Some(dtend) = vev.prop("DTEND")
        && let Some(IcsDateTime::Date(end_d)) = parse_ics_datetime(dtend, None)
    {
        let diff = days_from_civil(end_d.year, end_d.month, end_d.day)
            - days_from_civil(start_d.year, start_d.month, start_d.day);
        return diff.max(1);
    }
    if let Some(dur) = vev.prop("DURATION")
        && let Some(secs) = parse_ics_duration_secs(&dur.value)
    {
        return (secs / 86_400).max(1);
    }
    1
}

pub(super) fn collect_timed_list(vev: &IcsComponent, prop_name: &str) -> HashSet<i64> {
    let mut set = HashSet::new();
    for line in vev.props_named(prop_name) {
        let tzid = line.param("TZID");
        let val_type = line.param("VALUE");
        for tok in line.value.split(',') {
            if let Some(IcsDateTime::DateTime { unix_s, .. }) =
                parse_ics_datetime_raw(tok, val_type, tzid)
            {
                set.insert(unix_s);
            }
        }
    }
    set
}

pub(super) fn collect_date_list(vev: &IcsComponent, prop_name: &str) -> HashSet<CivilDate> {
    let mut set = HashSet::new();
    for line in vev.props_named(prop_name) {
        let val_type = line.param("VALUE");
        for tok in line.value.split(',') {
            if let Some(IcsDateTime::Date(d)) = parse_ics_datetime_raw(tok, val_type, None) {
                set.insert(d);
            }
        }
    }
    set
}

pub(super) fn strip_mailto(raw: &str) -> &str {
    const SCHEME: &str = "mailto:";
    let trimmed = raw.trim();
    match trimmed.split_at_checked(SCHEME.len()) {
        Some((scheme, address)) if scheme.eq_ignore_ascii_case(SCHEME) => address.trim(),
        _ => trimmed,
    }
}

fn map_partstat(partstat: Option<&str>) -> AttendeeResponse {
    match partstat.map(str::to_ascii_uppercase).as_deref() {
        Some("TENTATIVE") => AttendeeResponse::Tentative,
        Some("DECLINED") => AttendeeResponse::Declined,
        Some("NEEDS-ACTION") => AttendeeResponse::NeedsAction,
        _ => AttendeeResponse::Accepted,
    }
}

#[cfg(test)]
mod tests {
    use super::{AttendeeResponse, IcsComponent, extract_vevent_attendees, strip_mailto};
    use crate::calendar::ics::ContentLine;

    fn attendee(value: &str, partstat: &str) -> ContentLine {
        ContentLine {
            name: "ATTENDEE".to_owned(),
            params: vec![("PARTSTAT".to_owned(), vec![partstat.to_owned()])],
            value: value.to_owned(),
        }
    }

    #[test]
    fn strip_mailto_drops_the_scheme_in_any_case() {
        assert_eq!(strip_mailto(" MAILTO:ayşe@örnek.test "), "ayşe@örnek.test");
    }

    #[test]
    fn strip_mailto_keeps_text_whose_scheme_cut_splits_a_letter() {
        // Byte 7 falls inside the two-byte letter after "mailto".
        assert_eq!(strip_mailto("mailtoşü"), "mailtoşü");
    }

    #[test]
    fn strip_mailto_keeps_a_short_turkish_name() {
        // Byte 7 falls inside the "ü".
        assert_eq!(strip_mailto("Ayşegül"), "Ayşegül");
    }

    #[test]
    fn attendees_with_turkish_addresses_are_read_from_a_server_event() {
        let vev = IcsComponent {
            name: "VEVENT".to_owned(),
            props: vec![
                attendee("Ayşegül", "ACCEPTED"),
                attendee("mailto:gönül@örnek.test", "DECLINED"),
            ],
            children: Vec::new(),
        };
        let (attendees, response) = extract_vevent_attendees(&vev, "gönül@örnek.test");
        let addresses: Vec<&str> = attendees.iter().map(|a| a.address.as_str()).collect();
        assert_eq!(addresses, ["Ayşegül", "gönül@örnek.test"]);
        assert_eq!(response, AttendeeResponse::Declined);
    }
}
