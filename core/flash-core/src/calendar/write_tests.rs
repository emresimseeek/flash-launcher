//! Offline unit and integration tests for calendar write operations:
//! - RFC 5545 iCalendar writer, VTIMEZONE generation, 75-octet UTF-8 folding, minimal edits,
//!   `RECURRENCE-ID` overrides, `EXDATE` single-instance deletes, and `PARTSTAT` updates;
//! - Google Calendar v3, Microsoft Graph, and iCloud `CalDAV` write clients via scripted transport;
//! - Native form builder, cross-field validation, sparse edit diffs, RAM attendee suggestions,
//!   1-step Cancel Meeting confirmation, and full `Core` end-to-end fixture writes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_testkit::Scratch;
use serde_json::Value;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::plugins::calculator::zones::{offset_at, transitions, zone_by_id};
use crate::row_actions::RowActionKind;
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::FLUSH_WAIT;

use super::caldav_write;
use super::forms::{
    WritableCalendarOption, build_cancel_confirm_form, build_create_form, build_edit_form,
    default_create_times, suggest_attendees, validate_create_submit, validate_edit_submit,
};
use super::google_write;
use super::graph_write;
use super::ics::parse_ics;
use super::ics_write::{
    build_new_ics, build_vtimezone, delete_ics_occurrence_exdate, edit_ics_master,
    edit_ics_occurrence, fold_content_line, serialize_ics, update_ics_partstat,
};
use super::model::{
    AttendeeResponse, CALENDAR_EVENT_FLAG_HAS_ATTENDEES, CALENDAR_EVENT_FLAG_ORGANIZER,
    CALENDAR_EVENT_FLAG_RECURRING, CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN,
    CALENDAR_FLAG_WRITABLE, CALENDAR_NATIVE_OWNER, CalendarAttendee, CalendarEvent,
    CalendarProvider, CalendarReason, CalendarSnapshot,
};
use super::transport::{CalendarHttpReply, CalendarTransport, TransportError};
use super::write_types::{
    AlertChoice, EventDraft, EventPatch, EventTiming, RepeatChoice, WriteError, WriteScope,
};

struct RecordedRequest {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

struct WriteScriptTransport {
    replies: Mutex<Vec<Result<CalendarHttpReply, TransportError>>>,
    requests: Mutex<Vec<RecordedRequest>>,
}

impl WriteScriptTransport {
    fn new(replies: Vec<CalendarHttpReply>) -> Self {
        Self::with_results(replies.into_iter().map(Ok).collect())
    }

    fn with_results(replies: Vec<Result<CalendarHttpReply, TransportError>>) -> Self {
        Self {
            replies: Mutex::new(replies),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn take_requests(&self) -> Vec<RecordedRequest> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }

    fn pop_reply(&self) -> Result<CalendarHttpReply, TransportError> {
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        q.remove(0)
    }
}

impl CalendarTransport for WriteScriptTransport {
    fn get(
        &self,
        _provider: CalendarProvider,
        url: &str,
        headers: &[(&str, &str)],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.requests.lock().unwrap().push(RecordedRequest {
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            body: String::new(),
        });
        self.pop_reply()
    }

    fn webdav(
        &self,
        _provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.requests.lock().unwrap().push(RecordedRequest {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            body: String::from_utf8_lossy(body).into_owned(),
        });
        self.pop_reply()
    }

    fn send(
        &self,
        _provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.requests.lock().unwrap().push(RecordedRequest {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            body: body.map_or_default(|b| String::from_utf8_lossy(b).into_owned()),
        });
        self.pop_reply()
    }
}

fn reply(status: u16, headers: &[(&str, &str)], body: &str) -> CalendarHttpReply {
    CalendarHttpReply {
        status,
        headers: headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        body: body.as_bytes().to_vec(),
    }
}

fn sample_draft() -> EventDraft {
    EventDraft {
        calendar_id: 1,
        title: "Design Review".to_owned(),
        timing: EventTiming {
            all_day: false,
            start_s: 1_796_810_400, // 2026-12-09T10:00:00Z
            end_s: 1_796_812_200,   // 2026-12-09T10:30:00Z
            start_date: String::new(),
            end_date: String::new(),
            local_tz_id: "America/New_York".to_owned(),
        },
        location: "Room 4B".to_owned(),
        notes: "Bring slides".to_owned(),
        repeat: RepeatChoice::Weekly,
        alert: AlertChoice::Minutes(15),
        add_video: true,
        attendees: vec!["alice@example.com".to_owned(), "bob@example.com".to_owned()],
    }
}

fn sample_event(provider: CalendarProvider, recurring: bool, organizer: bool) -> CalendarEvent {
    let mut flags = 0_u32;
    if recurring {
        flags |= CALENDAR_EVENT_FLAG_RECURRING;
    }
    if organizer {
        flags |= CALENDAR_EVENT_FLAG_ORGANIZER;
    }
    flags |= CALENDAR_EVENT_FLAG_HAS_ATTENDEES;
    CalendarEvent {
        account_id: 1,
        provider,
        calendar_id: 1,
        calendar_name: "Work".to_owned(),
        color_hex: "#4285F4".to_owned(),
        account_address: "me@example.com".to_owned(),
        item_key: "calendar:0123456789abcdef".to_owned(),
        instance_id: "evt_inst_1".to_owned(),
        series_id: if recurring {
            "evt_master_1".to_owned()
        } else {
            String::new()
        },
        start_s: 1_796_810_400,
        end_s: 1_796_812_200,
        start_date: String::new(),
        end_date: String::new(),
        all_day: false,
        title: "Design Review".to_owned(),
        folded_title: "design review".to_owned(),
        location: "Room 4B".to_owned(),
        folded_meta: "work room 4b".to_owned(),
        notes: "Agenda".to_owned(),
        join_url: String::new(),
        web_url: String::new(),
        flags,
        response: AttendeeResponse::NeedsAction,
        href: "https://caldav.icloud.com/123/calendars/work/uid-1.ics".to_owned(),
        etag: "\"etag-1\"".to_owned(),
        attendees: vec![
            CalendarAttendee {
                address: "me@example.com".to_owned(),
                name: "Me".to_owned(),
                response: AttendeeResponse::NeedsAction,
            },
            CalendarAttendee {
                address: "alice@example.com".to_owned(),
                name: "Alice".to_owned(),
                response: AttendeeResponse::Accepted,
            },
        ],
    }
}

#[test]
fn zones_transitions_and_vtimezone_match_bundled_engine() {
    let ny = zone_by_id("America/New_York").unwrap();
    let trs = transitions(&ny, 1_767_225_600, 1_798_761_600); // 2026 full year
    assert_eq!(trs.len(), 2);
    assert_eq!(trs[0].offset_from_s, -18_000);
    assert_eq!(trs[0].offset_to_s, -14_400);
    assert!(trs[0].is_dst);
    assert_eq!(trs[1].offset_from_s, -14_400);
    assert_eq!(trs[1].offset_to_s, -18_000);
    assert!(!trs[1].is_dst);

    let vtz = build_vtimezone("America/New_York", 1_772_953_200).unwrap();
    assert_eq!(vtz.name, "VTIMEZONE");
    assert_eq!(vtz.prop("TZID").unwrap().value, "America/New_York");
    assert!(vtz.children.iter().any(|c| c.name == "DAYLIGHT"));
    assert!(vtz.children.iter().any(|c| c.name == "STANDARD"));
    assert_eq!(offset_at(&ny, trs[0].timestamp_s), Some(-14_400));

    let ist = zone_by_id("Europe/Istanbul").unwrap();
    assert_eq!(transitions(&ist, 1_767_225_600, 1_798_761_600).len(), 0);
    let ist_vtz = build_vtimezone("Europe/Istanbul", 1_772_953_200).unwrap();
    assert_eq!(ist_vtz.children.len(), 1);
    assert_eq!(
        ist_vtz.children[0].prop("TZOFFSETTO").unwrap().value,
        "+0300"
    );
}

#[test]
fn ics_writer_round_trips_folds_utf8_and_preserves_unknown_lines_on_edit() {
    let long_utf8 = format!("SUMMARY:{}", "İstanbul tasarım toplantısı 🎉 ".repeat(6));
    let folded = fold_content_line(&long_utf8);
    for physical in folded.split("\r\n") {
        assert!(
            physical.len() <= 75,
            "line exceeded 75 octets: {}",
            physical.len()
        );
    }

    let draft = sample_draft();
    let ics = build_new_ics("uid-test-1", 1_796_800_000, "me@example.com", &draft);
    let parsed = parse_ics(ics.as_bytes()).unwrap();
    assert_eq!(parsed.len(), 1);
    let vcal = &parsed[0];
    assert!(vcal.children.iter().any(|c| c.name == "VTIMEZONE"));
    let vev = vcal.children.iter().find(|c| c.name == "VEVENT").unwrap();
    assert_eq!(
        vev.prop("SUMMARY").unwrap().unescaped_text(),
        "Design Review"
    );
    assert_eq!(vev.prop("LOCATION").unwrap().unescaped_text(), "Room 4B");
    assert_eq!(vev.prop("RRULE").unwrap().value, "FREQ=WEEKLY");
    assert_eq!(vev.children.len(), 1);
    assert_eq!(vev.children[0].prop("TRIGGER").unwrap().value, "-PT15M");

    // Minimal edit preserves unknown X-APPLE-* lines and bumps SEQUENCE.
    let raw_with_apple = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20261201T000000Z\r\nSEQUENCE:2\r\nDTSTART:20261209T100000Z\r\nDTEND:20261209T103000Z\r\nSUMMARY:Old Title\r\nX-APPLE-STRUCTURED-LOCATION;VALUE=URI:geo:37.33,-122.03\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let mut roots = parse_ics(raw_with_apple.as_bytes()).unwrap();
    let patch = EventPatch {
        title: Some("New, Escaped; Title".to_owned()),
        ..EventPatch::default()
    };
    assert!(edit_ics_master(
        &mut roots,
        &patch,
        "me@example.com",
        1_796_805_000
    ));
    let out = serialize_ics(&roots);
    assert!(out.contains("X-APPLE-STRUCTURED-LOCATION;VALUE=URI:geo:37.33,-122.03"));
    let reparsed = parse_ics(out.as_bytes()).unwrap();
    let master = &reparsed[0].children[0];
    assert_eq!(
        master.prop("SUMMARY").unwrap().unescaped_text(),
        "New, Escaped; Title"
    );
    assert_eq!(master.prop("SEQUENCE").unwrap().value, "3");

    // Occurrence edit creates RECURRENCE-ID override; EXDATE deletes occurrence and strips override.
    let ev = sample_event(CalendarProvider::Icloud, true, true);
    let occ_patch = EventPatch {
        location: Some("Zoom".to_owned()),
        ..EventPatch::default()
    };
    assert!(edit_ics_occurrence(
        &mut roots,
        &ev,
        &occ_patch,
        "me@example.com",
        1_796_806_000
    ));
    assert_eq!(
        roots[0]
            .children
            .iter()
            .filter(|c| c.name == "VEVENT")
            .count(),
        2
    );
    assert!(delete_ics_occurrence_exdate(&mut roots, &ev, 1_796_807_000));
    assert_eq!(
        roots[0]
            .children
            .iter()
            .filter(|c| c.name == "VEVENT")
            .count(),
        1
    );
    assert!(roots[0].children[0].prop("EXDATE").is_some());

    // PARTSTAT update modifies only the account's ATTENDEE.
    let invite_ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u2\r\nDTSTART:20261209T100000Z\r\nDTEND:20261209T103000Z\r\nSUMMARY:Sync\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@example.com\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:alice@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let mut inv_roots = parse_ics(invite_ics.as_bytes()).unwrap();
    assert!(update_ics_partstat(
        &mut inv_roots,
        &ev,
        "me@example.com",
        AttendeeResponse::Tentative,
        1_796_808_000
    ));
    let rendered = serialize_ics(&inv_roots);
    assert!(rendered.contains("ATTENDEE;PARTSTAT=TENTATIVE:mailto:me@example.com"));
    assert!(rendered.contains("ATTENDEE;PARTSTAT=ACCEPTED:mailto:alice@example.com"));
}

#[test]
fn google_write_create_patch_delete_and_respond_follow_api_contract() {
    let draft = sample_draft();
    // Simulate a dropped reply on first POST, then 409 (already created with same client id).
    let transport = WriteScriptTransport::with_results(vec![
        Err(TransportError::new(CalendarReason::Offline)),
        Ok(reply(409, &[], "{}")),
    ]);
    google_write::create_event(&transport, "tok", "primary", "abc123def", "req-1", &draft).unwrap();
    let reqs = transport.take_requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "POST");
    assert!(reqs[0].url.contains("conferenceDataVersion=1"));
    assert!(reqs[0].url.contains("sendUpdates=all"));
    let body: Value = serde_json::from_str(&reqs[0].body).unwrap();
    assert_eq!(body["id"], "abc123def");
    assert_eq!(
        body["conferenceData"]["createRequest"]["conferenceSolutionKey"]["type"],
        "hangoutsMeet"
    );
    assert_eq!(body["reminders"]["overrides"][0]["method"], "popup");
    assert_eq!(body["reminders"]["overrides"][0]["minutes"], 15);
    assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY");

    // Patch: "All Events" targets recurringEventId and omits unchanged attendees.
    let ev = sample_event(CalendarProvider::Google, true, true);
    let patch_transport = WriteScriptTransport::new(vec![reply(200, &[], "{}")]);
    let patch = EventPatch {
        title: Some("Renamed".to_owned()),
        ..EventPatch::default()
    };
    google_write::patch_event(
        &patch_transport,
        "tok",
        "primary",
        &ev,
        WriteScope::AllEvents,
        "req-2",
        &patch,
    )
    .unwrap();
    let preqs = patch_transport.take_requests();
    assert!(preqs[0].url.contains("/events/evt%5Fmaster%5F1?"));
    let pbody: Value = serde_json::from_str(&preqs[0].body).unwrap();
    assert_eq!(pbody["summary"], "Renamed");
    assert!(pbody.get("attendees").is_none());

    // Delete "This Event" targets instance id with sendUpdates=all.
    let del_transport = WriteScriptTransport::new(vec![reply(204, &[], "")]);
    google_write::delete_event(
        &del_transport,
        "tok",
        "primary",
        &ev,
        WriteScope::ThisEvent,
        true,
    )
    .unwrap();
    let dreqs = del_transport.take_requests();
    assert_eq!(dreqs[0].method, "DELETE");
    assert!(
        dreqs[0]
            .url
            .contains("/events/evt%5Finst%5F1?sendUpdates=all")
    );

    // Respond reads attendees first and patches self responseStatus while keeping others.
    let resp_transport = WriteScriptTransport::new(vec![
        reply(
            200,
            &[],
            r#"{"attendees":[{"email":"me@example.com","self":true,"responseStatus":"needsAction"},{"email":"boss@example.com","responseStatus":"accepted"}]}"#,
        ),
        reply(200, &[], "{}"),
    ]);
    google_write::respond_event(
        &resp_transport,
        "tok",
        "primary",
        &ev,
        AttendeeResponse::Accepted,
    )
    .unwrap();
    let respond_reqs = resp_transport.take_requests();
    assert_eq!(respond_reqs.len(), 2);
    assert_eq!(respond_reqs[0].method, "GET");
    assert_eq!(respond_reqs[1].method, "PATCH");
    let rbody: Value = serde_json::from_str(&respond_reqs[1].body).unwrap();
    assert_eq!(rbody["attendees"].as_array().unwrap().len(), 2);
    assert_eq!(rbody["attendees"][0]["responseStatus"], "accepted");
    assert_eq!(rbody["attendees"][1]["email"], "boss@example.com");
}

#[test]
fn graph_write_create_overlap_error_delete_and_respond_follow_api_contract() {
    let draft = sample_draft();
    let create_t = WriteScriptTransport::new(vec![reply(201, &[], "{}")]);
    graph_write::create_event(&create_t, "tok", "cal-1", "txn-1", &draft).unwrap();
    let creqs = create_t.take_requests();
    assert_eq!(creqs[0].method, "POST");
    let cbody: Value = serde_json::from_str(&creqs[0].body).unwrap();
    assert_eq!(cbody["transactionId"], "txn-1");
    assert_eq!(cbody["isOnlineMeeting"], true);
    assert_eq!(cbody["onlineMeetingProvider"], "teamsForBusiness");
    assert_eq!(cbody["recurrence"]["pattern"]["type"], "weekly");
    assert_eq!(cbody["reminderMinutesBeforeStart"], 15);

    // ErrorOccurrenceCrossingBoundary maps to field error on "start".
    let ev = sample_event(CalendarProvider::Microsoft, true, true);
    let err_t = WriteScriptTransport::new(vec![reply(
        400,
        &[],
        r#"{"error":{"code":"ErrorOccurrenceCrossingBoundary","message":"overlap"}}"#,
    )]);
    let err = graph_write::patch_event(
        &err_t,
        "tok",
        &ev,
        WriteScope::ThisEvent,
        &EventPatch {
            title: Some("Moved".to_owned()),
            ..EventPatch::default()
        },
        "UTC",
    )
    .unwrap_err();
    assert_eq!(
        err,
        WriteError::FieldError {
            field: "start",
            message: "This change would overlap the next repeat".to_owned(),
        }
    );

    // Respond uses /tentativelyAccept with sendResponse=true.
    let resp_t = WriteScriptTransport::new(vec![reply(202, &[], "")]);
    graph_write::respond_event(&resp_t, "tok", &ev, AttendeeResponse::Tentative).unwrap();
    let rreqs = resp_t.take_requests();
    assert_eq!(rreqs[0].method, "POST");
    assert!(
        rreqs[0]
            .url
            .ends_with("/v1.0/me/events/evt%5Finst%5F1/tentativelyAccept")
    );
    let rbody: Value = serde_json::from_str(&rreqs[0].body).unwrap();
    assert_eq!(rbody["sendResponse"], true);
}

#[test]
fn caldav_write_handles_if_none_match_and_single_412_retry_and_conflict() {
    let draft = sample_draft();
    let create_t = WriteScriptTransport::new(vec![reply(201, &[("etag", "\"e1\"")], "")]);
    caldav_write::create_event(
        &create_t,
        "me@example.com",
        "app-pass",
        "https://caldav.icloud.com/123/calendars/work/",
        "uid-new",
        1_796_800_000,
        &draft,
    )
    .unwrap();
    let creqs = create_t.take_requests();
    assert_eq!(creqs[0].method, "PUT");
    assert!(
        creqs[0]
            .headers
            .iter()
            .any(|(k, v)| k == "If-None-Match" && v == "*")
    );

    let base_ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:uid-1\r\nDTSTART:20261209T100000Z\r\nDTEND:20261209T103000Z\r\nSUMMARY:Original\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let ev = sample_event(CalendarProvider::Icloud, false, true);
    let patch = EventPatch {
        title: Some("Updated".to_owned()),
        ..EventPatch::default()
    };

    // Single 412 retries GET + PUT and succeeds.
    let retry_ok = WriteScriptTransport::new(vec![
        reply(200, &[("etag", "\"v1\"")], base_ics),
        reply(412, &[], ""),
        reply(200, &[("etag", "\"v2\"")], base_ics),
        reply(204, &[("etag", "\"v3\"")], ""),
    ]);
    caldav_write::edit_event(
        &retry_ok,
        "me@example.com",
        "app-pass",
        &ev,
        WriteScope::Single,
        &patch,
        1_796_800_000,
    )
    .unwrap();
    let reqs = retry_ok.take_requests();
    assert_eq!(reqs.len(), 4);
    assert!(
        reqs[3]
            .headers
            .iter()
            .any(|(k, v)| k == "If-Match" && v == "\"v2\"")
    );

    // Second 412 surfaces the conflict message.
    let retry_conflict = WriteScriptTransport::new(vec![
        reply(200, &[("etag", "\"v1\"")], base_ics),
        reply(412, &[], ""),
        reply(200, &[("etag", "\"v2\"")], base_ics),
        reply(412, &[], ""),
    ]);
    let err = caldav_write::edit_event(
        &retry_conflict,
        "me@example.com",
        "app-pass",
        &ev,
        WriteScope::Single,
        &patch,
        1_796_800_000,
    )
    .unwrap_err();
    assert_eq!(
        err,
        WriteError::FormError("This event changed somewhere else. Close and try again.".to_owned())
    );
}

#[test]
fn forms_validation_suggestions_cancel_confirm_and_debug_redaction() {
    // Next half-hour default across a non-aligned clock.
    let (s, e) = default_create_times(1_796_810_400 + 600, None); // 10:10 -> 10:30..11:00
    assert_eq!(s, "2026-12-09T10:30:00Z");
    assert_eq!(e, "2026-12-09T11:00:00Z");

    let cals = vec![
        WritableCalendarOption {
            calendar_id: 1,
            provider: CalendarProvider::Google,
            label: "Work (me@example.com)".to_owned(),
            is_default: true,
            supports_video: true,
        },
        WritableCalendarOption {
            calendar_id: 2,
            provider: CalendarProvider::Icloud,
            label: "Home (me@icloud.com)".to_owned(),
            is_default: false,
            supports_video: false,
        },
    ];
    let _create_page = build_create_form(1_796_810_400, None, &cals);

    // Cross-field validation: end before start + video on iCloud.
    let mut bad = BTreeMap::new();
    bad.insert("title".to_owned(), "Standup".to_owned());
    bad.insert("calendar".to_owned(), "2".to_owned());
    bad.insert("start".to_owned(), "2026-12-09T11:00:00Z".to_owned());
    bad.insert("end".to_owned(), "2026-12-09T10:30:00Z".to_owned());
    bad.insert("video".to_owned(), "1".to_owned());
    let errs = validate_create_submit(&bad, &cals, "UTC").unwrap_err();
    assert_eq!(
        errs.get("end").map(String::as_str),
        Some("Ends before it starts")
    );
    assert_eq!(
        errs.get("video").map(String::as_str),
        Some("This calendar can't add a video call")
    );

    // Sparse edit diff omits unchanged fields.
    let ev = sample_event(CalendarProvider::Google, false, true);
    let (_edit_page, initial) = build_edit_form(&ev, WriteScope::Single, None, "Work");
    let mut unchanged = BTreeMap::new();
    unchanged.insert("title".to_owned(), ev.title.clone());
    unchanged.insert("start".to_owned(), "2026-12-09T10:00:00Z".to_owned());
    unchanged.insert("end".to_owned(), "2026-12-09T10:30:00Z".to_owned());
    unchanged.insert("all_day".to_owned(), "0".to_owned());
    unchanged.insert("location".to_owned(), ev.location.clone());
    unchanged.insert("notes".to_owned(), ev.notes.clone());
    unchanged.insert("attendees".to_owned(), "alice@example.com".to_owned());
    let patch = validate_edit_submit(&unchanged, &initial, true, "UTC").unwrap();
    assert!(patch.is_empty());

    // Cancel confirmation page mentions event title and attendee count.
    let confirm = build_cancel_confirm_form(&ev, WriteScope::Single);
    let flash_plugin_protocol::pages::Page::Form {
        fields,
        submit_title,
        ..
    } = confirm
    else {
        panic!("expected form");
    };
    assert_eq!(submit_title.as_deref(), Some("Cancel Meeting"));
    let flash_plugin_protocol::pages::Field::Description { text, .. } = &fields[0] else {
        panic!("expected description");
    };
    assert!(text.contains("Design Review"));
    assert!(text.contains("1 person"));

    // Suggestions match prefix from RAM snapshot.
    let snap = CalendarSnapshot {
        events: vec![Arc::new(ev)],
        oldest_sync_s: 0,
        window_start: String::new(),
    };
    let sugs = suggest_attendees(&snap, "ali");
    assert_eq!(sugs.len(), 1);
    assert_eq!(sugs[0].value.address, "alice@example.com");

    // Sensitive fields redacted in Debug.
    let draft = sample_draft();
    let dbg = format!("{draft:?}");
    assert!(!dbg.contains("Design Review"));
    assert!(!dbg.contains("Room 4B"));
    assert!(!dbg.contains("Bring slides"));
    assert!(!dbg.contains("alice@example.com"));
}

fn setup_e2e_calendar_core(
    dir: &Scratch,
) -> (Core, std::sync::mpsc::Receiver<Got>, std::path::PathBuf) {
    let fixtures = dir.path().join("fixtures");
    let gdir = fixtures.join("google");
    std::fs::create_dir_all(&gdir).unwrap();
    std::fs::write(
        gdir.join("calendarList.json"),
        r#"{"items":[{"id":"me@example.com","summary":"Work","accessRole":"owner","primary":true,"selected":true,"conferenceProperties":{"allowedConferenceSolutionTypes":["hangoutsMeet"]}}]}"#,
    )
    .unwrap();
    std::fs::write(
        gdir.join("events.json"),
        r#"{"items":[
            {"id":"ev-solo","summary":"Solo Focus","start":{"dateTime":"2026-12-09T10:00:00Z"},"end":{"dateTime":"2026-12-09T10:30:00Z"},"organizer":{"self":true}},
            {"id":"ev-meet","summary":"Team Sync","recurringEventId":"master-1","start":{"dateTime":"2026-12-09T11:00:00Z"},"end":{"dateTime":"2026-12-09T11:30:00Z"},"organizer":{"self":true},"attendees":[{"email":"me@example.com","self":true,"responseStatus":"accepted"},{"email":"peer@example.com","responseStatus":"needsAction"}]},
            {"id":"ev-invite","summary":"External Invite","start":{"dateTime":"2026-12-09T12:00:00Z"},"end":{"dateTime":"2026-12-09T12:30:00Z"},"organizer":{"self":false},"attendees":[{"email":"me@example.com","self":true,"responseStatus":"needsAction"},{"email":"host@example.com","responseStatus":"accepted"}]}
        ]}"#,
    )
    .unwrap();

    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        clock: Some(Arc::new(CoreClock::fixed(1_796_809_800_000))),
        events: Some(sink),
        calendar: true,
        plugin_views: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.set_locale(&crate::plugins::calculator::Locale {
        time_zone: Some("UTC".to_owned()),
        hour_cycle: crate::plugins::calculator::HourCycle::TwentyFour,
        currency: None,
    })
    .unwrap();
    core.test_set_calendar_source(fixtures.to_str().unwrap())
        .unwrap();
    core.setting_set("calendar.enabled", "true").unwrap();
    core.calendar_account_add(CalendarProvider::Google, None, None)
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if core.calendar_service().snapshot().events.len() == 3 {
            break;
        }
        let _ = rx.recv_timeout(Duration::from_millis(20));
    }
    assert_eq!(core.calendar_service().snapshot().events.len(), 3);
    (core, rx, fixtures)
}

#[test]
fn core_calendar_write_end_to_end_native_form_and_row_actions() {
    let dir = Scratch::new("calendar-write", "e2e");
    let (core, rx, fixtures) = setup_e2e_calendar_core(&dir);

    let cals = core.calendar_service().calendars(0);
    assert_eq!(cals.len(), 1);
    assert_ne!(cals[0].flags & CALENDAR_FLAG_WRITABLE, 0);
    assert_ne!(cals[0].flags & CALENDAR_FLAG_DEFAULT, 0);
    core.calendar_set(
        cals[0].account_id,
        cals[0].calendar_id,
        CALENDAR_FLAG_SHOWN | CALENDAR_FLAG_DEFAULT,
    )
    .unwrap();

    let qno = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Calendar,
            limit: 20,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let (block_no, rows) = wait_for_results(&rx, qno).expect("calendar scope rows");
    let solo_idx = rows.iter().position(|r| r.title == "Solo Focus").unwrap();
    let meet_idx = rows.iter().position(|r| r.title == "Team Sync").unwrap();
    let invite_idx = rows
        .iter()
        .position(|r| r.title == "External Invite")
        .unwrap();

    let actions_of = |idx: usize| -> Vec<RowActionKind> {
        core.row_actions(qno, block_no, u32::try_from(idx).unwrap())
            .unwrap()
            .into_iter()
            .map(|a| a.kind)
            .collect()
    };
    let solo_actions = actions_of(solo_idx);
    assert!(solo_actions.contains(&RowActionKind::CalendarEditEvent));
    assert!(solo_actions.contains(&RowActionKind::CalendarDeleteEvent));
    assert!(!solo_actions.contains(&RowActionKind::CalendarRespondAccept));

    let meet_actions = actions_of(meet_idx);
    assert!(meet_actions.contains(&RowActionKind::CalendarEditEvent));
    assert!(meet_actions.contains(&RowActionKind::CalendarEditAll));
    assert!(meet_actions.contains(&RowActionKind::CalendarDeleteEvent));
    assert!(meet_actions.contains(&RowActionKind::CalendarDeleteAll));

    let invite_actions = actions_of(invite_idx);
    assert!(invite_actions.contains(&RowActionKind::CalendarRespondAccept));
    assert!(invite_actions.contains(&RowActionKind::CalendarRespondTentative));
    assert!(invite_actions.contains(&RowActionKind::CalendarRespondDecline));
    assert!(!invite_actions.contains(&RowActionKind::CalendarDeleteEvent));

    core.calendar_event_action("", "create").unwrap();
    let page_no = wait_for_show_page(&rx).expect("create form page_no");
    let (info, _) = core.page_get(CALENDAR_NATIVE_OWNER, page_no).unwrap();
    assert_eq!(info.kind, crate::abi_pages::PageKind::Form);

    let values = BTreeMap::from([
        ("title".to_owned(), "New Launch Meeting".to_owned()),
        ("start".to_owned(), "2026-12-09T14:00:00Z".to_owned()),
        ("end".to_owned(), "2026-12-09T14:30:00Z".to_owned()),
        ("all_day".to_owned(), "0".to_owned()),
        ("calendar".to_owned(), cals[0].calendar_id.to_string()),
        ("repeat".to_owned(), "never".to_owned()),
        ("alert".to_owned(), "10".to_owned()),
        ("video".to_owned(), "1".to_owned()),
    ]);
    core.form_submit(CALENDAR_NATIVE_OWNER, page_no, &values)
        .unwrap();
    assert!(wait_for_message(&rx, "Event created"));
    let log = std::fs::read_to_string(fixtures.join("writes.log")).unwrap();
    assert!(log.contains("google POST events"), "writes.log={log}");

    let meet_key = core
        .row_item_key(qno, block_no, u32::try_from(meet_idx).unwrap())
        .unwrap();
    core.calendar_event_action(&meet_key, "delete").unwrap();
    let confirm_page = wait_for_show_page(&rx).expect("cancel confirm page_no");
    core.page_activate(CALENDAR_NATIVE_OWNER, confirm_page, Pick::Primary as u32)
        .unwrap();
    assert!(wait_for_message(&rx, "Meeting cancelled"));

    let invite_key = core
        .row_item_key(qno, block_no, u32::try_from(invite_idx).unwrap())
        .unwrap();
    core.calendar_event_action(&invite_key, "accept").unwrap();
    assert!(wait_for_message(&rx, "Invitation accepted"));

    core.flush(FLUSH_WAIT).unwrap();
}

fn wait_for_results(
    rx: &std::sync::mpsc::Receiver<Got>,
    target_qno: u64,
) -> Option<(u64, Vec<crate::test_support::block::Row>)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(Got::Results {
            query_no,
            block_no,
            rows,
            ..
        }) = rx.recv_timeout(Duration::from_millis(50))
            && query_no == target_qno
        {
            return Some((block_no, rows));
        }
    }
    None
}

fn wait_for_show_page(rx: &std::sync::mpsc::Receiver<Got>) -> Option<u32> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(Got::PluginAction { plugin, action }) = rx.recv_timeout(Duration::from_millis(50))
            && plugin == CALENDAR_NATIVE_OWNER
            && let Action::ShowPage(arg) = action
            && let Some((target, page_str)) = arg.split_once('\n')
            && target == CALENDAR_NATIVE_OWNER
            && let Ok(n) = page_str.parse::<u32>()
            && n > 0
        {
            return Some(n);
        }
    }
    None
}

fn wait_for_message(rx: &std::sync::mpsc::Receiver<Got>, expected: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(Got::PluginAction { plugin, action }) = rx.recv_timeout(Duration::from_millis(50))
            && plugin == CALENDAR_NATIVE_OWNER
            && let Action::ShowMessage(msg) = action
            && msg == expected
        {
            return true;
        }
    }
    false
}
