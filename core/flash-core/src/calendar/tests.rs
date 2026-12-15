//! Unit and integration tests for the native calendar engine.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::clock::CivilDate;
use crate::plugins::calculator::zones::zone_by_id;

use super::caldav::{
    CalDavSourceContext, basic_auth_header, extract_home_set_href, extract_principal_href,
    fetch_calendar_events as fetch_caldav_events, parse_calendars_multistatus,
    parse_events_multistatus,
};
use super::google::{
    GoogleSourceContext, fetch_calendar_events as fetch_google_events,
    fetch_calendar_list as fetch_google_calendars,
};
use super::graph::{
    GraphSourceContext, fetch_calendar_view as fetch_graph_events,
    fetch_calendars as fetch_graph_calendars,
};
use super::ics::{IcsError, parse_ics, parse_ics_duration_secs};
use super::join_link::{MeetingService, extract_join_link};
use super::model::{
    AttendeeResponse, CALENDAR_EVENT_FLAG_DECLINED, CALENDAR_EVENT_FLAG_READ_ONLY,
    CALENDAR_NOTES_BYTES, CalendarAccount, CalendarAccountState, CalendarAttendee, CalendarEvent,
    CalendarProvider, CalendarReason, CalendarSnapshot, CalendarSource, build_mailto_attendees,
    calendar_item_key, format_copy_details, format_up_next_subtitle, strip_html_to_plain,
};
use super::rrule::{expand_timed_rrule, parse_rrule};
use super::transport::{CalendarHttpReply, CalendarTransport, TransportError};
use super::window::{compute_sync_window, compute_upcoming_valid_s, select_up_next};

struct ScriptedTransport {
    replies: Mutex<Vec<CalendarHttpReply>>,
    seen_urls: Mutex<Vec<String>>,
}

impl ScriptedTransport {
    fn new(replies: Vec<CalendarHttpReply>) -> Self {
        Self {
            replies: Mutex::new(replies),
            seen_urls: Mutex::new(Vec::new()),
        }
    }

    fn urls(&self) -> Vec<String> {
        self.seen_urls.lock().unwrap().clone()
    }
}

impl CalendarTransport for ScriptedTransport {
    fn get(
        &self,
        _provider: CalendarProvider,
        url: &str,
        _headers: &[(&str, &str)],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.seen_urls.lock().unwrap().push(url.to_owned());
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        Ok(q.remove(0))
    }

    fn webdav(
        &self,
        _provider: CalendarProvider,
        _method: &str,
        url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.seen_urls.lock().unwrap().push(url.to_owned());
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        Ok(q.remove(0))
    }

    fn send(
        &self,
        _provider: CalendarProvider,
        _method: &str,
        url: &str,
        _headers: &[(&str, &str)],
        _body: Option<&[u8]>,
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.seen_urls.lock().unwrap().push(url.to_owned());
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        Ok(q.remove(0))
    }
}

#[test]
fn join_link_extracts_zoom_meet_teams_webex_and_rejects_near_misses() {
    assert_eq!(
        extract_join_link(None, "https://us02web.zoom.us/j/123456789?pwd=abc", "", ""),
        Some((
            "https://us02web.zoom.us/j/123456789?pwd=abc".to_owned(),
            MeetingService::Zoom
        ))
    );
    assert_eq!(
        extract_join_link(
            None,
            "",
            "",
            "Join at https://meet.google.com/abc-defg-hij."
        ),
        Some((
            "https://meet.google.com/abc-defg-hij".to_owned(),
            MeetingService::GoogleMeet
        ))
    );
    assert_eq!(
        extract_join_link(
            None,
            "",
            "",
            "Teams: https://teams.microsoft.com/l/meetup-join/19%3ameeting"
        ),
        Some((
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting".to_owned(),
            MeetingService::Teams
        ))
    );
    assert_eq!(
        extract_join_link(None, "", "", "https://teams.live.com/meet/987654321"),
        Some((
            "https://teams.live.com/meet/987654321".to_owned(),
            MeetingService::Teams
        ))
    );
    assert_eq!(
        extract_join_link(None, "", "", "https://acme.webex.com/meet/design"),
        Some((
            "https://acme.webex.com/meet/design".to_owned(),
            MeetingService::Webex
        ))
    );
    // Provider conference field wins over text fields.
    assert_eq!(
        extract_join_link(
            Some("https://meet.google.com/xyz-abcd-efg"),
            "https://zoom.us/j/999",
            "",
            ""
        ),
        Some((
            "https://meet.google.com/xyz-abcd-efg".to_owned(),
            MeetingService::GoogleMeet
        ))
    );
    // Near misses refused: spoofed hosts, http, userinfo, IP host, wrong path.
    assert_eq!(
        extract_join_link(None, "https://zoom.us.evil.test/j/123", "", ""),
        None
    );
    assert_eq!(
        extract_join_link(None, "http://zoom.us/j/123", "", ""),
        None
    );
    assert_eq!(
        extract_join_link(None, "https://user@zoom.us/j/123", "", ""),
        None
    );
    assert_eq!(
        extract_join_link(None, "https://127.0.0.1/j/123", "", ""),
        None
    );
    assert_eq!(
        extract_join_link(None, "https://teams.microsoft.com/other/123", "", ""),
        None
    );
    // Past 16 KiB notes scan cap is ignored.
    let big_notes = format!(
        "{} https://meet.google.com/abc-defg-hij",
        "a".repeat(CALENDAR_NOTES_BYTES + 64)
    );
    assert_eq!(extract_join_link(None, "", "", &big_notes), None);
}

#[test]
fn ics_reader_unfolds_unescapes_and_enforces_caps() {
    let raw = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:ev-1@example.test\r\n\
SUMMARY:Design\\, Review\\nPart\r\n 2\r\n\
DTSTART:20261201T100000Z\r\n\
DURATION:PT45M\r\n\
LOCATION;ALTREP=\"http://a,b\":Room 1\\; North\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    let roots = parse_ics(raw.as_bytes()).unwrap();
    assert_eq!(roots.len(), 1);
    let vev = &roots[0].children[0];
    assert_eq!(
        vev.prop("SUMMARY").unwrap().unescaped_text(),
        "Design, Review\nPart2"
    );
    assert_eq!(
        vev.prop("LOCATION").unwrap().unescaped_text(),
        "Room 1; North"
    );
    assert_eq!(parse_ics_duration_secs("PT45M"), Some(2700));
    assert_eq!(parse_ics_duration_secs("P1D"), Some(86_400));

    // Invalid UTF-8 refused.
    assert_eq!(parse_ics(&[0xFF, 0xFE]), Err(IcsError::InvalidUtf8));
    // Mismatched END refused.
    assert_eq!(
        parse_ics(b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nEND:VCALENDAR\r\n"),
        Err(IcsError::Malformed)
    );
}

#[test]
fn rrule_expander_expands_weekly_with_exdate_and_override() {
    let rrule = parse_rrule("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE;COUNT=6").unwrap();
    // 2026-11-30 is Monday, 10:00:00 UTC.
    let dtstart_s = 1_796_032_800_i64;
    let win_start_s = dtstart_s;
    let win_end_s = dtstart_s + 21 * 86_400;
    let mut exdates = HashSet::new();
    exdates.insert(dtstart_s + 2 * 86_400); // Skip Wed Dec 2
    let mut overrides = HashSet::new();
    overrides.insert(dtstart_s + 7 * 86_400); // Mon Dec 7 overridden

    let instances = expand_timed_rrule(
        &rrule,
        dtstart_s,
        Some("UTC"),
        win_start_s,
        win_end_s,
        &exdates,
        &[],
        &overrides,
    );
    // Expected: Mon Nov 30, (skip Wed Dec 2), (override Mon Dec 7), Wed Dec 9, Mon Dec 14, Wed Dec 16.
    assert_eq!(
        instances,
        vec![
            dtstart_s,
            dtstart_s + 9 * 86_400,
            dtstart_s + 14 * 86_400,
            dtstart_s + 16 * 86_400,
        ]
    );
}

const GOOGLE_CAL_LIST_JSON: &[u8] = br##"{
  "items": [
    {
      "id": "ada@example.test",
      "summary": "Work",
      "accessRole": "owner",
      "primary": true,
      "selected": true,
      "backgroundColor": "#4285f4"
    },
    {
      "id": "busy@example.test",
      "summary": "BusyOnly",
      "accessRole": "freeBusyReader",
      "selected": true
    }
  ]
}"##;

const GOOGLE_EVENTS_JSON: &[u8] = br#"{
  "items": [
    {
      "id": "ev-1",
      "status": "confirmed",
      "summary": "Sprint Planning",
      "description": "<p>Notes &amp; <b>agenda</b></p>",
      "htmlLink": "https://calendar.google.com/event?eid=1",
      "start": { "dateTime": "2026-12-01T10:00:00Z" },
      "end": { "dateTime": "2026-12-01T10:30:00Z" },
      "conferenceData": {
        "entryPoints": [{ "entryPointType": "video", "uri": "https://meet.google.com/abc-defg-hij" }]
      },
      "organizer": { "self": true },
      "attendees": [
        { "email": "ada@example.test", "self": true, "responseStatus": "accepted" },
        { "email": "bob@example.test", "displayName": "Bob", "responseStatus": "tentative" }
      ]
    },
    {
      "id": "ev-loc",
      "status": "confirmed",
      "eventType": "workingLocation",
      "summary": "Home",
      "start": { "date": "2026-12-01" },
      "end": { "date": "2026-12-02" }
    },
    {
      "id": "ev-bday",
      "status": "confirmed",
      "eventType": "birthday",
      "summary": "Ada's Birthday",
      "start": { "date": "2026-12-03" },
      "end": { "date": "2026-12-04" }
    }
  ],
  "nextSyncToken": "sync-v2"
}"#;

#[test]
fn google_sync_maps_events_and_handles_410_gone_resync() {
    let transport = ScriptedTransport::new(vec![
        CalendarHttpReply {
            status: 200,
            headers: vec![],
            body: GOOGLE_CAL_LIST_JSON.to_vec(),
        },
        CalendarHttpReply {
            status: 410,
            headers: vec![],
            body: Vec::new(),
        },
        CalendarHttpReply {
            status: 200,
            headers: vec![],
            body: GOOGLE_EVENTS_JSON.to_vec(),
        },
    ]);

    let (cals, addr) = fetch_google_calendars(&transport, "tok").unwrap();
    assert_eq!(addr, "ada@example.test");
    assert_eq!(cals.len(), 2);
    assert_eq!(cals[0].color_hex, "#4285F4");
    assert!(cals[1].is_free_busy_only);

    let ctx = GoogleSourceContext {
        account_id: 1,
        account_address: &addr,
        calendar_id: 10,
        remote_id: "ada@example.test",
        calendar_name: "Work",
        color_hex: "#4285F4",
        writable: true,
    };
    let synced = fetch_google_events(
        &transport,
        "tok",
        &ctx,
        "2026-12-01T00:00:00Z",
        "2026-12-15T00:00:00Z",
        Some("stale-sync-token"),
    )
    .unwrap();
    assert!(!synced.is_incremental);
    assert_eq!(synced.next_sync_token, "sync-v2");
    assert_eq!(synced.events.len(), 2);
    assert_eq!(synced.events[0].title, "Sprint Planning");
    assert_eq!(synced.events[0].notes, "Notes & agenda");
    assert_eq!(
        synced.events[0].join_url,
        "https://meet.google.com/abc-defg-hij"
    );
    assert_eq!(
        build_mailto_attendees(&synced.events[0]).as_deref(),
        Some("mailto:bob@example.test")
    );
    // Birthday is marked read-only and workingLocation was skipped.
    assert!(synced.events[1].all_day);
    assert_ne!(synced.events[1].flags & CALENDAR_EVENT_FLAG_READ_ONLY, 0);
    // Confirm 3 requests happened (calendarList, 410 incremental, full fallback).
    assert_eq!(transport.urls().len(), 3);
}

#[test]
fn graph_sync_maps_calendars_and_events_and_rejects_foreign_next_link() {
    let cals_json = br##"{
      "value": [{
        "id": "cal-1",
        "name": "Calendar",
        "canEdit": true,
        "isDefaultCalendar": true,
        "hexColor": "#0078D4",
        "owner": { "address": "ada@contoso.test" }
      }]
    }"##;
    let events_json = br#"{
      "value": [{
        "id": "g-ev-1",
        "subject": "Weekly Sync",
        "bodyPreview": "Discuss roadmap",
        "start": { "dateTime": "2026-12-01T14:00:00.0000000", "timeZone": "UTC" },
        "end": { "dateTime": "2026-12-01T14:30:00.0000000", "timeZone": "UTC" },
        "isAllDay": false,
        "isCancelled": false,
        "isOrganizer": true,
        "onlineMeeting": { "joinUrl": "https://teams.microsoft.com/l/meetup-join/abc" },
        "webLink": "https://outlook.office365.com/owa/?itemid=1",
        "responseStatus": { "response": "organizer" }
      }],
      "@odata.nextLink": "https://evil.example.test/v1.0/next"
    }"#;

    let transport = ScriptedTransport::new(vec![
        CalendarHttpReply {
            status: 200,
            headers: vec![],
            body: cals_json.to_vec(),
        },
        CalendarHttpReply {
            status: 200,
            headers: vec![],
            body: events_json.to_vec(),
        },
    ]);
    let (cals, addr) = fetch_graph_calendars(&transport, "tok").unwrap();
    assert_eq!(addr, "ada@contoso.test");
    assert_eq!(cals[0].color_hex, "#0078D4");

    let ctx = GraphSourceContext {
        account_id: 2,
        account_address: &addr,
        calendar_id: 20,
        remote_id: "cal-1",
        calendar_name: "Calendar",
        color_hex: "#0078D4",
        writable: true,
    };
    let err = fetch_graph_events(
        &transport,
        "tok",
        &ctx,
        "2026-12-01T00:00:00Z",
        "2026-12-15T00:00:00Z",
    )
    .unwrap_err();
    assert_eq!(
        err,
        super::graph::GraphApiError::Reason(CalendarReason::Server)
    );
}

const CALDAV_PRINCIPAL_XML: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:propstat>
      <d:prop><d:current-user-principal><d:href>/12345/principal/</d:href></d:current-user-principal></d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

const CALDAV_CALS_XML: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/">
  <d:response>
    <d:href>/12345/calendars/work/</d:href>
    <d:propstat>
      <d:prop>
        <d:displayname>Work</d:displayname>
        <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
        <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
        <cs:getctag>ctag-99</cs:getctag>
        <ic:calendar-color>#1BADF8FF</ic:calendar-color>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/12345/calendars/tasks/</d:href>
    <d:propstat>
      <d:prop>
        <d:displayname>Reminders</d:displayname>
        <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
        <c:supported-calendar-component-set><c:comp name="VTODO"/></c:supported-calendar-component-set>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

const CALDAV_REPORT_XML: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/12345/calendars/work/standup.ics</d:href>
    <d:propstat>
      <d:prop>
        <d:getetag>"etag-1"</d:getetag>
        <c:calendar-data><![CDATA[BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:standup-1
DTSTART:20261201T090000Z
DTEND:20261201T091500Z
RRULE:FREQ=DAILY;COUNT=3
SUMMARY:Daily Standup
CONFERENCE;FEATURE=VIDEO:https://zoom.us/j/5551234
END:VEVENT
END:VCALENDAR]]></c:calendar-data>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

#[test]
fn caldav_discovery_skips_vtodo_and_expands_unexpanded_rrule_fallback() {
    assert_eq!(
        basic_auth_header("ada@icloud.test", "abcd-efgh"),
        "Basic YWRhQGljbG91ZC50ZXN0OmFiY2QtZWZnaA=="
    );
    assert_eq!(
        extract_principal_href(CALDAV_PRINCIPAL_XML).as_deref(),
        Some("/12345/principal/")
    );

    let home_host = format!("https://p{}-caldav.icloud.com/12345/calendars/", 42);
    let home_xml = format!(
        r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:propstat><d:prop><c:calendar-home-set><d:href>{home_host}</d:href></c:calendar-home-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#
    );
    assert_eq!(
        extract_home_set_href(&home_xml).as_deref(),
        Some(home_host.as_str())
    );

    let cals = parse_calendars_multistatus(&home_host, CALDAV_CALS_XML).unwrap();
    assert_eq!(cals.len(), 1);
    assert_eq!(cals[0].name, "Work");
    assert_eq!(cals[0].color_hex, "#1BADF8");
    assert_eq!(cals[0].ctag, "ctag-99");

    let cal_url = format!("{home_host}work/");
    let ctx = CalDavSourceContext {
        account_id: 3,
        account_address: "ada@icloud.test",
        calendar_id: 30,
        calendar_url: &cal_url,
        calendar_name: "Work",
        color_hex: "#1BADF8",
        writable: true,
    };
    let win_start = 1_796_083_200_i64;
    let win_end = win_start + 14 * 86_400;
    let parsed = parse_events_multistatus(&ctx, CALDAV_REPORT_XML, win_start, win_end).unwrap();
    assert!(parsed.expand_ignored);
    assert_eq!(parsed.events.len(), 3);
    assert_eq!(parsed.events[0].join_url, "https://zoom.us/j/5551234");
    assert_eq!(parsed.events[1].start_s - parsed.events[0].start_s, 86_400);

    let transport = ScriptedTransport::new(vec![CalendarHttpReply {
        status: 207,
        headers: vec![],
        body: CALDAV_REPORT_XML.as_bytes().to_vec(),
    }]);
    let res = fetch_caldav_events(
        &transport,
        "ada@icloud.test",
        "pass",
        &ctx,
        win_start,
        win_end,
    )
    .unwrap();
    assert_eq!(res.events.len(), 3);
}

#[test]
fn dst_window_and_up_next_expiry_are_exact() {
    // 2026-03-08 is US spring-forward day in America/New_York (23-hour day).
    let ny = zone_by_id("America/New_York").unwrap();
    let march_8_noon_utc = 1_772_971_200_i64; // 2026-03-08T12:00:00Z
    let win = compute_sync_window(march_8_noon_utc, Some(&ny));
    assert_eq!(win.start_date_ymd, "2026-03-08");
    // 14 local days across spring-forward = 14 * 86400 - 3600 seconds.
    assert_eq!(win.end_s - win.start_s, 14 * 86_400 - 3_600);

    let start_s = 1_796_090_400_i64; // 2026-12-01T02:00:00Z
    let make_ev = |id: &str, s: i64, e: i64, all_day: bool, declined: bool| {
        Arc::new(CalendarEvent {
            account_id: 1,
            provider: CalendarProvider::Google,
            calendar_id: 1,
            calendar_name: "Work".to_owned(),
            color_hex: "#4285F4".to_owned(),
            account_address: "ada@example.test".to_owned(),
            item_key: calendar_item_key(1, 1, id),
            instance_id: id.to_owned(),
            series_id: String::new(),
            start_s: s,
            end_s: e,
            start_date: if all_day {
                "2026-12-01".to_owned()
            } else {
                String::new()
            },
            end_date: if all_day {
                "2026-12-02".to_owned()
            } else {
                String::new()
            },
            all_day,
            title: id.to_owned(),
            folded_title: id.to_owned(),
            location: String::new(),
            folded_meta: String::new(),
            notes: String::new(),
            join_url: String::new(),
            web_url: String::new(),
            flags: if declined {
                CALENDAR_EVENT_FLAG_DECLINED
            } else {
                0
            },
            response: if declined {
                AttendeeResponse::Declined
            } else {
                AttendeeResponse::Accepted
            },
            href: String::new(),
            etag: String::new(),
            attendees: vec![],
        })
    };
    let snap = CalendarSnapshot {
        events: vec![
            make_ev("allday", 0, 0, true, false),
            make_ev("declined", start_s, start_s + 1800, false, true),
            make_ev("m1", start_s, start_s + 1800, false, false),
            make_ev("m2", start_s + 60, start_s + 1800, false, false),
            make_ev("m3", start_s + 120, start_s + 1800, false, false),
        ],
        oldest_sync_s: start_s - 600,
        window_start: "2026-12-01".to_owned(),
    };

    // 4 minutes before m1: m1 and m2 are Up Next (capped at 2); valid_s = 240s (when m1 starts).
    let now_s = start_s - 240;
    let up = select_up_next(&snap, now_s, Some(&ny), 10);
    assert_eq!(up.len(), 2);
    assert_eq!(up[0].title, "m1");
    assert_eq!(up[1].title, "m2");
    assert_eq!(compute_upcoming_valid_s(&snap, now_s, Some(&ny), 10), 240);
    // Without local zone, no Up Next and valid_s == 0.
    assert_eq!(select_up_next(&snap, now_s, None, 10).len(), 0);
    assert_eq!(compute_upcoming_valid_s(&snap, now_s, None, 10), 0);
    // upcoming_minutes == 0 shows none.
    assert_eq!(select_up_next(&snap, now_s, Some(&ny), 0).len(), 0);

    let utc = zone_by_id("UTC").unwrap();
    assert_eq!(
        format_up_next_subtitle(&up[0], now_s, Some(&utc), false),
        "02:00 \u{2013} 02:30"
    );
    assert_eq!(
        format_up_next_subtitle(&up[0], start_s + 30, Some(&utc), false),
        "Now \u{00B7} until 02:30"
    );
    let details = format_copy_details(&up[0], Some(&utc), false);
    assert!(details.contains("m1"));
    assert!(details.contains("Work"));
}

#[test]
fn sensitive_calendar_types_redact_fields_in_debug() {
    let acc = CalendarAccount {
        account_id: 1,
        provider: CalendarProvider::Icloud,
        address: "secret-email@example.test".to_owned(),
        state: CalendarAccountState::Authorizing,
        reason: CalendarReason::None,
        host_status: 0,
        synced_at: 0,
        authorize_url: "https://auth.example.test/?state=CANARY_STATE".to_owned(),
        status_line: String::new(),
    };
    let src = CalendarSource {
        account_id: 1,
        calendar_id: 2,
        remote_id: "CANARY_REMOTE_ID".to_owned(),
        name: "CANARY_CAL_NAME".to_owned(),
        color_hex: "#123456".to_owned(),
        flags: 1,
        is_primary: true,
        writable: true,
    };
    let ev = CalendarEvent {
        account_id: 1,
        provider: CalendarProvider::Google,
        calendar_id: 2,
        calendar_name: "CANARY_CAL_NAME".to_owned(),
        color_hex: "#123456".to_owned(),
        account_address: "secret-email@example.test".to_owned(),
        item_key: calendar_item_key(1, 2, "CANARY_INST"),
        instance_id: "CANARY_INST".to_owned(),
        series_id: "CANARY_SERIES".to_owned(),
        start_s: 100,
        end_s: 200,
        start_date: String::new(),
        end_date: String::new(),
        all_day: false,
        title: "CANARY_TITLE".to_owned(),
        folded_title: "canary_title".to_owned(),
        location: "CANARY_LOC".to_owned(),
        folded_meta: String::new(),
        notes: "CANARY_NOTES".to_owned(),
        join_url: "https://zoom.us/j/CANARY_JOIN".to_owned(),
        web_url: "https://calendar.google.com/CANARY_WEB".to_owned(),
        flags: 0,
        response: AttendeeResponse::Accepted,
        href: "CANARY_HREF".to_owned(),
        etag: "CANARY_ETAG".to_owned(),
        attendees: vec![CalendarAttendee {
            address: "CANARY_ATTENDEE@example.test".to_owned(),
            name: "CANARY_ATT_NAME".to_owned(),
            response: AttendeeResponse::Accepted,
        }],
    };
    let dump = format!("{acc:?} {src:?} {ev:?}");
    for needle in [
        "secret-email",
        "CANARY_STATE",
        "CANARY_REMOTE_ID",
        "CANARY_CAL_NAME",
        "CANARY_INST",
        "CANARY_TITLE",
        "CANARY_LOC",
        "CANARY_NOTES",
        "CANARY_JOIN",
        "CANARY_WEB",
        "CANARY_HREF",
        "CANARY_ETAG",
        "CANARY_ATTENDEE",
        "CANARY_ATT_NAME",
    ] {
        assert!(!dump.contains(needle), "Debug leaked {needle}: {dump}");
    }
    assert_eq!(
        strip_html_to_plain("<div>Hi<br>there</div>", 64),
        "Hi\nthere"
    );
    let _ = CivilDate {
        year: 2026,
        month: 12,
        day: 1,
    };
}

struct MemoryHostServices {
    secrets: Mutex<std::collections::HashMap<String, Vec<u8>>>,
}

impl MemoryHostServices {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            secrets: Mutex::new(std::collections::HashMap::new()),
        })
    }
}

impl crate::cloud::HostServices for MemoryHostServices {
    fn secret_read(&self, key: &str) -> crate::cloud::SecretReadResult {
        let map = self.secrets.lock().unwrap();
        match map.get(key) {
            Some(v) => crate::cloud::SecretReadResult::Found(v.clone()),
            None => crate::cloud::SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (crate::cloud::HostStatus, i32)> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (crate::cloud::HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (crate::cloud::HostStatus, i32)> {
        Err((crate::cloud::HostStatus::NotFound, 0))
    }
}

fn write_icloud_fixture(dir: &std::path::Path) {
    let icloud = dir.join("icloud");
    std::fs::create_dir_all(&icloud).unwrap();
    std::fs::write(
        icloud.join("principal.xml"),
        br#"<d:multistatus xmlns:d="DAV:"><d:response><d:propstat><d:prop>
            <d:current-user-principal><d:href>/12345/principal/</d:href></d:current-user-principal>
        </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
    )
    .unwrap();
    std::fs::write(
        icloud.join("home.xml"),
        br#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
            <d:response><d:propstat><d:prop>
                <c:calendar-home-set><d:href>https://caldav.icloud.com/12345/calendars/</d:href></c:calendar-home-set>
            </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
        </d:multistatus>"#,
    )
    .unwrap();
    std::fs::write(
        icloud.join("calendars.xml"),
        br#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
            xmlns:cs="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/">
            <d:response>
                <d:href>/12345/calendars/work/</d:href>
                <d:propstat><d:prop>
                    <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
                    <d:displayname>Work</d:displayname>
                    <a:calendar-color>#0A84FFFF</a:calendar-color>
                    <cs:getctag>ctag-fixture-1</cs:getctag>
                    <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
            </d:response>
        </d:multistatus>"#,
    )
    .unwrap();
    std::fs::write(
        icloud.join("report.xml"),
        br#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
            <d:response>
                <d:href>/12345/calendars/work/standup.ics</d:href>
                <d:propstat><d:prop>
                    <d:getetag>"etag-standup"</d:getetag>
                    <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:standup-1
DTSTART:20261201T100500Z
DTEND:20261201T103000Z
SUMMARY:Morning Standup
LOCATION:https://zoom.us/j/987654321
END:VEVENT
END:VCALENDAR</c:calendar-data>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
            </d:response>
        </d:multistatus>"#,
    )
    .unwrap();
}

fn wait_for_fixture_sync(
    core: &crate::core::Core,
    rx: &std::sync::mpsc::Receiver<crate::test_support::events::Got>,
) -> (bool, bool) {
    let mut saw_open_settings = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(crate::test_support::events::Got::CalendarChanged(notices)) =
            rx.recv_timeout(std::time::Duration::from_millis(50))
        {
            if notices & crate::calendar::CALENDAR_NOTICE_OPEN_SETTINGS != 0 {
                saw_open_settings = true;
            }
            let ev_block = core.calendar_events().unwrap();
            if u32::from_ne_bytes(ev_block[4..8].try_into().unwrap()) > 0 {
                return (saw_open_settings, true);
            }
        }
    }
    (saw_open_settings, false)
}

fn wait_for_query_block(
    rx: &std::sync::mpsc::Receiver<crate::test_support::events::Got>,
    target_query: u64,
) -> u64 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(crate::test_support::events::Got::Results {
            query_no, block_no, ..
        }) = rx.recv_timeout(std::time::Duration::from_millis(50))
            && query_no == target_query
        {
            return block_no;
        }
    }
    0
}

#[test]
fn core_calendar_idle_zero_cost_and_offline_fixture_end_to_end() {
    use crate::abi::{Pick, Scope};
    use crate::action::Action;
    use crate::clock::CoreClock;
    use crate::core::{Core, CoreConfig};
    use crate::error::ErrorKind;
    use crate::home::HomeRequest;
    use crate::search::SearchRequest;
    use crate::test_support::events::channel_sink;

    let dir = flash_testkit::Scratch::new("calendar-e2e", "core");
    let fixture_dir = dir.path().join("fixtures");
    write_icloud_fixture(&fixture_dir);
    let now_ms = 1_796_119_200_000_i64;
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().join("data"),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(now_ms))),
        host_services: Some(MemoryHostServices::new()),
        calendar: true,
        ..CoreConfig::default()
    })
    .unwrap();

    // Idle zero-cost when [calendar] enabled = false.
    assert_eq!(
        u32::from_ne_bytes(core.calendar_accounts().unwrap()[4..8].try_into().unwrap()),
        0
    );
    assert_eq!(
        u32::from_ne_bytes(core.calendar_events().unwrap()[4..8].try_into().unwrap()),
        0
    );
    assert_eq!(core.calendar.worker_stats(), (0, 0));
    assert_eq!(
        core.scope_shown(Scope::Calendar).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    core.setting_set("calendar.enabled", "true").unwrap();
    core.test_set_calendar_source(fixture_dir.to_str().unwrap())
        .unwrap();
    core.calendar_account_add(
        CalendarProvider::Icloud,
        Some("ada@icloud.test"),
        Some("abcd-efgh-ijkl-mnop"),
    )
    .unwrap();

    let (saw_open_settings, synced) = wait_for_fixture_sync(&core, &rx);
    assert!(saw_open_settings, "should emit OPEN_SETTINGS on enable");
    assert!(synced, "fixture iCloud sync should populate events");

    let (_home_no_tz, sections_no_tz) = core.home(&HomeRequest::default()).unwrap();
    assert_eq!(sections_no_tz.upcoming, 0);

    core.set_locale(&crate::plugins::calculator::Locale {
        time_zone: Some("UTC".to_owned()),
        hour_cycle: crate::plugins::calculator::HourCycle::TwentyFour,
        currency: None,
    })
    .unwrap();
    let (_home_block, sections) = core.home(&HomeRequest::default()).unwrap();
    assert_eq!(sections.upcoming, 1);
    assert_eq!(sections.upcoming_valid_s, 300);

    let q = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Calendar,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let got_block_no = wait_for_query_block(&rx, q);
    assert!(got_block_no > 0);
    let (layout_info, layout_bytes) = core.block_layout(q, got_block_no).unwrap();
    assert_eq!(layout_info.kind, crate::abi_pages::LayoutKind::Agenda);
    assert!(layout_bytes.is_some());
    assert_eq!(
        core.activate(q, got_block_no, 0, Pick::Primary).unwrap(),
        Action::OpenUrl("https://zoom.us/j/987654321".to_owned())
    );
    core.panel_shown().unwrap();
}

#[test]
fn outlook_calendar_provider_is_rejected_and_hidden_from_actions_and_notices() {
    let dir = flash_testkit::Scratch::new("calendar-no-outlook", "reject");
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let core = crate::Core::new(crate::CoreConfig {
        data_dir,
        calendar: true,
        ..crate::CoreConfig::default()
    })
    .unwrap();
    core.setting_set("calendar.enabled", "true").unwrap();

    let err = core
        .calendar_account_add(CalendarProvider::Microsoft, None, None)
        .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument);
    assert!(core.calendar_service().accounts().is_empty());
    assert!(CalendarProvider::Microsoft.open_web_label().is_none());
    assert!(
        !super::CALENDAR_SCHEMA.settings[0]
            .doc
            .to_ascii_lowercase()
            .contains("outlook")
    );
    core.shutdown();
}
