//! Apple iCloud `CalDAV` client, `WebDAV` XML mappers, and iCalendar event builder.
//!
//! Uses RFC 7617 HTTP Basic authentication (UTF-8 + Base64) with an app-specific password stored
//! in the OS keychain, `WebDAV` `PROPFIND` discovery (`current-user-principal` -> `calendar-home-set`
//! -> `Depth: 1` calendars), `getctag` short-circuiting, and `REPORT` `calendar-query` with
//! `CALDAV:expand` plus an own RFC 5545 `RRULE` fallback expander when unexpanded repeats arrive.

use std::collections::HashSet;

use crate::clock::{CivilDate, days_from_civil};
use crate::xml::{self, Element};

use super::caldav_vevent::{
    collect_date_list, collect_timed_list, compute_all_day_span, compute_timed_duration,
    extract_vevent_attendees, strip_mailto,
};
use super::ics::{IcsComponent, IcsDateTime, parse_ics, parse_ics_datetime};
use super::ics_write::format_ics_utc;
use super::join_link::extract_join_link;
use super::model::{
    AttendeeResponse, CALENDAR_EVENT_FLAG_ALL_DAY, CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
    CALENDAR_EVENT_FLAG_INVITATION, CALENDAR_EVENT_FLAG_ORGANIZER, CALENDAR_EVENT_FLAG_READ_ONLY,
    CALENDAR_EVENT_FLAG_RECURRING, CALENDAR_EVENTS_PER_SOURCE, CALENDAR_NOTES_BYTES,
    CALENDAR_REPLY_BYTES, CALENDAR_SOURCES_PER_ACCOUNT, CALENDAR_TITLE_BYTES, CalendarAttendee,
    CalendarEvent, CalendarProvider, CalendarReason, EventFlagBuilder, calendar_item_key,
    civil_from_days, finalize_event_search_fields, format_ymd, normalize_color_hex, sanitize_text,
};
use super::rrule::{expand_all_day_rrule, expand_timed_rrule, parse_rrule};
use super::transport::{CalendarTransport, ICLOUD_CALDAV_HOST, is_allowed_provider_url};

const NS_DAV: &str = "DAV:";
const NS_CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const NS_CS: &str = "http://calendarserver.org/ns/";
const NS_ICAL: &str = "http://apple.com/ns/ical/";

const PROPFIND_PRINCIPAL_BODY: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop><d:current-user-principal/></d:prop>
</d:propfind>"#;

const PROPFIND_HOME_BODY: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><c:calendar-home-set/></d:prop>
</d:propfind>"#;

const PROPFIND_CALENDARS_BODY: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/">
  <d:prop>
    <d:displayname/>
    <d:resourcetype/>
    <c:supported-calendar-component-set/>
    <d:current-user-privilege-set/>
    <cs:getctag/>
    <ic:calendar-color/>
  </d:prop>
</d:propfind>"#;

/// Remote iCloud calendar collection returned by `CalDAV` discovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalDavCalendar {
    /// Absolute HTTPS URL to the calendar collection.
    pub href_url: String,
    pub name: String,
    pub color_hex: String,
    pub writable: bool,
    pub ctag: String,
}

/// Failure from an iCloud `CalDAV` operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalDavError {
    /// HTTP 401 Unauthorized (wrong or revoked app-specific password).
    Unauthorized,
    /// HTTP 404/403/301 on a cached home URL (caller should re-discover once).
    StaleHome,
    /// HTTP 429 or 503 with optional `Retry-After` seconds.
    RateLimited(Option<u64>),
    /// Classified network or server error.
    Reason(CalendarReason),
}

/// Builds an RFC 7617 `Authorization: Basic <base64(user:password)>` header value.
#[must_use]
pub fn basic_auth_header(user: &str, password: &str) -> String {
    let mut raw = Vec::with_capacity(user.len() + 1 + password.len());
    raw.extend_from_slice(user.as_bytes());
    raw.push(b':');
    raw.extend_from_slice(password.as_bytes());
    format!("Basic {}", encode_base64(&raw))
}

/// Discovers the iCloud principal URL and calendar-home-set URL using Basic credentials.
pub fn discover_home(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
) -> Result<(String, String), CalDavError> {
    let auth = basic_auth_header(user, password);
    let root_url = format!("https://{ICLOUD_CALDAV_HOST}/");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Depth", "0"),
        ("Content-Type", "application/xml; charset=utf-8"),
    ];
    let p_reply = transport
        .webdav(
            CalendarProvider::Icloud,
            "PROPFIND",
            &root_url,
            &headers,
            PROPFIND_PRINCIPAL_BODY,
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| CalDavError::Reason(e.reason))?;
    check_caldav_status(p_reply.status, p_reply.header("retry-after"))?;

    let p_xml = std::str::from_utf8(&p_reply.body)
        .map_err(|_| CalDavError::Reason(CalendarReason::Server))?;
    let principal_href =
        extract_principal_href(p_xml).ok_or(CalDavError::Reason(CalendarReason::Server))?;
    let principal_url = resolve_dav_url(&root_url, &principal_href)
        .filter(|u| is_allowed_provider_url(CalendarProvider::Icloud, u))
        .ok_or(CalDavError::Reason(CalendarReason::Server))?;

    let h_reply = transport
        .webdav(
            CalendarProvider::Icloud,
            "PROPFIND",
            &principal_url,
            &headers,
            PROPFIND_HOME_BODY,
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| CalDavError::Reason(e.reason))?;
    check_caldav_status(h_reply.status, h_reply.header("retry-after"))?;

    let h_xml = std::str::from_utf8(&h_reply.body)
        .map_err(|_| CalDavError::Reason(CalendarReason::Server))?;
    let home_href =
        extract_home_set_href(h_xml).ok_or(CalDavError::Reason(CalendarReason::Server))?;
    let home_url = resolve_dav_url(&principal_url, &home_href)
        .filter(|u| is_allowed_provider_url(CalendarProvider::Icloud, u))
        .ok_or(CalDavError::Reason(CalendarReason::Server))?;

    Ok((principal_url, home_url))
}

/// Lists `VEVENT`-capable calendars under `home_url` (skipping `VTODO`-only Reminders lists).
pub fn fetch_calendars(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    home_url: &str,
) -> Result<Vec<RemoteCalDavCalendar>, CalDavError> {
    if !is_allowed_provider_url(CalendarProvider::Icloud, home_url) {
        return Err(CalDavError::Reason(CalendarReason::Server));
    }
    let auth = basic_auth_header(user, password);
    let headers = [
        ("Authorization", auth.as_str()),
        ("Depth", "1"),
        ("Content-Type", "application/xml; charset=utf-8"),
    ];
    let reply = transport
        .webdav(
            CalendarProvider::Icloud,
            "PROPFIND",
            home_url,
            &headers,
            PROPFIND_CALENDARS_BODY,
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| {
            if e.is_redirect {
                CalDavError::StaleHome
            } else {
                CalDavError::Reason(e.reason)
            }
        })?;
    if matches!(reply.status, 301 | 302 | 307 | 308 | 403 | 404) {
        return Err(CalDavError::StaleHome);
    }
    check_caldav_status(reply.status, reply.header("retry-after"))?;

    let xml_str = std::str::from_utf8(&reply.body)
        .map_err(|_| CalDavError::Reason(CalendarReason::Server))?;
    parse_calendars_multistatus(home_url, xml_str)
        .ok_or(CalDavError::Reason(CalendarReason::Server))
}

/// Context needed to map `CalDAV` events into normalized [`CalendarEvent`] rows.
pub struct CalDavSourceContext<'a> {
    pub account_id: u64,
    pub account_address: &'a str,
    pub calendar_id: u64,
    pub calendar_url: &'a str,
    pub calendar_name: &'a str,
    pub color_hex: &'a str,
    pub writable: bool,
}

/// Result of querying one `CalDAV` calendar's events.
pub struct CalDavEventsResult {
    pub events: Vec<CalendarEvent>,
    pub expand_ignored: bool,
    pub skipped_resources: usize,
    pub truncated: bool,
}

/// Sends a `CalDAV` `REPORT` `calendar-query` with `CALDAV:expand` over `[window_start_s, window_end_s)`.
///
/// If the server ignores `expand` and returns an unexpanded `RRULE`, falls back to the built-in
/// RRULE expander so recurring events still appear accurately across the 14-day window.
pub fn fetch_calendar_events(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    ctx: &CalDavSourceContext<'_>,
    window_start_s: i64,
    window_end_s: i64,
) -> Result<CalDavEventsResult, CalDavError> {
    if !is_allowed_provider_url(CalendarProvider::Icloud, ctx.calendar_url) {
        return Err(CalDavError::Reason(CalendarReason::Server));
    }
    let auth = basic_auth_header(user, password);
    let headers = [
        ("Authorization", auth.as_str()),
        ("Depth", "1"),
        ("Content-Type", "application/xml; charset=utf-8"),
    ];
    let start_utc = format_ics_utc(window_start_s);
    let end_utc = format_ics_utc(window_end_s);
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data>
      <c:expand start="{start_utc}" end="{end_utc}"/>
    </c:calendar-data>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VEVENT">
        <c:time-range start="{start_utc}" end="{end_utc}"/>
      </c:comp-filter>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#
    );
    let reply = transport
        .webdav(
            CalendarProvider::Icloud,
            "REPORT",
            ctx.calendar_url,
            &headers,
            body.as_bytes(),
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| CalDavError::Reason(e.reason))?;
    check_caldav_status(reply.status, reply.header("retry-after"))?;

    let xml_str = std::str::from_utf8(&reply.body)
        .map_err(|_| CalDavError::Reason(CalendarReason::Server))?;
    parse_events_multistatus(ctx, xml_str, window_start_s, window_end_s)
        .ok_or(CalDavError::Reason(CalendarReason::Server))
}

fn check_caldav_status(status: u16, retry_after: Option<&str>) -> Result<(), CalDavError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(CalDavError::Unauthorized),
        429 | 503 => {
            let delay = retry_after.and_then(|s| s.trim().parse::<u64>().ok());
            Err(CalDavError::RateLimited(delay))
        }
        _ => Err(CalDavError::Reason(CalendarReason::Server)),
    }
}

/// Extracts `DAV:current-user-principal / DAV:href` from a `WebDAV` multistatus document.
#[must_use]
pub fn extract_principal_href(xml_text: &str) -> Option<String> {
    let root = xml::parse(xml_text).ok()?;
    for resp in root.children_ns(NS_DAV, "response") {
        for propstat in resp.children_ns(NS_DAV, "propstat") {
            if !propstat_is_ok(propstat) {
                continue;
            }
            if let Some(prop) = propstat.child_ns(NS_DAV, "prop")
                && let Some(cup) = prop.child_ns(NS_DAV, "current-user-principal")
                && let Some(href) = cup.child_ns(NS_DAV, "href")
            {
                let trimmed = href.text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    None
}

/// Extracts `CALDAV:calendar-home-set / DAV:href` from a `WebDAV` multistatus document.
#[must_use]
pub fn extract_home_set_href(xml_text: &str) -> Option<String> {
    let root = xml::parse(xml_text).ok()?;
    for resp in root.children_ns(NS_DAV, "response") {
        for propstat in resp.children_ns(NS_DAV, "propstat") {
            if !propstat_is_ok(propstat) {
                continue;
            }
            if let Some(prop) = propstat.child_ns(NS_DAV, "prop")
                && let Some(home) = prop.child_ns(NS_CALDAV, "calendar-home-set")
                && let Some(href) = home.child_ns(NS_DAV, "href")
            {
                let trimmed = href.text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    None
}

/// Parses a `Depth: 1` `CalDAV` home multistatus into `VEVENT`-capable calendars.
#[must_use]
pub fn parse_calendars_multistatus(
    home_url: &str,
    xml_text: &str,
) -> Option<Vec<RemoteCalDavCalendar>> {
    let root = xml::parse(xml_text).ok()?;
    if !root.is_ns(NS_DAV, "multistatus") {
        return None;
    }
    let mut out = Vec::new();
    for resp in root.children_ns(NS_DAV, "response") {
        if out.len() >= CALENDAR_SOURCES_PER_ACCOUNT {
            break;
        }
        let Some(href_el) = resp.child_ns(NS_DAV, "href") else {
            continue;
        };
        let Some(cal_url) = resolve_dav_url(home_url, href_el.text.trim()) else {
            continue;
        };
        if !is_allowed_provider_url(CalendarProvider::Icloud, &cal_url) {
            continue;
        }
        let Some(prop) = ok_prop(resp) else {
            continue;
        };
        let is_calendar = prop
            .child_ns(NS_DAV, "resourcetype")
            .is_some_and(|rt| rt.child_ns(NS_CALDAV, "calendar").is_some());
        if !is_calendar {
            continue;
        }
        // Skip VTODO-only Reminders collections.
        let supports_vevent = prop
            .child_ns(NS_CALDAV, "supported-calendar-component-set")
            .is_none_or(|set| {
                let comps: Vec<_> = set.children_ns(NS_CALDAV, "comp").collect();
                comps.is_empty()
                    || comps.iter().any(|c| {
                        c.attr("name")
                            .is_some_and(|n| n.eq_ignore_ascii_case("VEVENT"))
                    })
            });
        if !supports_vevent {
            continue;
        }
        let name = prop
            .child_ns(NS_DAV, "displayname")
            .map(|e| sanitize_text(&e.text, CALENDAR_TITLE_BYTES))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "iCloud".to_owned());
        let color_hex = prop
            .child_ns(NS_ICAL, "calendar-color")
            .map_or_default(|e| normalize_color_hex(&e.text));
        let ctag = prop
            .child_ns(NS_CS, "getctag")
            .map_or_default(|e| e.text.trim().to_owned());
        let writable = prop
            .child_ns(NS_DAV, "current-user-privilege-set")
            .is_none_or(has_write_privilege);
        out.push(RemoteCalDavCalendar {
            href_url: cal_url,
            name,
            color_hex,
            writable,
            ctag,
        });
    }
    Some(out)
}

/// Parses a `CalDAV` `REPORT` multistatus response into normalized [`CalendarEvent`] rows.
#[must_use]
pub fn parse_events_multistatus(
    ctx: &CalDavSourceContext<'_>,
    xml_text: &str,
    window_start_s: i64,
    window_end_s: i64,
) -> Option<CalDavEventsResult> {
    let root = xml::parse(xml_text).ok()?;
    if !root.is_ns(NS_DAV, "multistatus") {
        return None;
    }
    let mut events = Vec::new();
    let mut expand_ignored = false;
    let mut skipped_resources = 0_usize;
    let mut truncated = false;

    for resp in root.children_ns(NS_DAV, "response") {
        if events.len() >= CALENDAR_EVENTS_PER_SOURCE {
            truncated = true;
            break;
        }
        let href = resp
            .child_ns(NS_DAV, "href")
            .map_or_default(|e| e.text.trim().to_owned());
        let Some(prop) = ok_prop(resp) else {
            continue;
        };
        let etag = prop
            .child_ns(NS_DAV, "getetag")
            .map_or_default(|e| e.text.trim().to_owned());
        let Some(cal_data) = prop.child_ns(NS_CALDAV, "calendar-data") else {
            continue;
        };
        let Ok(roots) = parse_ics(cal_data.text.as_bytes()) else {
            skipped_resources += 1;
            continue;
        };
        let mut vevents = Vec::new();
        for r in &roots {
            if r.name == "VCALENDAR" {
                for ch in &r.children {
                    if ch.name == "VEVENT" {
                        vevents.push(ch);
                    }
                }
            }
        }
        if vevents.is_empty() {
            continue;
        }
        let (mapped, saw_unexpanded) =
            map_vevent_resource(ctx, &vevents, &href, &etag, window_start_s, window_end_s);
        if saw_unexpanded {
            expand_ignored = true;
        }
        for ev in mapped {
            if events.len() >= CALENDAR_EVENTS_PER_SOURCE {
                truncated = true;
                break;
            }
            events.push(ev);
        }
    }

    Some(CalDavEventsResult {
        events,
        expand_ignored,
        skipped_resources,
        truncated,
    })
}

/// Maps all `VEVENT` components from one `.ics` resource into normalized [`CalendarEvent`] rows,
/// expanding any unexpanded `RRULE` over `[window_start_s, window_end_s)` while honouring
/// `EXDATE`, `RDATE`, and `RECURRENCE-ID` overrides.
pub fn map_vevent_resource(
    ctx: &CalDavSourceContext<'_>,
    vevents: &[&IcsComponent],
    href: &str,
    etag: &str,
    window_start_s: i64,
    window_end_s: i64,
) -> (Vec<CalendarEvent>, bool) {
    let mut out = Vec::new();
    let mut saw_unexpanded = false;

    // Collect override recurrence-ids first so RRULE expansion skips overridden occurrences.
    let mut override_timed: HashSet<i64> = HashSet::new();
    let mut override_dates: HashSet<CivilDate> = HashSet::new();
    for vev in vevents {
        if let Some(rec_line) = vev.prop("RECURRENCE-ID")
            && let Some(dt) = parse_ics_datetime(rec_line, None)
        {
            match dt {
                IcsDateTime::Date(d) => {
                    override_dates.insert(d);
                }
                IcsDateTime::DateTime { unix_s, .. } => {
                    override_timed.insert(unix_s);
                }
            }
        }
    }

    for vev in vevents {
        if vev
            .prop("STATUS")
            .is_some_and(|p| p.value.trim().eq_ignore_ascii_case("CANCELLED"))
        {
            continue;
        }
        let Some(dtstart_line) = vev.prop("DTSTART") else {
            continue;
        };
        let Some(start_dt) = parse_ics_datetime(dtstart_line, None) else {
            continue;
        };

        if let Some(rrule_line) = vev.prop("RRULE") {
            saw_unexpanded = true;
            if let Some(rrule) = parse_rrule(&rrule_line.value) {
                let expanded = expand_vevent_with_rrule(
                    ctx,
                    vev,
                    &start_dt,
                    &rrule,
                    href,
                    etag,
                    window_start_s,
                    window_end_s,
                    &override_timed,
                    &override_dates,
                );
                out.extend(expanded);
                continue;
            }
        }

        let built = build_single_vevent(ctx, vev, &start_dt, None, href, etag, false);
        if caldav_event_overlaps_window(&built, window_start_s, window_end_s) {
            out.push(built);
        }
    }
    (out, saw_unexpanded)
}

fn caldav_event_overlaps_window(
    ev: &CalendarEvent,
    window_start_s: i64,
    window_end_s: i64,
) -> bool {
    if ev.all_day {
        let win_start = format_ymd(civil_from_days(window_start_s.div_euclid(86_400)));
        let win_end = format_ymd(civil_from_days(window_end_s.div_euclid(86_400) + 1));
        if ev.start_date.is_empty() || ev.start_date >= win_end {
            return false;
        }
        if ev.end_date > ev.start_date {
            ev.end_date > win_start
        } else {
            ev.start_date >= win_start
        }
    } else {
        if ev.start_s >= window_end_s {
            return false;
        }
        if ev.end_s > ev.start_s {
            ev.end_s > window_start_s
        } else {
            ev.start_s >= window_start_s
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal RRULE expansion helper receives parsed resource state directly"
)]
fn expand_vevent_with_rrule(
    ctx: &CalDavSourceContext<'_>,
    vev: &IcsComponent,
    start_dt: &IcsDateTime,
    rrule: &super::rrule::RRule,
    href: &str,
    etag: &str,
    window_start_s: i64,
    window_end_s: i64,
    override_timed: &HashSet<i64>,
    override_dates: &HashSet<CivilDate>,
) -> Vec<CalendarEvent> {
    let mut out = Vec::new();
    match start_dt {
        IcsDateTime::DateTime { unix_s, tzid, .. } => {
            let exdates = collect_timed_list(vev, "EXDATE");
            let rdates: Vec<i64> = collect_timed_list(vev, "RDATE").into_iter().collect();
            let duration_s = compute_timed_duration(vev, *unix_s);
            let starts = expand_timed_rrule(
                rrule,
                *unix_s,
                tzid.as_deref(),
                window_start_s,
                window_end_s,
                &exdates,
                &rdates,
                override_timed,
            );
            for inst_start in starts {
                let dt = IcsDateTime::DateTime {
                    unix_s: inst_start,
                    tzid: tzid.clone(),
                    is_utc: true,
                };
                out.push(build_single_vevent(
                    ctx,
                    vev,
                    &dt,
                    Some((inst_start + duration_s, None)),
                    href,
                    etag,
                    true,
                ));
            }
        }
        IcsDateTime::Date(start_date) => {
            let exdates = collect_date_list(vev, "EXDATE");
            let span_days = compute_all_day_span(vev, *start_date);
            let win_start = civil_from_days(window_start_s.div_euclid(86_400));
            let win_end = civil_from_days(window_end_s.div_euclid(86_400) + 1);
            let starts = expand_all_day_rrule(
                rrule,
                *start_date,
                win_start,
                win_end,
                &exdates,
                override_dates,
            );
            for inst_date in starts {
                let end_d = civil_from_days(
                    days_from_civil(inst_date.year, inst_date.month, inst_date.day) + span_days,
                );
                let dt = IcsDateTime::Date(inst_date);
                out.push(build_single_vevent(
                    ctx,
                    vev,
                    &dt,
                    Some((0, Some(end_d))),
                    href,
                    etag,
                    true,
                ));
            }
        }
    }
    out
}

fn build_single_vevent(
    ctx: &CalDavSourceContext<'_>,
    vev: &IcsComponent,
    start_dt: &IcsDateTime,
    override_end: Option<(i64, Option<CivilDate>)>,
    href: &str,
    etag: &str,
    from_rrule: bool,
) -> CalendarEvent {
    let uid = vev
        .prop("UID")
        .map(|p| p.value.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| href.to_owned());
    let (all_day, start_s, end_s, start_date, end_date, suffix) =
        resolve_vevent_times(vev, start_dt, override_end);
    let rec_id = vev.prop("RECURRENCE-ID").map(|p| p.value.trim());
    let is_recurring = from_rrule || rec_id.is_some();
    let instance_id = if let Some(rid) = rec_id {
        format!("{href}#{rid}")
    } else if from_rrule {
        format!("{href}#{suffix}")
    } else {
        format!("{href}#{uid}")
    };

    let raw_title = vev
        .prop("SUMMARY")
        .map_or_default(super::ics::ContentLine::unescaped_text);
    let clean_title = sanitize_text(&raw_title, CALENDAR_TITLE_BYTES);
    let title = if clean_title.is_empty() {
        "Untitled event".to_owned()
    } else {
        clean_title
    };
    let location = vev
        .prop("LOCATION")
        .map_or_default(|p| sanitize_text(&p.unescaped_text(), CALENDAR_TITLE_BYTES));
    let notes = vev
        .prop("DESCRIPTION")
        .map_or_default(|p| sanitize_text(&p.unescaped_text(), CALENDAR_NOTES_BYTES));
    let event_url = vev
        .prop("URL")
        .map_or_default(|p| p.value.trim().to_owned());
    let conference_url = vev
        .props_named("CONFERENCE")
        .find(|p| {
            p.param("FEATURE")
                .is_none_or(|f| f.eq_ignore_ascii_case("VIDEO"))
        })
        .map(|p| p.value.trim());
    let join_url =
        extract_join_link(conference_url, &location, &event_url, &notes).map_or_default(|(u, _)| u);

    let (attendees, response) = extract_vevent_attendees(vev, ctx.account_address);
    let flags = vevent_flags(ctx, vev, &attendees, response, all_day, is_recurring);

    let mut ev = CalendarEvent {
        account_id: ctx.account_id,
        provider: CalendarProvider::Icloud,
        calendar_id: ctx.calendar_id,
        calendar_name: ctx.calendar_name.to_owned(),
        color_hex: ctx.color_hex.to_owned(),
        account_address: ctx.account_address.to_owned(),
        item_key: calendar_item_key(ctx.account_id, ctx.calendar_id, &instance_id),
        instance_id,
        series_id: if is_recurring { uid } else { String::new() },
        start_s,
        end_s,
        start_date,
        end_date,
        all_day,
        title,
        folded_title: String::new(),
        location,
        folded_meta: String::new(),
        notes,
        join_url,
        web_url: String::new(),
        flags,
        response,
        href: href.to_owned(),
        etag: etag.to_owned(),
        attendees,
    };
    finalize_event_search_fields(&mut ev);
    ev
}

fn vevent_flags(
    ctx: &CalDavSourceContext<'_>,
    vev: &IcsComponent,
    attendees: &[CalendarAttendee],
    response: AttendeeResponse,
    all_day: bool,
    is_recurring: bool,
) -> u32 {
    let organizer_addr = vev
        .prop("ORGANIZER")
        .map(|p| strip_mailto(&p.value))
        .filter(|a| !a.is_empty());
    let is_organizer = organizer_addr.is_some_and(|addr| {
        !ctx.account_address.is_empty() && addr.eq_ignore_ascii_case(ctx.account_address)
    });
    let has_external_organizer = organizer_addr.is_some_and(|addr| {
        ctx.account_address.is_empty() || !addr.eq_ignore_ascii_case(ctx.account_address)
    });
    let has_other_attendees = attendees.iter().any(|a| {
        ctx.account_address.is_empty() || !a.address.eq_ignore_ascii_case(ctx.account_address)
    });
    let is_invitation = !is_organizer && (!attendees.is_empty() || has_external_organizer);
    EventFlagBuilder::new()
        .with(CALENDAR_EVENT_FLAG_ALL_DAY, all_day)
        .with(CALENDAR_EVENT_FLAG_RECURRING, is_recurring)
        .with(CALENDAR_EVENT_FLAG_ORGANIZER, is_organizer)
        .with(CALENDAR_EVENT_FLAG_READ_ONLY, !ctx.writable)
        .with(CALENDAR_EVENT_FLAG_HAS_ATTENDEES, has_other_attendees)
        .with(CALENDAR_EVENT_FLAG_INVITATION, is_invitation)
        .with_response(response)
        .build()
}

fn resolve_vevent_times(
    vev: &IcsComponent,
    start_dt: &IcsDateTime,
    override_end: Option<(i64, Option<CivilDate>)>,
) -> (bool, i64, i64, String, String, String) {
    match start_dt {
        IcsDateTime::Date(sd) => {
            let end_d = override_end.and_then(|(_, ed)| ed).unwrap_or_else(|| {
                let span = compute_all_day_span(vev, *sd);
                civil_from_days(days_from_civil(sd.year, sd.month, sd.day) + span)
            });
            let sd_str = format_ymd(*sd);
            let ed_str = format_ymd(end_d);
            (true, 0, 0, sd_str.clone(), ed_str, sd_str)
        }
        IcsDateTime::DateTime { unix_s, .. } => {
            let end_s = override_end.map_or_else(
                || *unix_s + compute_timed_duration(vev, *unix_s),
                |(es, _)| es,
            );
            (
                false,
                *unix_s,
                end_s.max(*unix_s),
                String::new(),
                String::new(),
                unix_s.to_string(),
            )
        }
    }
}

fn propstat_is_ok(propstat: &Element) -> bool {
    propstat
        .child_ns(NS_DAV, "status")
        .is_none_or(|s| s.text.contains(" 200 "))
}

fn ok_prop(resp: &Element) -> Option<&Element> {
    resp.children_ns(NS_DAV, "propstat")
        .find(|ps| propstat_is_ok(ps))
        .and_then(|ps| ps.child_ns(NS_DAV, "prop"))
}

fn has_write_privilege(priv_set: &Element) -> bool {
    for priv_el in priv_set.children_ns(NS_DAV, "privilege") {
        if priv_el.child_ns(NS_DAV, "write").is_some()
            || priv_el.child_ns(NS_DAV, "write-content").is_some()
            || priv_el.child_ns(NS_DAV, "all").is_some()
        {
            return true;
        }
    }
    false
}

/// Resolves a `WebDAV` `href` (absolute HTTPS URL or root-relative path) against `base_url`.
#[must_use]
pub fn resolve_dav_url(base_url: &str, href: &str) -> Option<String> {
    let trimmed = href.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("https://") {
        return Some(trimmed.to_owned());
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("//") {
        return None;
    }
    let after = base_url.strip_prefix("https://")?;
    let host_end = after.find('/').unwrap_or(after.len());
    let origin = &base_url[..8 + host_end];
    if trimmed.starts_with('/') {
        Some(format!("{origin}{trimmed}"))
    } else {
        let base_dir = base_url.rsplit_once('/').map_or(origin, |(d, _)| d);
        Some(format!("{base_dir}/{trimmed}"))
    }
}

/// Minimal standard RFC 4648 Base64 encoder for RFC 7617 Basic auth (zero extra dependencies).
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
