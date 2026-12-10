//! Calendar domain model, limits, text sanitization, and snapshot types.
//!
//! Types holding addresses, event titles, notes, locations, links, or credentials implement
//! `Debug` by hand with redacted fields so sensitive user data never reaches logs.

use std::fmt;
use std::sync::Arc;

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

use crate::clock::{CivilDate, days_from_civil};
use crate::plugins::calculator::zones::{Zone, offset_at};
use flash_search::fold::fold;

/// Number of local days fetched and cached ahead from the start of today.
pub const CALENDAR_WINDOW_DAYS: i64 = 14;
/// Maximum connected calendar accounts per installation.
pub const CALENDAR_ACCOUNTS_MAX: usize = 10;
/// Maximum individual calendars stored per account.
pub const CALENDAR_SOURCES_PER_ACCOUNT: usize = 100;
/// Maximum Up Next rows displayed in the empty window and root search.
pub const CALENDAR_UPCOMING_ROWS: usize = 2;
/// Maximum rows returned by the My Schedule scope.
pub const CALENDAR_SCOPE_ROWS: usize = 500;
/// Maximum UTF-8 bytes kept for event notes (also caps join-link text scanning).
pub const CALENDAR_NOTES_BYTES: usize = 16 * 1024;
/// Maximum UTF-8 bytes kept for event title or location.
pub const CALENDAR_TITLE_BYTES: usize = 1024;
/// Maximum attendees stored per event.
pub const CALENDAR_ATTENDEES_MAX: usize = 100;
/// Maximum byte length of a `mailto:` attendee URI.
pub const CALENDAR_MAILTO_BYTES: usize = 2048;
/// Minimum seconds between automatic panel-shown refreshes.
pub const CALENDAR_SHOW_REFRESH_GAP_S: i64 = 120;
/// Minimum seconds between automatic My Schedule scope-open refreshes.
pub const CALENDAR_SCOPE_REFRESH_GAP_S: i64 = 30;
/// Idle linger duration before the lazy `flash.calendar` worker thread exits.
pub const CALENDAR_WORKER_LINGER_S: u64 = 30;
/// Maximum HTTP JSON or multistatus reply size accepted from a calendar provider (4 MiB).
pub const CALENDAR_REPLY_BYTES: usize = 4 * 1024 * 1024;
/// Maximum single iCalendar resource size accepted (1 MiB).
pub const ICS_RESOURCE_BYTES: usize = 1024 * 1024;
/// Maximum pagination pages read per calendar per sync.
pub const CALENDAR_PAGES_PER_SOURCE: usize = 10;
/// Maximum events kept per calendar per sync.
pub const CALENDAR_EVENTS_PER_SOURCE: usize = 2000;
/// Maximum bytes allowed for an iCloud app-specific password.
pub const CALDAV_PASSWORD_BYTES: usize = 64;
/// Maximum bytes allowed for an account email address.
pub const CALENDAR_EMAIL_MAX_BYTES: usize = 254;
/// Default minutes before/after an event start for Up Next visibility.
pub const DEFAULT_UPCOMING_MINUTES: i64 = 10;
/// Allowed discrete values for `[calendar] upcoming_minutes`.
pub const ALLOWED_UPCOMING_MINUTES: [i64; 6] = [0, 2, 5, 10, 15, 30];

/// `CalendarRecord` flag: calendar is shown in Flash.
pub const CALENDAR_FLAG_SHOWN: u32 = 1;
/// `CalendarRecord` flag: default calendar for newly created events.
pub const CALENDAR_FLAG_DEFAULT: u32 = 2;
/// `CalendarRecord` flag: calendar allows writing events (read-only capability bit).
pub const CALENDAR_FLAG_WRITABLE: u32 = 4;
/// `CalendarChange` notice bit: open Settings > Calendar once after install with no account.
pub const CALENDAR_NOTICE_OPEN_SETTINGS: u32 = 1;

/// Default duration in minutes for newly created calendar events.
pub const CALENDAR_DEFAULT_EVENT_MINUTES: i64 = 30;
/// Maximum attendee autocomplete suggestions returned from the RAM cache.
pub const CALENDAR_SUGGESTIONS_MAX: usize = 8;
/// Years of transitions included in generated `VTIMEZONE` blocks for repeating iCloud events.
pub const CALENDAR_VTIMEZONE_YEARS: i32 = 10;
/// Native page stack owner identifier for Calendar forms (contains a dot so plugin ids never collide).
pub const CALENDAR_NATIVE_OWNER: &str = "native.calendar";

/// `CalendarEvent` flag: all-day event (`start_date`/`end_date`).
pub const CALENDAR_EVENT_FLAG_ALL_DAY: u32 = 1;
/// `CalendarEvent` flag: instance belongs to a recurring series.
pub const CALENDAR_EVENT_FLAG_RECURRING: u32 = 2;
/// `CalendarEvent` flag: connected account is the organizer.
pub const CALENDAR_EVENT_FLAG_ORGANIZER: u32 = 4;
/// `CalendarEvent` flag: event cannot be edited (read-only calendar or immutable birthday).
pub const CALENDAR_EVENT_FLAG_READ_ONLY: u32 = 8;
/// `CalendarEvent` flag: current user has not yet responded to an invitation.
pub const CALENDAR_EVENT_FLAG_NEEDS_RESPONSE: u32 = 16;
/// `CalendarEvent` flag: current user declined the event.
pub const CALENDAR_EVENT_FLAG_DECLINED: u32 = 32;
/// `CalendarEvent` flag: event includes at least one attendee other than the account owner.
pub const CALENDAR_EVENT_FLAG_HAS_ATTENDEES: u32 = 64;
/// `CalendarEvent` flag: event is a received invitation from another organizer.
pub const CALENDAR_EVENT_FLAG_INVITATION: u32 = 128;
/// `CalendarEvent` flag: invited guest is explicitly permitted to modify the event.
pub const CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY: u32 = 256;

/// Connected calendar provider kind (`FlashCalendarProvider`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarProvider {
    /// Google Calendar API v3 (OAuth PKCE).
    Google = 1,
    /// Microsoft Graph Calendar API (OAuth PKCE).
    Microsoft = 2,
    /// Apple iCloud `CalDAV` (app-specific password in OS keychain).
    Icloud = 3,
}

impl CalendarProvider {
    /// Decodes a numeric wire provider value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Self::Google),
            2 => Some(Self::Microsoft),
            3 => Some(Self::Icloud),
            _ => None,
        }
    }

    /// Human-readable provider display name for status messages and actions.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Outlook",
            Self::Icloud => "iCloud",
        }
    }

    /// Provider web action label ("Open in Google Calendar" / "Open in Outlook").
    #[must_use]
    pub const fn open_web_label(self) -> Option<&'static str> {
        match self {
            Self::Google => Some("Open in Google Calendar"),
            Self::Microsoft => Some("Open in Outlook"),
            Self::Icloud => None,
        }
    }
}

/// Lifecycle state of a calendar account (`FlashCalendarAccountState`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarAccountState {
    /// Connected and usable.
    #[default]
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

impl CalendarAccountState {
    /// Decodes a numeric wire state value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Connected),
            1 => Some(Self::Authorizing),
            2 => Some(Self::Checking),
            3 => Some(Self::NeedsSignIn),
            4 => Some(Self::NeedsPassword),
            _ => None,
        }
    }
}

/// Last failure reason for a calendar account (`FlashCalendarReason`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarReason {
    /// No error.
    #[default]
    None = 0,
    /// Network unreachable or connection timed out.
    Offline = 1,
    /// HTTP proxy refused connection.
    Proxy = 2,
    /// OS automatic proxy configuration (PAC/WPAD) is not supported.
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
    /// OS keychain/credential store failed or denied access.
    SecretStore = 11,
}

impl CalendarReason {
    /// Decodes a numeric wire reason value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Offline),
            2 => Some(Self::Proxy),
            3 => Some(Self::ProxyAutoUnsupported),
            4 => Some(Self::Tls),
            5 => Some(Self::Declined),
            6 => Some(Self::Timeout),
            7 => Some(Self::WrongPassword),
            8 => Some(Self::AdminConsent),
            9 => Some(Self::RateLimited),
            10 => Some(Self::Server),
            11 => Some(Self::SecretStore),
            _ => None,
        }
    }
}

/// Attendee response status.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttendeeResponse {
    /// Accepted (or default for events without invitation state).
    #[default]
    Accepted = 0,
    /// Tentatively accepted ("Maybe").
    Tentative = 1,
    /// Declined.
    Declined = 2,
    /// Not yet answered.
    NeedsAction = 3,
}

impl AttendeeResponse {
    /// Decodes a numeric response value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Tentative,
            2 => Self::Declined,
            3 => Self::NeedsAction,
            _ => Self::Accepted,
        }
    }

    /// Accessory label shown in My Schedule for non-accepted responses.
    #[must_use]
    pub const fn accessory_label(self) -> &'static str {
        match self {
            Self::Accepted => "",
            Self::Tentative => "Maybe",
            Self::Declined => "Declined",
            Self::NeedsAction => "Not answered",
        }
    }
}

/// One connected calendar account published to UI surfaces.
#[derive(Clone, PartialEq, Eq)]
pub struct CalendarAccount {
    /// Monotonic local account id.
    pub account_id: u64,
    /// Provider kind.
    pub provider: CalendarProvider,
    /// Display address (redacted in `Debug`).
    pub address: String,
    /// Lifecycle state.
    pub state: CalendarAccountState,
    /// Last failure reason.
    pub reason: CalendarReason,
    /// OS secret-store status when `reason == SecretStore`, else 0.
    pub host_status: i32,
    /// Last good sync time in Unix seconds (0 = never).
    pub synced_at: i64,
    /// Browser authorize URL when `state == Authorizing` (redacted in `Debug`).
    pub authorize_url: String,
    /// Core-authored status line for state and reason (empty when healthy).
    pub status_line: String,
}

impl fmt::Debug for CalendarAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CalendarAccount")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("address", &"***")
            .field("state", &self.state)
            .field("reason", &self.reason)
            .field("host_status", &self.host_status)
            .field("synced_at", &self.synced_at)
            .field("authorize_url", &"***")
            .field("status_line", &self.status_line)
            .finish()
    }
}

/// One calendar belonging to a connected account.
#[derive(Clone, PartialEq, Eq)]
pub struct CalendarSource {
    /// Owning account id.
    pub account_id: u64,
    /// Local calendar id.
    pub calendar_id: u64,
    /// Remote calendar id (redacted in `Debug`).
    pub remote_id: String,
    /// Display name (redacted in `Debug`).
    pub name: String,
    /// Optional `#RRGGBB` calendar swatch colour.
    pub color_hex: String,
    /// `CALENDAR_FLAG_*` bitmask.
    pub flags: u32,
    /// Whether this is the account's primary/default calendar.
    pub is_primary: bool,
    /// Whether the calendar allows writing events.
    pub writable: bool,
}

impl fmt::Debug for CalendarSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CalendarSource")
            .field("account_id", &self.account_id)
            .field("calendar_id", &self.calendar_id)
            .field("remote_id", &"***")
            .field("name", &"***")
            .field("color_hex", &self.color_hex)
            .field("flags", &self.flags)
            .field("is_primary", &self.is_primary)
            .field("writable", &self.writable)
            .finish()
    }
}

/// One attendee on a cached event.
#[derive(Clone, PartialEq, Eq)]
pub struct CalendarAttendee {
    /// Email address (redacted in `Debug`).
    pub address: String,
    /// Optional display name (redacted in `Debug`).
    pub name: String,
    /// Response status.
    pub response: AttendeeResponse,
}

impl fmt::Debug for CalendarAttendee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CalendarAttendee")
            .field("address", &"***")
            .field("name", &"***")
            .field("response", &self.response)
            .finish()
    }
}

/// One normalized calendar event instance held in the RAM snapshot.
#[derive(Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    /// Owning account id.
    pub account_id: u64,
    /// Owning provider kind.
    pub provider: CalendarProvider,
    /// Owning calendar source id.
    pub calendar_id: u64,
    /// Calendar display name (redacted in `Debug`).
    pub calendar_name: String,
    /// Calendar `#RRGGBB` swatch colour (empty if unavailable).
    pub color_hex: String,
    /// Owning account address for excluding self from `mailto:` (redacted in `Debug`).
    pub account_address: String,
    /// Opaque stable item key `calendar:<16 hex>`.
    pub item_key: String,
    /// Provider instance id (redacted in `Debug`).
    pub instance_id: String,
    /// Recurring series id or UID (redacted in `Debug`).
    pub series_id: String,
    /// Start instant in Unix seconds (0 for all-day).
    pub start_s: i64,
    /// End instant in Unix seconds (0 for all-day).
    pub end_s: i64,
    /// All-day start date `YYYY-MM-DD` (empty for timed events).
    pub start_date: String,
    /// All-day exclusive end date `YYYY-MM-DD` (empty for timed events).
    pub end_date: String,
    /// True for all-day events.
    pub all_day: bool,
    /// Display title (redacted in `Debug`).
    pub title: String,
    /// Pre-folded title for fast fuzzy search.
    pub folded_title: String,
    /// Event location (redacted in `Debug`).
    pub location: String,
    /// Pre-folded location + calendar name for secondary search matching.
    pub folded_meta: String,
    /// Plain-text notes (redacted in `Debug`).
    pub notes: String,
    /// Extracted HTTPS meeting join URL (redacted in `Debug`).
    pub join_url: String,
    /// Provider web URL (redacted in `Debug`).
    pub web_url: String,
    /// `CALENDAR_EVENT_FLAG_*` bitmask.
    pub flags: u32,
    /// Current user's response status.
    pub response: AttendeeResponse,
    /// `CalDAV` href (redacted in `Debug`).
    pub href: String,
    /// `CalDAV` `ETag` (redacted in `Debug`).
    pub etag: String,
    /// Capped attendee list.
    pub attendees: Vec<CalendarAttendee>,
}

impl fmt::Debug for CalendarEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CalendarEvent")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("calendar_id", &self.calendar_id)
            .field("all_day", &self.all_day)
            .field("flags", &self.flags)
            .field("response", &self.response)
            .field("has_join_url", &!self.join_url.is_empty())
            .field("has_web_url", &!self.web_url.is_empty())
            .field("attendees_count", &self.attendees.len())
            .field("title", &"***")
            .field("location", &"***")
            .field("notes", &"***")
            .finish_non_exhaustive()
    }
}

/// Builder for `CALENDAR_EVENT_FLAG_*` bitmasks shared across providers.
#[derive(Default, Clone, Copy)]
pub struct EventFlagBuilder(u32);

impl EventFlagBuilder {
    /// Creates an empty flag bitmask.
    #[must_use]
    pub const fn new() -> Self {
        Self(0)
    }

    /// Conditionally sets `flag` when `enabled` is true.
    #[must_use]
    pub const fn with(self, flag: u32, enabled: bool) -> Self {
        Self(if enabled { self.0 | flag } else { self.0 })
    }

    /// Sets response-derived flags (`NEEDS_RESPONSE` or `DECLINED`).
    #[must_use]
    pub const fn with_response(self, response: AttendeeResponse) -> Self {
        match response {
            AttendeeResponse::NeedsAction => Self(self.0 | CALENDAR_EVENT_FLAG_NEEDS_RESPONSE),
            AttendeeResponse::Declined => Self(self.0 | CALENDAR_EVENT_FLAG_DECLINED),
            AttendeeResponse::Accepted | AttendeeResponse::Tentative => self,
        }
    }

    /// Finishes the bitmask.
    #[must_use]
    pub const fn build(self) -> u32 {
        self.0
    }
}

impl CalendarEvent {
    /// True when the user declined this event.
    #[must_use]
    pub const fn is_declined(&self) -> bool {
        matches!(self.response, AttendeeResponse::Declined)
            || (self.flags & CALENDAR_EVENT_FLAG_DECLINED) != 0
    }

    /// True when the event is read-only (non-writable calendar or immutable type).
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        (self.flags & CALENDAR_EVENT_FLAG_READ_ONLY) != 0
    }

    /// True when the event belongs to a recurring series.
    #[must_use]
    pub const fn is_recurring(&self) -> bool {
        (self.flags & CALENDAR_EVENT_FLAG_RECURRING) != 0
    }

    /// True when the connected account is the event organizer.
    #[must_use]
    pub const fn is_organizer(&self) -> bool {
        (self.flags & CALENDAR_EVENT_FLAG_ORGANIZER) != 0
    }

    /// Count of attendees other than the connected account owner.
    #[must_use]
    pub fn other_attendee_count(&self) -> usize {
        self.attendees
            .iter()
            .filter(|a| {
                self.account_address.is_empty()
                    || !a.address.eq_ignore_ascii_case(&self.account_address)
            })
            .count()
    }

    /// True when the event has at least one attendee other than the connected account owner.
    #[must_use]
    pub fn has_other_attendees(&self) -> bool {
        self.other_attendee_count() > 0 || (self.flags & CALENDAR_EVENT_FLAG_HAS_ATTENDEES) != 0
    }

    /// True when the event is a received invitation from another organizer (including 1-on-1
    /// invitations where `attendees` lists only the connected account or is hidden).
    #[must_use]
    pub fn is_invitation(&self) -> bool {
        !self.is_organizer()
            && ((self.flags & CALENDAR_EVENT_FLAG_INVITATION) != 0
                || !self.attendees.is_empty()
                || (self.flags & CALENDAR_EVENT_FLAG_HAS_ATTENDEES) != 0)
    }

    /// True when an invited guest has explicit permission from the organizer to modify the event.
    #[must_use]
    pub const fn guest_can_modify(&self) -> bool {
        (self.flags & CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY) != 0
    }

    /// True when Edit actions should be offered on this event.
    #[must_use]
    pub fn can_edit(&self) -> bool {
        if self.is_read_only() {
            return false;
        }
        // Non-organizer guests cannot edit meetings they didn't organize unless explicitly allowed.
        if self.is_invitation() && !self.guest_can_modify() {
            return false;
        }
        true
    }

    /// True when Delete/Cancel actions should be offered on this event (organizer or personal).
    #[must_use]
    pub fn can_delete(&self) -> bool {
        if self.is_read_only() {
            return false;
        }
        self.is_organizer() || !self.is_invitation()
    }

    /// True when deleting this event notifies other attendees and requires 1-step confirmation.
    #[must_use]
    pub fn delete_requires_confirmation(&self) -> bool {
        self.can_delete() && self.is_organizer() && self.has_other_attendees()
    }

    /// True when Accept / Maybe / Decline actions should be offered (received invitation).
    #[must_use]
    pub fn can_respond(&self) -> bool {
        !self.is_read_only() && self.is_invitation()
    }

    /// Icon key used in launcher result rows.
    #[must_use]
    pub fn icon_key(&self) -> &'static str {
        if self.join_url.is_empty() {
            "calendar.event"
        } else {
            "calendar.meeting"
        }
    }
}

/// Immutable RAM snapshot of visible calendar events, read lock-free via `ArcSwap`.
#[derive(Debug, Clone, Default)]
pub struct CalendarSnapshot {
    /// Shown, non-cancelled events sorted chronologically (all-day first per date).
    pub events: Vec<Arc<CalendarEvent>>,
    /// Unix seconds of the oldest successful sync across enabled calendars (`0` = never).
    pub oldest_sync_s: i64,
    /// Local `YYYY-MM-DD` date when the snapshot was synced (empty if never).
    pub window_start: String,
}

/// Builds the opaque stable key `calendar:<16 lowercase hex>` using blake3 so no email address or
/// remote id ever appears in item keys.
#[must_use]
pub fn calendar_item_key(account_id: u64, calendar_id: u64, instance_id: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&account_id.to_le_bytes());
    hasher.update(&calendar_id.to_le_bytes());
    hasher.update(instance_id.as_bytes());
    let hash = hasher.finalize();
    let bytes = hash.as_bytes();
    let mut out = String::with_capacity(9 + 16);
    out.push_str("calendar:");
    for b in &bytes[..8] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Removes ASCII control characters other than LF (`\n`) and TAB (`\t`) and truncates to at most
/// `max_bytes` on a UTF-8 character boundary.
#[must_use]
pub fn sanitize_text(input: &str, max_bytes: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_bytes));
    for ch in input.chars() {
        let keep = ch == '\n' || ch == '\t' || !ch.is_control();
        if !keep {
            continue;
        }
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out.trim().to_owned()
}

/// Strips HTML tags and decodes common HTML entities into plain text (used for Google Calendar
/// event descriptions which may contain HTML markup).
#[must_use]
pub fn strip_html_to_plain(input: &str, max_bytes: usize) -> String {
    let mut plain = String::with_capacity(input.len().min(max_bytes));
    let mut in_tag = false;
    let mut tag_buf = String::new();
    for ch in input.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let lower = tag_buf.trim().to_ascii_lowercase();
                if lower.starts_with("br")
                    || lower.starts_with("/p")
                    || lower.starts_with("/div")
                    || lower.starts_with("/li")
                {
                    plain.push('\n');
                }
                tag_buf.clear();
            } else if tag_buf.len() < 32 {
                tag_buf.push(ch);
            }
            continue;
        }
        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else {
            plain.push(ch);
        }
    }
    let decoded = decode_basic_html_entities(&plain);
    sanitize_text(&decoded, max_bytes)
}

fn decode_basic_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// Normalizes a `#RRGGBB` or `#RRGGBBAA` calendar hex colour into `#RRGGBB`, or returns empty.
#[must_use]
pub fn normalize_color_hex(raw: &str) -> String {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("#{}", hex[..6].to_ascii_uppercase())
    } else {
        String::new()
    }
}

/// Validates a basic email address (1..=254 bytes, single `@`, non-empty local/domain parts, no
/// whitespace or control characters).
#[must_use]
pub fn is_valid_email(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.len() > CALENDAR_EMAIL_MAX_BYTES {
        return false;
    }
    if s.bytes()
        .any(|b| b <= 0x20 || b == 0x7F || b == b',' || b == b';')
    {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

/// Builds the core-authored status line for an account state and failure reason.
#[must_use]
pub fn account_status_line(
    provider: CalendarProvider,
    state: CalendarAccountState,
    reason: CalendarReason,
    host_status: i32,
) -> String {
    match state {
        CalendarAccountState::Authorizing => "Finish signing in in your browser.".to_owned(),
        CalendarAccountState::Checking => "Checking iCloud credentials\u{2026}".to_owned(),
        CalendarAccountState::NeedsSignIn => {
            format!("Sign in to {} again.", provider.display_name())
        }
        CalendarAccountState::NeedsPassword => {
            if reason == CalendarReason::WrongPassword {
                "The Apple Account email or app-specific password is wrong.".to_owned()
            } else {
                "Your iCloud app-specific password was revoked. Create a new one and add the account again."
                    .to_owned()
            }
        }
        CalendarAccountState::Connected => reason_status_line(provider, reason, host_status),
    }
}

/// Builds the core-authored status line for a failure reason.
#[must_use]
pub fn reason_status_line(
    provider: CalendarProvider,
    reason: CalendarReason,
    host_status: i32,
) -> String {
    match reason {
        CalendarReason::None => String::new(),
        CalendarReason::Offline => format!("Flash can't reach {}.", provider.display_name()),
        CalendarReason::Proxy => "Your proxy refused the connection.".to_owned(),
        CalendarReason::ProxyAutoUnsupported => {
            "Automatic proxy configuration isn't supported.".to_owned()
        }
        CalendarReason::Tls => "Secure connection check failed.".to_owned(),
        CalendarReason::Declined => "Access was not allowed in the browser.".to_owned(),
        CalendarReason::Timeout => "Sign-in took too long. Try again.".to_owned(),
        CalendarReason::WrongPassword => {
            "The Apple Account email or app-specific password is wrong.".to_owned()
        }
        CalendarReason::AdminConsent => "Your organization must approve Flash first.".to_owned(),
        CalendarReason::RateLimited => {
            format!(
                "{} asked Flash to slow down. Try again soon.",
                provider.display_name()
            )
        }
        CalendarReason::Server => {
            format!(
                "{} had a problem. Flash will try again.",
                provider.display_name()
            )
        }
        CalendarReason::SecretStore => {
            format!("Flash couldn't use the keychain (error {host_status}).")
        }
    }
}

/// Builds the plain-text details copied by "Copy Details" (omits notes for privacy/brevity).
#[must_use]
pub fn format_copy_details(ev: &CalendarEvent, zone: Option<&Zone>, hour_12: bool) -> String {
    let mut lines = Vec::with_capacity(5);
    lines.push(ev.title.clone());
    lines.push(format_event_date_time(ev, zone, hour_12));
    if !ev.location.is_empty() {
        lines.push(ev.location.clone());
    }
    if !ev.join_url.is_empty() {
        lines.push(ev.join_url.clone());
    }
    if !ev.calendar_name.is_empty() {
        lines.push(ev.calendar_name.clone());
    }
    lines.join("\n")
}

/// Formats a human-readable date and time range for an event.
#[must_use]
pub fn format_event_date_time(ev: &CalendarEvent, zone: Option<&Zone>, hour_12: bool) -> String {
    if ev.all_day {
        return format!("{} \u{00B7} All day", ev.start_date);
    }
    let (sy, sm, sd, sh, smin) = unix_to_local_parts(ev.start_s, zone);
    let (_, _, _, eh, emin) = unix_to_local_parts(ev.end_s.max(ev.start_s), zone);
    let start_t = format_clock_hm(sh, smin, hour_12);
    let end_t = format_clock_hm(eh, emin, hour_12);
    format!("{sy:04}-{sm:02}-{sd:02} {start_t} \u{2013} {end_t}")
}

/// Formats an Up Next subtitle ("10:00 – 10:30" before start, "Now · until 10:30" once started).
#[must_use]
pub fn format_up_next_subtitle(
    ev: &CalendarEvent,
    now_s: i64,
    zone: Option<&Zone>,
    hour_12: bool,
) -> String {
    let (_, _, _, sh, smin) = unix_to_local_parts(ev.start_s, zone);
    let (_, _, _, eh, emin) = unix_to_local_parts(ev.end_s.max(ev.start_s), zone);
    let end_t = format_clock_hm(eh, emin, hour_12);
    if now_s >= ev.start_s {
        format!("Now \u{00B7} until {end_t}")
    } else {
        let start_t = format_clock_hm(sh, smin, hour_12);
        format!("{start_t} \u{2013} {end_t}")
    }
}

/// Formats hours and minutes in 12-hour or 24-hour clock format.
#[must_use]
pub fn format_clock_hm(hour: u32, minute: u32, hour_12: bool) -> String {
    if hour_12 {
        let (h12, suffix) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        format!("{h12}:{minute:02} {suffix}")
    } else {
        format!("{hour:02}:{minute:02}")
    }
}

/// Converts a Unix instant in seconds into `(year, month, day, hour, minute)` in `zone` (or UTC).
#[must_use]
pub fn unix_to_local_parts(unix_s: i64, zone: Option<&Zone>) -> (i32, u32, u32, u32, u32) {
    let offset_s = zone.and_then(|z| offset_at(z, unix_s)).unwrap_or(0);
    let local_s = unix_s.saturating_add(i64::from(offset_s));
    let days = local_s.div_euclid(86_400);
    let secs_of_day = local_s.rem_euclid(86_400);
    let d = civil_from_days(days);
    let hour = u32::try_from(secs_of_day / 3_600).unwrap_or(0);
    let minute = u32::try_from((secs_of_day % 3_600) / 60).unwrap_or(0);
    (d.year, d.month, d.day, hour, minute)
}

/// Converts days since 1970-01-01 into a [`CivilDate`].
#[must_use]
pub fn civil_from_days(days: i64) -> CivilDate {
    crate::clock::civil_date(days.saturating_mul(86_400_000))
}

/// Formats a [`CivilDate`] as `YYYY-MM-DD`.
#[must_use]
pub fn format_ymd(date: CivilDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

/// Parses `YYYY-MM-DD` into a [`CivilDate`].
#[must_use]
pub fn parse_ymd(text: &str) -> Option<CivilDate> {
    let mut parts = text.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let round_trip = civil_from_days(days);
    if round_trip.year == year && round_trip.month == month && round_trip.day == day {
        Some(round_trip)
    } else {
        None
    }
}

/// RFC 6068 percent-encoding set for `mailto:` addr-spec components.
const MAILTO_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'&')
    .add(b',')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// Builds an RFC 6068 `mailto:` URI for all attendees other than `account_address`, capped at
/// [`CALENDAR_MAILTO_BYTES`]. Returns `None` when no other attendees exist or the URI exceeds cap.
#[must_use]
pub fn build_mailto_attendees(ev: &CalendarEvent) -> Option<String> {
    let self_addr = ev.account_address.trim();
    let mut out = String::from("mailto:");
    let mut count = 0_usize;
    for att in &ev.attendees {
        let addr = att.address.trim();
        if addr.is_empty() || (!self_addr.is_empty() && addr.eq_ignore_ascii_case(self_addr)) {
            continue;
        }
        if count > 0 {
            out.push(',');
        }
        let encoded = utf8_percent_encode(addr, MAILTO_ENCODE_SET).to_string();
        if out.len() + encoded.len() > CALENDAR_MAILTO_BYTES {
            return None;
        }
        out.push_str(&encoded);
        count += 1;
    }
    if count == 0 { None } else { Some(out) }
}

/// Populates `folded_title` and `folded_meta` for fast case/diacritic-folded search matching.
pub fn finalize_event_search_fields(ev: &mut CalendarEvent) {
    ev.folded_title = fold(&ev.title);
    let meta = if ev.location.is_empty() {
        ev.calendar_name.clone()
    } else if ev.calendar_name.is_empty() {
        ev.location.clone()
    } else {
        format!("{} {}", ev.calendar_name, ev.location)
    };
    ev.folded_meta = fold(&meta);
}
