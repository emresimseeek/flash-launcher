//! Google Calendar API v3 write client: create (`events.insert`), edit (`events.patch`),
//! delete (`events.delete`), and invitation response (`GET` + `PATCH` self attendee).

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tracing::warn;

use crate::plugins::calculator::zones::{offset_at, zone_by_id};

use super::model::{
    AttendeeResponse, CALENDAR_REPLY_BYTES, CalendarEvent, CalendarProvider, CalendarReason,
    unix_to_local_parts,
};
use super::transport::{CalendarTransport, GOOGLE_API_HOST};
use super::write_types::{
    AlertChoice, EventDraft, EventPatch, EventTiming, RepeatChoice, WriteError, WriteScope,
};

/// Creates a new event in Google Calendar using a caller-supplied base32hex `event_id` for
/// idempotent single-retry safety on dropped replies.
pub fn create_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    remote_calendar_id: &str,
    event_id: &str,
    request_id: &str,
    draft: &EventDraft,
) -> Result<(), WriteError> {
    let encoded_cal = utf8_percent_encode(remote_calendar_id, NON_ALPHANUMERIC).to_string();
    let send_updates = if draft.attendees.is_empty() {
        "none"
    } else {
        "all"
    };
    let mut url = format!(
        "https://{GOOGLE_API_HOST}/calendar/v3/calendars/{encoded_cal}/events?sendUpdates={send_updates}"
    );
    if draft.add_video {
        url.push_str("&conferenceDataVersion=1");
    }
    let body_json = build_create_body(event_id, request_id, draft);
    let body =
        serde_json::to_vec(&body_json).map_err(|_| WriteError::Network(CalendarReason::Server))?;
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];

    // Idempotent create: retry once immediately on a network drop using the same client event id.
    let (reply, retried) = match transport.send(
        CalendarProvider::Google,
        "POST",
        &url,
        &headers,
        Some(&body),
        CALENDAR_REPLY_BYTES,
    ) {
        Ok(r) => (r, false),
        Err(err) if err.reason == CalendarReason::Offline => (
            transport
                .send(
                    CalendarProvider::Google,
                    "POST",
                    &url,
                    &headers,
                    Some(&body),
                    CALENDAR_REPLY_BYTES,
                )
                .map_err(|e| WriteError::Network(e.reason))?,
            true,
        ),
        Err(err) => return Err(WriteError::Network(err.reason)),
    };
    // 409 on retry means the first attempt already created the event with this client id.
    if retried && reply.status == 409 {
        return Ok(());
    }
    check_google_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Patches only changed fields of an existing Google Calendar event (`instance_id` for single or
/// "This Event", `series_id` for "All Events").
pub fn patch_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    remote_calendar_id: &str,
    event: &CalendarEvent,
    scope: WriteScope,
    request_id: &str,
    patch: &EventPatch,
) -> Result<(), WriteError> {
    if patch.is_empty() {
        return Ok(());
    }
    let target_id = resolve_google_target_id(event, scope);
    let encoded_cal = utf8_percent_encode(remote_calendar_id, NON_ALPHANUMERIC).to_string();
    let encoded_ev = utf8_percent_encode(target_id, NON_ALPHANUMERIC).to_string();
    let has_attendees = patch
        .attendees
        .as_ref()
        .map_or_else(|| event.has_other_attendees(), |a| !a.is_empty());
    let send_updates = if has_attendees { "all" } else { "none" };
    let mut url = format!(
        "https://{GOOGLE_API_HOST}/calendar/v3/calendars/{encoded_cal}/events/{encoded_ev}?sendUpdates={send_updates}"
    );
    if patch.add_video == Some(true) {
        url.push_str("&conferenceDataVersion=1");
    }
    let body_json = build_patch_body(request_id, patch, scope);
    let body =
        serde_json::to_vec(&body_json).map_err(|_| WriteError::Network(CalendarReason::Server))?;
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    let reply = transport
        .send(
            CalendarProvider::Google,
            "PATCH",
            &url,
            &headers,
            Some(&body),
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_google_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Deletes a Google Calendar event or recurring series master.
pub fn delete_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    remote_calendar_id: &str,
    event: &CalendarEvent,
    scope: WriteScope,
    notify_attendees: bool,
) -> Result<(), WriteError> {
    let target_id = resolve_google_target_id(event, scope);
    let encoded_cal = utf8_percent_encode(remote_calendar_id, NON_ALPHANUMERIC).to_string();
    let encoded_ev = utf8_percent_encode(target_id, NON_ALPHANUMERIC).to_string();
    let send_updates = if notify_attendees { "all" } else { "none" };
    let url = format!(
        "https://{GOOGLE_API_HOST}/calendar/v3/calendars/{encoded_cal}/events/{encoded_ev}?sendUpdates={send_updates}"
    );
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Accept", "application/json"),
    ];
    let reply = transport
        .send(
            CalendarProvider::Google,
            "DELETE",
            &url,
            &headers,
            None,
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_google_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Responds to a Google Calendar invitation: reads the current `attendees` array first so no other
/// attendee is dropped (Google array patches overwrite), updates the `self` entry's
/// `responseStatus`, and sends `PATCH` with `sendUpdates=all`.
pub fn respond_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    remote_calendar_id: &str,
    event: &CalendarEvent,
    response: AttendeeResponse,
) -> Result<(), WriteError> {
    let encoded_cal = utf8_percent_encode(remote_calendar_id, NON_ALPHANUMERIC).to_string();
    let encoded_ev = utf8_percent_encode(&event.instance_id, NON_ALPHANUMERIC).to_string();
    let get_url = format!(
        "https://{GOOGLE_API_HOST}/calendar/v3/calendars/{encoded_cal}/events/{encoded_ev}?fields=attendees"
    );
    let auth = format!("Bearer {access_token}");
    let get_headers = [("Authorization", auth.as_str())];
    let get_reply = transport
        .get(
            CalendarProvider::Google,
            &get_url,
            &get_headers,
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_google_write_status(
        get_reply.status,
        get_reply.header("retry-after"),
        &get_reply.body,
    )?;

    let mut attendees = parse_raw_attendees(&get_reply.body, event);
    let wire_status = google_response_status(response);
    let mut updated_self = false;
    for entry in &mut attendees {
        let is_self = entry.get("self").and_then(Value::as_bool).unwrap_or(false)
            || entry.get("email").and_then(Value::as_str).is_some_and(|e| {
                !event.account_address.is_empty() && e.eq_ignore_ascii_case(&event.account_address)
            });
        if is_self && let Some(obj) = entry.as_object_mut() {
            obj.insert(
                "responseStatus".to_owned(),
                Value::String(wire_status.to_owned()),
            );
            updated_self = true;
        }
    }
    if !updated_self && !event.account_address.is_empty() {
        attendees.push(json!({
            "email": event.account_address,
            "responseStatus": wire_status,
        }));
    }

    let patch_url = format!(
        "https://{GOOGLE_API_HOST}/calendar/v3/calendars/{encoded_cal}/events/{encoded_ev}?sendUpdates=all"
    );
    let body = serde_json::to_vec(&json!({ "attendees": attendees }))
        .map_err(|_| WriteError::Network(CalendarReason::Server))?;
    let patch_headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    let reply = transport
        .send(
            CalendarProvider::Google,
            "PATCH",
            &patch_url,
            &patch_headers,
            Some(&body),
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_google_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Builds the JSON request body for Google `events.insert`.
#[must_use]
pub fn build_create_body(event_id: &str, request_id: &str, draft: &EventDraft) -> Value {
    let mut map = Map::new();
    if !event_id.is_empty() {
        map.insert("id".to_owned(), Value::String(event_id.to_owned()));
    }
    map.insert("summary".to_owned(), Value::String(draft.title.clone()));
    let (start_val, end_val) = build_google_timing(&draft.timing, false);
    map.insert("start".to_owned(), start_val);
    map.insert("end".to_owned(), end_val);
    if !draft.location.is_empty() {
        map.insert("location".to_owned(), Value::String(draft.location.clone()));
    }
    if !draft.notes.is_empty() {
        map.insert("description".to_owned(), Value::String(draft.notes.clone()));
    }
    if let Some(rrule) = draft.repeat.to_rrule() {
        map.insert(
            "recurrence".to_owned(),
            Value::Array(vec![Value::String(format!("RRULE:{rrule}"))]),
        );
    }
    if let Some(rem) = build_google_reminders(draft.alert) {
        map.insert("reminders".to_owned(), rem);
    }
    if draft.add_video {
        map.insert("conferenceData".to_owned(), build_meet_request(request_id));
    }
    if !draft.attendees.is_empty() {
        let list: Vec<Value> = draft
            .attendees
            .iter()
            .map(|e| json!({ "email": e }))
            .collect();
        map.insert("attendees".to_owned(), Value::Array(list));
    }
    Value::Object(map)
}

/// Builds a sparse JSON patch body containing ONLY changed fields for Google `events.patch`.
#[must_use]
pub fn build_patch_body(request_id: &str, patch: &EventPatch, scope: WriteScope) -> Value {
    let mut map = Map::new();
    if let Some(title) = &patch.title {
        map.insert("summary".to_owned(), Value::String(title.clone()));
    }
    if let Some(timing) = &patch.timing {
        let (start_val, end_val) = build_google_timing(timing, true);
        map.insert("start".to_owned(), start_val);
        map.insert("end".to_owned(), end_val);
    }
    if let Some(location) = &patch.location {
        map.insert("location".to_owned(), Value::String(location.clone()));
    }
    if let Some(notes) = &patch.notes {
        map.insert("description".to_owned(), Value::String(notes.clone()));
    }
    if scope != WriteScope::ThisEvent
        && let Some(repeat) = patch.repeat
    {
        match repeat {
            RepeatChoice::Custom => {}
            RepeatChoice::Never => {
                map.insert("recurrence".to_owned(), Value::Array(Vec::new()));
            }
            other => {
                if let Some(rrule) = other.to_rrule() {
                    map.insert(
                        "recurrence".to_owned(),
                        Value::Array(vec![Value::String(format!("RRULE:{rrule}"))]),
                    );
                }
            }
        }
    }
    if let Some(alert) = patch.alert {
        if let Some(rem) = build_google_reminders(alert) {
            map.insert("reminders".to_owned(), rem);
        } else {
            map.insert("reminders".to_owned(), json!({ "useDefault": true }));
        }
    }
    if patch.add_video == Some(true) {
        map.insert("conferenceData".to_owned(), build_meet_request(request_id));
    }
    if let Some(attendees) = &patch.attendees {
        let list: Vec<Value> = attendees.iter().map(|e| json!({ "email": e })).collect();
        map.insert("attendees".to_owned(), Value::Array(list));
    }
    Value::Object(map)
}

fn build_google_timing(timing: &EventTiming, for_patch: bool) -> (Value, Value) {
    if timing.all_day {
        if for_patch {
            return (
                json!({
                    "date": timing.start_date,
                    "dateTime": Value::Null,
                    "timeZone": Value::Null,
                }),
                json!({
                    "date": timing.end_date,
                    "dateTime": Value::Null,
                    "timeZone": Value::Null,
                }),
            );
        }
        return (
            json!({ "date": timing.start_date }),
            json!({ "date": timing.end_date }),
        );
    }
    let tz = if timing.local_tz_id.is_empty() {
        "UTC"
    } else {
        timing.local_tz_id.as_str()
    };
    let start_dt = format_rfc3339_in_zone(timing.start_s, tz);
    let end_dt = format_rfc3339_in_zone(timing.end_s.max(timing.start_s), tz);
    if for_patch {
        return (
            json!({ "date": Value::Null, "dateTime": start_dt, "timeZone": tz }),
            json!({ "date": Value::Null, "dateTime": end_dt, "timeZone": tz }),
        );
    }
    (
        json!({ "dateTime": start_dt, "timeZone": tz }),
        json!({ "dateTime": end_dt, "timeZone": tz }),
    )
}

fn format_rfc3339_in_zone(unix_s: i64, tz_id: &str) -> String {
    let zone = zone_by_id(tz_id);
    let offset_s = zone
        .as_ref()
        .and_then(|z| offset_at(z, unix_s))
        .unwrap_or(0);
    let (y, m, d, h, min) = unix_to_local_parts(unix_s, zone.as_ref());
    let sec = unix_s.rem_euclid(60);
    if offset_s == 0 {
        return format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}Z");
    }
    let sign = if offset_s < 0 { '-' } else { '+' };
    let abs = offset_s.unsigned_abs();
    let oh = abs / 3600;
    let om = (abs % 3600) / 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}{sign}{oh:02}:{om:02}")
}

fn build_google_reminders(alert: AlertChoice) -> Option<Value> {
    match alert {
        AlertChoice::Default => None,
        AlertChoice::None => Some(json!({ "useDefault": false, "overrides": [] })),
        AlertChoice::Minutes(m) => Some(json!({
            "useDefault": false,
            "overrides": [{ "method": "popup", "minutes": m }]
        })),
    }
}

fn build_meet_request(request_id: &str) -> Value {
    json!({
        "createRequest": {
            "requestId": request_id,
            "conferenceSolutionKey": {
                "type": "hangoutsMeet"
            }
        }
    })
}

fn resolve_google_target_id(event: &CalendarEvent, scope: WriteScope) -> &str {
    match scope {
        WriteScope::AllEvents if !event.series_id.is_empty() => &event.series_id,
        _ => &event.instance_id,
    }
}

const fn google_response_status(resp: AttendeeResponse) -> &'static str {
    match resp {
        AttendeeResponse::Accepted => "accepted",
        AttendeeResponse::Tentative => "tentative",
        AttendeeResponse::Declined => "declined",
        AttendeeResponse::NeedsAction => "needsAction",
    }
}

fn parse_raw_attendees(body: &[u8], fallback_event: &CalendarEvent) -> Vec<Value> {
    if let Ok(parsed) = serde_json::from_slice::<Value>(body)
        && let Some(arr) = parsed.get("attendees").and_then(Value::as_array)
    {
        return arr.clone();
    }
    fallback_event
        .attendees
        .iter()
        .map(|a| {
            json!({
                "email": a.address,
                "responseStatus": google_response_status(a.response),
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct GoogleErrorEnvelope {
    error: Option<GoogleErrorBody>,
}

#[derive(Deserialize)]
struct GoogleErrorBody {
    #[serde(default)]
    errors: Vec<GoogleErrorDetail>,
}

#[derive(Deserialize)]
struct GoogleErrorDetail {
    reason: Option<String>,
}

fn check_google_write_status(
    status: u16,
    retry_after: Option<&str>,
    body: &[u8],
) -> Result<(), WriteError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(WriteError::Unauthorized),
        403 => Err(WriteError::FormError(
            "You can't change events in this calendar.".to_owned(),
        )),
        404 => Err(WriteError::NotFound),
        400 => {
            let reason_code = serde_json::from_slice::<GoogleErrorEnvelope>(body)
                .ok()
                .and_then(|e| e.error)
                .and_then(|b| b.errors.into_iter().next())
                .and_then(|d| d.reason)
                .unwrap_or_else(|| "badRequest".to_owned());
            warn!(provider = "google", status, code = %reason_code, "calendar_write_refused");
            Err(WriteError::FormError(
                "Google refused this change.".to_owned(),
            ))
        }
        429 | 503 => {
            let delay = retry_after.and_then(|s| s.trim().parse::<u64>().ok());
            Err(WriteError::RateLimited(delay))
        }
        _ => Err(WriteError::Network(CalendarReason::Server)),
    }
}
