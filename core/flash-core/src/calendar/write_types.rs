//! Shared domain types for calendar write operations (create, edit, delete, invitation response).
//!
//! All types carrying event titles, locations, notes, or attendee email addresses implement
//! `Debug` by hand with redacted fields so sensitive content never reaches logs.

use std::fmt;

use super::model::{AttendeeResponse, CalendarReason};

/// Recurrence choice offered in the native Create / Edit Event form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepeatChoice {
    /// Does not repeat.
    #[default]
    Never,
    /// Repeats every day (`FREQ=DAILY`).
    Daily,
    /// Repeats Monday through Friday (`FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR`).
    Weekdays,
    /// Repeats every week (`FREQ=WEEKLY`).
    Weekly,
    /// Repeats every month (`FREQ=MONTHLY`).
    Monthly,
    /// Repeats every year (`FREQ=YEARLY`).
    Yearly,
    /// Existing custom rule on an edited series (kept untouched; disallowed on create).
    Custom,
}

impl RepeatChoice {
    /// Wire value used in form choice options.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Daily => "daily",
            Self::Weekdays => "weekdays",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
            Self::Custom => "custom",
        }
    }

    /// Parses a form wire value into [`RepeatChoice`].
    #[must_use]
    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim() {
            "never" | "" => Some(Self::Never),
            "daily" => Some(Self::Daily),
            "weekdays" => Some(Self::Weekdays),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "yearly" => Some(Self::Yearly),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// RFC 5545 `RRULE` value (without the `RRULE:` prefix), or `None` for `Never`/`Custom`.
    #[must_use]
    pub const fn to_rrule(self) -> Option<&'static str> {
        match self {
            Self::Daily => Some("FREQ=DAILY"),
            Self::Weekdays => Some("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"),
            Self::Weekly => Some("FREQ=WEEKLY"),
            Self::Monthly => Some("FREQ=MONTHLY"),
            Self::Yearly => Some("FREQ=YEARLY"),
            Self::Never | Self::Custom => None,
        }
    }
}

/// Reminder alert choice offered in the native Create / Edit Event form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlertChoice {
    /// Keep the target calendar's default reminder rule.
    #[default]
    Default,
    /// Explicitly disable reminders on this event.
    None,
    /// Popup reminder N minutes before event start (`0, 5, 10, 15, 30, 60, 1440`).
    Minutes(u32),
}

impl AlertChoice {
    /// Parses a form wire value into [`AlertChoice`].
    #[must_use]
    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim() {
            "default" | "" => Some(Self::Default),
            "none" => Some(Self::None),
            "0" => Some(Self::Minutes(0)),
            "5" => Some(Self::Minutes(5)),
            "10" => Some(Self::Minutes(10)),
            "15" => Some(Self::Minutes(15)),
            "30" => Some(Self::Minutes(30)),
            "60" => Some(Self::Minutes(60)),
            "1440" => Some(Self::Minutes(1440)),
            _ => None,
        }
    }
}

/// Scope of an edit or delete operation on an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteScope {
    /// Non-recurring event.
    Single,
    /// Single instance/occurrence of a recurring series.
    ThisEvent,
    /// Entire recurring series master.
    AllEvents,
}

/// Normalized start/end timing for an event create or edit.
#[derive(Clone, PartialEq, Eq)]
pub struct EventTiming {
    /// True for an all-day event (`start_date`/`end_date` apply).
    pub all_day: bool,
    /// Start instant in Unix seconds (timed events).
    pub start_s: i64,
    /// End instant in Unix seconds (timed events).
    pub end_s: i64,
    /// Inclusive all-day start date `YYYY-MM-DD`.
    pub start_date: String,
    /// Exclusive all-day end date `YYYY-MM-DD`.
    pub end_date: String,
    /// Local IANA time zone id (empty -> UTC; redacted in `Debug`).
    pub local_tz_id: String,
}

impl fmt::Debug for EventTiming {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventTiming")
            .field("all_day", &self.all_day)
            .field("has_tz", &!self.local_tz_id.is_empty())
            .finish_non_exhaustive()
    }
}

/// Validated event creation payload.
#[derive(Clone, PartialEq, Eq)]
pub struct EventDraft {
    /// Target writable calendar id.
    pub calendar_id: u64,
    /// Event title (redacted in `Debug`).
    pub title: String,
    /// Start/end timing.
    pub timing: EventTiming,
    /// Optional location (redacted in `Debug`).
    pub location: String,
    /// Optional plain-text notes (redacted in `Debug`).
    pub notes: String,
    /// Recurrence choice.
    pub repeat: RepeatChoice,
    /// Reminder alert choice.
    pub alert: AlertChoice,
    /// True when the user toggled "Add a video call".
    pub add_video: bool,
    /// Invitee email addresses (redacted in `Debug`).
    pub attendees: Vec<String>,
}

impl fmt::Debug for EventDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventDraft")
            .field("calendar_id", &self.calendar_id)
            .field("title", &"***")
            .field("all_day", &self.timing.all_day)
            .field("location", &"***")
            .field("notes", &"***")
            .field("repeat", &self.repeat)
            .field("alert", &self.alert)
            .field("add_video", &self.add_video)
            .field("attendees_count", &self.attendees.len())
            .finish()
    }
}

/// Sparse diff for editing an existing event: only `Some` fields are transmitted to the provider.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EventPatch {
    /// Updated title, if changed.
    pub title: Option<String>,
    /// Updated timing, if start, end, or all-day changed.
    pub timing: Option<EventTiming>,
    /// Updated location, if changed.
    pub location: Option<String>,
    /// Updated notes, if changed.
    pub notes: Option<String>,
    /// Updated recurrence rule (applicable on series master / single events).
    pub repeat: Option<RepeatChoice>,
    /// Updated alert choice, if changed.
    pub alert: Option<AlertChoice>,
    /// Updated video call toggle, if newly enabled.
    pub add_video: Option<bool>,
    /// Full replacement attendee email list, present only when attendees changed.
    pub attendees: Option<Vec<String>>,
}

impl EventPatch {
    /// True when no field changed compared to the initial form values.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.timing.is_none()
            && self.location.is_none()
            && self.notes.is_none()
            && self.repeat.is_none()
            && self.alert.is_none()
            && self.add_video.is_none()
            && self.attendees.is_none()
    }
}

impl fmt::Debug for EventPatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventPatch")
            .field("has_title", &self.title.is_some())
            .field("has_timing", &self.timing.is_some())
            .field("has_location", &self.location.is_some())
            .field("has_notes", &self.notes.is_some())
            .field("repeat", &self.repeat)
            .field("alert", &self.alert)
            .field("add_video", &self.add_video)
            .field("attendees_changed", &self.attendees.is_some())
            .finish()
    }
}

/// Write operation queued onto the `flash.calendar` worker thread.
#[derive(Clone)]
pub enum CalendarWriteJob {
    /// Create a new event on `draft.calendar_id` from form `page_no`.
    Create {
        /// Active form page number to close on success or update with errors on failure.
        page_no: u32,
        /// Validated event draft.
        draft: EventDraft,
    },
    /// Edit an existing event (`item_key`) with sparse changed fields from form `page_no`.
    Edit {
        /// Active form page number.
        page_no: u32,
        /// Target event item key (redacted in `Debug`).
        item_key: String,
        /// Edit scope (`Single`, `ThisEvent`, `AllEvents`).
        scope: WriteScope,
        /// Sparse changed fields.
        patch: EventPatch,
    },
    /// Delete or cancel an existing event (`item_key`).
    Delete {
        /// Optional confirmation form page number (`0` when invoked without confirmation).
        page_no: u32,
        /// Target event item key (redacted in `Debug`).
        item_key: String,
        /// Delete scope (`Single`, `ThisEvent`, `AllEvents`).
        scope: WriteScope,
        /// True when cancelling a meeting with attendees (sets `sendUpdates=all` and wording).
        is_meeting_cancel: bool,
    },
    /// Respond to a received meeting invitation (`Accept`, `Tentative`, `Decline`).
    Respond {
        /// Target event item key (redacted in `Debug`).
        item_key: String,
        /// New response status.
        response: AttendeeResponse,
    },
}

impl fmt::Debug for CalendarWriteJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create { page_no, draft } => f
                .debug_struct("CalendarWriteJob::Create")
                .field("page_no", page_no)
                .field("draft", draft)
                .finish(),
            Self::Edit {
                page_no,
                scope,
                patch,
                ..
            } => f
                .debug_struct("CalendarWriteJob::Edit")
                .field("page_no", page_no)
                .field("item_key", &"***")
                .field("scope", scope)
                .field("patch", patch)
                .finish(),
            Self::Delete {
                page_no,
                scope,
                is_meeting_cancel,
                ..
            } => f
                .debug_struct("CalendarWriteJob::Delete")
                .field("page_no", page_no)
                .field("item_key", &"***")
                .field("scope", scope)
                .field("is_meeting_cancel", is_meeting_cancel)
                .finish(),
            Self::Respond { response, .. } => f
                .debug_struct("CalendarWriteJob::Respond")
                .field("item_key", &"***")
                .field("response", response)
                .finish(),
        }
    }
}

/// Outcome failure from a provider write call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// HTTP 401 Unauthorized (OAuth refresh once, or iCloud `NeedsPassword`).
    Unauthorized,
    /// HTTP 429 or 503 with optional `Retry-After` seconds.
    RateLimited(Option<u64>),
    /// Provider rejected a specific form field (e.g. Graph `ErrorOccurrenceCrossingBoundary`).
    FieldError {
        /// Form field id (`"start"`, `"video"`, etc.).
        field: &'static str,
        /// Core-authored user-facing error text.
        message: String,
    },
    /// Provider refused the write with a form-level or status-line error message.
    FormError(String),
    /// Target event no longer exists (`404`); caller resyncs that calendar.
    NotFound,
    /// Classified network failure (offline, proxy, TLS, server).
    Network(CalendarReason),
}

impl WriteError {
    /// User-facing status/form message for non-field errors.
    #[must_use]
    pub fn user_message(&self, provider: super::model::CalendarProvider) -> String {
        match self {
            Self::Unauthorized => match provider {
                super::model::CalendarProvider::Icloud => {
                    "Your iCloud app-specific password was revoked. Create a new one and add the account again.".to_owned()
                }
                _ => format!("Sign in to {} again.", provider.display_name()),
            },
            Self::RateLimited(_) => format!(
                "{} asked Flash to slow down. Try again soon.",
                provider.display_name()
            ),
            Self::FieldError { message, .. } | Self::FormError(message) => message.clone(),
            Self::NotFound => "This event no longer exists.".to_owned(),
            Self::Network(reason) => super::model::reason_status_line(provider, *reason, 0),
        }
    }
}
