//! Google Calendar API v3 client and pure JSON mappers.
//!
//! Fetches subscribed calendars via `calendarList.list` and expanded 14-day events via
//! `events.list` (`singleEvents=true`), supporting incremental `syncToken` and `410 Gone` full
//! resyncs.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;

use crate::clock::days_from_civil;
use crate::plugins::external::layout::{AgendaTime, parse_agenda_time};

use super::join_link::extract_join_link;
use super::model::{
    AttendeeResponse, CALENDAR_ATTENDEES_MAX, CALENDAR_EVENT_FLAG_ALL_DAY,
    CALENDAR_EVENT_FLAG_ORGANIZER, CALENDAR_EVENT_FLAG_READ_ONLY, CALENDAR_EVENT_FLAG_RECURRING,
    CALENDAR_EVENTS_PER_SOURCE, CALENDAR_NOTES_BYTES, CALENDAR_PAGES_PER_SOURCE,
    CALENDAR_REPLY_BYTES, CALENDAR_SOURCES_PER_ACCOUNT, CALENDAR_TITLE_BYTES, CalendarAttendee,
    CalendarEvent, CalendarProvider, CalendarReason, EventFlagBuilder, calendar_item_key,
    finalize_event_search_fields, normalize_color_hex, sanitize_text, strip_html_to_plain,
};
use super::transport::{CalendarTransport, GOOGLE_API_HOST};

const CALENDAR_LIST_FIELDS: &str = "items(id,summary,summaryOverride,accessRole,primary,selected,hidden,backgroundColor,conferenceProperties),nextPageToken";
const EVENTS_FIELDS: &str = "items(id,status,htmlLink,summary,description,location,start,end,recurrence,recurringEventId,organizer,attendees,hangoutLink,conferenceData,eventType,guestsCanModify),nextPageToken,nextSyncToken";

/// Remote calendar descriptor returned by Google `calendarList.list`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent Google CalendarList boolean attributes"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteGoogleCalendar {
    pub remote_id: String,
    pub name: String,
    pub color_hex: String,
    pub writable: bool,
    pub is_primary: bool,
    pub default_shown: bool,
    pub is_free_busy_only: bool,
    pub supports_meet: bool,
}

/// Result of syncing one Google calendar's events.
#[derive(Debug, Clone)]
pub struct GoogleEventsSyncResult {
    pub events: Vec<CalendarEvent>,
    pub next_sync_token: String,
    pub truncated: bool,
    /// True when the response was an incremental delta (caller merges with cached events) rather
    /// than a full 14-day window replacement.
    pub is_incremental: bool,
    /// Cancelled/removed instance ids reported during an incremental sync.
    pub deleted_instance_ids: Vec<String>,
}

/// Failure from a Google Calendar API call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoogleApiError {
    /// HTTP 401 Unauthorized (caller may refresh OAuth token once and retry).
    Unauthorized,
    /// HTTP 429 or 503 with optional `Retry-After` delta seconds.
    RateLimited(Option<u64>),
    /// Classified network or server error.
    Reason(CalendarReason),
}

/// Fetches all calendars on the user's Google account.
pub fn fetch_calendar_list(
    transport: &dyn CalendarTransport,
    access_token: &str,
) -> Result<(Vec<RemoteGoogleCalendar>, String), GoogleApiError> {
    let auth = format!("Bearer {access_token}");
    let headers = [("Authorization", auth.as_str())];
    let mut out = Vec::new();
    let mut page_token: Option<String> = None;
    let mut account_address = String::new();

    for _ in 0..CALENDAR_PAGES_PER_SOURCE {
        let mut url = format!(
            "https://{GOOGLE_API_HOST}/calendar/v3/users/me/calendarList?maxResults=250&fields={}",
            utf8_percent_encode(CALENDAR_LIST_FIELDS, NON_ALPHANUMERIC)
        );
        if let Some(tok) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&utf8_percent_encode(tok, NON_ALPHANUMERIC).to_string());
        }
        let reply = transport
            .get(
                CalendarProvider::Google,
                &url,
                &headers,
                CALENDAR_REPLY_BYTES,
            )
            .map_err(|e| GoogleApiError::Reason(e.reason))?;
        check_google_status(reply.status, reply.header("retry-after"))?;

        let parsed: GoogleCalendarListResponse = serde_json::from_slice(&reply.body)
            .map_err(|_| GoogleApiError::Reason(CalendarReason::Server))?;
        for item in parsed.items {
            if out.len() >= CALENDAR_SOURCES_PER_ACCOUNT {
                break;
            }
            let Some(mapped) = map_google_calendar(item) else {
                continue;
            };
            if mapped.is_primary && account_address.is_empty() {
                account_address = if mapped.remote_id.contains('@') {
                    mapped.remote_id.clone()
                } else {
                    mapped.name.clone()
                };
            }
            out.push(mapped);
        }
        if out.len() >= CALENDAR_SOURCES_PER_ACCOUNT {
            break;
        }
        match parsed.next_page_token {
            Some(tok) if !tok.is_empty() => page_token = Some(tok),
            _ => break,
        }
    }
    Ok((out, account_address))
}

/// Context needed to map Google events into normalized [`CalendarEvent`] rows.
pub struct GoogleSourceContext<'a> {
    pub account_id: u64,
    pub account_address: &'a str,
    pub calendar_id: u64,
    pub remote_id: &'a str,
    pub calendar_name: &'a str,
    pub color_hex: &'a str,
    pub writable: bool,
}

/// Fetches events for one Google calendar over `[time_min_rfc3339, time_max_rfc3339)`.
///
/// If `sync_token` is non-empty, attempts an incremental sync first; on `410 Gone`, automatically
/// falls back to a clean full windowed sync without `syncToken`.
pub fn fetch_calendar_events(
    transport: &dyn CalendarTransport,
    access_token: &str,
    ctx: &GoogleSourceContext<'_>,
    time_min_rfc3339: &str,
    time_max_rfc3339: &str,
    sync_token: Option<&str>,
) -> Result<GoogleEventsSyncResult, GoogleApiError> {
    if let Some(tok) = sync_token.filter(|s| !s.is_empty()) {
        match fetch_events_inner(
            transport,
            access_token,
            ctx,
            time_min_rfc3339,
            time_max_rfc3339,
            Some(tok),
        ) {
            Ok(res) => return Ok(res),
            Err(InnerSyncError::Gone | InnerSyncError::NeedsFullResync) => {
                // 410 Gone or an unexpanded recurring master arrived: perform a clean windowed sync.
            }
            Err(InnerSyncError::Api(err)) => return Err(err),
        }
    }
    fetch_events_inner(
        transport,
        access_token,
        ctx,
        time_min_rfc3339,
        time_max_rfc3339,
        None,
    )
    .map_err(|e| match e {
        InnerSyncError::Gone | InnerSyncError::NeedsFullResync => {
            GoogleApiError::Reason(CalendarReason::Server)
        }
        InnerSyncError::Api(err) => err,
    })
}

enum InnerSyncError {
    Gone,
    NeedsFullResync,
    Api(GoogleApiError),
}

fn fetch_events_inner(
    transport: &dyn CalendarTransport,
    access_token: &str,
    ctx: &GoogleSourceContext<'_>,
    time_min_rfc3339: &str,
    time_max_rfc3339: &str,
    sync_token: Option<&str>,
) -> Result<GoogleEventsSyncResult, InnerSyncError> {
    let auth = format!("Bearer {access_token}");
    let headers = [("Authorization", auth.as_str())];
    let encoded_cal = utf8_percent_encode(ctx.remote_id, NON_ALPHANUMERIC).to_string();
    let encoded_fields = utf8_percent_encode(EVENTS_FIELDS, NON_ALPHANUMERIC).to_string();
    let is_incremental = sync_token.is_some();

    let mut events = Vec::new();
    let mut deleted_instance_ids = Vec::new();
    let mut page_token: Option<String> = None;
    let mut next_sync_token = String::new();
    let mut truncated = false;

    for page in 0..CALENDAR_PAGES_PER_SOURCE {
        let mut url = format!(
            "https://{GOOGLE_API_HOST}/calendar/v3/calendars/{encoded_cal}/events?maxResults=250&fields={encoded_fields}"
        );
        if let Some(tok) = sync_token {
            url.push_str("&syncToken=");
            url.push_str(&utf8_percent_encode(tok, NON_ALPHANUMERIC).to_string());
        } else {
            url.push_str("&singleEvents=true&orderBy=startTime&showDeleted=false&timeMin=");
            url.push_str(&utf8_percent_encode(time_min_rfc3339, NON_ALPHANUMERIC).to_string());
            url.push_str("&timeMax=");
            url.push_str(&utf8_percent_encode(time_max_rfc3339, NON_ALPHANUMERIC).to_string());
        }
        if let Some(pt) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&utf8_percent_encode(pt, NON_ALPHANUMERIC).to_string());
        }

        let reply = transport
            .get(
                CalendarProvider::Google,
                &url,
                &headers,
                CALENDAR_REPLY_BYTES,
            )
            .map_err(|e| InnerSyncError::Api(GoogleApiError::Reason(e.reason)))?;
        if reply.status == 410 {
            return Err(InnerSyncError::Gone);
        }
        check_google_status(reply.status, reply.header("retry-after"))
            .map_err(InnerSyncError::Api)?;

        let parsed: GoogleEventsResponse = serde_json::from_slice(&reply.body)
            .map_err(|_| InnerSyncError::Api(GoogleApiError::Reason(CalendarReason::Server)))?;

        for item in parsed.items {
            if item.status.as_deref() == Some("cancelled") {
                if let Some(id) = item.id {
                    deleted_instance_ids.push(id);
                }
                continue;
            }
            if is_incremental && !item.recurrence.is_empty() {
                return Err(InnerSyncError::NeedsFullResync);
            }
            if events.len() >= CALENDAR_EVENTS_PER_SOURCE {
                truncated = true;
                break;
            }
            if let Some(ev) = map_google_event(ctx, item) {
                events.push(ev);
            }
        }
        if let Some(tok) = parsed.next_sync_token
            && !tok.is_empty()
        {
            next_sync_token = tok;
        }
        if truncated {
            break;
        }
        match parsed.next_page_token {
            Some(tok) if !tok.is_empty() => {
                if page + 1 == CALENDAR_PAGES_PER_SOURCE {
                    truncated = true;
                    break;
                }
                page_token = Some(tok);
            }
            _ => break,
        }
    }

    Ok(GoogleEventsSyncResult {
        events,
        next_sync_token,
        truncated,
        is_incremental,
        deleted_instance_ids,
    })
}

fn check_google_status(status: u16, retry_after: Option<&str>) -> Result<(), GoogleApiError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(GoogleApiError::Unauthorized),
        429 | 503 => {
            let delay = retry_after.and_then(|s| s.trim().parse::<u64>().ok());
            Err(GoogleApiError::RateLimited(delay))
        }
        _ => Err(GoogleApiError::Reason(CalendarReason::Server)),
    }
}

/// Pure mapper from a Google `CalendarList` item JSON value to [`RemoteGoogleCalendar`].
pub fn map_google_calendar(item: GoogleCalendarItem) -> Option<RemoteGoogleCalendar> {
    if item.hidden.unwrap_or(false) {
        return None;
    }
    let remote_id = item.id?;
    if remote_id.is_empty() {
        return None;
    }
    let raw_name = item
        .summary_override
        .filter(|s| !s.trim().is_empty())
        .or(item.summary)
        .unwrap_or_else(|| remote_id.clone());
    let name = sanitize_text(&raw_name, CALENDAR_TITLE_BYTES);
    let role = item.access_role.as_deref().unwrap_or("");
    let writable = matches!(role, "owner" | "writer");
    let is_free_busy_only = role == "freeBusyReader";
    let color_hex = item
        .background_color
        .as_deref()
        .map_or_default(normalize_color_hex);
    let supports_meet = item.conference_properties.as_ref().is_some_and(|cp| {
        cp.allowed_conference_solution_types
            .iter()
            .any(|s| s == "hangoutsMeet")
    });
    Some(RemoteGoogleCalendar {
        remote_id,
        name: if name.is_empty() {
            "Calendar".to_owned()
        } else {
            name
        },
        color_hex,
        writable,
        is_primary: item.primary.unwrap_or(false),
        default_shown: item.selected.unwrap_or(true),
        is_free_busy_only,
        supports_meet,
    })
}

/// Pure mapper from a Google Event JSON object to a normalized [`CalendarEvent`].
pub fn map_google_event(
    ctx: &GoogleSourceContext<'_>,
    item: GoogleEventItem,
) -> Option<CalendarEvent> {
    if item.status.as_deref() == Some("cancelled") {
        return None;
    }
    if item.event_type.as_deref() == Some("workingLocation") {
        return None;
    }
    let instance_id = item.id.filter(|s| !s.is_empty())?;
    let start_obj = item.start?;
    let (all_day, start_s, end_s, start_date, end_date) =
        parse_google_times(&start_obj, item.end.as_ref())?;

    let raw_title = item.summary.as_deref().unwrap_or("");
    let clean_title = sanitize_text(raw_title, CALENDAR_TITLE_BYTES);
    let title = if clean_title.is_empty() {
        "Untitled event".to_owned()
    } else {
        clean_title
    };
    let location = item
        .location
        .as_deref()
        .map_or_default(|s| sanitize_text(s, CALENDAR_TITLE_BYTES));
    let notes = item
        .description
        .as_deref()
        .map_or_default(|s| strip_html_to_plain(s, CALENDAR_NOTES_BYTES));
    let provider_video = item
        .conference_data
        .as_ref()
        .and_then(|cd| {
            cd.entry_points
                .iter()
                .find(|ep| ep.entry_point_type.as_deref() == Some("video"))
                .and_then(|ep| ep.uri.as_deref())
        })
        .or(item.hangout_link.as_deref());
    let join_url =
        extract_join_link(provider_video, &location, "", &notes).map_or_default(|(u, _)| u);
    let web_url = item
        .html_link
        .filter(|u| u.starts_with("https://"))
        .unwrap_or_default();

    let (attendees, response) = extract_google_attendees(item.attendees);
    let is_recurring = item
        .recurring_event_id
        .as_deref()
        .is_some_and(|s| !s.is_empty());
    let flags = google_event_flags(
        ctx,
        item.organizer.as_ref(),
        item.event_type.as_deref(),
        item.guests_can_modify,
        &attendees,
        response,
        all_day,
        is_recurring,
    );

    let mut ev = CalendarEvent {
        account_id: ctx.account_id,
        provider: CalendarProvider::Google,
        calendar_id: ctx.calendar_id,
        calendar_name: ctx.calendar_name.to_owned(),
        color_hex: ctx.color_hex.to_owned(),
        account_address: ctx.account_address.to_owned(),
        item_key: calendar_item_key(ctx.account_id, ctx.calendar_id, &instance_id),
        instance_id,
        series_id: item.recurring_event_id.unwrap_or_default(),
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

#[expect(
    clippy::too_many_arguments,
    reason = "flag computation groups independent Google event attributes"
)]
fn google_event_flags(
    ctx: &GoogleSourceContext<'_>,
    organizer: Option<&GoogleOrganizer>,
    event_type: Option<&str>,
    guests_can_modify: Option<bool>,
    attendees: &[CalendarAttendee],
    response: AttendeeResponse,
    all_day: bool,
    is_recurring: bool,
) -> u32 {
    let is_organizer = organizer.and_then(|o| o.is_self).unwrap_or(false);
    let has_other_attendees = attendees.iter().any(|a| {
        ctx.account_address.is_empty() || !a.address.eq_ignore_ascii_case(ctx.account_address)
    });
    let has_external_organizer = organizer.is_some_and(|o| {
        if o.is_self == Some(true) {
            return false;
        }
        if o.is_self == Some(false) {
            return true;
        }
        o.email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .is_some_and(|e| {
                ctx.account_address.is_empty() || !e.eq_ignore_ascii_case(ctx.account_address)
            })
    });
    let is_invitation = !is_organizer && (!attendees.is_empty() || has_external_organizer);
    let read_only =
        !ctx.writable || matches!(event_type, Some("birthday" | "outOfOffice" | "focusTime"));
    let allow_guest_edit = is_invitation && guests_can_modify.unwrap_or(false) && !read_only;
    EventFlagBuilder::new()
        .with(CALENDAR_EVENT_FLAG_ALL_DAY, all_day)
        .with(CALENDAR_EVENT_FLAG_RECURRING, is_recurring)
        .with(CALENDAR_EVENT_FLAG_ORGANIZER, is_organizer)
        .with(CALENDAR_EVENT_FLAG_READ_ONLY, read_only)
        .with(
            super::model::CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
            has_other_attendees,
        )
        .with(super::model::CALENDAR_EVENT_FLAG_INVITATION, is_invitation)
        .with(
            super::model::CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY,
            allow_guest_edit,
        )
        .with_response(response)
        .build()
}

fn extract_google_attendees(raw: Vec<GoogleAttendee>) -> (Vec<CalendarAttendee>, AttendeeResponse) {
    let mut response = AttendeeResponse::Accepted;
    let mut attendees = Vec::new();
    for att in raw.into_iter().take(CALENDAR_ATTENDEES_MAX) {
        let Some(email) = att.email.filter(|e| !e.trim().is_empty()) else {
            continue;
        };
        let resp = map_google_response(att.response_status.as_deref());
        if att.is_self.unwrap_or(false) {
            response = resp;
        }
        attendees.push(CalendarAttendee {
            address: sanitize_text(&email, CALENDAR_TITLE_BYTES),
            name: att
                .display_name
                .as_deref()
                .map_or_default(|s| sanitize_text(s, CALENDAR_TITLE_BYTES)),
            response: resp,
        });
    }
    (attendees, response)
}

fn parse_google_times(
    start: &GoogleDateTime,
    end: Option<&GoogleDateTime>,
) -> Option<(bool, i64, i64, String, String)> {
    if let Some(date) = start.date.as_deref().filter(|s| !s.is_empty()) {
        let end_date = end
            .and_then(|e| e.date.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(date);
        return Some((true, 0, 0, date.to_owned(), end_date.to_owned()));
    }
    let dt = start.date_time.as_deref()?;
    let start_s = parse_rfc3339_secs(dt)?;
    let end_s = end
        .and_then(|e| e.date_time.as_deref())
        .and_then(parse_rfc3339_secs)
        .unwrap_or(start_s);
    Some((
        false,
        start_s,
        end_s.max(start_s),
        String::new(),
        String::new(),
    ))
}

/// Parses an RFC 3339 date-time string into Unix seconds.
#[must_use]
pub fn parse_rfc3339_secs(text: &str) -> Option<i64> {
    match parse_agenda_time(text)? {
        AgendaTime::Timed { ms, .. } => Some(ms.div_euclid(1_000)),
        AgendaTime::AllDay(y, m, d) => {
            Some(days_from_civil(y, u32::from(m), u32::from(d)) * 86_400)
        }
    }
}

fn map_google_response(status: Option<&str>) -> AttendeeResponse {
    match status {
        Some("tentative") => AttendeeResponse::Tentative,
        Some("declined") => AttendeeResponse::Declined,
        Some("needsAction") => AttendeeResponse::NeedsAction,
        _ => AttendeeResponse::Accepted,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleCalendarListResponse {
    #[serde(default)]
    items: Vec<GoogleCalendarItem>,
    next_page_token: Option<String>,
}

/// Google `CalendarList` JSON item.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleCalendarItem {
    pub id: Option<String>,
    pub summary: Option<String>,
    pub summary_override: Option<String>,
    pub access_role: Option<String>,
    pub primary: Option<bool>,
    pub selected: Option<bool>,
    pub hidden: Option<bool>,
    pub background_color: Option<String>,
    pub conference_properties: Option<GoogleConferenceProperties>,
}

/// Google `CalendarList.conferenceProperties` object.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleConferenceProperties {
    #[serde(default)]
    pub allowed_conference_solution_types: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleEventsResponse {
    #[serde(default)]
    items: Vec<GoogleEventItem>,
    next_page_token: Option<String>,
    next_sync_token: Option<String>,
}

/// Google Calendar Event JSON item.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleEventItem {
    pub id: Option<String>,
    pub status: Option<String>,
    pub html_link: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: Option<GoogleDateTime>,
    pub end: Option<GoogleDateTime>,
    #[serde(default)]
    pub recurrence: Vec<String>,
    pub recurring_event_id: Option<String>,
    pub organizer: Option<GoogleOrganizer>,
    #[serde(default)]
    pub attendees: Vec<GoogleAttendee>,
    pub hangout_link: Option<String>,
    pub conference_data: Option<GoogleConferenceData>,
    pub event_type: Option<String>,
    pub guests_can_modify: Option<bool>,
}

/// Google Event `start`/`end` object.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDateTime {
    pub date: Option<String>,
    pub date_time: Option<String>,
}

/// Google Event `organizer` object.
#[derive(Debug, Deserialize)]
pub struct GoogleOrganizer {
    pub email: Option<String>,
    #[serde(rename = "self")]
    pub is_self: Option<bool>,
}

/// Google Event `attendees[]` entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAttendee {
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub response_status: Option<String>,
    #[serde(rename = "self")]
    pub is_self: Option<bool>,
}

/// Google Event `conferenceData` object.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleConferenceData {
    #[serde(default)]
    pub entry_points: Vec<GoogleEntryPoint>,
}

/// Google Event `conferenceData.entryPoints[]` entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleEntryPoint {
    pub entry_point_type: Option<String>,
    pub uri: Option<String>,
}
