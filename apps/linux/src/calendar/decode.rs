//! Safe little-endian decoders for `flash-core` calendar list blocks (`lists_calendar.rs`).

use flash_core::AlignedBytes;
use flash_core::calendar::{
    CALENDAR_EVENT_FLAG_ALL_DAY, CALENDAR_EVENT_FLAG_DECLINED, CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
    CALENDAR_EVENT_FLAG_INVITATION, CALENDAR_EVENT_FLAG_NEEDS_RESPONSE,
    CALENDAR_EVENT_FLAG_ORGANIZER, CALENDAR_EVENT_FLAG_READ_ONLY, CALENDAR_EVENT_FLAG_RECURRING,
    CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN, CALENDAR_FLAG_WRITABLE, CalendarAccountState,
    CalendarProvider,
};

const LIST_VERSION: u32 = 1;
const HEADER_LEN: usize = 24;

/// Decoded calendar account from `ListKind::CalendarAccounts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalAccount {
    pub account_id: u64,
    pub provider: CalendarProvider,
    pub state: CalendarAccountState,
    pub reason: u32,
    pub host_status: i32,
    pub synced_at: i64,
    pub address: String,
    pub authorize_url: String,
    pub status_line: String,
}

/// Decoded calendar source from `ListKind::Calendars`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalSource {
    pub account_id: u64,
    pub calendar_id: u64,
    pub flags: u32,
    pub name: String,
    pub color_hex: String,
}

impl CalSource {
    pub const fn is_shown(&self) -> bool {
        self.flags & CALENDAR_FLAG_SHOWN != 0
    }
    pub const fn is_default(&self) -> bool {
        self.flags & CALENDAR_FLAG_DEFAULT != 0
    }
    pub const fn is_writable(&self) -> bool {
        self.flags & CALENDAR_FLAG_WRITABLE != 0
    }
}

/// Decoded calendar event from `ListKind::CalendarEvents`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalEvent {
    pub account_id: u64,
    pub calendar_id: u64,
    pub start_s: i64,
    pub end_s: i64,
    pub flags: u32,
    pub response: u32,
    pub item_key: String,
    pub title: String,
    pub calendar_name: String,
    pub color_hex: String,
    pub location: String,
    pub notes: String,
    pub join_url: String,
    pub web_url: String,
    pub start_date: String,
    pub end_date: String,
}

impl CalEvent {
    pub const fn is_all_day(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_ALL_DAY != 0
    }
    #[allow(dead_code)]
    pub const fn is_recurring(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_RECURRING != 0
    }
    pub const fn is_organizer(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_ORGANIZER != 0
    }
    pub const fn is_read_only(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_READ_ONLY != 0
    }
    pub const fn needs_response(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_NEEDS_RESPONSE != 0
    }
    pub const fn is_declined(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_DECLINED != 0
    }
    pub const fn has_attendees(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_HAS_ATTENDEES != 0
    }
    pub const fn is_invitation(&self) -> bool {
        self.flags & CALENDAR_EVENT_FLAG_INVITATION != 0
    }
    pub fn can_edit(&self) -> bool {
        !self.is_read_only()
    }
    pub fn can_respond(&self) -> bool {
        self.is_invitation() || self.needs_response()
    }
    pub fn has_join_url(&self) -> bool {
        !self.join_url.is_empty()
    }
    pub fn color_rgb(&self, fallback: u32) -> u32 {
        let hex = self.color_hex.trim().trim_start_matches('#');
        if hex.len() == 6 {
            u32::from_str_radix(hex, 16).unwrap_or(fallback)
        } else {
            fallback
        }
    }
}

pub fn decode_accounts(block: &AlignedBytes) -> Vec<CalAccount> {
    let data = block.as_bytes();
    let Some((count, rec_size, text_off)) = parse_header(data) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = HEADER_LEN + i * rec_size;
        if base + 56 > data.len() {
            break;
        }
        let account_id = read_u64(data, base);
        let provider = CalendarProvider::from_u32(read_u32(data, base + 8))
            .unwrap_or(CalendarProvider::Icloud);
        let state = CalendarAccountState::from_u32(read_u32(data, base + 12))
            .unwrap_or(CalendarAccountState::Checking);
        let reason = read_u32(data, base + 16);
        let host_status = read_i32(data, base + 20);
        let synced_at = read_i64(data, base + 24);
        let address = read_text(data, text_off, base + 32);
        let authorize_url = read_text(data, text_off, base + 40);
        let status_line = read_text(data, text_off, base + 48);
        out.push(CalAccount {
            account_id,
            provider,
            state,
            reason,
            host_status,
            synced_at,
            address,
            authorize_url,
            status_line,
        });
    }
    out
}

pub fn decode_calendars(block: &AlignedBytes) -> Vec<CalSource> {
    let data = block.as_bytes();
    let Some((count, rec_size, text_off)) = parse_header(data) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = HEADER_LEN + i * rec_size;
        if base + 40 > data.len() {
            break;
        }
        out.push(CalSource {
            account_id: read_u64(data, base),
            calendar_id: read_u64(data, base + 8),
            flags: read_u32(data, base + 16),
            name: read_text(data, text_off, base + 24),
            color_hex: read_text(data, text_off, base + 32),
        });
    }
    out
}

pub fn decode_events(block: &AlignedBytes) -> Vec<CalEvent> {
    let data = block.as_bytes();
    let Some((count, rec_size, text_off)) = parse_header(data) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = HEADER_LEN + i * rec_size;
        if base + 120 > data.len() {
            break;
        }
        out.push(CalEvent {
            account_id: read_u64(data, base),
            calendar_id: read_u64(data, base + 8),
            start_s: read_i64(data, base + 16),
            end_s: read_i64(data, base + 24),
            flags: read_u32(data, base + 32),
            response: read_u32(data, base + 36),
            item_key: read_text(data, text_off, base + 40),
            title: read_text(data, text_off, base + 48),
            calendar_name: read_text(data, text_off, base + 56),
            color_hex: read_text(data, text_off, base + 64),
            location: read_text(data, text_off, base + 72),
            notes: read_text(data, text_off, base + 80),
            join_url: read_text(data, text_off, base + 88),
            web_url: read_text(data, text_off, base + 96),
            start_date: read_text(data, text_off, base + 104),
            end_date: read_text(data, text_off, base + 112),
        });
    }
    out
}

fn parse_header(data: &[u8]) -> Option<(usize, usize, usize)> {
    if data.len() < HEADER_LEN {
        return None;
    }
    if read_u32(data, 0) != LIST_VERSION {
        return None;
    }
    let count = read_u32(data, 4) as usize;
    let rec_size = read_u32(data, 8) as usize;
    let text_off = read_u32(data, 16) as usize;
    if text_off > data.len() || rec_size == 0 {
        return None;
    }
    Some((count, rec_size, text_off))
}

fn read_u32(data: &[u8], off: usize) -> u32 {
    data.get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

fn read_i32(data: &[u8], off: usize) -> i32 {
    data.get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, i32::from_le_bytes)
}

fn read_u64(data: &[u8], off: usize) -> u64 {
    data.get(off..off + 8)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

fn read_i64(data: &[u8], off: usize) -> i64 {
    data.get(off..off + 8)
        .and_then(|s| s.try_into().ok())
        .map_or(0, i64::from_le_bytes)
}

fn read_text(data: &[u8], text_off: usize, field_off: usize) -> String {
    let off = read_u32(data, field_off) as usize;
    let len = read_u32(data, field_off + 4) as usize;
    let start = text_off.saturating_add(off);
    let end = start.saturating_add(len);
    data.get(start..end)
        .and_then(|s| std::str::from_utf8(s).ok())
        .unwrap_or("")
        .to_owned()
}
