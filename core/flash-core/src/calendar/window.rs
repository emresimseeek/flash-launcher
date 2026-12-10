//! Local-time 14-day window computation, Up Next filtering, expiry timing, and snapshot building.

use std::collections::HashMap;
use std::sync::Arc;

use flash_store::{CalendarAccountRow, CalendarAttendeeRow, CalendarEventRow, CalendarSourceRow};

use crate::clock::{CivilDate, days_from_civil};
use crate::plugins::calculator::zones::{Zone, instant_of};

use super::model::{
    AttendeeResponse, CALENDAR_EVENT_FLAG_ALL_DAY, CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
    CALENDAR_EVENT_FLAG_INVITATION, CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN,
    CALENDAR_FLAG_WRITABLE, CALENDAR_UPCOMING_ROWS, CALENDAR_WINDOW_DAYS, CalendarAccount,
    CalendarAccountState, CalendarAttendee, CalendarEvent, CalendarProvider, CalendarReason,
    CalendarSnapshot, CalendarSource, account_status_line, civil_from_days,
    finalize_event_search_fields, format_clock_hm, format_ymd, unix_to_local_parts,
};

/// Computed 14-day local sync window `[start_s, end_s)` and its local start/end dates `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncWindow {
    /// Local `YYYY-MM-DD` of today.
    pub start_date_ymd: String,
    /// Local `YYYY-MM-DD` of `today + 14 days` (exclusive upper bound for all-day events).
    pub end_date_ymd: String,
    /// UTC Unix seconds at local `00:00:00` of today.
    pub start_s: i64,
    /// UTC Unix seconds at local `00:00:00` of `today + 14 days` (DST-aware: 23h/25h days respected).
    pub end_s: i64,
    /// RFC 3339 UTC string for `start_s`.
    pub start_rfc3339: String,
    /// RFC 3339 UTC string for `end_s`.
    pub end_rfc3339: String,
}

/// Computes the 14-day window from the local start of `now_s` in `zone` (or UTC when `zone` is
/// absent).
#[must_use]
pub fn compute_sync_window(now_s: i64, zone: Option<&Zone>) -> SyncWindow {
    let (y, m, d, _, _) = unix_to_local_parts(now_s, zone);
    let today = CivilDate {
        year: y,
        month: m,
        day: d,
    };
    let end_date = civil_from_days(days_from_civil(y, m, d) + CALENDAR_WINDOW_DAYS);
    let start_s = local_midnight_s(today, zone);
    let end_s = local_midnight_s(end_date, zone);
    SyncWindow {
        start_date_ymd: format_ymd(today),
        end_date_ymd: format_ymd(end_date),
        start_s,
        end_s,
        start_rfc3339: format_rfc3339_utc(start_s),
        end_rfc3339: format_rfc3339_utc(end_s),
    }
}

/// Returns true when a persisted [`CalendarEventRow`] overlaps the 14-day `window`.
#[must_use]
pub fn event_row_overlaps_window(ev: &CalendarEventRow, window: &SyncWindow) -> bool {
    if ev.all_day {
        if ev.start_date.is_empty() || ev.start_date >= window.end_date_ymd {
            return false;
        }
        if ev.end_date > ev.start_date {
            ev.end_date > window.start_date_ymd
        } else {
            ev.start_date >= window.start_date_ymd
        }
    } else {
        if ev.start_s >= window.end_s {
            return false;
        }
        if ev.end_s > ev.start_s {
            ev.end_s > window.start_s
        } else {
            ev.start_s >= window.start_s
        }
    }
}

/// Computes UTC Unix seconds for local midnight `00:00:00` on `date` in `zone` (or UTC).
#[must_use]
pub fn local_midnight_s(date: CivilDate, zone: Option<&Zone>) -> i64 {
    if let Some(z) = zone
        && let Some(ts) = instant_of(z, date.year, date.month, date.day, 0, 0, 0)
    {
        return ts;
    }
    days_from_civil(date.year, date.month, date.day) * 86_400
}

/// Formats a UTC Unix timestamp in seconds as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`).
#[must_use]
pub fn format_rfc3339_utc(unix_s: i64) -> String {
    let (y, m, d, h, min) = unix_to_local_parts(unix_s, None);
    let sec = unix_s.rem_euclid(60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}Z")
}

/// Returns up to [`CALENDAR_UPCOMING_ROWS`] (2) Up Next events at `now_s`.
///
/// Timed, non-declined events whose start lies within `[now_s - window, now_s + window]` (and not
/// already ended) are returned nearest start first. Returns empty when `zone` is absent or
/// `upcoming_minutes <= 0`.
#[must_use]
pub fn select_up_next(
    snapshot: &CalendarSnapshot,
    now_s: i64,
    zone: Option<&Zone>,
    upcoming_minutes: i64,
) -> Vec<Arc<CalendarEvent>> {
    if zone.is_none() || upcoming_minutes <= 0 {
        return Vec::new();
    }
    let margin_s = upcoming_minutes.saturating_mul(60);
    let mut matches: Vec<&Arc<CalendarEvent>> = snapshot
        .events
        .iter()
        .filter(|ev| {
            if ev.all_day || ev.is_declined() {
                return false;
            }
            let diff = (ev.start_s - now_s).abs();
            let not_ended = ev.end_s > now_s || ev.end_s <= ev.start_s;
            diff <= margin_s && not_ended
        })
        .collect();
    matches.sort_by_key(|ev| (ev.start_s, ev.item_key.as_str()));
    matches
        .into_iter()
        .take(CALENDAR_UPCOMING_ROWS)
        .cloned()
        .collect()
}

/// Computes seconds from `now_s` until the Up Next section of a prefetched home block changes
/// (next event entering the window, crossing its start time into "Now", or exiting the window /
/// ending). Returns `0` when no future transition exists (or Calendar is off / `upcoming_minutes`
/// is 0 / no local zone).
#[must_use]
pub fn compute_upcoming_valid_s(
    snapshot: &CalendarSnapshot,
    now_s: i64,
    zone: Option<&Zone>,
    upcoming_minutes: i64,
) -> u32 {
    if zone.is_none() || upcoming_minutes <= 0 {
        return 0;
    }
    let margin_s = upcoming_minutes.saturating_mul(60);
    let mut next_change: Option<i64> = None;

    for ev in &snapshot.events {
        if ev.all_day || ev.is_declined() {
            continue;
        }
        let enter_at = ev.start_s.saturating_sub(margin_s);
        let start_at = ev.start_s;
        let window_exit = ev.start_s.saturating_add(margin_s).saturating_add(1);
        let exit_at = if ev.end_s > ev.start_s {
            window_exit.min(ev.end_s)
        } else {
            window_exit
        };
        for boundary in [enter_at, start_at, exit_at] {
            if boundary > now_s {
                next_change = Some(match next_change {
                    Some(cur) => cur.min(boundary),
                    None => boundary,
                });
            }
        }
    }

    match next_change {
        Some(t) => u32::try_from((t - now_s).max(1)).unwrap_or(u32::MAX),
        None => 0,
    }
}

/// Finds the next meeting today with a join link (either currently in progress or starting before
/// local midnight tonight).
#[must_use]
pub fn next_joinable_meeting_today(
    snapshot: &CalendarSnapshot,
    now_s: i64,
    zone: Option<&Zone>,
) -> Option<Arc<CalendarEvent>> {
    let (y, m, d, _, _) = unix_to_local_parts(now_s, zone);
    let tomorrow = civil_from_days(days_from_civil(y, m, d) + 1);
    let end_of_today_s = local_midnight_s(tomorrow, zone);

    snapshot
        .events
        .iter()
        .filter(|ev| {
            !ev.all_day
                && !ev.is_declined()
                && !ev.join_url.is_empty()
                && ev.start_s < end_of_today_s
                && (ev.end_s > now_s || ev.start_s >= now_s)
        })
        .min_by_key(|ev| (ev.start_s, ev.item_key.as_str()))
        .cloned()
}

/// Builds the dynamic subtitle for the `My Schedule` command row.
#[must_use]
pub fn my_schedule_subtitle(
    snapshot: &CalendarSnapshot,
    has_accounts: bool,
    now_s: i64,
    zone: Option<&Zone>,
    hour_12: bool,
) -> String {
    if !has_accounts {
        return "No calendar connected".to_owned();
    }
    let next = snapshot
        .events
        .iter()
        .filter(|ev| !ev.all_day && !ev.is_declined() && ev.end_s > now_s)
        .min_by_key(|ev| ev.start_s);
    if let Some(ev) = next {
        let (_, _, _, h, min) = unix_to_local_parts(ev.start_s, zone);
        let t = format_clock_hm(h, min, hour_12);
        return format!("Next: {} at {t}", ev.title);
    }
    if let Some(ev) = snapshot.events.first() {
        return format!("Next: {}", ev.title);
    }
    "Nothing in the next 14 days".to_owned()
}

/// Builds the dynamic subtitle for the `Join Next Meeting` command row.
#[must_use]
pub fn join_next_subtitle(
    snapshot: &CalendarSnapshot,
    now_s: i64,
    zone: Option<&Zone>,
    hour_12: bool,
) -> String {
    let Some(ev) = next_joinable_meeting_today(snapshot, now_s, zone) else {
        return "No more meetings today".to_owned();
    };
    let (_, _, _, h, min) = unix_to_local_parts(ev.start_s, zone);
    let t = format_clock_hm(h, min, hour_12);
    format!("{} \u{00B7} {t}", ev.title)
}

/// Builds a sorted, lock-free [`CalendarSnapshot`] from persisted store rows.
#[must_use]
pub fn build_snapshot_from_rows(
    accounts: &[CalendarAccountRow],
    sources: &[CalendarSourceRow],
    events: &[CalendarEventRow],
    zone: Option<&Zone>,
) -> CalendarSnapshot {
    let acc_map: HashMap<i64, &CalendarAccountRow> = accounts
        .iter()
        .filter(|a| !a.removing)
        .map(|a| (a.id, a))
        .collect();
    let src_map: HashMap<i64, &CalendarSourceRow> = sources
        .iter()
        .filter(|s| s.shown && acc_map.contains_key(&s.account_id))
        .map(|s| (s.id, s))
        .collect();

    let mut oldest_sync_s = 0_i64;
    let mut window_start = String::new();
    for src in src_map.values() {
        if src.synced_at > 0 && (oldest_sync_s == 0 || src.synced_at < oldest_sync_s) {
            oldest_sync_s = src.synced_at;
        }
        if window_start.is_empty() && !src.window_start.is_empty() {
            window_start.clone_from(&src.window_start);
        }
    }
    if oldest_sync_s == 0 {
        for acc in acc_map.values() {
            if acc.synced_at > 0 && (oldest_sync_s == 0 || acc.synced_at < oldest_sync_s) {
                oldest_sync_s = acc.synced_at;
            }
        }
    }
    if window_start.is_empty() && oldest_sync_s > 0 {
        window_start = compute_sync_window(oldest_sync_s, zone).start_date_ymd;
    }

    let mut built: Vec<Arc<CalendarEvent>> = Vec::with_capacity(events.len());
    for row in events {
        let Some(src) = src_map.get(&row.source_id) else {
            continue;
        };
        let Some(acc) = acc_map.get(&src.account_id) else {
            continue;
        };
        let Some(provider) = CalendarProvider::from_u32(acc.provider) else {
            continue;
        };
        let mut ev = CalendarEvent {
            account_id: u64::try_from(acc.id).unwrap_or(0),
            provider,
            calendar_id: u64::try_from(src.id).unwrap_or(0),
            calendar_name: src.name.clone(),
            color_hex: src.color_hex.clone(),
            account_address: acc.address.clone(),
            item_key: row.item_key.clone(),
            instance_id: row.instance_id.clone(),
            series_id: row.series_id.clone(),
            start_s: row.start_s,
            end_s: row.end_s,
            start_date: row.start_date.clone(),
            end_date: row.end_date.clone(),
            all_day: row.all_day,
            title: row.title.clone(),
            folded_title: String::new(),
            location: row.location.clone(),
            folded_meta: String::new(),
            notes: row.notes.clone(),
            join_url: row.join_url.clone(),
            web_url: row.web_url.clone(),
            flags: row.flags,
            response: AttendeeResponse::from_u32(row.response),
            href: row.href.clone(),
            etag: row.etag.clone(),
            attendees: row
                .attendees
                .iter()
                .map(|a| CalendarAttendee {
                    address: a.address.clone(),
                    name: a.name.clone(),
                    response: AttendeeResponse::from_u32(a.response),
                })
                .collect(),
        };
        if ev.other_attendee_count() > 0 {
            ev.flags |= CALENDAR_EVENT_FLAG_HAS_ATTENDEES;
        }
        if ev.is_invitation() {
            ev.flags |= CALENDAR_EVENT_FLAG_INVITATION;
        }
        finalize_event_search_fields(&mut ev);
        built.push(Arc::new(ev));
    }

    sort_events_chronologically(&mut built, zone);
    CalendarSnapshot {
        events: built,
        oldest_sync_s,
        window_start,
    }
}

/// Sorts calendar events chronologically by local date (all-day first on a date, then by start).
pub fn sort_events_chronologically(events: &mut [Arc<CalendarEvent>], zone: Option<&Zone>) {
    events.sort_by(|a, b| {
        let key_a = event_sort_key(a, zone);
        let key_b = event_sort_key(b, zone);
        key_a.cmp(&key_b).then_with(|| a.item_key.cmp(&b.item_key))
    });
}

fn event_sort_key(ev: &CalendarEvent, zone: Option<&Zone>) -> (i32, u32, u32, bool, i64) {
    if ev.all_day
        && let Some(d) = super::model::parse_ymd(&ev.start_date)
    {
        return (d.year, d.month, d.day, false, i64::MIN);
    }
    let (y, m, d, _, _) = unix_to_local_parts(ev.start_s, zone);
    (y, m, d, true, ev.start_s)
}

/// Converts a store account row + optional live authorize URL into a published [`CalendarAccount`].
#[must_use]
pub fn account_row_to_public(row: &CalendarAccountRow, authorize_url: String) -> CalendarAccount {
    let provider = CalendarProvider::from_u32(row.provider).unwrap_or(CalendarProvider::Google);
    let state =
        CalendarAccountState::from_u32(row.state).unwrap_or(CalendarAccountState::NeedsSignIn);
    let reason = CalendarReason::from_u32(row.reason).unwrap_or(CalendarReason::Server);
    let status_line = account_status_line(provider, state, reason, row.host_status);
    CalendarAccount {
        account_id: u64::try_from(row.id).unwrap_or(0),
        provider,
        address: row.address.clone(),
        state,
        reason,
        host_status: row.host_status,
        synced_at: row.synced_at,
        authorize_url,
        status_line,
    }
}

/// Converts a store source row into a published [`CalendarSource`].
#[must_use]
pub fn source_row_to_public(row: &CalendarSourceRow) -> CalendarSource {
    let mut flags = 0_u32;
    if row.shown {
        flags |= CALENDAR_FLAG_SHOWN;
    }
    if row.is_default {
        flags |= CALENDAR_FLAG_DEFAULT;
    }
    if row.writable {
        flags |= CALENDAR_FLAG_WRITABLE;
    }
    CalendarSource {
        account_id: u64::try_from(row.account_id).unwrap_or(0),
        calendar_id: u64::try_from(row.id).unwrap_or(0),
        remote_id: row.remote_id.clone(),
        name: row.name.clone(),
        color_hex: row.color_hex.clone(),
        flags,
        is_primary: row.is_primary,
        writable: row.writable,
    }
}

/// Converts a [`CalendarEvent`] into a `flash_store::CalendarEventRow` for atomic persistence.
#[must_use]
pub fn event_to_store_row(ev: &CalendarEvent) -> CalendarEventRow {
    CalendarEventRow {
        source_id: i64::try_from(ev.calendar_id).unwrap_or(0),
        item_key: ev.item_key.clone(),
        instance_id: ev.instance_id.clone(),
        series_id: ev.series_id.clone(),
        start_s: ev.start_s,
        end_s: ev.end_s,
        start_date: ev.start_date.clone(),
        end_date: ev.end_date.clone(),
        all_day: ev.all_day || (ev.flags & CALENDAR_EVENT_FLAG_ALL_DAY) != 0,
        title: ev.title.clone(),
        location: ev.location.clone(),
        notes: ev.notes.clone(),
        join_url: ev.join_url.clone(),
        web_url: ev.web_url.clone(),
        flags: ev.flags,
        response: ev.response as u32,
        href: ev.href.clone(),
        etag: ev.etag.clone(),
        attendees: ev
            .attendees
            .iter()
            .map(|a| CalendarAttendeeRow {
                address: a.address.clone(),
                name: a.name.clone(),
                response: a.response as u32,
            })
            .collect(),
    }
}
