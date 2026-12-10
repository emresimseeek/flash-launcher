//! Calendar accounts, calendar sources, cached events, and attendees owned by the calendar module.
//!
//! Nothing here logs account addresses, event titles, notes, locations, attendee emails, or URLs.

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, text_of};

/// One stored calendar account row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarAccountRow {
    /// Positive monotonic account id (never reused after removal).
    pub id: i64,
    /// Provider kind (`1` = Google, `2` = Microsoft, `3` = iCloud).
    pub provider: u32,
    /// Account display address (email or primary calendar summary).
    pub address: String,
    /// OAuth grant id (Google/Microsoft) or empty (iCloud).
    pub grant_id: String,
    /// Cached `CalDAV` principal URL (iCloud only).
    pub principal: String,
    /// Cached `CalDAV` calendar-home-set URL (iCloud only).
    pub home_url: String,
    /// Account lifecycle state (`0..=4`).
    pub state: u32,
    /// Last failure reason (`0..=11`).
    pub reason: u32,
    /// OS secret-store error number when `reason == SECRET_STORE`, else `0`.
    pub host_status: i32,
    /// Last successful sync timestamp in Unix seconds (`0` = never).
    pub synced_at: i64,
    /// Creation timestamp in Unix seconds.
    pub created_at: i64,
    /// True while crash-safe removal is in progress (sources/events already dropped).
    pub removing: bool,
}

/// One stored calendar source (individual calendar within an account).
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "maps 1:1 to SQLite calendar_sources boolean columns"
)]
pub struct CalendarSourceRow {
    /// Positive monotonic calendar id.
    pub id: i64,
    /// Owning account id.
    pub account_id: i64,
    /// Provider-side calendar id or `CalDAV` collection href.
    pub remote_id: String,
    /// Display name.
    pub name: String,
    /// Optional `#RRGGBB` calendar swatch hex colour.
    pub color_hex: String,
    /// Whether the provider allows creating/editing events on this calendar.
    pub writable: bool,
    /// Whether this is the provider's primary/default calendar.
    pub is_primary: bool,
    /// User choice: show this calendar's events in Flash.
    pub shown: bool,
    /// User choice: default calendar for new events.
    pub is_default: bool,
    /// Last `CalDAV` `getctag` value (empty when unused).
    pub ctag: String,
    /// Last Google incremental `syncToken` (empty when unused).
    pub sync_token: String,
    /// Last successful sync timestamp in Unix seconds (`0` = never).
    pub synced_at: i64,
    /// Local `YYYY-MM-DD` start day of the last synced 14-day window.
    pub window_start: String,
}

/// One attendee row belonging to a cached calendar event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarAttendeeRow {
    /// Attendee email address.
    pub address: String,
    /// Optional display name.
    pub name: String,
    /// Response status (`0` = accepted, `1` = tentative, `2` = declined, `3` = needsAction).
    pub response: u32,
}

/// One cached calendar event instance in the 14-day window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventRow {
    /// Owning calendar source id.
    pub source_id: i64,
    /// Opaque stable key `calendar:<16 hex>`.
    pub item_key: String,
    /// Provider instance identifier.
    pub instance_id: String,
    /// Recurring series master id or `CalDAV` UID.
    pub series_id: String,
    /// Start instant in Unix seconds (timed events) or `0` (all-day).
    pub start_s: i64,
    /// End instant in Unix seconds (timed events) or `0` (all-day).
    pub end_s: i64,
    /// Start date `YYYY-MM-DD` (all-day events) or empty.
    pub start_date: String,
    /// Exclusive end date `YYYY-MM-DD` (all-day events) or empty.
    pub end_date: String,
    /// True for all-day events.
    pub all_day: bool,
    /// Event title.
    pub title: String,
    /// Event location text.
    pub location: String,
    /// Plain-text notes (capped).
    pub notes: String,
    /// Extracted HTTPS video meeting join link (empty if none).
    pub join_url: String,
    /// Provider web URL (empty for iCloud).
    pub web_url: String,
    /// Event flags bitmask.
    pub flags: u32,
    /// Current user's response status (`0..=3`).
    pub response: u32,
    /// `CalDAV` resource href (iCloud).
    pub href: String,
    /// `CalDAV` `ETag` (iCloud).
    pub etag: String,
    /// Capped attendee list.
    pub attendees: Vec<CalendarAttendeeRow>,
}

const UPSERT_ACCOUNT: &str = "INSERT INTO calendar_account (\
    id, provider, address, grant_id, principal, home_url, state, reason, host_status, \
    synced_at, created_at, removing\
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
ON CONFLICT (id) DO UPDATE SET \
    provider = excluded.provider, \
    address = excluded.address, \
    grant_id = excluded.grant_id, \
    principal = excluded.principal, \
    home_url = excluded.home_url, \
    state = excluded.state, \
    reason = excluded.reason, \
    host_status = excluded.host_status, \
    synced_at = excluded.synced_at, \
    removing = excluded.removing";

const UPSERT_SOURCE: &str = "INSERT INTO calendar_source (\
    id, account_id, remote_id, name, color_hex, writable, is_primary, shown, is_default, \
    ctag, sync_token, synced_at, window_start\
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
ON CONFLICT (id) DO UPDATE SET \
    name = excluded.name, \
    color_hex = excluded.color_hex, \
    writable = excluded.writable, \
    is_primary = excluded.is_primary, \
    shown = excluded.shown, \
    is_default = excluded.is_default, \
    ctag = excluded.ctag, \
    sync_token = excluded.sync_token, \
    synced_at = excluded.synced_at, \
    window_start = excluded.window_start";

const INSERT_EVENT: &str = "INSERT INTO calendar_event (\
    source_id, item_key, instance_id, series_id, start_s, end_s, start_date, end_date, \
    all_day, title, location, notes, join_url, web_url, flags, response, href, etag\
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)";

const INSERT_ATTENDEE: &str = "INSERT INTO calendar_attendee (\
    event_id, address, name, response\
) VALUES (?1, ?2, ?3, ?4)";

pub(crate) fn put_calendar_account(
    tx: &Transaction<'_>,
    row: &CalendarAccountRow,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_ACCOUNT)?.execute((
        row.id,
        i64::from(row.provider),
        &row.address,
        &row.grant_id,
        &row.principal,
        &row.home_url,
        i64::from(row.state),
        i64::from(row.reason),
        i64::from(row.host_status),
        row.synced_at,
        row.created_at,
        i64::from(row.removing),
    ))?;
    Ok(())
}

pub(crate) fn mark_calendar_account_removing(
    tx: &Transaction<'_>,
    id: i64,
) -> rusqlite::Result<()> {
    tx.prepare_cached("UPDATE calendar_account SET removing = 1 WHERE id = ?1")?
        .execute([id])?;
    tx.prepare_cached("DELETE FROM calendar_source WHERE account_id = ?1")?
        .execute([id])?;
    Ok(())
}

pub(crate) fn delete_calendar_account(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM calendar_account WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}

pub(crate) fn put_calendar_source(
    tx: &Transaction<'_>,
    row: &CalendarSourceRow,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_SOURCE)?.execute((
        row.id,
        row.account_id,
        &row.remote_id,
        &row.name,
        &row.color_hex,
        i64::from(row.writable),
        i64::from(row.is_primary),
        i64::from(row.shown),
        i64::from(row.is_default),
        &row.ctag,
        &row.sync_token,
        row.synced_at,
        &row.window_start,
    ))?;
    Ok(())
}

pub(crate) fn delete_calendar_source(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM calendar_source WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}

pub(crate) fn replace_calendar_source_events(
    tx: &Transaction<'_>,
    source_id: i64,
    ctag: &str,
    sync_token: &str,
    synced_at: i64,
    window_start: &str,
    events: &[CalendarEventRow],
) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM calendar_event WHERE source_id = ?1")?
        .execute([source_id])?;
    {
        let mut insert_ev = tx.prepare_cached(INSERT_EVENT)?;
        let mut insert_att = tx.prepare_cached(INSERT_ATTENDEE)?;
        for ev in events {
            insert_ev.execute(rusqlite::params![
                source_id,
                &ev.item_key,
                &ev.instance_id,
                &ev.series_id,
                ev.start_s,
                ev.end_s,
                &ev.start_date,
                &ev.end_date,
                i64::from(ev.all_day),
                &ev.title,
                &ev.location,
                &ev.notes,
                &ev.join_url,
                &ev.web_url,
                i64::from(ev.flags),
                i64::from(ev.response),
                &ev.href,
                &ev.etag,
            ])?;
            let event_id = tx.last_insert_rowid();
            for att in &ev.attendees {
                insert_att.execute((event_id, &att.address, &att.name, i64::from(att.response)))?;
            }
        }
    }
    tx.prepare_cached(
        "UPDATE calendar_source \
         SET ctag = ?2, sync_token = ?3, synced_at = ?4, window_start = ?5 \
         WHERE id = ?1",
    )?
    .execute((source_id, ctag, sync_token, synced_at, window_start))?;
    Ok(())
}

pub(crate) fn clear_all_calendar_events(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM calendar_event")?
        .execute([])?;
    tx.prepare_cached(
        "UPDATE calendar_source SET ctag = '', sync_token = '', synced_at = 0, window_start = ''",
    )?
    .execute([])?;
    Ok(())
}

impl ReaderConn {
    /// Loads every readable calendar account row and the next unused account id.
    pub fn load_calendar_accounts(&self) -> Result<(Vec<CalendarAccountRow>, i64), StoreError> {
        let load = |e| StoreError::sqlite("loading calendar accounts", e);
        let db = self.db();
        let mut stmt = db
            .prepare(
                "SELECT id, provider, address, grant_id, principal, home_url, state, reason, \
                 host_status, synced_at, created_at, removing \
                 FROM calendar_account ORDER BY id",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut rows = Vec::new();
        let mut max_id = 0_i64;
        while let Some(row) = cursor.next().map_err(load)? {
            let id: i64 = row.get(0).map_err(load)?;
            max_id = max_id.max(id);
            let Some(address) = text_of(row.get_ref(2).map_err(load)?) else {
                continue;
            };
            let Some(grant_id) = text_of(row.get_ref(3).map_err(load)?) else {
                continue;
            };
            let Some(principal) = text_of(row.get_ref(4).map_err(load)?) else {
                continue;
            };
            let Some(home_url) = text_of(row.get_ref(5).map_err(load)?) else {
                continue;
            };
            let provider: i64 = row.get(1).map_err(load)?;
            let state: i64 = row.get(6).map_err(load)?;
            let reason: i64 = row.get(7).map_err(load)?;
            let host_status: i64 = row.get(8).map_err(load)?;
            let removing: i64 = row.get(11).map_err(load)?;
            rows.push(CalendarAccountRow {
                id,
                provider: u32::try_from(provider).unwrap_or(0),
                address,
                grant_id,
                principal,
                home_url,
                state: u32::try_from(state).unwrap_or(0),
                reason: u32::try_from(reason).unwrap_or(0),
                host_status: i32::try_from(host_status).unwrap_or(0),
                synced_at: row.get(9).map_err(load)?,
                created_at: row.get(10).map_err(load)?,
                removing: removing != 0,
            });
        }
        let seq_max: i64 = db
            .query_row(
                "SELECT COALESCE(seq, 0) FROM sqlite_sequence WHERE name = 'calendar_account'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let next = max_id.max(seq_max).saturating_add(1).max(1);
        Ok((rows, next))
    }

    /// Loads every readable calendar source row and the next unused source id.
    pub fn load_calendar_sources(&self) -> Result<(Vec<CalendarSourceRow>, i64), StoreError> {
        let load = |e| StoreError::sqlite("loading calendar sources", e);
        let db = self.db();
        let mut stmt = db
            .prepare(
                "SELECT id, account_id, remote_id, name, color_hex, writable, is_primary, shown, \
                 is_default, ctag, sync_token, synced_at, window_start \
                 FROM calendar_source ORDER BY account_id, is_primary DESC, id",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut rows = Vec::new();
        let mut max_id = 0_i64;
        while let Some(row) = cursor.next().map_err(load)? {
            let id: i64 = row.get(0).map_err(load)?;
            max_id = max_id.max(id);
            let (
                Some(remote_id),
                Some(name),
                Some(color_hex),
                Some(ctag),
                Some(sync_token),
                Some(window_start),
            ) = (
                text_of(row.get_ref(2).map_err(load)?),
                text_of(row.get_ref(3).map_err(load)?),
                text_of(row.get_ref(4).map_err(load)?),
                text_of(row.get_ref(9).map_err(load)?),
                text_of(row.get_ref(10).map_err(load)?),
                text_of(row.get_ref(12).map_err(load)?),
            )
            else {
                continue;
            };
            rows.push(CalendarSourceRow {
                id,
                account_id: row.get(1).map_err(load)?,
                remote_id,
                name,
                color_hex,
                writable: row.get::<_, i64>(5).map_err(load)? != 0,
                is_primary: row.get::<_, i64>(6).map_err(load)? != 0,
                shown: row.get::<_, i64>(7).map_err(load)? != 0,
                is_default: row.get::<_, i64>(8).map_err(load)? != 0,
                ctag,
                sync_token,
                synced_at: row.get(11).map_err(load)?,
                window_start,
            });
        }
        let seq_max: i64 = db
            .query_row(
                "SELECT COALESCE(seq, 0) FROM sqlite_sequence WHERE name = 'calendar_source'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let next = max_id.max(seq_max).saturating_add(1).max(1);
        Ok((rows, next))
    }

    /// Loads every readable cached calendar event along with its attendees; unreadable non-UTF-8
    /// rows are skipped and counted.
    pub fn load_calendar_events(&self) -> Result<(Vec<CalendarEventRow>, usize), StoreError> {
        let load = |e| StoreError::sqlite("loading calendar events", e);
        let db = self.db();
        let mut att_stmt = db
            .prepare(
                "SELECT event_id, address, name, response FROM calendar_attendee ORDER BY event_id, rowid",
            )
            .map_err(load)?;
        let mut att_map: std::collections::HashMap<i64, Vec<CalendarAttendeeRow>> =
            std::collections::HashMap::new();
        let mut att_cursor = att_stmt.query([]).map_err(load)?;
        while let Some(row) = att_cursor.next().map_err(load)? {
            let event_id: i64 = row.get(0).map_err(load)?;
            let (Some(address), Some(name)) = (
                text_of(row.get_ref(1).map_err(load)?),
                text_of(row.get_ref(2).map_err(load)?),
            ) else {
                continue;
            };
            let response: i64 = row.get(3).map_err(load)?;
            att_map
                .entry(event_id)
                .or_default()
                .push(CalendarAttendeeRow {
                    address,
                    name,
                    response: u32::try_from(response).unwrap_or(0),
                });
        }

        let mut stmt = db
            .prepare(
                "SELECT id, source_id, item_key, instance_id, series_id, start_s, end_s, \
                 start_date, end_date, all_day, title, location, notes, join_url, web_url, \
                 flags, response, href, etag \
                 FROM calendar_event ORDER BY start_s, start_date, id",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut rows = Vec::new();
        let mut skipped = 0_usize;
        while let Some(row) = cursor.next().map_err(load)? {
            let id: i64 = row.get(0).map_err(load)?;
            let Some(parsed) = read_event_row(row, &mut att_map, id).map_err(load)? else {
                skipped += 1;
                continue;
            };
            rows.push(parsed);
        }
        Ok((rows, skipped))
    }
}

fn read_event_row(
    row: &rusqlite::Row<'_>,
    att_map: &mut std::collections::HashMap<i64, Vec<CalendarAttendeeRow>>,
    id: i64,
) -> rusqlite::Result<Option<CalendarEventRow>> {
    let (
        Some(item_key),
        Some(instance_id),
        Some(series_id),
        Some(start_date),
        Some(end_date),
        Some(title),
        Some(location),
        Some(notes),
        Some(join_url),
        Some(web_url),
        Some(href),
        Some(etag),
    ) = (
        text_of(row.get_ref(2)?),
        text_of(row.get_ref(3)?),
        text_of(row.get_ref(4)?),
        text_of(row.get_ref(7)?),
        text_of(row.get_ref(8)?),
        text_of(row.get_ref(10)?),
        text_of(row.get_ref(11)?),
        text_of(row.get_ref(12)?),
        text_of(row.get_ref(13)?),
        text_of(row.get_ref(14)?),
        text_of(row.get_ref(17)?),
        text_of(row.get_ref(18)?),
    )
    else {
        return Ok(None);
    };
    let flags: i64 = row.get(15)?;
    let response: i64 = row.get(16)?;
    Ok(Some(CalendarEventRow {
        source_id: row.get(1)?,
        item_key,
        instance_id,
        series_id,
        start_s: row.get(5)?,
        end_s: row.get(6)?,
        start_date,
        end_date,
        all_day: row.get::<_, i64>(9)? != 0,
        title,
        location,
        notes,
        join_url,
        web_url,
        flags: u32::try_from(flags).unwrap_or(0),
        response: u32::try_from(response).unwrap_or(0),
        href,
        etag,
        attendees: att_map.remove(&id).unwrap_or_default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::{CalendarAccountRow, CalendarAttendeeRow, CalendarEventRow, CalendarSourceRow};
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn sample_account(id: i64) -> CalendarAccountRow {
        CalendarAccountRow {
            id,
            provider: 1,
            address: "ada@example.test".to_owned(),
            grant_id: "g-1".to_owned(),
            principal: String::new(),
            home_url: String::new(),
            state: 0,
            reason: 0,
            host_status: 0,
            synced_at: 1_700_000_000,
            created_at: 1_700_000_000,
            removing: false,
        }
    }

    fn sample_source(id: i64, account_id: i64) -> CalendarSourceRow {
        CalendarSourceRow {
            id,
            account_id,
            remote_id: "primary".to_owned(),
            name: "Work".to_owned(),
            color_hex: "#4285F4".to_owned(),
            writable: true,
            is_primary: true,
            shown: true,
            is_default: false,
            ctag: String::new(),
            sync_token: String::new(),
            synced_at: 0,
            window_start: String::new(),
        }
    }

    fn sample_event(source_id: i64, key: &str, title: &str) -> CalendarEventRow {
        CalendarEventRow {
            source_id,
            item_key: key.to_owned(),
            instance_id: "ev-1".to_owned(),
            series_id: String::new(),
            start_s: 1_700_003_600,
            end_s: 1_700_005_400,
            start_date: String::new(),
            end_date: String::new(),
            all_day: false,
            title: title.to_owned(),
            location: "Room 2".to_owned(),
            notes: "Agenda".to_owned(),
            join_url: "https://meet.google.com/abc-defg-hij".to_owned(),
            web_url: "https://calendar.google.com/event?eid=1".to_owned(),
            flags: 0,
            response: 0,
            href: String::new(),
            etag: String::new(),
            attendees: vec![CalendarAttendeeRow {
                address: "bob@example.test".to_owned(),
                name: "Bob".to_owned(),
                response: 0,
            }],
        }
    }

    #[test]
    fn calendar_round_trip_replace_clear_and_crash_safe_remove() {
        let dir = temp_dir("calendar-crud");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[
            WriteOp::CalendarAccountPut(sample_account(1)),
            WriteOp::CalendarSourcePut(sample_source(1, 1)),
            WriteOp::CalendarSourceReplaceEvents {
                source_id: 1,
                ctag: "ctag-1".to_owned(),
                sync_token: "tok-1".to_owned(),
                synced_at: 1_700_001_000,
                window_start: "2026-11-25".to_owned(),
                events: vec![sample_event(1, "calendar:0000000000000001", "Standup")],
            },
        ])
        .unwrap();

        let reader = open_reader(&dir).unwrap();
        let (accounts, next_acc) = reader.load_calendar_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(next_acc, 2);
        let (sources, next_src) = reader.load_calendar_sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].sync_token, "tok-1");
        assert_eq!(sources[0].color_hex, "#4285F4");
        assert_eq!(next_src, 2);
        let (events, skipped) = reader.load_calendar_events().unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Standup");
        assert_eq!(events[0].attendees.len(), 1);

        // Clear events keeps accounts and sources intact.
        w.apply(&[WriteOp::CalendarClearAllEvents]).unwrap();
        let (events_after_clear, _) = reader.load_calendar_events().unwrap();
        assert_eq!(events_after_clear.len(), 0);
        assert_eq!(reader.load_calendar_accounts().unwrap().0.len(), 1);
        assert_eq!(reader.load_calendar_sources().unwrap().0.len(), 1);

        // Crash-safe remove marks removing and cascades sources/events first.
        w.apply(&[WriteOp::CalendarAccountMarkRemoving { id: 1 }])
            .unwrap();
        let (accs, _) = reader.load_calendar_accounts().unwrap();
        assert!(accs[0].removing);
        assert_eq!(reader.load_calendar_sources().unwrap().0.len(), 0);

        w.apply(&[WriteOp::CalendarAccountDelete { id: 1 }])
            .unwrap();
        assert_eq!(reader.load_calendar_accounts().unwrap().0.len(), 0);
    }
}
