//! C-compatible calendar types crossing the bridge.

use super::core::FlashTextRef;

/// Calendar provider kind (`flash_calendar_account_add`, `FlashCalendarAccountRecord.provider`).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashCalendarProvider {
    /// Google Calendar API v3 (OAuth PKCE).
    Google = 1,
    /// Microsoft Graph Calendar API (OAuth PKCE).
    Microsoft = 2,
    /// Apple iCloud `CalDAV` (app-specific password in OS keychain).
    Icloud = 3,
}

/// Lifecycle state of a connected calendar account (`FlashCalendarAccountRecord.state`).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashCalendarAccountState {
    /// Connected and usable.
    Connected = 0,
    /// Waiting for the user to finish browser OAuth sign-in.
    Authorizing = 1,
    /// Verifying iCloud `CalDAV` credentials.
    Checking = 2,
    /// OAuth token expired or revoked; sign in again.
    NeedsSignIn = 3,
    /// iCloud app-specific password rejected or removed; enter a new one.
    NeedsPassword = 4,
}

/// Last failure reason for a calendar account (`FlashCalendarAccountRecord.reason`).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashCalendarReason {
    /// No error.
    None = 0,
    /// Network unreachable or connection timed out.
    Offline = 1,
    /// HTTP proxy refused connection.
    Proxy = 2,
    /// Automatic proxy configuration (PAC/WPAD) is not supported.
    ProxyAutoUnsupported = 3,
    /// TLS certificate or handshake verification failed.
    Tls = 4,
    /// User declined access in the browser.
    Declined = 5,
    /// Authorization flow timed out.
    Timeout = 6,
    /// Apple Account email or app-specific password was rejected.
    WrongPassword = 7,
    /// Organization tenant requires admin consent.
    AdminConsent = 8,
    /// Provider rate-limited requests (`429` / `503`).
    RateLimited = 9,
    /// Provider returned an unexpected server error or malformed response.
    Server = 10,
    /// OS secret store failed or denied access (`host_status` carries the OS error number).
    SecretStore = 11,
}

/// `FlashCalendarRecord.flags` bit: calendar is shown in Flash.
pub const FLASH_CALENDAR_FLAG_SHOWN: u32 = 1;
/// `FlashCalendarRecord.flags` bit: default calendar for newly created events.
pub const FLASH_CALENDAR_FLAG_DEFAULT: u32 = 2;
/// `FlashCalendarRecord.flags` bit: calendar allows writing events (read-only capability bit).
pub const FLASH_CALENDAR_FLAG_WRITABLE: u32 = 4;
/// `FlashCalendarChange.notices` bit: open Settings > Calendar once (install with no account).
pub const FLASH_CALENDAR_NOTICE_OPEN_SETTINGS: u32 = 1;

/// `FlashCalendarEventRecord.flags` bit: all-day event (`start_date`/`end_date`).
pub const FLASH_CALENDAR_EVENT_FLAG_ALL_DAY: u32 = 1;
/// `FlashCalendarEventRecord.flags` bit: instance belongs to a recurring series.
pub const FLASH_CALENDAR_EVENT_FLAG_RECURRING: u32 = 2;
/// `FlashCalendarEventRecord.flags` bit: connected account is the organizer.
pub const FLASH_CALENDAR_EVENT_FLAG_ORGANIZER: u32 = 4;
/// `FlashCalendarEventRecord.flags` bit: read-only calendar or immutable birthday.
pub const FLASH_CALENDAR_EVENT_FLAG_READ_ONLY: u32 = 8;
/// `FlashCalendarEventRecord.flags` bit: invitation has not been answered.
pub const FLASH_CALENDAR_EVENT_FLAG_NEEDS_RESPONSE: u32 = 16;
/// `FlashCalendarEventRecord.flags` bit: current user declined the event.
pub const FLASH_CALENDAR_EVENT_FLAG_DECLINED: u32 = 32;
/// `FlashCalendarEventRecord.flags` bit: event has at least one attendee other than the owner.
pub const FLASH_CALENDAR_EVENT_FLAG_HAS_ATTENDEES: u32 = 64;
/// `FlashCalendarEventRecord.flags` bit: event is a received invitation from another organizer.
pub const FLASH_CALENDAR_EVENT_FLAG_INVITATION: u32 = 128;
/// `FlashCalendarEventRecord.flags` bit: invited guest is explicitly permitted to modify the event.
pub const FLASH_CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY: u32 = 256;

/// Borrowed payload of `FLASH_EVENT_KIND_CALENDAR_CHANGED` (8 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashCalendarChange {
    /// `sizeof(FlashCalendarChange)` (8).
    pub struct_size: u32,
    /// `FLASH_CALENDAR_NOTICE_*` bitmask to act on once.
    pub notices: u32,
}

/// One account record in a `FLASH_LIST_KIND_CALENDAR_ACCOUNTS` block (56 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashCalendarAccountRecord {
    /// Monotonic local account id.
    pub account_id: u64,
    /// `FlashCalendarProvider`.
    pub provider: u32,
    /// `FlashCalendarAccountState`.
    pub state: u32,
    /// `FlashCalendarReason`.
    pub reason: u32,
    /// OS secret-store error number when `reason == FLASH_CALENDAR_REASON_SECRET_STORE`, else 0.
    pub host_status: i32,
    /// Last successful sync in Unix seconds (`0` = never).
    pub synced_at: i64,
    /// Display address (UTF-8; never log).
    pub address: FlashTextRef,
    /// Browser authorize URL while `AUTHORIZING`, else empty (open once; never log).
    pub authorize_url: FlashTextRef,
    /// Core-authored status message for state and reason; empty when healthy.
    pub status_line: FlashTextRef,
}

/// One calendar record in a `FLASH_LIST_KIND_CALENDARS` block (40 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashCalendarRecord {
    /// Owning account id.
    pub account_id: u64,
    /// Local calendar id.
    pub calendar_id: u64,
    /// `FLASH_CALENDAR_FLAG_*` bitmask.
    pub flags: u32,
    /// Named padding, always 0.
    pub padding: u32,
    /// Calendar display name (UTF-8; never log).
    pub name: FlashTextRef,
    /// Optional `#RRGGBB` calendar swatch colour (empty when unavailable).
    pub color_hex: FlashTextRef,
}

/// One cached event record in a `FLASH_LIST_KIND_CALENDAR_EVENTS` block (120 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashCalendarEventRecord {
    /// Owning account id.
    pub account_id: u64,
    /// Owning calendar id.
    pub calendar_id: u64,
    /// Start instant in Unix seconds (`0` for all-day events).
    pub start_s: i64,
    /// End instant in Unix seconds (`0` for all-day events).
    pub end_s: i64,
    /// `FLASH_CALENDAR_EVENT_FLAG_*` bitmask.
    pub flags: u32,
    /// User response status (`0` = accepted, `1` = tentative, `2` = declined, `3` = needsAction).
    pub response: u32,
    /// Opaque stable key `calendar:<16 hex>`.
    pub item_key: FlashTextRef,
    /// Event title (UTF-8; never log).
    pub title: FlashTextRef,
    /// Owning calendar display name (UTF-8; never log).
    pub calendar_name: FlashTextRef,
    /// Optional `#RRGGBB` calendar swatch colour.
    pub color_hex: FlashTextRef,
    /// Event location (UTF-8; never log).
    pub location: FlashTextRef,
    /// Plain-text notes (UTF-8; never log).
    pub notes: FlashTextRef,
    /// Extracted HTTPS meeting join link, or empty (never log).
    pub join_url: FlashTextRef,
    /// Provider web URL, or empty (never log).
    pub web_url: FlashTextRef,
    /// All-day start date `YYYY-MM-DD`, or empty.
    pub start_date: FlashTextRef,
    /// All-day exclusive end date `YYYY-MM-DD`, or empty.
    pub end_date: FlashTextRef,
}

const _: () = assert!(std::mem::size_of::<FlashCalendarChange>() == 8);
const _: () = assert!(std::mem::align_of::<FlashCalendarChange>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashCalendarChange, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashCalendarChange, notices) == 4);

const _: () = assert!(
    std::mem::size_of::<FlashCalendarAccountRecord>()
        == flash_core::lists_calendar::CALENDAR_ACCOUNT_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashCalendarAccountRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, account_id) == 0);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, provider) == 8);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, state) == 12);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, reason) == 16);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, host_status) == 20);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, synced_at) == 24);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, address) == 32);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, authorize_url) == 40);
const _: () = assert!(std::mem::offset_of!(FlashCalendarAccountRecord, status_line) == 48);

const _: () = assert!(
    std::mem::size_of::<FlashCalendarRecord>() == flash_core::lists_calendar::CALENDAR_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashCalendarRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashCalendarRecord, account_id) == 0);
const _: () = assert!(std::mem::offset_of!(FlashCalendarRecord, calendar_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashCalendarRecord, flags) == 16);
const _: () = assert!(std::mem::offset_of!(FlashCalendarRecord, padding) == 20);
const _: () = assert!(std::mem::offset_of!(FlashCalendarRecord, name) == 24);
const _: () = assert!(std::mem::offset_of!(FlashCalendarRecord, color_hex) == 32);

const _: () = assert!(
    std::mem::size_of::<FlashCalendarEventRecord>()
        == flash_core::lists_calendar::CALENDAR_EVENT_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashCalendarEventRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, account_id) == 0);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, calendar_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, start_s) == 16);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, end_s) == 24);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, flags) == 32);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, response) == 36);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, item_key) == 40);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, title) == 48);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, calendar_name) == 56);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, color_hex) == 64);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, location) == 72);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, notes) == 80);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, join_url) == 88);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, web_url) == 96);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, start_date) == 104);
const _: () = assert!(std::mem::offset_of!(FlashCalendarEventRecord, end_date) == 112);

const _: () = assert!(
    FlashCalendarProvider::Google as u32 == flash_core::calendar::CalendarProvider::Google as u32
);
const _: () = assert!(
    FlashCalendarProvider::Microsoft as u32
        == flash_core::calendar::CalendarProvider::Microsoft as u32
);
const _: () = assert!(
    FlashCalendarProvider::Icloud as u32 == flash_core::calendar::CalendarProvider::Icloud as u32
);
const _: () = assert!(FLASH_CALENDAR_FLAG_SHOWN == flash_core::calendar::CALENDAR_FLAG_SHOWN);
const _: () = assert!(FLASH_CALENDAR_FLAG_DEFAULT == flash_core::calendar::CALENDAR_FLAG_DEFAULT);
const _: () = assert!(FLASH_CALENDAR_FLAG_WRITABLE == flash_core::calendar::CALENDAR_FLAG_WRITABLE);
const _: () = assert!(
    FLASH_CALENDAR_NOTICE_OPEN_SETTINGS == flash_core::calendar::CALENDAR_NOTICE_OPEN_SETTINGS
);
const _: () =
    assert!(FLASH_CALENDAR_EVENT_FLAG_ALL_DAY == flash_core::calendar::CALENDAR_EVENT_FLAG_ALL_DAY);
const _: () = assert!(
    FLASH_CALENDAR_EVENT_FLAG_DECLINED == flash_core::calendar::CALENDAR_EVENT_FLAG_DECLINED
);
const _: () = assert!(
    FLASH_CALENDAR_EVENT_FLAG_HAS_ATTENDEES
        == flash_core::calendar::CALENDAR_EVENT_FLAG_HAS_ATTENDEES
);
const _: () = assert!(
    FLASH_CALENDAR_EVENT_FLAG_INVITATION == flash_core::calendar::CALENDAR_EVENT_FLAG_INVITATION
);
const _: () = assert!(
    FLASH_CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY
        == flash_core::calendar::CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY
);
