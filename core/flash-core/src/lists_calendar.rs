//! List block builders for calendar accounts, calendars, and cached calendar events.

use std::sync::Arc;

use crate::calendar::{CalendarAccount, CalendarEvent, CalendarSource};
use crate::error::Error;
use crate::lists::{ListBuilder, ListKind};
use crate::results::AlignedBytes;

/// Bytes in a `FlashCalendarAccountRecord` (56 bytes, align 8).
pub const CALENDAR_ACCOUNT_RECORD_LEN: usize = 56;
/// Bytes in a `FlashCalendarRecord` (40 bytes, align 8).
pub const CALENDAR_RECORD_LEN: usize = 40;
/// Bytes in a `FlashCalendarEventRecord` (120 bytes, align 8).
pub const CALENDAR_EVENT_RECORD_LEN: usize = 120;

/// Builds a `ListKind::CalendarAccounts` block.
pub fn build_calendar_accounts_list(accounts: &[CalendarAccount]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::CalendarAccounts, CALENDAR_ACCOUNT_RECORD_LEN);
    for acc in accounts {
        b.push_bytes(&acc.account_id.to_le_bytes());
        b.u32(acc.provider as u32);
        b.u32(acc.state as u32);
        b.u32(acc.reason as u32);
        b.push_bytes(&acc.host_status.to_le_bytes());
        b.push_bytes(&acc.synced_at.to_le_bytes());
        b.text(&acc.address)?;
        b.text(&acc.authorize_url)?;
        b.text(&acc.status_line)?;
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::Calendars` block.
pub fn build_calendars_list(calendars: &[CalendarSource]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Calendars, CALENDAR_RECORD_LEN);
    for cal in calendars {
        b.push_bytes(&cal.account_id.to_le_bytes());
        b.push_bytes(&cal.calendar_id.to_le_bytes());
        b.u32(cal.flags);
        b.u32(0);
        b.text(&cal.name)?;
        b.text(&cal.color_hex)?;
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::CalendarEvents` block from the RAM snapshot's events.
pub fn build_calendar_events_list(events: &[Arc<CalendarEvent>]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::CalendarEvents, CALENDAR_EVENT_RECORD_LEN);
    for ev in events {
        b.push_bytes(&ev.account_id.to_le_bytes());
        b.push_bytes(&ev.calendar_id.to_le_bytes());
        b.push_bytes(&ev.start_s.to_le_bytes());
        b.push_bytes(&ev.end_s.to_le_bytes());
        b.u32(ev.flags);
        b.u32(ev.response as u32);
        b.text(&ev.item_key)?;
        b.text(&ev.title)?;
        b.text(&ev.calendar_name)?;
        b.text(&ev.color_hex)?;
        b.text(&ev.location)?;
        b.text(&ev.notes)?;
        b.text(&ev.join_url)?;
        b.text(&ev.web_url)?;
        b.text(&ev.start_date)?;
        b.text(&ev.end_date)?;
        b.end_record()?;
    }
    b.finish()
}
