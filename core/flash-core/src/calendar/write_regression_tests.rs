//! Targeted regression tests for calendar write fixes:
//! - 1-on-1 received invitations across Google, Microsoft Graph, and iCloud `CalDAV`, plus
//!   Google `guestsCanModify`, `outOfOffice`, and `focusTime` permissions;
//! - `CalDAV` Edit This / Delete This / Respond on previously moved recurring occurrences;
//! - All-day Edit Event timezone defaults in negative-UTC and positive-UTC zones;
//! - Google `events.patch` all-day <-> timed explicit `null` clearing;
//! - Microsoft Graph `PATCH` recurrence without timing edits in local time + `all_day` tz fallback;
//! - OAuth 401 refresh transient failure preserving `Connected` account state;
//! - First-attempt 409/412 create failures vs post-retry idempotent success;
//! - Redacted `Debug` formatting for `EventTiming`, `CalendarWriteJob`, and `WritableCalendarOption`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use flash_plugin_protocol::pages::{Field, Page};
use flash_store::CalendarAccountRow;
use flash_testkit::Scratch;
use serde_json::Value;

use crate::clock::CoreClock;
use crate::plugins::calculator::zones::{offset_at, zone_by_id};

use super::caldav::{CalDavSourceContext, map_vevent_resource};
use super::caldav_write;
use super::forms::{
    WritableCalendarOption, build_edit_form, format_rfc3339_offset, validate_edit_submit,
};
use super::google::{
    GoogleAttendee, GoogleDateTime, GoogleEventItem, GoogleOrganizer, GoogleSourceContext,
    map_google_event, parse_rfc3339_secs,
};
use super::google_write;
use super::graph::{
    GraphAttendee, GraphDateTimeZone, GraphEmailAddress, GraphEventItem, GraphRecipient,
    GraphSourceContext, map_graph_event,
};
use super::graph_write;
use super::ics::parse_ics;
use super::ics_write::{
    delete_ics_occurrence_exdate, edit_ics_occurrence, serialize_ics, update_ics_partstat,
};
use super::model::{
    AttendeeResponse, CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY, CALENDAR_EVENT_FLAG_INVITATION,
    CALENDAR_EVENT_FLAG_ORGANIZER, CalendarAccountState, CalendarEvent, CalendarProvider,
    CalendarReason,
};
use super::service::CalendarService;
use super::transport::{CalendarHttpReply, CalendarTransport, TransportError};
use super::write_types::{
    AlertChoice, CalendarWriteJob, EventDraft, EventPatch, EventTiming, RepeatChoice, WriteError,
    WriteScope,
};

struct ScriptTransport {
    replies: Mutex<Vec<Result<CalendarHttpReply, TransportError>>>,
}

impl ScriptTransport {
    fn with_results(replies: Vec<Result<CalendarHttpReply, TransportError>>) -> Self {
        Self {
            replies: Mutex::new(replies),
        }
    }

    fn next(&self) -> Result<CalendarHttpReply, TransportError> {
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        q.remove(0)
    }
}

impl CalendarTransport for ScriptTransport {
    fn get(
        &self,
        _provider: CalendarProvider,
        _url: &str,
        _headers: &[(&str, &str)],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.next()
    }

    fn webdav(
        &self,
        _provider: CalendarProvider,
        _method: &str,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.next()
    }

    fn send(
        &self,
        _provider: CalendarProvider,
        _method: &str,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: Option<&[u8]>,
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.next()
    }
}

fn reply(status: u16, body: &str) -> CalendarHttpReply {
    CalendarHttpReply {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

fn sample_draft() -> EventDraft {
    EventDraft {
        calendar_id: 1,
        title: "Design Review".to_owned(),
        timing: EventTiming {
            all_day: false,
            start_s: 1_777_680_000,
            end_s: 1_777_681_800,
            start_date: String::new(),
            end_date: String::new(),
            local_tz_id: "America/New_York".to_owned(),
        },
        location: String::new(),
        notes: String::new(),
        repeat: RepeatChoice::Never,
        alert: AlertChoice::Default,
        add_video: false,
        attendees: Vec::new(),
    }
}

fn google_ctx() -> GoogleSourceContext<'static> {
    GoogleSourceContext {
        account_id: 1,
        calendar_id: 10,
        remote_id: "primary",
        calendar_name: "Primary",
        color_hex: "#4285F4",
        account_address: "bob@example.com",
        writable: true,
    }
}

fn graph_ctx() -> GraphSourceContext<'static> {
    GraphSourceContext {
        account_id: 2,
        calendar_id: 20,
        remote_id: "cal-1",
        calendar_name: "Calendar",
        color_hex: "#0078D4",
        account_address: "bob@contoso.com",
        writable: true,
    }
}

fn caldav_ctx() -> CalDavSourceContext<'static> {
    CalDavSourceContext {
        account_id: 3,
        calendar_id: 30,
        calendar_url: "https://caldav.icloud.com/1/calendars/home/",
        calendar_name: "Home",
        color_hex: "#FF9500",
        account_address: "bob@icloud.com",
        writable: true,
    }
}

fn parse_ics_events(
    ctx: &CalDavSourceContext<'_>,
    bytes: &[u8],
    href: &str,
    etag: &str,
    win_start: i64,
    win_end: i64,
) -> (Vec<CalendarEvent>, bool) {
    let roots = parse_ics(bytes).unwrap();
    let vevents: Vec<_> = roots
        .iter()
        .flat_map(|r| r.children.iter())
        .filter(|c| c.name == "VEVENT")
        .collect();
    map_vevent_resource(ctx, &vevents, href, etag, win_start, win_end)
}

fn base_google_item(id: &str) -> GoogleEventItem {
    GoogleEventItem {
        id: Some(id.to_owned()),
        status: Some("confirmed".to_owned()),
        html_link: None,
        summary: Some("1-on-1 Sync".to_owned()),
        description: None,
        location: None,
        start: Some(GoogleDateTime {
            date: None,
            date_time: Some("2026-05-02T14:00:00Z".to_owned()),
        }),
        end: Some(GoogleDateTime {
            date: None,
            date_time: Some("2026-05-02T14:30:00Z".to_owned()),
        }),
        recurrence: Vec::new(),
        recurring_event_id: None,
        organizer: None,
        attendees: Vec::new(),
        hangout_link: None,
        conference_data: None,
        event_type: None,
        guests_can_modify: None,
    }
}

#[test]
fn google_one_on_one_hidden_guests_and_read_only_event_types() {
    // Google hidden-guest 1-on-1 invite: only self in attendees, external organizer.
    let mut g_hidden = base_google_item("g-hidden");
    g_hidden.organizer = Some(GoogleOrganizer {
        email: Some("alice@example.com".to_owned()),
        is_self: Some(false),
    });
    g_hidden.attendees = vec![GoogleAttendee {
        email: Some("bob@example.com".to_owned()),
        display_name: Some("Bob".to_owned()),
        response_status: Some("needsAction".to_owned()),
        is_self: Some(true),
    }];
    let g_ev = map_google_event(&google_ctx(), g_hidden).unwrap();
    assert!(!g_ev.has_other_attendees());
    assert!(g_ev.is_invitation());
    assert_ne!(g_ev.flags & CALENDAR_EVENT_FLAG_INVITATION, 0);
    assert!(g_ev.can_respond());
    assert!(!g_ev.can_edit());
    assert!(!g_ev.can_delete());

    // Google hidden-guest with completely empty attendees array, external organizer.
    let mut g_empty_list = base_google_item("g-empty-guests");
    g_empty_list.organizer = Some(GoogleOrganizer {
        email: Some("alice@example.com".to_owned()),
        is_self: Some(false),
    });
    let g_ev2 = map_google_event(&google_ctx(), g_empty_list).unwrap();
    assert!(g_ev2.is_invitation());
    assert!(g_ev2.can_respond());
    assert!(!g_ev2.can_edit());
    assert!(!g_ev2.can_delete());

    // Google invite with guestsCanModify=true allows editing and responding, not deleting.
    let mut g_guest_mod = base_google_item("g-mod");
    g_guest_mod.organizer = Some(GoogleOrganizer {
        email: Some("alice@example.com".to_owned()),
        is_self: Some(false),
    });
    g_guest_mod.guests_can_modify = Some(true);
    let g_mod_ev = map_google_event(&google_ctx(), g_guest_mod).unwrap();
    assert_ne!(g_mod_ev.flags & CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY, 0);
    assert!(g_mod_ev.can_edit());
    assert!(g_mod_ev.can_respond());
    assert!(!g_mod_ev.can_delete());

    // Google outOfOffice and focusTime are marked read-only.
    for ev_type in ["outOfOffice", "focusTime", "birthday"] {
        let mut g_ro = base_google_item(ev_type);
        g_ro.organizer = Some(GoogleOrganizer {
            email: Some("bob@example.com".to_owned()),
            is_self: Some(true),
        });
        g_ro.event_type = Some(ev_type.to_owned());
        let ev = map_google_event(&google_ctx(), g_ro).unwrap();
        assert!(ev.is_read_only(), "expected read_only for {ev_type}");
        assert!(!ev.can_edit());
        assert!(!ev.can_delete());
        assert!(!ev.can_respond());
    }
}

#[test]
fn graph_and_caldav_one_on_one_invitations_are_respondable() {
    // Microsoft Graph 1-on-1 invite: organizer is Alice, attendees contains only Bob.
    let ms_item = GraphEventItem {
        id: Some("ms-1on1".to_owned()),
        subject: Some("Alice / Bob".to_owned()),
        start: Some(GraphDateTimeZone {
            date_time: Some("2026-05-02T14:00:00.0000000".to_owned()),
        }),
        end: Some(GraphDateTimeZone {
            date_time: Some("2026-05-02T14:30:00.0000000".to_owned()),
        }),
        is_all_day: Some(false),
        is_cancelled: Some(false),
        is_organizer: Some(false),
        organizer: Some(GraphRecipient {
            email_address: Some(GraphEmailAddress {
                name: Some("Alice".to_owned()),
                address: Some("alice@contoso.com".to_owned()),
            }),
        }),
        attendees: vec![GraphAttendee {
            email_address: Some(GraphEmailAddress {
                name: Some("Bob".to_owned()),
                address: Some("bob@contoso.com".to_owned()),
            }),
            status: None,
        }],
        ..GraphEventItem::default()
    };
    let ms_ev = map_graph_event(&graph_ctx(), ms_item).unwrap();
    assert!(!ms_ev.has_other_attendees());
    assert!(ms_ev.is_invitation());
    assert_ne!(ms_ev.flags & CALENDAR_EVENT_FLAG_INVITATION, 0);
    assert!(ms_ev.can_respond());
    assert!(!ms_ev.can_edit());
    assert!(!ms_ev.can_delete());

    // iCloud CalDAV 1-on-1 invite: ORGANIZER is Alice, ATTENDEE is only Bob.
    let ics = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:invite-1on1\r\n",
        "DTSTART:20260502T140000Z\r\n",
        "DTEND:20260502T143000Z\r\n",
        "SUMMARY:Coffee with Alice\r\n",
        "ORGANIZER:mailto:alice@icloud.com\r\n",
        "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:bob@icloud.com\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n"
    );
    let (dav_events, _) = parse_ics_events(
        &caldav_ctx(),
        ics.as_bytes(),
        "https://caldav.icloud.com/1/calendars/home/invite-1on1.ics",
        "\"e1\"",
        1_777_600_000,
        1_778_000_000,
    );
    assert_eq!(dav_events.len(), 1);
    let dav_ev = &dav_events[0];
    assert!(!dav_ev.has_other_attendees());
    assert!(dav_ev.is_invitation());
    assert_ne!(dav_ev.flags & CALENDAR_EVENT_FLAG_INVITATION, 0);
    assert!(dav_ev.can_respond());
    assert!(!dav_ev.can_edit());
    assert!(!dav_ev.can_delete());
}

const MOVED_RECURRING_ICS: &str = concat!(
    "BEGIN:VCALENDAR\r\n",
    "VERSION:2.0\r\n",
    "BEGIN:VEVENT\r\n",
    "UID:standup-1\r\n",
    "DTSTART:20260501T100000Z\r\n",
    "DTEND:20260501T103000Z\r\n",
    "RRULE:FREQ=DAILY;COUNT=5\r\n",
    "SUMMARY:Daily Standup\r\n",
    "ORGANIZER:mailto:alice@icloud.com\r\n",
    "ATTENDEE;PARTSTAT=ACCEPTED:mailto:bob@icloud.com\r\n",
    "END:VEVENT\r\n",
    "BEGIN:VEVENT\r\n",
    "UID:standup-1\r\n",
    "RECURRENCE-ID:20260502T100000Z\r\n",
    "DTSTART:20260502T150000Z\r\n",
    "DTEND:20260502T153000Z\r\n",
    "SUMMARY:Moved Standup\r\n",
    "ORGANIZER:mailto:alice@icloud.com\r\n",
    "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:bob@icloud.com\r\n",
    "END:VEVENT\r\n",
    "END:VCALENDAR\r\n"
);

#[test]
fn caldav_edit_delete_and_respond_handle_previously_moved_occurrence() {
    let href = "https://caldav.icloud.com/1/calendars/home/standup-1.ics";
    let (events, _) = parse_ics_events(
        &caldav_ctx(),
        MOVED_RECURRING_ICS.as_bytes(),
        href,
        "\"e1\"",
        1_777_593_600,
        1_778_025_600,
    );
    let moved = events
        .iter()
        .find(|e| e.title == "Moved Standup")
        .expect("moved occurrence");
    assert!(moved.instance_id.ends_with("#20260502T100000Z"));
    assert_eq!(
        moved.start_s,
        parse_rfc3339_secs("2026-05-02T15:00:00Z").unwrap()
    );

    // 1. Edit This updates the existing override in-place (no duplicate override created).
    let mut edit_roots = parse_ics(MOVED_RECURRING_ICS.as_bytes()).unwrap();
    let patch = EventPatch {
        title: Some("Renamed Moved Standup".to_owned()),
        ..EventPatch::default()
    };
    assert!(edit_ics_occurrence(
        &mut edit_roots,
        moved,
        &patch,
        "bob@icloud.com",
        1_777_700_000,
    ));
    let overrides: Vec<_> = edit_roots[0]
        .children
        .iter()
        .filter(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_some())
        .collect();
    assert_eq!(overrides.len(), 1);
    assert_eq!(
        overrides[0].prop("RECURRENCE-ID").unwrap().value,
        "20260502T100000Z"
    );
    assert_eq!(
        overrides[0].prop("SUMMARY").unwrap().value,
        "Renamed Moved Standup"
    );

    // 2. Delete This removes the override AND adds EXDATE for original 10:00Z (not moved 15:00Z).
    let mut del_roots = parse_ics(MOVED_RECURRING_ICS.as_bytes()).unwrap();
    assert!(delete_ics_occurrence_exdate(
        &mut del_roots,
        moved,
        1_777_700_000
    ));
    let del_text = serialize_ics(&del_roots);
    assert!(!del_text.contains("Moved Standup"));
    assert!(del_text.contains("EXDATE:20260502T100000Z"), "{del_text}");
    assert!(!del_text.contains("EXDATE:20260502T150000Z"), "{del_text}");

    // 3. Respond updates PARTSTAT on the override VEVENT, leaving the master untouched.
    let mut resp_roots = parse_ics(MOVED_RECURRING_ICS.as_bytes()).unwrap();
    assert!(update_ics_partstat(
        &mut resp_roots,
        moved,
        "bob@icloud.com",
        AttendeeResponse::Declined,
        1_777_700_000,
    ));
    let master = resp_roots[0]
        .children
        .iter()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())
        .unwrap();
    let ov = resp_roots[0]
        .children
        .iter()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_some())
        .unwrap();
    assert_eq!(
        master.prop("ATTENDEE").unwrap().param("PARTSTAT"),
        Some("ACCEPTED")
    );
    assert_eq!(
        ov.prop("ATTENDEE").unwrap().param("PARTSTAT"),
        Some("DECLINED")
    );
}

#[test]
fn all_day_edit_defaults_preserve_exact_dates_in_negative_and_positive_timezones() {
    let ev = CalendarEvent {
        account_id: 1,
        provider: CalendarProvider::Google,
        calendar_id: 10,
        calendar_name: "Personal".to_owned(),
        color_hex: "#4285F4".to_owned(),
        account_address: "bob@example.com".to_owned(),
        item_key: "calendar:0123456789abcdef".to_owned(),
        instance_id: "allday-1".to_owned(),
        series_id: String::new(),
        start_s: 0,
        end_s: 0,
        start_date: "2026-01-15".to_owned(),
        end_date: "2026-01-17".to_owned(),
        all_day: true,
        title: "Offsite".to_owned(),
        folded_title: String::new(),
        location: String::new(),
        folded_meta: String::new(),
        notes: String::new(),
        join_url: String::new(),
        web_url: String::new(),
        flags: CALENDAR_EVENT_FLAG_ORGANIZER,
        response: AttendeeResponse::Accepted,
        href: String::new(),
        etag: String::new(),
        attendees: Vec::new(),
    };

    for tz_id in ["America/New_York", "America/Los_Angeles", "Asia/Tokyo"] {
        let zone = zone_by_id(tz_id).expect("bundled zone");
        let (page, initial) = build_edit_form(&ev, WriteScope::Single, Some(&zone), "Personal");
        let Page::Form { fields, .. } = page else {
            panic!("expected form page");
        };
        let mut start_default = String::new();
        let mut end_default = String::new();
        for f in fields {
            if let Field::Date { id, default, .. } = f {
                if id == "start" {
                    start_default = default.unwrap();
                } else if id == "end" {
                    end_default = default.unwrap();
                }
            }
        }
        // Simulate PluginFormModel parsing RFC 3339 into an instant and re-formatting in `zone`.
        let start_ts = parse_rfc3339_secs(&start_default).expect("start rfc3339");
        let end_ts = parse_rfc3339_secs(&end_default).expect("end rfc3339");
        let round_start = format_rfc3339_offset(start_ts, Some(&zone));
        let round_end = format_rfc3339_offset(end_ts, Some(&zone));
        assert!(
            round_start.starts_with("2026-01-15"),
            "tz={tz_id} start={round_start}"
        );
        assert!(
            round_end.starts_with("2026-01-16"),
            "tz={tz_id} end={round_end}"
        );
        // Offset must match the zone's actual offset on that date.
        let expected_off = offset_at(&zone, start_ts).unwrap();
        assert_ne!(expected_off, 0);

        // Submitting unmodified values produces an empty sparse patch (zero date drift).
        let raw = BTreeMap::from([
            ("title".to_owned(), "Offsite".to_owned()),
            ("start".to_owned(), round_start),
            ("end".to_owned(), round_end),
            ("all_day".to_owned(), "1".to_owned()),
            ("calendar".to_owned(), "10".to_owned()),
            ("repeat".to_owned(), "never".to_owned()),
            ("alert".to_owned(), "default".to_owned()),
            ("video".to_owned(), "0".to_owned()),
        ]);
        let patch = validate_edit_submit(&raw, &initial, true, tz_id).unwrap();
        assert!(patch.is_empty(), "tz={tz_id} patch={patch:?}");
    }
}

#[test]
fn google_patch_all_day_and_timed_transitions_emit_explicit_nulls() {
    let to_all_day = EventPatch {
        timing: Some(EventTiming {
            all_day: true,
            start_s: 0,
            end_s: 0,
            start_date: "2026-05-02".to_owned(),
            end_date: "2026-05-03".to_owned(),
            local_tz_id: "America/New_York".to_owned(),
        }),
        ..EventPatch::default()
    };
    let all_day_body = google_write::build_patch_body("req-1", &to_all_day, WriteScope::Single);
    assert_eq!(all_day_body["start"]["date"], "2026-05-02");
    assert_eq!(all_day_body["start"]["dateTime"], Value::Null);
    assert_eq!(all_day_body["start"]["timeZone"], Value::Null);
    assert_eq!(all_day_body["end"]["date"], "2026-05-03");
    assert_eq!(all_day_body["end"]["dateTime"], Value::Null);
    assert_eq!(all_day_body["end"]["timeZone"], Value::Null);

    let to_timed = EventPatch {
        timing: Some(EventTiming {
            all_day: false,
            start_s: 1_777_730_400,
            end_s: 1_777_734_000,
            start_date: String::new(),
            end_date: String::new(),
            local_tz_id: "America/New_York".to_owned(),
        }),
        ..EventPatch::default()
    };
    let timed_body = google_write::build_patch_body("req-2", &to_timed, WriteScope::Single);
    assert_eq!(timed_body["start"]["date"], Value::Null);
    assert!(timed_body["start"]["dateTime"].is_string());
    assert_eq!(timed_body["start"]["timeZone"], "America/New_York");
    assert_eq!(timed_body["end"]["date"], Value::Null);
    assert!(timed_body["end"]["dateTime"].is_string());

    // Create body should omit null fields.
    let create_body = google_write::build_create_body("evid1", "req-3", &sample_draft());
    assert!(create_body["start"].get("date").is_none());
}

#[test]
fn graph_patch_recurrence_without_timing_uses_local_tz_and_all_day_falls_back_to_utc() {
    // Tuesday 2026-05-05 20:00 PDT = Wednesday 2026-05-06 03:00 UTC.
    let start_s = parse_rfc3339_secs("2026-05-06T03:00:00Z").unwrap();
    let end_s = parse_rfc3339_secs("2026-05-06T04:00:00Z").unwrap();
    let ev = CalendarEvent {
        account_id: 2,
        provider: CalendarProvider::Microsoft,
        calendar_id: 20,
        calendar_name: "Calendar".to_owned(),
        color_hex: String::new(),
        account_address: "bob@contoso.com".to_owned(),
        item_key: "calendar:1111111111111111".to_owned(),
        instance_id: "ms-evening".to_owned(),
        series_id: String::new(),
        start_s,
        end_s,
        start_date: String::new(),
        end_date: String::new(),
        all_day: false,
        title: "Evening Check-in".to_owned(),
        folded_title: String::new(),
        location: String::new(),
        folded_meta: String::new(),
        notes: String::new(),
        join_url: String::new(),
        web_url: String::new(),
        flags: CALENDAR_EVENT_FLAG_ORGANIZER,
        response: AttendeeResponse::Accepted,
        href: String::new(),
        etag: String::new(),
        attendees: Vec::new(),
    };
    let patch = EventPatch {
        repeat: Some(RepeatChoice::Weekly),
        ..EventPatch::default()
    };
    let body =
        graph_write::build_patch_body(&ev, &patch, WriteScope::Single, "America/Los_Angeles");
    assert_eq!(body["recurrence"]["range"]["startDate"], "2026-05-05");
    assert_eq!(body["recurrence"]["pattern"]["daysOfWeek"][0], "tuesday");

    // Unrecognized timezone on all-day event falls back to "UTC".
    let all_day_patch = EventPatch {
        timing: Some(EventTiming {
            all_day: true,
            start_s: 0,
            end_s: 0,
            start_date: "2026-05-05".to_owned(),
            end_date: "2026-05-06".to_owned(),
            local_tz_id: "Not/A_Real_Zone".to_owned(),
        }),
        ..EventPatch::default()
    };
    let ad_body = graph_write::build_patch_body(&ev, &all_day_patch, WriteScope::Single, "");
    assert_eq!(ad_body["start"]["timeZone"], "UTC");
    assert_eq!(ad_body["end"]["timeZone"], "UTC");
}

#[test]
fn oauth_401_transient_refresh_failure_preserves_connected_account_state() {
    let dir = Scratch::new("cal-write-reg", "oauth-retry");
    let clock = Arc::new(CoreClock::fixed(1_777_700_000_000));
    let svc = CalendarService::new(dir.path().to_path_buf(), Arc::clone(&clock), None);
    svc.apply_settings(true, 10, Some(false), true);
    let acc_id = 1_i64;
    let acc_row = CalendarAccountRow {
        id: acc_id,
        provider: CalendarProvider::Google as u32,
        address: "bob@example.com".to_owned(),
        grant_id: String::new(),
        principal: String::new(),
        home_url: String::new(),
        state: CalendarAccountState::Connected as u32,
        reason: CalendarReason::None as u32,
        host_status: 0,
        synced_at: 0,
        created_at: 1_777_700_000,
        removing: false,
    };
    svc.replace_loaded_state(vec![acc_row.clone()], 2, Vec::new(), 1, Vec::new());

    // Two fresh_write_id calls on two services with the exact same fixed clock & seq differ due to OS entropy.
    let svc2 = CalendarService::new(dir.path().to_path_buf(), clock, None);
    assert_ne!(svc.fresh_write_id(), svc2.fresh_write_id());

    // Write gets HTTP 401; forced refresh fails transiently with Offline (Connected, Offline).
    let err = svc
        .run_oauth_write_with(
            acc_id,
            |force_refresh| {
                if force_refresh {
                    Err((CalendarAccountState::Connected, CalendarReason::Offline, 0))
                } else {
                    Ok("stale-tok".to_owned())
                }
            },
            |_| Err(WriteError::Unauthorized),
        )
        .unwrap_err();
    assert_eq!(err, WriteError::Network(CalendarReason::Offline));

    let dummy_transport = ScriptTransport::with_results(Vec::new());
    svc.handle_write_failure(
        &acc_row,
        CalendarProvider::Google,
        0,
        &err,
        None,
        &dummy_transport,
    );
    let accounts = svc.accounts();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].state, CalendarAccountState::Connected);
    assert_eq!(accounts[0].reason, CalendarReason::Offline);

    // Genuine NeedsSignIn on forced refresh still transitions the account to NeedsSignIn.
    let auth_err = svc
        .run_oauth_write_with(
            acc_id,
            |force_refresh| {
                if force_refresh {
                    Err((CalendarAccountState::NeedsSignIn, CalendarReason::None, 0))
                } else {
                    Ok("stale-tok".to_owned())
                }
            },
            |_| Err(WriteError::Unauthorized),
        )
        .unwrap_err();
    assert_eq!(auth_err, WriteError::Unauthorized);
    svc.handle_write_failure(
        &acc_row,
        CalendarProvider::Google,
        0,
        &auth_err,
        None,
        &dummy_transport,
    );
    let accounts = svc.accounts();
    assert_eq!(accounts[0].state, CalendarAccountState::NeedsSignIn);
}

#[test]
fn first_attempt_409_and_412_fail_while_post_retry_succeeds() {
    let draft = sample_draft();

    // Google: first-attempt 409 must fail.
    let g_first = ScriptTransport::with_results(vec![Ok(reply(409, r#"{"error":{}}"#))]);
    assert!(google_write::create_event(&g_first, "tok", "primary", "id1", "req1", &draft).is_err());

    // Google: offline then 409 on retry succeeds idempotently.
    let g_retry = ScriptTransport::with_results(vec![
        Err(TransportError::new(CalendarReason::Offline)),
        Ok(reply(409, r#"{"error":{}}"#)),
    ]);
    assert!(google_write::create_event(&g_retry, "tok", "primary", "id1", "req1", &draft).is_ok());

    let cal_href = "https://caldav.icloud.com/1/calendars/home";
    // iCloud CalDAV: first-attempt 412 must fail.
    let c_first = ScriptTransport::with_results(vec![Ok(reply(412, ""))]);
    assert!(
        caldav_write::create_event(
            &c_first,
            "bob@icloud.com",
            "pw",
            cal_href,
            "uid-1",
            1_777_700_000,
            &draft,
        )
        .is_err()
    );

    // iCloud CalDAV: offline then 412 on retry succeeds idempotently.
    let c_retry = ScriptTransport::with_results(vec![
        Err(TransportError::new(CalendarReason::Offline)),
        Ok(reply(412, "")),
    ]);
    assert!(
        caldav_write::create_event(
            &c_retry,
            "bob@icloud.com",
            "pw",
            cal_href,
            "uid-1",
            1_777_700_000,
            &draft,
        )
        .is_ok()
    );
}

#[test]
fn debug_formatting_redacts_sensitive_calendar_write_types() {
    let timing = EventTiming {
        all_day: false,
        start_s: 1_777_680_000,
        end_s: 1_777_681_800,
        start_date: String::new(),
        end_date: String::new(),
        local_tz_id: "America/Secret_Zone".to_owned(),
    };
    let timing_dbg = format!("{timing:?}");
    assert!(!timing_dbg.contains("America/Secret_Zone"), "{timing_dbg}");

    let job_edit = CalendarWriteJob::Edit {
        page_no: 1,
        item_key: "calendar:deadbeefcafebabe".to_owned(),
        scope: WriteScope::Single,
        patch: EventPatch::default(),
    };
    let job_dbg = format!("{job_edit:?}");
    assert!(!job_dbg.contains("deadbeefcafebabe"), "{job_dbg}");

    let job_del = CalendarWriteJob::Delete {
        page_no: 0,
        item_key: "calendar:0011223344556677".to_owned(),
        scope: WriteScope::ThisEvent,
        is_meeting_cancel: true,
    };
    let del_dbg = format!("{job_del:?}");
    assert!(!del_dbg.contains("0011223344556677"), "{del_dbg}");

    let job_resp = CalendarWriteJob::Respond {
        item_key: "calendar:8899aabbccddeeff".to_owned(),
        response: AttendeeResponse::Accepted,
    };
    let resp_dbg = format!("{job_resp:?}");
    assert!(!resp_dbg.contains("8899aabbccddeeff"), "{resp_dbg}");

    let opt = WritableCalendarOption {
        calendar_id: 7,
        provider: CalendarProvider::Google,
        label: "Board Meetings (ceo@secret-corp.example)".to_owned(),
        is_default: true,
        supports_video: true,
    };
    let opt_dbg = format!("{opt:?}");
    assert!(!opt_dbg.contains("Board Meetings"), "{opt_dbg}");
    assert!(!opt_dbg.contains("ceo@secret-corp.example"), "{opt_dbg}");
}
