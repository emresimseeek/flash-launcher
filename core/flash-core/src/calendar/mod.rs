//! Native calendar engine: Google Calendar v3, Microsoft Graph, iCloud `CalDAV`, 14-day cache,
//! Up Next, My Schedule, and video meeting link extraction.

pub(crate) mod caldav;
mod caldav_vevent;
pub(crate) mod caldav_write;
pub(crate) mod forms;
pub(crate) mod google;
pub(crate) mod google_write;
pub(crate) mod graph;
pub(crate) mod graph_write;
pub(crate) mod ics;
pub(crate) mod ics_write;
pub(crate) mod join_link;
pub(crate) mod model;
pub(crate) mod pages;
pub(crate) mod rrule;
pub(crate) mod service;
pub(crate) mod state_ops;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;
pub(crate) mod transport;
pub(crate) mod window;
pub(crate) mod worker;
pub(crate) mod worker_sync;
#[cfg(test)]
mod worker_tests;
mod worker_thread;
pub(crate) mod worker_write;
#[cfg(test)]
mod write_regression_tests;
#[cfg(test)]
mod write_tests;
pub(crate) mod write_types;

use crate::abi::SettingKind;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};

pub use model::{
    ALLOWED_UPCOMING_MINUTES, AttendeeResponse, CALDAV_PASSWORD_BYTES, CALENDAR_ACCOUNTS_MAX,
    CALENDAR_ATTENDEES_MAX, CALENDAR_DEFAULT_EVENT_MINUTES, CALENDAR_EMAIL_MAX_BYTES,
    CALENDAR_EVENT_FLAG_ALL_DAY, CALENDAR_EVENT_FLAG_DECLINED,
    CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY, CALENDAR_EVENT_FLAG_HAS_ATTENDEES,
    CALENDAR_EVENT_FLAG_INVITATION, CALENDAR_EVENT_FLAG_NEEDS_RESPONSE,
    CALENDAR_EVENT_FLAG_ORGANIZER, CALENDAR_EVENT_FLAG_READ_ONLY, CALENDAR_EVENT_FLAG_RECURRING,
    CALENDAR_EVENTS_PER_SOURCE, CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN, CALENDAR_FLAG_WRITABLE,
    CALENDAR_MAILTO_BYTES, CALENDAR_NATIVE_OWNER, CALENDAR_NOTES_BYTES,
    CALENDAR_NOTICE_OPEN_SETTINGS, CALENDAR_PAGES_PER_SOURCE, CALENDAR_REPLY_BYTES,
    CALENDAR_SCOPE_REFRESH_GAP_S, CALENDAR_SCOPE_ROWS, CALENDAR_SHOW_REFRESH_GAP_S,
    CALENDAR_SOURCES_PER_ACCOUNT, CALENDAR_SUGGESTIONS_MAX, CALENDAR_TITLE_BYTES,
    CALENDAR_UPCOMING_ROWS, CALENDAR_VTIMEZONE_YEARS, CALENDAR_WINDOW_DAYS,
    CALENDAR_WORKER_LINGER_S, CalendarAccount, CalendarAccountState, CalendarAttendee,
    CalendarEvent, CalendarProvider, CalendarReason, CalendarSnapshot, CalendarSource,
    DEFAULT_UPCOMING_MINUTES,
};
pub use service::{CalendarChangeCallback, CalendarService};

/// Returns `true` when a Google Calendar OAuth client id was compiled into this build.
#[must_use]
pub const fn google_oauth_available() -> bool {
    crate::oauth::registry::google_calendar_oauth_available()
}

fn check_upcoming_minutes(val: &Value) -> Result<(), &'static str> {
    match val {
        Value::Integer(n) if ALLOWED_UPCOMING_MINUTES.contains(n) => Ok(()),
        _ => Err("must be one of 0, 2, 5, 10, 15, or 30"),
    }
}

/// Settings schema for `[calendar]`.
pub static CALENDAR_SCHEMA: Schema = Schema {
    section: "calendar",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Google Calendar and iCloud in Flash: your next meeting, My Schedule, and calendar views.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "upcoming_minutes",
            kind: SettingKind::Integer,
            default: "10",
            doc: "Minutes before and after an event starts to show it in Up Next (0, 2, 5, 10, 15, or 30).",
            check: Some(check_upcoming_minutes),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};
