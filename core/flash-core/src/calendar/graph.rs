//! Microsoft Graph Calendar API client and pure JSON mappers.
//!
//! Fetches calendars via `/v1.0/me/calendars` and expanded 14-day events via
//! `/v1.0/me/calendars/{id}/calendarView?startDateTime=...&endDateTime=...` with explicit UTC
//! timezone preference and host-checked `@odata.nextLink` pagination.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;

use super::google::parse_rfc3339_secs;
use super::join_link::extract_join_link;
use super::model::{
    AttendeeResponse, CALENDAR_ATTENDEES_MAX, CALENDAR_EVENT_FLAG_ALL_DAY,
    CALENDAR_EVENT_FLAG_ORGANIZER, CALENDAR_EVENT_FLAG_READ_ONLY, CALENDAR_EVENT_FLAG_RECURRING,
    CALENDAR_EVENTS_PER_SOURCE, CALENDAR_NOTES_BYTES, CALENDAR_PAGES_PER_SOURCE,
    CALENDAR_REPLY_BYTES, CALENDAR_SOURCES_PER_ACCOUNT, CALENDAR_TITLE_BYTES, CalendarAttendee,
    CalendarEvent, CalendarProvider, CalendarReason, EventFlagBuilder, calendar_item_key,
    finalize_event_search_fields, normalize_color_hex, sanitize_text, strip_html_to_plain,
};
use super::transport::{CalendarTransport, GRAPH_API_HOST, is_allowed_provider_url};

const CALENDARS_SELECT: &str = "id,name,canEdit,isDefaultCalendar,owner,hexColor,allowedOnlineMeetingProviders,defaultOnlineMeetingProvider";
const EVENTS_SELECT: &str = "id,subject,bodyPreview,body,location,start,end,isAllDay,isCancelled,isOrganizer,organizer,onlineMeeting,webLink,responseStatus,attendees,seriesMasterId,type";

/// Remote calendar descriptor returned by Microsoft Graph `/v1.0/me/calendars`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteGraphCalendar {
    pub remote_id: String,
    pub name: String,
    pub color_hex: String,
    pub writable: bool,
    pub is_primary: bool,
    pub owner_address: String,
    pub supports_teams: bool,
}

/// Failure from a Microsoft Graph Calendar call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphApiError {
    /// HTTP 401 Unauthorized (caller may refresh OAuth token once and retry).
    Unauthorized,
    /// HTTP 429 or 503 with optional `Retry-After` delta seconds.
    RateLimited(Option<u64>),
    /// Classified network or server error.
    Reason(CalendarReason),
}

/// Fetches all calendars on the user's Microsoft account.
pub fn fetch_calendars(
    transport: &dyn CalendarTransport,
    access_token: &str,
) -> Result<(Vec<RemoteGraphCalendar>, String), GraphApiError> {
    let auth = format!("Bearer {access_token}");
    let headers = [("Authorization", auth.as_str())];
    let mut url = format!("https://{GRAPH_API_HOST}/v1.0/me/calendars?$select={CALENDARS_SELECT}");
    let mut out = Vec::new();
    let mut account_address = String::new();

    for _ in 0..CALENDAR_PAGES_PER_SOURCE {
        if !is_allowed_provider_url(CalendarProvider::Microsoft, &url) {
            return Err(GraphApiError::Reason(CalendarReason::Server));
        }
        let reply = transport
            .get(
                CalendarProvider::Microsoft,
                &url,
                &headers,
                CALENDAR_REPLY_BYTES,
            )
            .map_err(|e| GraphApiError::Reason(e.reason))?;
        check_graph_status(reply.status, reply.header("retry-after"))?;

        let parsed: GraphListResponse<GraphCalendarItem> = serde_json::from_slice(&reply.body)
            .map_err(|_| GraphApiError::Reason(CalendarReason::Server))?;
        for item in parsed.value {
            if out.len() >= CALENDAR_SOURCES_PER_ACCOUNT {
                break;
            }
            let Some(mapped) = map_graph_calendar(item) else {
                continue;
            };
            if mapped.is_primary && account_address.is_empty() && !mapped.owner_address.is_empty() {
                account_address.clone_from(&mapped.owner_address);
            }
            out.push(mapped);
        }
        if account_address.is_empty()
            && let Some(first_addr) = out
                .iter()
                .find(|c| !c.owner_address.is_empty())
                .map(|c| c.owner_address.clone())
        {
            account_address = first_addr;
        }
        if out.len() >= CALENDAR_SOURCES_PER_ACCOUNT {
            break;
        }
        match parsed.next_link {
            Some(next) if !next.is_empty() => url = next,
            _ => break,
        }
    }
    Ok((out, account_address))
}

/// Context needed to map Microsoft Graph events into normalized [`CalendarEvent`] rows.
pub struct GraphSourceContext<'a> {
    pub account_id: u64,
    pub account_address: &'a str,
    pub calendar_id: u64,
    pub remote_id: &'a str,
    pub calendar_name: &'a str,
    pub color_hex: &'a str,
    pub writable: bool,
}

/// Fetches expanded events for one Microsoft Graph calendar over `[start_rfc3339, end_rfc3339)`.
pub fn fetch_calendar_view(
    transport: &dyn CalendarTransport,
    access_token: &str,
    ctx: &GraphSourceContext<'_>,
    start_rfc3339: &str,
    end_rfc3339: &str,
) -> Result<(Vec<CalendarEvent>, bool), GraphApiError> {
    let auth = format!("Bearer {access_token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Prefer", "outlook.timezone=\"UTC\""),
        ("Prefer", "outlook.body-content-type=\"text\""),
    ];
    let encoded_cal = utf8_percent_encode(ctx.remote_id, NON_ALPHANUMERIC).to_string();
    let encoded_start = utf8_percent_encode(start_rfc3339, NON_ALPHANUMERIC).to_string();
    let encoded_end = utf8_percent_encode(end_rfc3339, NON_ALPHANUMERIC).to_string();
    let mut url = format!(
        "https://{GRAPH_API_HOST}/v1.0/me/calendars/{encoded_cal}/calendarView?startDateTime={encoded_start}&endDateTime={encoded_end}&$select={EVENTS_SELECT}&$top=100"
    );

    let mut events = Vec::new();
    let mut truncated = false;

    for page in 0..CALENDAR_PAGES_PER_SOURCE {
        if !is_allowed_provider_url(CalendarProvider::Microsoft, &url) {
            return Err(GraphApiError::Reason(CalendarReason::Server));
        }
        let reply = transport
            .get(
                CalendarProvider::Microsoft,
                &url,
                &headers,
                CALENDAR_REPLY_BYTES,
            )
            .map_err(|e| GraphApiError::Reason(e.reason))?;
        check_graph_status(reply.status, reply.header("retry-after"))?;

        let parsed: GraphListResponse<GraphEventItem> = serde_json::from_slice(&reply.body)
            .map_err(|_| GraphApiError::Reason(CalendarReason::Server))?;
        for item in parsed.value {
            if events.len() >= CALENDAR_EVENTS_PER_SOURCE {
                truncated = true;
                break;
            }
            if let Some(ev) = map_graph_event(ctx, item) {
                events.push(ev);
            }
        }
        if truncated {
            break;
        }
        match parsed.next_link {
            Some(next) if !next.is_empty() => {
                if page + 1 == CALENDAR_PAGES_PER_SOURCE {
                    truncated = true;
                    break;
                }
                url = next;
            }
            _ => break,
        }
    }
    Ok((events, truncated))
}

fn check_graph_status(status: u16, retry_after: Option<&str>) -> Result<(), GraphApiError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(GraphApiError::Unauthorized),
        429 | 503 => {
            let delay = retry_after.and_then(|s| s.trim().parse::<u64>().ok());
            Err(GraphApiError::RateLimited(delay))
        }
        _ => Err(GraphApiError::Reason(CalendarReason::Server)),
    }
}

/// Pure mapper from a Microsoft Graph calendar JSON object to [`RemoteGraphCalendar`].
pub fn map_graph_calendar(item: GraphCalendarItem) -> Option<RemoteGraphCalendar> {
    let remote_id = item.id.filter(|s| !s.is_empty())?;
    let name = item
        .name
        .as_deref()
        .map(|s| sanitize_text(s, CALENDAR_TITLE_BYTES))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Calendar".to_owned());
    let color_hex = item
        .hex_color
        .as_deref()
        .map_or_default(normalize_color_hex);
    let owner_address = item
        .owner
        .and_then(|o| o.address)
        .map_or_default(|s| sanitize_text(&s, CALENDAR_TITLE_BYTES));
    let supports_teams = item
        .allowed_online_meeting_providers
        .iter()
        .any(|p| p == "teamsForBusiness")
        || item.default_online_meeting_provider.as_deref() == Some("teamsForBusiness");
    Some(RemoteGraphCalendar {
        remote_id,
        name,
        color_hex,
        writable: item.can_edit.unwrap_or(false),
        is_primary: item.is_default_calendar.unwrap_or(false),
        owner_address,
        supports_teams,
    })
}

/// Pure mapper from a Microsoft Graph Event JSON object to a normalized [`CalendarEvent`].
pub fn map_graph_event(
    ctx: &GraphSourceContext<'_>,
    item: GraphEventItem,
) -> Option<CalendarEvent> {
    if item.is_cancelled.unwrap_or(false) {
        return None;
    }
    let instance_id = item.id.filter(|s| !s.is_empty())?;
    let is_all_day = item.is_all_day.unwrap_or(false);
    let start_obj = item.start?;
    let (start_s, end_s, start_date, end_date) =
        parse_graph_times(&start_obj, item.end.as_ref(), is_all_day)?;

    let raw_title = item.subject.as_deref().unwrap_or("");
    let clean_title = sanitize_text(raw_title, CALENDAR_TITLE_BYTES);
    let title = if clean_title.is_empty() {
        "Untitled event".to_owned()
    } else {
        clean_title
    };
    let location = item
        .location
        .as_ref()
        .and_then(|l| l.display_name.as_deref())
        .map_or_default(|s| sanitize_text(s, CALENDAR_TITLE_BYTES));
    let notes = extract_graph_notes(item.body.as_ref(), item.body_preview.as_deref());
    let provider_join = item
        .online_meeting
        .as_ref()
        .and_then(|om| om.join_url.as_deref());
    let join_url =
        extract_join_link(provider_join, &location, "", &notes).map_or_default(|(u, _)| u);
    let web_url = item
        .web_link
        .filter(|u| u.starts_with("https://"))
        .unwrap_or_default();

    let response = map_graph_response(
        item.response_status
            .as_ref()
            .and_then(|r| r.response.as_deref()),
    );
    let attendees = extract_graph_attendees(item.attendees);
    let is_recurring = item
        .series_master_id
        .as_deref()
        .is_some_and(|s| !s.is_empty())
        || matches!(item.event_type.as_deref(), Some("occurrence" | "exception"));
    let flags = graph_event_flags(
        ctx,
        item.is_organizer.unwrap_or(false),
        item.organizer.as_ref(),
        &attendees,
        response,
        is_all_day,
        is_recurring,
    );

    let mut ev = CalendarEvent {
        account_id: ctx.account_id,
        provider: CalendarProvider::Microsoft,
        calendar_id: ctx.calendar_id,
        calendar_name: ctx.calendar_name.to_owned(),
        color_hex: ctx.color_hex.to_owned(),
        account_address: ctx.account_address.to_owned(),
        item_key: calendar_item_key(ctx.account_id, ctx.calendar_id, &instance_id),
        instance_id,
        series_id: item.series_master_id.unwrap_or_default(),
        start_s,
        end_s,
        start_date,
        end_date,
        all_day: is_all_day,
        title,
        folded_title: String::new(),
        location,
        folded_meta: String::new(),
        notes,
        join_url,
        web_url,
        flags,
        response,
        href: String::new(),
        etag: String::new(),
        attendees,
    };
    finalize_event_search_fields(&mut ev);
    Some(ev)
}

fn graph_event_flags(
    ctx: &GraphSourceContext<'_>,
    is_organizer: bool,
    organizer: Option<&GraphRecipient>,
    attendees: &[CalendarAttendee],
    response: AttendeeResponse,
    is_all_day: bool,
    is_recurring: bool,
) -> u32 {
    let has_other_attendees = attendees.iter().any(|a| {
        ctx.account_address.is_empty() || !a.address.eq_ignore_ascii_case(ctx.account_address)
    });
    let has_external_organizer = !is_organizer
        && organizer
            .and_then(|o| o.email_address.as_ref())
            .and_then(|ea| ea.address.as_deref())
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .is_some_and(|a| {
                ctx.account_address.is_empty() || !a.eq_ignore_ascii_case(ctx.account_address)
            });
    let is_invitation = !is_organizer && (!attendees.is_empty() || has_external_organizer);
    EventFlagBuilder::new()
        .with(CALENDAR_EVENT_FLAG_ALL_DAY, is_all_day)
        .with(CALENDAR_EVENT_FLAG_RECURRING, is_recurring)
        .with(CALENDAR_EVENT_FLAG_ORGANIZER, is_organizer)
        .with(CALENDAR_EVENT_FLAG_READ_ONLY, !ctx.writable)
        .with(
            super::model::CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
            has_other_attendees,
        )
        .with(super::model::CALENDAR_EVENT_FLAG_INVITATION, is_invitation)
        .with_response(response)
        .build()
}

fn extract_graph_attendees(raw: Vec<GraphAttendee>) -> Vec<CalendarAttendee> {
    let mut attendees = Vec::new();
    for att in raw.into_iter().take(CALENDAR_ATTENDEES_MAX) {
        let Some(ea) = att.email_address else {
            continue;
        };
        let Some(addr) = ea.address.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let resp = map_graph_response(att.status.as_ref().and_then(|s| s.response.as_deref()));
        attendees.push(CalendarAttendee {
            address: sanitize_text(&addr, CALENDAR_TITLE_BYTES),
            name: ea
                .name
                .as_deref()
                .map_or_default(|s| sanitize_text(s, CALENDAR_TITLE_BYTES)),
            response: resp,
        });
    }
    attendees
}

fn parse_graph_times(
    start: &GraphDateTimeZone,
    end: Option<&GraphDateTimeZone>,
    is_all_day: bool,
) -> Option<(i64, i64, String, String)> {
    let raw_start = start.date_time.as_deref()?;
    if is_all_day {
        let sd = raw_start.get(..10)?;
        let ed = end
            .and_then(|e| e.date_time.as_deref())
            .and_then(|s| s.get(..10))
            .unwrap_or(sd);
        return Some((0, 0, sd.to_owned(), ed.to_owned()));
    }
    let start_s = parse_graph_utc_timestamp(raw_start)?;
    let end_s = end
        .and_then(|e| e.date_time.as_deref())
        .and_then(parse_graph_utc_timestamp)
        .unwrap_or(start_s);
    Some((start_s, end_s.max(start_s), String::new(), String::new()))
}

fn parse_graph_utc_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.ends_with('Z') || trimmed.ends_with('z') || has_explicit_offset(trimmed) {
        return parse_rfc3339_secs(trimmed);
    }
    // Graph returns `YYYY-MM-DDTHH:MM:SS.0000000` without `Z` when `Prefer: outlook.timezone="UTC"`.
    let with_z = format!("{trimmed}Z");
    parse_rfc3339_secs(&with_z)
}

fn has_explicit_offset(s: &str) -> bool {
    let Some(t_pos) = s.find('T') else {
        return false;
    };
    let time_part = &s[t_pos + 1..];
    time_part.contains('+') || time_part.contains('-')
}

fn extract_graph_notes(body: Option<&GraphBody>, preview: Option<&str>) -> String {
    if let Some(b) = body
        && let Some(content) = b.content.as_deref().filter(|s| !s.trim().is_empty())
    {
        if b.content_type
            .as_deref()
            .is_some_and(|ct| ct.eq_ignore_ascii_case("text"))
        {
            return sanitize_text(content, CALENDAR_NOTES_BYTES);
        }
        return strip_html_to_plain(content, CALENDAR_NOTES_BYTES);
    }
    preview.map_or_default(|p| sanitize_text(p, CALENDAR_NOTES_BYTES))
}

fn map_graph_response(resp: Option<&str>) -> AttendeeResponse {
    match resp {
        Some("tentativelyAccepted") => AttendeeResponse::Tentative,
        Some("declined") => AttendeeResponse::Declined,
        Some("notResponded") => AttendeeResponse::NeedsAction,
        _ => AttendeeResponse::Accepted,
    }
}

#[derive(Debug, Deserialize)]
struct GraphListResponse<T> {
    #[serde(default)]
    value: Vec<T>,
    #[serde(rename = "@odata.nextLink")]
    next_link: Option<String>,
}

/// Microsoft Graph Calendar JSON item.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphCalendarItem {
    pub id: Option<String>,
    pub name: Option<String>,
    pub can_edit: Option<bool>,
    pub is_default_calendar: Option<bool>,
    pub hex_color: Option<String>,
    pub owner: Option<GraphEmailAddress>,
    #[serde(default)]
    pub allowed_online_meeting_providers: Vec<String>,
    pub default_online_meeting_provider: Option<String>,
}

/// Microsoft Graph Event JSON item.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEventItem {
    pub id: Option<String>,
    pub subject: Option<String>,
    pub body_preview: Option<String>,
    pub body: Option<GraphBody>,
    pub location: Option<GraphLocation>,
    pub start: Option<GraphDateTimeZone>,
    pub end: Option<GraphDateTimeZone>,
    pub is_all_day: Option<bool>,
    pub is_cancelled: Option<bool>,
    pub is_organizer: Option<bool>,
    pub organizer: Option<GraphRecipient>,
    pub online_meeting: Option<GraphOnlineMeeting>,
    pub web_link: Option<String>,
    pub response_status: Option<GraphResponseStatus>,
    #[serde(default)]
    pub attendees: Vec<GraphAttendee>,
    pub series_master_id: Option<String>,
    #[serde(rename = "type")]
    pub event_type: Option<String>,
}

/// Microsoft Graph `body` object.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphBody {
    pub content_type: Option<String>,
    pub content: Option<String>,
}

/// Microsoft Graph `location` object.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLocation {
    pub display_name: Option<String>,
}

/// Microsoft Graph `dateTimeTimeZone` object.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDateTimeZone {
    pub date_time: Option<String>,
}

/// Microsoft Graph `onlineMeeting` object.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphOnlineMeeting {
    pub join_url: Option<String>,
}

/// Microsoft Graph `responseStatus` object.
#[derive(Debug, Deserialize)]
pub struct GraphResponseStatus {
    pub response: Option<String>,
}

/// Microsoft Graph `attendees[]` entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphAttendee {
    pub email_address: Option<GraphEmailAddress>,
    pub status: Option<GraphResponseStatus>,
}

/// Microsoft Graph `recipient` object (`organizer`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRecipient {
    pub email_address: Option<GraphEmailAddress>,
}

/// Microsoft Graph `emailAddress` object.
#[derive(Debug, Deserialize)]
pub struct GraphEmailAddress {
    pub name: Option<String>,
    pub address: Option<String>,
}
