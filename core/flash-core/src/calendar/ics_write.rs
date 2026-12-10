//! RFC 5545 iCalendar writer and minimal in-place editor for iCloud `CalDAV` writes.
//!
//! Creates new `VCALENDAR` resources (UTC for single timed events, local `TZID` + generated
//! `VTIMEZONE` from `zones::transitions` for repeating timed events, `VALUE=DATE` for all-day),
//! applies minimal tree edits preserving unknown `X-` lines and alarms, manages `RECURRENCE-ID`
//! overrides and `EXDATE` exclusions, updates `ATTENDEE` `PARTSTAT`, and folds lines at 75 octets
//! without splitting UTF-8 code points.

use std::collections::BTreeMap;

use crate::clock::{CivilDate, days_from_civil};
use crate::plugins::calculator::zones::{Zone, offset_at, transitions, zone_by_id};

use super::ics::{
    ContentLine, IcsComponent, IcsDateTime, parse_ics_datetime, parse_ics_datetime_raw,
};
use super::model::{
    AttendeeResponse, CALENDAR_VTIMEZONE_YEARS, CalendarEvent, civil_from_days, parse_ymd,
    unix_to_local_parts,
};
use super::write_types::{AlertChoice, EventDraft, EventPatch, EventTiming, RepeatChoice};

/// RFC 5545 recommended maximum content-line length in octets before folding.
const ICS_FOLD_OCTETS: usize = 75;
/// Approximate seconds in one year used to bracket generated `VTIMEZONE` transitions.
const SECONDS_PER_YEAR: i64 = 366 * 86_400;

/// Escapes a string according to RFC 5545 section 3.3.11 (`TEXT` value escaping).
#[must_use]
pub fn escape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Folds a single unfolded RFC 5545 content line to at most 75 octets per physical line using
/// `CRLF + SPACE` without splitting any multi-byte UTF-8 sequence.
#[must_use]
pub fn fold_content_line(line: &str) -> String {
    if line.len() <= ICS_FOLD_OCTETS {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + (line.len() / ICS_FOLD_OCTETS) * 3);
    let mut col_bytes = 0_usize;
    let mut max_bytes = ICS_FOLD_OCTETS;
    for ch in line.chars() {
        let len = ch.len_utf8();
        if col_bytes > 0 && col_bytes + len > max_bytes {
            out.push_str("\r\n ");
            col_bytes = 1;
            max_bytes = ICS_FOLD_OCTETS;
        }
        out.push(ch);
        col_bytes += len;
    }
    out
}

/// Formats a UTC Unix timestamp as RFC 5545 UTC `DATE-TIME` (`YYYYMMDDTHHMMSSZ`).
#[must_use]
pub fn format_ics_utc(unix_s: i64) -> String {
    let (y, m, d, h, min) = unix_to_local_parts(unix_s, None);
    let sec = unix_s.rem_euclid(60);
    format!("{y:04}{m:02}{d:02}T{h:02}{min:02}{sec:02}Z")
}

/// Formats a wall-clock `DATE-TIME` (`YYYYMMDDTHHMMSS`) in `zone` (or UTC if absent).
#[must_use]
pub fn format_ics_local(unix_s: i64, zone: Option<&Zone>) -> String {
    let (y, m, d, h, min) = unix_to_local_parts(unix_s, zone);
    let sec = unix_s.rem_euclid(60);
    format!("{y:04}{m:02}{d:02}T{h:02}{min:02}{sec:02}")
}

/// Formats a `YYYY-MM-DD` date string into RFC 5545 basic `YYYYMMDD`.
#[must_use]
pub fn format_ics_date(ymd: &str) -> String {
    ymd.replace('-', "")
}

/// Serializes one [`ContentLine`] into unfolded RFC 5545 text (`NAME;PARAM=VAL:VALUE`).
#[must_use]
pub fn serialize_content_line(line: &ContentLine) -> String {
    let mut out = String::new();
    out.push_str(&line.name);
    for (key, vals) in &line.params {
        out.push(';');
        out.push_str(key);
        out.push('=');
        for (idx, val) in vals.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let needs_quote = val.contains([':', ';', ',']);
            if needs_quote {
                out.push('"');
                out.push_str(val);
                out.push('"');
            } else {
                out.push_str(val);
            }
        }
    }
    out.push(':');
    out.push_str(&line.value);
    out
}

/// Serializes an [`IcsComponent`] tree into a CRLF-terminated, 75-octet-folded RFC 5545 string.
#[must_use]
pub fn serialize_ics(roots: &[IcsComponent]) -> String {
    let mut out = String::new();
    for root in roots {
        write_component(root, &mut out);
    }
    out
}

fn write_component(comp: &IcsComponent, out: &mut String) {
    out.push_str("BEGIN:");
    out.push_str(&comp.name);
    out.push_str("\r\n");
    for prop in &comp.props {
        let raw = serialize_content_line(prop);
        out.push_str(&fold_content_line(&raw));
        out.push_str("\r\n");
    }
    for child in &comp.children {
        write_component(child, out);
    }
    out.push_str("END:");
    out.push_str(&comp.name);
    out.push_str("\r\n");
}

fn prop(name: &str, value: String) -> ContentLine {
    ContentLine {
        name: name.to_owned(),
        params: Vec::new(),
        value,
    }
}

fn prop_with_params(name: &str, params: Vec<(&str, Vec<String>)>, value: String) -> ContentLine {
    ContentLine {
        name: name.to_owned(),
        params: params.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        value,
    }
}

/// Formats a signed UTC offset in seconds as RFC 5545 `TZOFFSET` (`+HHMM` or `-HHMM`).
#[must_use]
fn format_tz_offset(offset_s: i32) -> String {
    let sign = if offset_s < 0 { '-' } else { '+' };
    let abs = offset_s.unsigned_abs();
    let hours = abs / 3600;
    let mins = (abs % 3600) / 60;
    format!("{sign}{hours:02}{mins:02}")
}

/// Builds a `VTIMEZONE` component for `tzid` covering `[anchor_s - 1 year, anchor_s + 10 years]`
/// from the core's bundled time-zone engine.
#[must_use]
pub fn build_vtimezone(tzid: &str, anchor_s: i64) -> Option<IcsComponent> {
    let zone = zone_by_id(tzid)?;
    let from_s = anchor_s.saturating_sub(SECONDS_PER_YEAR);
    let to_s = anchor_s.saturating_add(SECONDS_PER_YEAR * i64::from(CALENDAR_VTIMEZONE_YEARS));
    let list = transitions(&zone, from_s, to_s);

    let mut children = Vec::new();
    if list.is_empty() {
        let off = offset_at(&zone, from_s).unwrap_or(0);
        let off_str = format_tz_offset(off);
        let start_local = format_ics_local(from_s, Some(&zone));
        children.push(IcsComponent {
            name: "STANDARD".to_owned(),
            props: vec![
                prop("DTSTART", start_local),
                prop("TZOFFSETFROM", off_str.clone()),
                prop("TZOFFSETTO", off_str),
            ],
            children: Vec::new(),
        });
    } else {
        // Group transitions by (is_dst, offset_from_s, offset_to_s) into STANDARD / DAYLIGHT blocks
        // with DTSTART = first onset and RDATEs for subsequent onsets in wall-clock local time
        // relative to TZOFFSETFROM (RFC 5545 section 3.6.5).
        let mut grouped: BTreeMap<(bool, i32, i32), Vec<String>> = BTreeMap::new();
        for tr in list {
            let local_onset = format_wall_with_offset(tr.timestamp_s, tr.offset_from_s);
            grouped
                .entry((tr.is_dst, tr.offset_from_s, tr.offset_to_s))
                .or_default()
                .push(local_onset);
        }
        for ((is_dst, from_off, to_off), onsets) in grouped {
            let Some(first) = onsets.first() else {
                continue;
            };
            let mut props = vec![
                prop("DTSTART", first.clone()),
                prop("TZOFFSETFROM", format_tz_offset(from_off)),
                prop("TZOFFSETTO", format_tz_offset(to_off)),
            ];
            for onset in onsets.iter().skip(1) {
                props.push(prop("RDATE", onset.clone()));
            }
            children.push(IcsComponent {
                name: if is_dst { "DAYLIGHT" } else { "STANDARD" }.to_owned(),
                props,
                children: Vec::new(),
            });
        }
    }

    Some(IcsComponent {
        name: "VTIMEZONE".to_owned(),
        props: vec![prop("TZID", tzid.to_owned())],
        children,
    })
}

fn format_wall_with_offset(unix_s: i64, offset_s: i32) -> String {
    let local_s = unix_s.saturating_add(i64::from(offset_s));
    let days = local_s.div_euclid(86_400);
    let secs_of_day = local_s.rem_euclid(86_400);
    let d = civil_from_days(days);
    let hour = u32::try_from(secs_of_day / 3_600).unwrap_or(0);
    let minute = u32::try_from((secs_of_day % 3_600) / 60).unwrap_or(0);
    let sec = u32::try_from(secs_of_day % 60).unwrap_or(0);
    format!(
        "{:04}{:02}{:02}T{hour:02}{minute:02}{sec:02}",
        d.year, d.month, d.day
    )
}

/// Builds a fresh RFC 5545 `VCALENDAR` document for creating a new iCloud `CalDAV` event.
#[must_use]
pub fn build_new_ics(uid: &str, now_s: i64, account_address: &str, draft: &EventDraft) -> String {
    let is_repeating = draft.repeat.to_rrule().is_some();
    let use_tzid = is_repeating
        && !draft.timing.all_day
        && !draft.timing.local_tz_id.is_empty()
        && zone_by_id(&draft.timing.local_tz_id).is_some();

    let mut vcal_children = Vec::new();
    if use_tzid && let Some(vtz) = build_vtimezone(&draft.timing.local_tz_id, draft.timing.start_s)
    {
        vcal_children.push(vtz);
    }

    let mut vevent_props = vec![
        prop("UID", uid.to_owned()),
        prop("DTSTAMP", format_ics_utc(now_s)),
        prop("SEQUENCE", "0".to_owned()),
    ];
    push_timing_props(&mut vevent_props, &draft.timing, use_tzid);
    vevent_props.push(prop("SUMMARY", escape_ics_text(&draft.title)));
    if !draft.location.is_empty() {
        vevent_props.push(prop("LOCATION", escape_ics_text(&draft.location)));
    }
    if !draft.notes.is_empty() {
        vevent_props.push(prop("DESCRIPTION", escape_ics_text(&draft.notes)));
    }
    if let Some(rrule) = draft.repeat.to_rrule() {
        vevent_props.push(prop("RRULE", rrule.to_owned()));
    }
    if !draft.attendees.is_empty() {
        if !account_address.is_empty() {
            vevent_props.push(prop("ORGANIZER", format!("mailto:{account_address}")));
        }
        for addr in &draft.attendees {
            vevent_props.push(prop_with_params(
                "ATTENDEE",
                vec![
                    ("RSVP", vec!["TRUE".to_owned()]),
                    ("PARTSTAT", vec!["NEEDS-ACTION".to_owned()]),
                ],
                format!("mailto:{addr}"),
            ));
        }
    }

    let mut vevent_children = Vec::new();
    if let AlertChoice::Minutes(mins) = draft.alert {
        vevent_children.push(build_valarm(mins));
    }

    vcal_children.push(IcsComponent {
        name: "VEVENT".to_owned(),
        props: vevent_props,
        children: vevent_children,
    });

    let root = IcsComponent {
        name: "VCALENDAR".to_owned(),
        props: vec![
            prop("VERSION", "2.0".to_owned()),
            prop("PRODID", "-//Flash//Calendar//EN".to_owned()),
        ],
        children: vcal_children,
    };
    serialize_ics(&[root])
}

fn push_timing_props(props: &mut Vec<ContentLine>, timing: &EventTiming, use_tzid: bool) {
    if timing.all_day {
        let start_basic = format_ics_date(&timing.start_date);
        let end_basic = if timing.end_date.is_empty() || timing.end_date <= timing.start_date {
            let next = parse_ymd(&timing.start_date).map_or_else(
                || timing.start_date.clone(),
                |d| {
                    let next_d = civil_from_days(days_from_civil(d.year, d.month, d.day) + 1);
                    format!("{:04}-{:02}-{:02}", next_d.year, next_d.month, next_d.day)
                },
            );
            format_ics_date(&next)
        } else {
            format_ics_date(&timing.end_date)
        };
        props.push(prop_with_params(
            "DTSTART",
            vec![("VALUE", vec!["DATE".to_owned()])],
            start_basic,
        ));
        props.push(prop_with_params(
            "DTEND",
            vec![("VALUE", vec!["DATE".to_owned()])],
            end_basic,
        ));
    } else if use_tzid {
        let zone = zone_by_id(&timing.local_tz_id);
        let tz = timing.local_tz_id.clone();
        props.push(prop_with_params(
            "DTSTART",
            vec![("TZID", vec![tz.clone()])],
            format_ics_local(timing.start_s, zone.as_ref()),
        ));
        props.push(prop_with_params(
            "DTEND",
            vec![("TZID", vec![tz])],
            format_ics_local(timing.end_s.max(timing.start_s), zone.as_ref()),
        ));
    } else {
        props.push(prop("DTSTART", format_ics_utc(timing.start_s)));
        props.push(prop(
            "DTEND",
            format_ics_utc(timing.end_s.max(timing.start_s)),
        ));
    }
}

fn build_valarm(minutes: u32) -> IcsComponent {
    IcsComponent {
        name: "VALARM".to_owned(),
        props: vec![
            prop("ACTION", "DISPLAY".to_owned()),
            prop("TRIGGER", format!("-PT{minutes}M")),
            prop("DESCRIPTION", "Reminder".to_owned()),
        ],
        children: Vec::new(),
    }
}

/// Applies a minimal patch to the master `VEVENT` (no `RECURRENCE-ID`) in `roots`, preserving all
/// untouched lines and unknown `X-` properties.
pub fn edit_ics_master(
    roots: &mut [IcsComponent],
    patch: &EventPatch,
    account_address: &str,
    now_s: i64,
) -> bool {
    let Some(vcal) = roots.iter_mut().find(|c| c.name == "VCALENDAR") else {
        return false;
    };
    let mut needs_vtimezone: Option<(String, i64)> = None;
    let Some(master) = vcal
        .children
        .iter_mut()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())
    else {
        return false;
    };
    let has_rrule_after = match patch.repeat {
        Some(RepeatChoice::Never) => false,
        Some(r) if r.to_rrule().is_some() => true,
        _ => master.prop("RRULE").is_some(),
    };
    if let Some(timing) = &patch.timing
        && has_rrule_after
        && !timing.all_day
        && !timing.local_tz_id.is_empty()
        && zone_by_id(&timing.local_tz_id).is_some()
    {
        needs_vtimezone = Some((timing.local_tz_id.clone(), timing.start_s));
    }
    apply_patch_to_vevent(
        master,
        patch,
        account_address,
        now_s,
        needs_vtimezone.is_some(),
    );
    if let Some((tzid, anchor_s)) = needs_vtimezone {
        ensure_vtimezone_present(vcal, &tzid, anchor_s);
    }
    true
}

/// Applies a minimal patch to one occurrence (`RECURRENCE-ID`) of a recurring `VEVENT`, updating an
/// existing override `VEVENT` or creating one cloned from the master.
pub fn edit_ics_occurrence(
    roots: &mut [IcsComponent],
    target: &CalendarEvent,
    patch: &EventPatch,
    account_address: &str,
    now_s: i64,
) -> bool {
    let Some(vcal) = roots.iter_mut().find(|c| c.name == "VCALENDAR") else {
        return false;
    };
    let master_tz = master_dtstart_tzid(vcal);
    if let Some(existing) = vcal
        .children
        .iter_mut()
        .find(|c| c.name == "VEVENT" && vevent_matches_occurrence(c, target, master_tz.as_deref()))
    {
        apply_patch_to_vevent(existing, patch, account_address, now_s, false);
        return true;
    }
    let Some(master) = vcal
        .children
        .iter()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())
        .cloned()
    else {
        return false;
    };
    let mut override_ev = build_override_from_master(&master, target, master_tz.as_deref());
    apply_patch_to_vevent(&mut override_ev, patch, account_address, now_s, false);
    vcal.children.push(override_ev);
    true
}

/// Deletes a single occurrence of a recurring `VEVENT` by adding an `EXDATE` to the master and
/// removing any matching `RECURRENCE-ID` override.
pub fn delete_ics_occurrence_exdate(
    roots: &mut [IcsComponent],
    target: &CalendarEvent,
    now_s: i64,
) -> bool {
    let Some(vcal) = roots.iter_mut().find(|c| c.name == "VCALENDAR") else {
        return false;
    };
    let master_tz = master_dtstart_tzid(vcal);
    let existing_rec_id = vcal
        .children
        .iter()
        .find(|c| c.name == "VEVENT" && vevent_matches_occurrence(c, target, master_tz.as_deref()))
        .and_then(|c| c.prop("RECURRENCE-ID").cloned());
    vcal.children.retain(|c| {
        !(c.name == "VEVENT" && vevent_matches_occurrence(c, target, master_tz.as_deref()))
    });
    let Some(master) = vcal
        .children
        .iter_mut()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())
    else {
        return false;
    };
    let exdate = if let Some(rec_id) = existing_rec_id {
        ContentLine {
            name: "EXDATE".to_owned(),
            params: rec_id.params,
            value: rec_id.value,
        }
    } else {
        build_exdate_from_target(target, master_tz.as_deref())
    };
    master.props.push(exdate);
    bump_sequence_and_stamp(master, now_s);
    true
}

/// Updates the `PARTSTAT` parameter of the account's own `ATTENDEE` property in the target `VEVENT`.
pub fn update_ics_partstat(
    roots: &mut [IcsComponent],
    target: &CalendarEvent,
    account_address: &str,
    response: AttendeeResponse,
    now_s: i64,
) -> bool {
    let Some(vcal) = roots.iter_mut().find(|c| c.name == "VCALENDAR") else {
        return false;
    };
    let master_tz = master_dtstart_tzid(vcal);
    let partstat = match response {
        AttendeeResponse::Accepted => "ACCEPTED",
        AttendeeResponse::Tentative => "TENTATIVE",
        AttendeeResponse::Declined => "DECLINED",
        AttendeeResponse::NeedsAction => "NEEDS-ACTION",
    };
    let idx = vcal
        .children
        .iter()
        .position(|c| {
            c.name == "VEVENT" && vevent_matches_occurrence(c, target, master_tz.as_deref())
        })
        .or_else(|| {
            vcal.children
                .iter()
                .position(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())
        });
    let Some(idx) = idx else {
        return false;
    };
    let vev = &mut vcal.children[idx];
    let mut updated = false;
    for line in &mut vev.props {
        if !line.name.eq_ignore_ascii_case("ATTENDEE") {
            continue;
        }
        let addr = line
            .value
            .trim()
            .strip_prefix("mailto:")
            .or_else(|| line.value.trim().strip_prefix("MAILTO:"))
            .unwrap_or(line.value.trim());
        if !account_address.is_empty() && addr.eq_ignore_ascii_case(account_address) {
            if let Some((_, vals)) = line
                .params
                .iter_mut()
                .find(|(k, _)| k.eq_ignore_ascii_case("PARTSTAT"))
            {
                *vals = vec![partstat.to_owned()];
            } else {
                line.params
                    .push(("PARTSTAT".to_owned(), vec![partstat.to_owned()]));
            }
            updated = true;
        }
    }
    if updated {
        bump_sequence_and_stamp(vev, now_s);
    }
    updated
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OccurrenceKey {
    Date(CivilDate),
    DateTime(i64),
}

fn master_dtstart_tzid(vcal: &IcsComponent) -> Option<String> {
    vcal.children
        .iter()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())
        .and_then(|m| m.prop("DTSTART"))
        .and_then(|dt| dt.param("TZID"))
        .map(str::to_owned)
}

fn target_recurrence_token(target: &CalendarEvent) -> Option<&str> {
    target
        .instance_id
        .rsplit_once('#')
        .map(|(_, tok)| tok.trim())
        .filter(|tok| !tok.is_empty())
}

fn resolve_occurrence_key(
    target: &CalendarEvent,
    master_tz: Option<&str>,
) -> Option<OccurrenceKey> {
    if let Some(tok) = target_recurrence_token(target) {
        if let Some(parsed) = parse_ics_datetime_raw(tok, None, master_tz) {
            return Some(match parsed {
                IcsDateTime::Date(d) => OccurrenceKey::Date(d),
                IcsDateTime::DateTime { unix_s, .. } => OccurrenceKey::DateTime(unix_s),
            });
        }
        if let Some(d) = parse_ymd(tok) {
            return Some(OccurrenceKey::Date(d));
        }
        if let Ok(unix_s) = tok.parse::<i64>() {
            return Some(OccurrenceKey::DateTime(unix_s));
        }
    }
    if target.all_day {
        parse_ymd(&target.start_date).map(OccurrenceKey::Date)
    } else {
        Some(OccurrenceKey::DateTime(target.start_s))
    }
}

fn build_exdate_from_target(target: &CalendarEvent, master_tz: Option<&str>) -> ContentLine {
    match resolve_occurrence_key(target, master_tz) {
        Some(OccurrenceKey::Date(d)) => prop_with_params(
            "EXDATE",
            vec![("VALUE", vec!["DATE".to_owned()])],
            format!("{:04}{:02}{:02}", d.year, d.month, d.day),
        ),
        Some(OccurrenceKey::DateTime(unix_s)) => prop("EXDATE", format_ics_utc(unix_s)),
        None if target.all_day => prop_with_params(
            "EXDATE",
            vec![("VALUE", vec!["DATE".to_owned()])],
            format_ics_date(&target.start_date),
        ),
        None => prop("EXDATE", format_ics_utc(target.start_s)),
    }
}

fn vevent_matches_occurrence(
    vev: &IcsComponent,
    target: &CalendarEvent,
    master_tz: Option<&str>,
) -> bool {
    let Some(rec_id) = vev.prop("RECURRENCE-ID") else {
        return false;
    };
    if let Some(tok) = target_recurrence_token(target)
        && rec_id.value.trim().eq_ignore_ascii_case(tok)
    {
        return true;
    }
    let Some(target_key) = resolve_occurrence_key(target, master_tz) else {
        return false;
    };
    match (parse_ics_datetime(rec_id, master_tz), target_key) {
        (Some(IcsDateTime::Date(d)), OccurrenceKey::Date(td)) => d == td,
        (Some(IcsDateTime::DateTime { unix_s, .. }), OccurrenceKey::DateTime(ts)) => unix_s == ts,
        _ => false,
    }
}

fn build_override_from_master(
    master: &IcsComponent,
    target: &CalendarEvent,
    master_tz: Option<&str>,
) -> IcsComponent {
    let mut props: Vec<ContentLine> = master
        .props
        .iter()
        .filter(|p| {
            !matches!(
                p.name.as_str(),
                "RRULE" | "RDATE" | "EXDATE" | "RECURRENCE-ID" | "DTSTART" | "DTEND" | "DURATION"
            )
        })
        .cloned()
        .collect();
    match resolve_occurrence_key(target, master_tz) {
        Some(OccurrenceKey::Date(d)) => {
            props.push(prop_with_params(
                "RECURRENCE-ID",
                vec![("VALUE", vec!["DATE".to_owned()])],
                format!("{:04}{:02}{:02}", d.year, d.month, d.day),
            ));
        }
        Some(OccurrenceKey::DateTime(unix_s)) => {
            props.push(prop("RECURRENCE-ID", format_ics_utc(unix_s)));
        }
        None if target.all_day => {
            props.push(prop_with_params(
                "RECURRENCE-ID",
                vec![("VALUE", vec!["DATE".to_owned()])],
                format_ics_date(&target.start_date),
            ));
        }
        None => {
            props.push(prop("RECURRENCE-ID", format_ics_utc(target.start_s)));
        }
    }
    if target.all_day {
        let start_basic = format_ics_date(&target.start_date);
        let end_basic = format_ics_date(&target.end_date);
        props.push(prop_with_params(
            "DTSTART",
            vec![("VALUE", vec!["DATE".to_owned()])],
            start_basic,
        ));
        props.push(prop_with_params(
            "DTEND",
            vec![("VALUE", vec!["DATE".to_owned()])],
            end_basic,
        ));
    } else {
        props.push(prop("DTSTART", format_ics_utc(target.start_s)));
        props.push(prop("DTEND", format_ics_utc(target.end_s)));
    }
    IcsComponent {
        name: "VEVENT".to_owned(),
        props,
        children: master.children.clone(),
    }
}

fn apply_patch_to_vevent(
    vev: &mut IcsComponent,
    patch: &EventPatch,
    account_address: &str,
    now_s: i64,
    use_tzid: bool,
) {
    if let Some(title) = &patch.title {
        replace_or_insert_prop(vev, prop("SUMMARY", escape_ics_text(title)));
    }
    if let Some(timing) = &patch.timing {
        vev.props
            .retain(|p| !matches!(p.name.as_str(), "DTSTART" | "DTEND" | "DURATION"));
        push_timing_props(&mut vev.props, timing, use_tzid);
    }
    if let Some(location) = &patch.location {
        if location.is_empty() {
            vev.props.retain(|p| p.name != "LOCATION");
        } else {
            replace_or_insert_prop(vev, prop("LOCATION", escape_ics_text(location)));
        }
    }
    if let Some(notes) = &patch.notes {
        if notes.is_empty() {
            vev.props.retain(|p| p.name != "DESCRIPTION");
        } else {
            replace_or_insert_prop(vev, prop("DESCRIPTION", escape_ics_text(notes)));
        }
    }
    if let Some(repeat) = patch.repeat {
        match repeat {
            RepeatChoice::Custom => {}
            RepeatChoice::Never => {
                vev.props.retain(|p| p.name != "RRULE");
            }
            other => {
                if let Some(rrule) = other.to_rrule() {
                    replace_or_insert_prop(vev, prop("RRULE", rrule.to_owned()));
                }
            }
        }
    }
    if let Some(alert) = patch.alert {
        match alert {
            AlertChoice::Default => {}
            AlertChoice::None => {
                vev.children.retain(|c| c.name != "VALARM");
            }
            AlertChoice::Minutes(mins) => {
                vev.children.retain(|c| c.name != "VALARM");
                vev.children.push(build_valarm(mins));
            }
        }
    }
    if let Some(attendees) = &patch.attendees {
        vev.props.retain(|p| p.name != "ATTENDEE");
        if !attendees.is_empty() && vev.prop("ORGANIZER").is_none() && !account_address.is_empty() {
            vev.props
                .push(prop("ORGANIZER", format!("mailto:{account_address}")));
        }
        for addr in attendees {
            vev.props.push(prop_with_params(
                "ATTENDEE",
                vec![
                    ("RSVP", vec!["TRUE".to_owned()]),
                    ("PARTSTAT", vec!["NEEDS-ACTION".to_owned()]),
                ],
                format!("mailto:{addr}"),
            ));
        }
    }
    bump_sequence_and_stamp(vev, now_s);
}

fn replace_or_insert_prop(vev: &mut IcsComponent, new_line: ContentLine) {
    if let Some(existing) = vev.props.iter_mut().find(|p| p.name == new_line.name) {
        *existing = new_line;
    } else {
        vev.props.push(new_line);
    }
}

fn bump_sequence_and_stamp(vev: &mut IcsComponent, now_s: i64) {
    let next_seq = vev
        .prop("SEQUENCE")
        .and_then(|p| p.value.trim().parse::<u32>().ok())
        .map_or(1, |n| n.saturating_add(1));
    replace_or_insert_prop(vev, prop("SEQUENCE", next_seq.to_string()));
    let stamp = format_ics_utc(now_s);
    replace_or_insert_prop(vev, prop("DTSTAMP", stamp.clone()));
    replace_or_insert_prop(vev, prop("LAST-MODIFIED", stamp));
}

fn ensure_vtimezone_present(vcal: &mut IcsComponent, tzid: &str, anchor_s: i64) {
    let exists = vcal.children.iter().any(|c| {
        c.name == "VTIMEZONE"
            && c.prop("TZID")
                .is_some_and(|p| p.value.trim().eq_ignore_ascii_case(tzid))
    });
    if !exists && let Some(vtz) = build_vtimezone(tzid, anchor_s) {
        vcal.children.insert(0, vtz);
    }
}
