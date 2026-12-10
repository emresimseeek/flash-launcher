//! Microsoft Graph Calendar API write client: create (`POST /v1.0/me/calendars/{id}/events`),
//! edit (`PATCH /v1.0/me/events/{id}`), delete (`DELETE /v1.0/me/events/{id}`), and invitation
//! responses (`POST /accept`, `/tentativelyAccept`, `/decline`).

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tracing::warn;

use crate::clock::days_from_civil;
use crate::plugins::calculator::zones::zone_by_id;

use super::model::{
    AttendeeResponse, CALENDAR_REPLY_BYTES, CalendarEvent, CalendarProvider, CalendarReason,
    parse_ymd, unix_to_local_parts,
};
use super::transport::{CalendarTransport, GRAPH_API_HOST};
use super::write_types::{
    AlertChoice, EventDraft, EventPatch, EventTiming, RepeatChoice, WriteError, WriteScope,
};

/// Creates a new Microsoft Graph event using a client `transactionId` for idempotent single-retry
/// safety when a network reply is dropped.
pub fn create_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    remote_calendar_id: &str,
    transaction_id: &str,
    draft: &EventDraft,
) -> Result<(), WriteError> {
    let encoded_cal = utf8_percent_encode(remote_calendar_id, NON_ALPHANUMERIC).to_string();
    let url = format!("https://{GRAPH_API_HOST}/v1.0/me/calendars/{encoded_cal}/events");
    let body_json = build_create_body(transaction_id, draft);
    let body =
        serde_json::to_vec(&body_json).map_err(|_| WriteError::Network(CalendarReason::Server))?;
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];

    // Idempotent create with `transactionId`: retry once on dropped network reply.
    let reply = match transport.send(
        CalendarProvider::Microsoft,
        "POST",
        &url,
        &headers,
        Some(&body),
        CALENDAR_REPLY_BYTES,
    ) {
        Ok(r) => r,
        Err(err) if err.reason == CalendarReason::Offline => transport
            .send(
                CalendarProvider::Microsoft,
                "POST",
                &url,
                &headers,
                Some(&body),
                CALENDAR_REPLY_BYTES,
            )
            .map_err(|e| WriteError::Network(e.reason))?,
        Err(err) => return Err(WriteError::Network(err.reason)),
    };
    check_graph_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Patches only changed fields of an existing Microsoft Graph event (`instance_id` for single or
/// occurrence, `series_id` for `seriesMasterId`). Maps `ErrorOccurrenceCrossingBoundary` to a
/// field error on `start`.
pub fn patch_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    event: &CalendarEvent,
    scope: WriteScope,
    patch: &EventPatch,
    local_tz_id: &str,
) -> Result<(), WriteError> {
    if patch.is_empty() {
        return Ok(());
    }
    let target_id = resolve_graph_target_id(event, scope);
    let encoded_ev = utf8_percent_encode(target_id, NON_ALPHANUMERIC).to_string();
    let url = format!("https://{GRAPH_API_HOST}/v1.0/me/events/{encoded_ev}");
    let body_json = build_patch_body(event, patch, scope, local_tz_id);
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
            CalendarProvider::Microsoft,
            "PATCH",
            &url,
            &headers,
            Some(&body),
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_graph_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Deletes a Microsoft Graph event or series master (Graph automatically sends cancellation emails
/// when deleting an organizer's meeting with attendees).
pub fn delete_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    event: &CalendarEvent,
    scope: WriteScope,
) -> Result<(), WriteError> {
    let target_id = resolve_graph_target_id(event, scope);
    let encoded_ev = utf8_percent_encode(target_id, NON_ALPHANUMERIC).to_string();
    let url = format!("https://{GRAPH_API_HOST}/v1.0/me/events/{encoded_ev}");
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Accept", "application/json"),
    ];
    let reply = transport
        .send(
            CalendarProvider::Microsoft,
            "DELETE",
            &url,
            &headers,
            None,
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_graph_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Responds to a Microsoft Graph meeting invitation via `/accept`, `/tentativelyAccept`, or
/// `/decline` with `sendResponse: true`.
pub fn respond_event(
    transport: &dyn CalendarTransport,
    access_token: &str,
    event: &CalendarEvent,
    response: AttendeeResponse,
) -> Result<(), WriteError> {
    let action_seg = match response {
        AttendeeResponse::Accepted => "accept",
        AttendeeResponse::Tentative => "tentativelyAccept",
        AttendeeResponse::Declined => "decline",
        AttendeeResponse::NeedsAction => {
            return Err(WriteError::FormError(
                "Outlook refused this change.".to_owned(),
            ));
        }
    };
    let encoded_ev = utf8_percent_encode(&event.instance_id, NON_ALPHANUMERIC).to_string();
    let url = format!("https://{GRAPH_API_HOST}/v1.0/me/events/{encoded_ev}/{action_seg}");
    let body = serde_json::to_vec(&json!({ "sendResponse": true }))
        .map_err(|_| WriteError::Network(CalendarReason::Server))?;
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    let reply = transport
        .send(
            CalendarProvider::Microsoft,
            "POST",
            &url,
            &headers,
            Some(&body),
            CALENDAR_REPLY_BYTES,
        )
        .map_err(|e| WriteError::Network(e.reason))?;
    check_graph_write_status(reply.status, reply.header("retry-after"), &reply.body)
}

/// Builds the JSON request body for Microsoft Graph `POST /v1.0/me/calendars/{id}/events`.
#[must_use]
pub fn build_create_body(transaction_id: &str, draft: &EventDraft) -> Value {
    let mut map = Map::new();
    if !transaction_id.is_empty() {
        map.insert(
            "transactionId".to_owned(),
            Value::String(transaction_id.to_owned()),
        );
    }
    map.insert("subject".to_owned(), Value::String(draft.title.clone()));
    let (start_val, end_val, is_all_day) = build_graph_timing(&draft.timing);
    map.insert("start".to_owned(), start_val);
    map.insert("end".to_owned(), end_val);
    map.insert("isAllDay".to_owned(), Value::Bool(is_all_day));
    if !draft.location.is_empty() {
        map.insert(
            "location".to_owned(),
            json!({ "displayName": draft.location }),
        );
    }
    if !draft.notes.is_empty() {
        map.insert(
            "body".to_owned(),
            json!({ "contentType": "text", "content": draft.notes }),
        );
    }
    if let Some(rec) = build_graph_recurrence(draft.repeat, &draft.timing) {
        map.insert("recurrence".to_owned(), rec);
    }
    apply_graph_alert(&mut map, draft.alert);
    if draft.add_video {
        map.insert("isOnlineMeeting".to_owned(), Value::Bool(true));
        map.insert(
            "onlineMeetingProvider".to_owned(),
            Value::String("teamsForBusiness".to_owned()),
        );
    }
    if !draft.attendees.is_empty() {
        map.insert(
            "attendees".to_owned(),
            build_graph_attendees(&draft.attendees),
        );
    }
    Value::Object(map)
}

/// Builds a sparse JSON body containing ONLY changed fields for Graph `PATCH /v1.0/me/events/{id}`.
#[must_use]
pub fn build_patch_body(
    event: &CalendarEvent,
    patch: &EventPatch,
    scope: WriteScope,
    local_tz_id: &str,
) -> Value {
    let mut map = Map::new();
    if let Some(title) = &patch.title {
        map.insert("subject".to_owned(), Value::String(title.clone()));
    }
    if let Some(timing) = &patch.timing {
        let (start_val, end_val, is_all_day) = build_graph_timing(timing);
        map.insert("start".to_owned(), start_val);
        map.insert("end".to_owned(), end_val);
        map.insert("isAllDay".to_owned(), Value::Bool(is_all_day));
    }
    if let Some(location) = &patch.location {
        map.insert("location".to_owned(), json!({ "displayName": location }));
    }
    if let Some(notes) = &patch.notes {
        map.insert(
            "body".to_owned(),
            json!({ "contentType": "text", "content": notes }),
        );
    }
    if scope != WriteScope::ThisEvent
        && let Some(repeat) = patch.repeat
    {
        match repeat {
            RepeatChoice::Custom => {}
            RepeatChoice::Never => {
                map.insert("recurrence".to_owned(), Value::Null);
            }
            other => {
                let fallback_tz = if local_tz_id.is_empty() {
                    "UTC"
                } else {
                    local_tz_id
                };
                let fallback_timing = EventTiming {
                    all_day: event.all_day,
                    start_s: event.start_s,
                    end_s: event.end_s,
                    start_date: event.start_date.clone(),
                    end_date: event.end_date.clone(),
                    local_tz_id: fallback_tz.to_owned(),
                };
                let timing = patch.timing.as_ref().unwrap_or(&fallback_timing);
                if let Some(rec) = build_graph_recurrence(other, timing) {
                    map.insert("recurrence".to_owned(), rec);
                }
            }
        }
    }
    if let Some(alert) = patch.alert {
        apply_graph_alert(&mut map, alert);
    }
    if patch.add_video == Some(true) {
        map.insert("isOnlineMeeting".to_owned(), Value::Bool(true));
        map.insert(
            "onlineMeetingProvider".to_owned(),
            Value::String("teamsForBusiness".to_owned()),
        );
    }
    if let Some(attendees) = &patch.attendees {
        map.insert("attendees".to_owned(), build_graph_attendees(attendees));
    }
    Value::Object(map)
}

fn build_graph_timing(timing: &EventTiming) -> (Value, Value, bool) {
    let tz = if timing.local_tz_id.is_empty() {
        "UTC"
    } else {
        timing.local_tz_id.as_str()
    };
    let zone = zone_by_id(tz);
    let tz_wire = if zone.is_some() { tz } else { "UTC" };
    if timing.all_day {
        return (
            json!({ "dateTime": format!("{}T00:00:00", timing.start_date), "timeZone": tz_wire }),
            json!({ "dateTime": format!("{}T00:00:00", timing.end_date), "timeZone": tz_wire }),
            true,
        );
    }
    let start_str = format_graph_local_dt(timing.start_s, zone.as_ref());
    let end_str = format_graph_local_dt(timing.end_s.max(timing.start_s), zone.as_ref());
    (
        json!({ "dateTime": start_str, "timeZone": tz_wire }),
        json!({ "dateTime": end_str, "timeZone": tz_wire }),
        false,
    )
}

fn format_graph_local_dt(
    unix_s: i64,
    zone: Option<&crate::plugins::calculator::zones::Zone>,
) -> String {
    let (y, m, d, h, min) = unix_to_local_parts(unix_s, zone);
    let sec = unix_s.rem_euclid(60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}")
}

fn build_graph_recurrence(repeat: RepeatChoice, timing: &EventTiming) -> Option<Value> {
    let (year, month, day) = if timing.all_day {
        let d = parse_ymd(&timing.start_date)?;
        (d.year, d.month, d.day)
    } else {
        let zone = zone_by_id(&timing.local_tz_id);
        let (y, m, d, _, _) = unix_to_local_parts(timing.start_s, zone.as_ref());
        (y, m, d)
    };
    let start_date = format!("{year:04}-{month:02}-{day:02}");
    let weekday = graph_weekday_name(days_from_civil(year, month, day));
    let pattern = match repeat {
        RepeatChoice::Daily => json!({ "type": "daily", "interval": 1 }),
        RepeatChoice::Weekdays => json!({
            "type": "weekly",
            "interval": 1,
            "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"]
        }),
        RepeatChoice::Weekly => json!({
            "type": "weekly",
            "interval": 1,
            "daysOfWeek": [weekday]
        }),
        RepeatChoice::Monthly => json!({
            "type": "absoluteMonthly",
            "interval": 1,
            "dayOfMonth": day
        }),
        RepeatChoice::Yearly => json!({
            "type": "absoluteYearly",
            "interval": 1,
            "dayOfMonth": day,
            "month": month
        }),
        RepeatChoice::Never | RepeatChoice::Custom => return None,
    };
    let range = json!({
        "type": "noEnd",
        "startDate": start_date
    });
    Some(json!({ "pattern": pattern, "range": range }))
}

const fn graph_weekday_name(days_since_epoch: i64) -> &'static str {
    // 1970-01-01 was Thursday (+3 shifts Monday to 0).
    match (days_since_epoch + 3).rem_euclid(7) {
        0 => "monday",
        1 => "tuesday",
        2 => "wednesday",
        3 => "thursday",
        4 => "friday",
        5 => "saturday",
        _ => "sunday",
    }
}

fn apply_graph_alert(map: &mut Map<String, Value>, alert: AlertChoice) {
    match alert {
        AlertChoice::Default => {}
        AlertChoice::None => {
            map.insert("isReminderOn".to_owned(), Value::Bool(false));
        }
        AlertChoice::Minutes(m) => {
            map.insert("isReminderOn".to_owned(), Value::Bool(true));
            map.insert("reminderMinutesBeforeStart".to_owned(), json!(m));
        }
    }
}

fn build_graph_attendees(attendees: &[String]) -> Value {
    Value::Array(
        attendees
            .iter()
            .map(|addr| {
                json!({
                    "emailAddress": { "address": addr },
                    "type": "required"
                })
            })
            .collect(),
    )
}

fn resolve_graph_target_id(event: &CalendarEvent, scope: WriteScope) -> &str {
    match scope {
        WriteScope::AllEvents if !event.series_id.is_empty() => &event.series_id,
        _ => &event.instance_id,
    }
}

#[derive(Deserialize)]
struct GraphErrorEnvelope {
    error: Option<GraphErrorBody>,
}

#[derive(Deserialize)]
struct GraphErrorBody {
    code: Option<String>,
}

fn check_graph_write_status(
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
            let code = serde_json::from_slice::<GraphErrorEnvelope>(body)
                .ok()
                .and_then(|e| e.error)
                .and_then(|b| b.code)
                .unwrap_or_else(|| "ErrorInvalidRequest".to_owned());
            warn!(provider = "microsoft", status, code = %code, "calendar_write_refused");
            if code == "ErrorOccurrenceCrossingBoundary" {
                return Err(WriteError::FieldError {
                    field: "start",
                    message: "This change would overlap the next repeat".to_owned(),
                });
            }
            Err(WriteError::FormError(
                "Outlook refused this change.".to_owned(),
            ))
        }
        429 | 503 => {
            let delay = retry_after.and_then(|s| s.trim().parse::<u64>().ok());
            Err(WriteError::RateLimited(delay))
        }
        _ => Err(WriteError::Network(CalendarReason::Server)),
    }
}
