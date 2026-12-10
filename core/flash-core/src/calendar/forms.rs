//! Native calendar form builders, cross-field validation, sparse edit diffing, and RAM-cached
//! attendee suggestions.
//!
//! Uses `flash_plugin_protocol::pages::Field` so forms compile directly into `plugin-3b`'s
//! `CompiledForm` via `PageStore` without any external process or JSON round-trip.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use flash_plugin_protocol::message::SuggestItem;
use flash_plugin_protocol::pages::{Field, FieldChoice, Page, Recipient};
use flash_plugin_protocol::row::Lenient;

use crate::clock::days_from_civil;
use crate::plugins::calculator::zones::{Zone, instant_of, offset_at};

use super::google::parse_rfc3339_secs;
use super::model::{
    CALENDAR_ATTENDEES_MAX, CALENDAR_DEFAULT_EVENT_MINUTES, CALENDAR_NOTES_BYTES,
    CALENDAR_SUGGESTIONS_MAX, CALENDAR_TITLE_BYTES, CalendarEvent, CalendarProvider,
    CalendarSnapshot, civil_from_days, format_ymd, is_valid_email, parse_ymd, sanitize_text,
    unix_to_local_parts,
};
use super::write_types::{
    AlertChoice, EventDraft, EventPatch, EventTiming, RepeatChoice, WriteScope,
};

/// One writable calendar option offered in the form's `calendar` picker.
#[derive(Clone)]
pub struct WritableCalendarOption {
    /// Local calendar source id.
    pub calendar_id: u64,
    /// Provider kind.
    pub provider: CalendarProvider,
    /// Display label `"<name> (<account address>)"` (redacted in `Debug`).
    pub label: String,
    /// True when this calendar is the user's default for new events.
    pub is_default: bool,
    /// True when the calendar supports adding a video conference (Google Meet or Teams).
    pub supports_video: bool,
}

impl fmt::Debug for WritableCalendarOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WritableCalendarOption")
            .field("calendar_id", &self.calendar_id)
            .field("provider", &self.provider)
            .field("label", &"***")
            .field("is_default", &self.is_default)
            .field("supports_video", &self.supports_video)
            .finish()
    }
}

/// Snapshot of initial form values used on edit to compute a minimal sparse [`EventPatch`].
#[derive(Clone)]
pub struct InitialEditValues {
    pub title: String,
    pub all_day: bool,
    pub start_s: i64,
    pub end_s: i64,
    pub start_date: String,
    pub end_date: String,
    pub location: String,
    pub notes: String,
    pub repeat: RepeatChoice,
    pub alert: AlertChoice,
    pub has_video: bool,
    pub attendees: Vec<String>,
}

/// Computes default `(start_rfc3339, end_rfc3339)` for Create Event: next half-hour boundary from
/// `now_s` in `zone`, with duration [`CALENDAR_DEFAULT_EVENT_MINUTES`] (30 min).
#[must_use]
pub fn default_create_times(now_s: i64, zone: Option<&Zone>) -> (String, String) {
    let half_hour = 30 * 60;
    let rem = now_s.rem_euclid(half_hour);
    let start_s = if rem == 0 {
        now_s.saturating_add(half_hour)
    } else {
        now_s.saturating_add(half_hour - rem)
    };
    let end_s = start_s.saturating_add(CALENDAR_DEFAULT_EVENT_MINUTES * 60);
    (
        format_rfc3339_offset(start_s, zone),
        format_rfc3339_offset(end_s, zone),
    )
}

/// Formats `unix_s` as RFC 3339 with the numeric offset of `zone` (or `Z` when UTC / no zone).
#[must_use]
pub fn format_rfc3339_offset(unix_s: i64, zone: Option<&Zone>) -> String {
    let offset_s = zone.and_then(|z| offset_at(z, unix_s)).unwrap_or(0);
    let (y, m, d, h, min) = unix_to_local_parts(unix_s, zone);
    let sec = unix_s.rem_euclid(60);
    if offset_s == 0 {
        return format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}Z");
    }
    let sign = if offset_s < 0 { '-' } else { '+' };
    let abs = offset_s.unsigned_abs();
    let oh = abs / 3600;
    let om = (abs % 3600) / 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}{sign}{oh:02}:{om:02}")
}

struct EventFormDefaults {
    title: Option<String>,
    start: String,
    end: String,
    all_day: bool,
    cal_choices: Vec<FieldChoice>,
    default_cal: Option<String>,
    location: Option<String>,
    notes: Option<String>,
    repeat: Option<(bool, String)>,
    has_video: bool,
    recipients: Option<Vec<Recipient>>,
}

fn build_event_fields(d: EventFormDefaults) -> Vec<Field> {
    let mut fields = vec![
        Field::Text {
            id: "title".to_owned(),
            title: "Title".to_owned(),
            required: true,
            info: None,
            placeholder: Some("Event title".to_owned()),
            default: d.title,
            max_chars: Some(1024),
        },
        Field::Date {
            id: "start".to_owned(),
            title: "Starts".to_owned(),
            required: true,
            info: None,
            with_time: true,
            default: Some(d.start),
        },
        Field::Date {
            id: "end".to_owned(),
            title: "Ends".to_owned(),
            required: true,
            info: None,
            with_time: true,
            default: Some(d.end),
        },
        Field::Toggle {
            id: "all_day".to_owned(),
            title: "All day".to_owned(),
            info: None,
            label: Some("All day".to_owned()),
            default: d.all_day,
        },
        Field::Choice {
            id: "calendar".to_owned(),
            title: "Calendar".to_owned(),
            required: true,
            info: None,
            choices: d.cal_choices,
            default: d.default_cal,
        },
        Field::Text {
            id: "location".to_owned(),
            title: "Location".to_owned(),
            required: false,
            info: None,
            placeholder: Some("Add location".to_owned()),
            default: d.location,
            max_chars: Some(1024),
        },
        Field::TextArea {
            id: "notes".to_owned(),
            title: "Notes".to_owned(),
            required: false,
            info: None,
            placeholder: Some("Add notes".to_owned()),
            default: d.notes,
            max_chars: Some(16_000),
        },
    ];
    if let Some((repeat_custom, repeat_default)) = d.repeat {
        fields.push(Field::Choice {
            id: "repeat".to_owned(),
            title: "Repeat".to_owned(),
            required: false,
            info: None,
            choices: repeat_choices(repeat_custom),
            default: Some(repeat_default),
        });
    }
    fields.push(Field::Choice {
        id: "alert".to_owned(),
        title: "Alert".to_owned(),
        required: false,
        info: None,
        choices: alert_choices(),
        default: Some("default".to_owned()),
    });
    fields.push(Field::Toggle {
        id: "video".to_owned(),
        title: "Video call".to_owned(),
        info: None,
        label: Some("Add a video call".to_owned()),
        default: d.has_video,
    });
    fields.push(Field::Recipients {
        id: "attendees".to_owned(),
        title: "Attendees".to_owned(),
        required: false,
        info: None,
        default: d.recipients,
        suggest: true,
        max_count: Some(u32::try_from(CALENDAR_ATTENDEES_MAX).unwrap_or(100)),
    });
    fields
}

/// Builds the native Create Event form [`Page`].
#[must_use]
pub fn build_create_form(
    now_s: i64,
    zone: Option<&Zone>,
    calendars: &[WritableCalendarOption],
) -> Page {
    let (start_default, end_default) = default_create_times(now_s, zone);
    let default_cal = calendars
        .iter()
        .find(|c| c.is_default)
        .or_else(|| calendars.first())
        .map(|c| c.calendar_id.to_string());
    let cal_choices: Vec<FieldChoice> = calendars
        .iter()
        .map(|c| FieldChoice {
            value: c.calendar_id.to_string(),
            title: c.label.clone(),
        })
        .collect();
    let fields = build_event_fields(EventFormDefaults {
        title: None,
        start: start_default,
        end: end_default,
        all_day: false,
        cal_choices,
        default_cal,
        location: None,
        notes: None,
        repeat: Some((false, "never".to_owned())),
        has_video: false,
        recipients: None,
    });
    Page::Form {
        id: "calendar.create".to_owned(),
        title: Some("Create Event".to_owned()),
        actions: Lenient::default(),
        fields,
        submit_title: Some("Create Event".to_owned()),
    }
}

/// Builds the native Edit Event form [`Page`] pre-populated from `event` and returns the
/// [`InitialEditValues`] snapshot used to compute a minimal diff on submit.
#[must_use]
pub fn build_edit_form(
    event: &CalendarEvent,
    scope: WriteScope,
    zone: Option<&Zone>,
    calendar_label: &str,
) -> (Page, InitialEditValues) {
    let title_str = match scope {
        WriteScope::Single => "Edit Event",
        WriteScope::ThisEvent => "Edit This Event",
        WriteScope::AllEvents => "Edit All Events",
    };
    let (start_default, end_default, inclusive_end_date) = edit_timing_defaults(event, zone);
    let init_repeat = if event.is_recurring() {
        RepeatChoice::Custom
    } else {
        RepeatChoice::Never
    };
    let (init_attendees, recipients_default) = edit_recipient_defaults(event);
    let fields = build_event_fields(EventFormDefaults {
        title: Some(event.title.clone()),
        start: start_default,
        end: end_default,
        all_day: event.all_day,
        cal_choices: vec![FieldChoice {
            value: event.calendar_id.to_string(),
            title: calendar_label.to_owned(),
        }],
        default_cal: Some(event.calendar_id.to_string()),
        location: (!event.location.is_empty()).then(|| event.location.clone()),
        notes: (!event.notes.is_empty()).then(|| event.notes.clone()),
        repeat: (scope != WriteScope::ThisEvent)
            .then(|| (event.is_recurring(), init_repeat.wire().to_owned())),
        has_video: !event.join_url.is_empty(),
        recipients: (!recipients_default.is_empty()).then_some(recipients_default),
    });
    let initial = InitialEditValues {
        title: event.title.clone(),
        all_day: event.all_day,
        start_s: event.start_s,
        end_s: event.end_s,
        start_date: event.start_date.clone(),
        end_date: if event.all_day {
            inclusive_end_date
        } else {
            String::new()
        },
        location: event.location.clone(),
        notes: event.notes.clone(),
        repeat: init_repeat,
        alert: AlertChoice::Default,
        has_video: !event.join_url.is_empty(),
        attendees: init_attendees,
    };
    let page = Page::Form {
        id: format!("calendar.edit:{}", event.item_key),
        title: Some(title_str.to_owned()),
        actions: Lenient::default(),
        fields,
        submit_title: Some("Save Event".to_owned()),
    };
    (page, initial)
}

fn edit_timing_defaults(event: &CalendarEvent, zone: Option<&Zone>) -> (String, String, String) {
    if event.all_day {
        let incl_end = compute_inclusive_end_date(&event.start_date, &event.end_date);
        let s_str = format_all_day_default_rfc3339(&event.start_date, zone);
        let e_str = format_all_day_default_rfc3339(&incl_end, zone);
        (s_str, e_str, incl_end)
    } else {
        (
            format_rfc3339_offset(event.start_s, zone),
            format_rfc3339_offset(event.end_s.max(event.start_s), zone),
            String::new(),
        )
    }
}

/// Formats an all-day `YYYY-MM-DD` date at local noon (`12:00:00`) in `zone` so negative-UTC and
/// positive-UTC date pickers always display and re-encode the exact local civil date.
fn format_all_day_default_rfc3339(ymd: &str, zone: Option<&Zone>) -> String {
    if let Some(d) = parse_ymd(ymd) {
        if let Some(z) = zone
            && let Some(unix_s) = instant_of(z, d.year, d.month, d.day, 12, 0, 0)
        {
            return format_rfc3339_offset(unix_s, Some(z));
        }
        return format!("{:04}-{:02}-{:02}T12:00:00Z", d.year, d.month, d.day);
    }
    format!("{ymd}T12:00:00Z")
}

fn edit_recipient_defaults(event: &CalendarEvent) -> (Vec<String>, Vec<Recipient>) {
    let others: Vec<&super::model::CalendarAttendee> = event
        .attendees
        .iter()
        .filter(|a| {
            event.account_address.is_empty()
                || !a.address.eq_ignore_ascii_case(&event.account_address)
        })
        .collect();
    let addrs = others.iter().map(|a| a.address.clone()).collect();
    let recs = others
        .into_iter()
        .map(|a| Recipient {
            name: (!a.name.is_empty()).then(|| a.name.clone()),
            address: a.address.clone(),
        })
        .collect();
    (addrs, recs)
}

/// Builds the 1-step confirmation form page for cancelling a meeting with attendees.
#[must_use]
pub fn build_cancel_confirm_form(event: &CalendarEvent, scope: WriteScope) -> Page {
    let count = event.other_attendee_count().max(1);
    let people = if count == 1 {
        "1 person".to_owned()
    } else {
        format!("{count} people")
    };
    let (title, submit_title) = match scope {
        WriteScope::Single => ("Cancel Meeting", "Cancel Meeting"),
        WriteScope::ThisEvent => ("Cancel This Meeting", "Cancel This Meeting"),
        WriteScope::AllEvents => ("Cancel All Meetings", "Cancel All Meetings"),
    };
    let text = format!(
        "Cancel \u{201C}{}\u{201D} for {people}? Each gets a cancellation email.",
        event.title
    );
    Page::Form {
        id: format!("calendar.cancel:{}", event.item_key),
        title: Some(title.to_owned()),
        actions: Lenient::default(),
        fields: vec![Field::Description {
            id: "confirm".to_owned(),
            text,
            info: None,
        }],
        submit_title: Some(submit_title.to_owned()),
    }
}

/// Validates submitted raw form values for Create Event and returns an [`EventDraft`] or a map of
/// `(field_id -> error_message)`.
pub fn validate_create_submit(
    raw: &BTreeMap<String, String>,
    calendars: &[WritableCalendarOption],
    local_tz_id: &str,
) -> Result<EventDraft, BTreeMap<String, String>> {
    let mut errors = BTreeMap::new();
    let title = sanitize_text(
        raw.get("title").map_or("", String::as_str),
        CALENDAR_TITLE_BYTES,
    );
    if title.is_empty() {
        errors.insert("title".to_owned(), "Enter a title".to_owned());
    }

    let cal_id = raw
        .get("calendar")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .and_then(|id| calendars.iter().find(|c| c.calendar_id == id));
    let Some(target_cal) = cal_id else {
        errors.insert(
            "calendar".to_owned(),
            "Choose a writable calendar".to_owned(),
        );
        return Err(errors);
    };

    let all_day = raw.get("all_day").is_some_and(|v| v == "1" || v == "true");
    let timing = parse_and_check_timing(
        raw.get("start").map_or("", String::as_str),
        raw.get("end").map_or("", String::as_str),
        all_day,
        local_tz_id,
        &mut errors,
    );

    let repeat = RepeatChoice::from_wire(raw.get("repeat").map_or("never", String::as_str))
        .unwrap_or(RepeatChoice::Never);
    if repeat == RepeatChoice::Custom {
        errors.insert("repeat".to_owned(), "Choose a repeat schedule".to_owned());
    } else if target_cal.provider == CalendarProvider::Microsoft
        && repeat.to_rrule().is_some()
        && !local_tz_id.is_empty()
        && crate::plugins::calculator::zones::zone_by_id(local_tz_id).is_none()
    {
        errors.insert(
            "repeat".to_owned(),
            "Outlook can't repeat events in this time zone".to_owned(),
        );
    }

    let alert = AlertChoice::from_wire(raw.get("alert").map_or("default", String::as_str))
        .unwrap_or(AlertChoice::Default);
    let add_video = raw.get("video").is_some_and(|v| v == "1" || v == "true");
    if add_video && !target_cal.supports_video {
        errors.insert(
            "video".to_owned(),
            "This calendar can't add a video call".to_owned(),
        );
    }

    let attendees =
        parse_attendees_wire(raw.get("attendees").map_or("", String::as_str), &mut errors);

    if !errors.is_empty() {
        return Err(errors);
    }
    let Some(timing) = timing else {
        return Err(errors);
    };

    Ok(EventDraft {
        calendar_id: target_cal.calendar_id,
        title,
        timing,
        location: sanitize_text(
            raw.get("location").map_or("", String::as_str),
            CALENDAR_TITLE_BYTES,
        ),
        notes: sanitize_text(
            raw.get("notes").map_or("", String::as_str),
            CALENDAR_NOTES_BYTES,
        ),
        repeat,
        alert,
        add_video,
        attendees,
    })
}

/// Validates submitted raw form values for Edit Event and computes a sparse [`EventPatch`]
/// containing ONLY fields that changed relative to `initial`.
pub fn validate_edit_submit(
    raw: &BTreeMap<String, String>,
    initial: &InitialEditValues,
    supports_video: bool,
    local_tz_id: &str,
) -> Result<EventPatch, BTreeMap<String, String>> {
    let mut errors = BTreeMap::new();
    let title = sanitize_text(
        raw.get("title").map_or("", String::as_str),
        CALENDAR_TITLE_BYTES,
    );
    if title.is_empty() {
        errors.insert("title".to_owned(), "Enter a title".to_owned());
    }

    let all_day = raw.get("all_day").is_some_and(|v| v == "1" || v == "true");
    let timing = parse_and_check_timing(
        raw.get("start").map_or("", String::as_str),
        raw.get("end").map_or("", String::as_str),
        all_day,
        local_tz_id,
        &mut errors,
    );

    let add_video = raw.get("video").is_some_and(|v| v == "1" || v == "true");
    if add_video && !initial.has_video && !supports_video {
        errors.insert(
            "video".to_owned(),
            "This calendar can't add a video call".to_owned(),
        );
    }

    let attendees =
        parse_attendees_wire(raw.get("attendees").map_or("", String::as_str), &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    let Some(timing) = timing else {
        return Err(errors);
    };

    let mut patch = EventPatch::default();
    if title != initial.title {
        patch.title = Some(title);
    }
    let timing_changed = if all_day != initial.all_day {
        true
    } else if all_day {
        let orig_excl = exclusive_end_from_inclusive(&initial.start_date, &initial.end_date);
        timing.start_date != initial.start_date || timing.end_date != orig_excl
    } else {
        timing.start_s != initial.start_s || timing.end_s != initial.end_s
    };
    if timing_changed {
        patch.timing = Some(timing);
    }

    let location = sanitize_text(
        raw.get("location").map_or("", String::as_str),
        CALENDAR_TITLE_BYTES,
    );
    if location != initial.location {
        patch.location = Some(location);
    }
    let notes = sanitize_text(
        raw.get("notes").map_or("", String::as_str),
        CALENDAR_NOTES_BYTES,
    );
    if notes != initial.notes {
        patch.notes = Some(notes);
    }
    if let Some(raw_repeat) = raw.get("repeat")
        && let Some(rep) = RepeatChoice::from_wire(raw_repeat)
        && rep != initial.repeat
    {
        patch.repeat = Some(rep);
    }
    if let Some(raw_alert) = raw.get("alert")
        && let Some(al) = AlertChoice::from_wire(raw_alert)
        && al != initial.alert
    {
        patch.alert = Some(al);
    }
    if add_video && !initial.has_video {
        patch.add_video = Some(true);
    }
    if attendees != initial.attendees {
        patch.attendees = Some(attendees);
    }
    Ok(patch)
}

/// Suggests up to [`CALENDAR_SUGGESTIONS_MAX`] attendees from the cached RAM snapshot whose name or
/// email starts with `query` (ASCII case-insensitive).
#[must_use]
pub fn suggest_attendees(snapshot: &CalendarSnapshot, query: &str) -> Vec<SuggestItem> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for ev in &snapshot.events {
        for att in &ev.attendees {
            let addr_lower = att.address.to_ascii_lowercase();
            if addr_lower.is_empty() || !seen.insert(addr_lower.clone()) {
                continue;
            }
            let name_lower = att.name.to_ascii_lowercase();
            let matches = addr_lower.starts_with(&q)
                || (!name_lower.is_empty() && name_lower.starts_with(&q));
            if !matches {
                continue;
            }
            let title = if att.name.is_empty() {
                att.address.clone()
            } else {
                format!("{} <{}>", att.name, att.address)
            };
            out.push(SuggestItem {
                title,
                value: Recipient {
                    name: (!att.name.is_empty()).then(|| att.name.clone()),
                    address: att.address.clone(),
                },
            });
            if out.len() >= CALENDAR_SUGGESTIONS_MAX {
                return out;
            }
        }
    }
    out
}

fn parse_and_check_timing(
    raw_start: &str,
    raw_end: &str,
    all_day: bool,
    local_tz_id: &str,
    errors: &mut BTreeMap<String, String>,
) -> Option<EventTiming> {
    if all_day {
        let s_ymd = extract_ymd_prefix(raw_start);
        let e_ymd = extract_ymd_prefix(raw_end);
        let Some(sd) = s_ymd.as_deref().and_then(parse_ymd) else {
            errors.insert("start".to_owned(), "Choose a start date".to_owned());
            return None;
        };
        let Some(ed) = e_ymd.as_deref().and_then(parse_ymd) else {
            errors.insert("end".to_owned(), "Choose an end date".to_owned());
            return None;
        };
        let s_days = days_from_civil(sd.year, sd.month, sd.day);
        let e_days = days_from_civil(ed.year, ed.month, ed.day);
        if e_days < s_days {
            errors.insert("end".to_owned(), "Ends before it starts".to_owned());
            return None;
        }
        let excl_end = civil_from_days(e_days + 1);
        return Some(EventTiming {
            all_day: true,
            start_s: 0,
            end_s: 0,
            start_date: format_ymd(sd),
            end_date: format_ymd(excl_end),
            local_tz_id: local_tz_id.to_owned(),
        });
    }

    let Some(start_s) = parse_rfc3339_secs(raw_start.trim()) else {
        errors.insert(
            "start".to_owned(),
            "Choose a start date and time".to_owned(),
        );
        return None;
    };
    let Some(end_s) = parse_rfc3339_secs(raw_end.trim()) else {
        errors.insert("end".to_owned(), "Choose an end date and time".to_owned());
        return None;
    };
    if end_s <= start_s {
        errors.insert("end".to_owned(), "Ends before it starts".to_owned());
        return None;
    }
    Some(EventTiming {
        all_day: false,
        start_s,
        end_s,
        start_date: String::new(),
        end_date: String::new(),
        local_tz_id: local_tz_id.to_owned(),
    })
}

fn extract_ymd_prefix(raw: &str) -> Option<String> {
    raw.trim().get(..10).map(str::to_owned)
}

fn compute_inclusive_end_date(start_ymd: &str, excl_end_ymd: &str) -> String {
    let Some(sd) = parse_ymd(start_ymd) else {
        return start_ymd.to_owned();
    };
    let Some(ed) = parse_ymd(excl_end_ymd) else {
        return start_ymd.to_owned();
    };
    let s_days = days_from_civil(sd.year, sd.month, sd.day);
    let e_days = days_from_civil(ed.year, ed.month, ed.day);
    if e_days > s_days {
        format_ymd(civil_from_days(e_days - 1))
    } else {
        format_ymd(sd)
    }
}

fn exclusive_end_from_inclusive(start_ymd: &str, incl_end_ymd: &str) -> String {
    let Some(ed) = parse_ymd(incl_end_ymd).or_else(|| parse_ymd(start_ymd)) else {
        return incl_end_ymd.to_owned();
    };
    format_ymd(civil_from_days(
        days_from_civil(ed.year, ed.month, ed.day) + 1,
    ))
}

fn parse_attendees_wire(raw: &str, errors: &mut BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // `FlashFormValue` encodes recipients as `"Name <addr>"` or `"addr"`.
        let addr = extract_recipient_address(trimmed);
        if !is_valid_email(addr) {
            errors.insert(
                "attendees".to_owned(),
                "Enter valid email addresses".to_owned(),
            );
            return Vec::new();
        }
        let lower = addr.to_ascii_lowercase();
        if seen.insert(lower) && out.len() < CALENDAR_ATTENDEES_MAX {
            out.push(addr.to_owned());
        }
    }
    out
}

fn extract_recipient_address(raw: &str) -> &str {
    if let Some(open) = raw.rfind('<')
        && let Some(close) = raw.rfind('>')
        && open + 1 < close
    {
        return raw[open + 1..close].trim();
    }
    raw.trim()
}

fn repeat_choices(include_custom: bool) -> Vec<FieldChoice> {
    let mut choices = vec![
        choice("never", "Never"),
        choice("daily", "Every day"),
        choice("weekdays", "Weekdays"),
        choice("weekly", "Every week"),
        choice("monthly", "Every month"),
        choice("yearly", "Every year"),
    ];
    if include_custom {
        choices.push(choice("custom", "Custom (kept as it is)"));
    }
    choices
}

fn alert_choices() -> Vec<FieldChoice> {
    vec![
        choice("default", "Calendar's default"),
        choice("none", "None"),
        choice("0", "At time of event"),
        choice("5", "5 minutes before"),
        choice("10", "10 minutes before"),
        choice("15", "15 minutes before"),
        choice("30", "30 minutes before"),
        choice("60", "1 hour before"),
        choice("1440", "1 day before"),
    ]
}

fn choice(value: &str, title: &str) -> FieldChoice {
    FieldChoice {
        value: value.to_owned(),
        title: title.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::parse_and_check_timing;

    fn all_day_errors(raw_start: &str, raw_end: &str) -> BTreeMap<String, String> {
        let mut errors = BTreeMap::new();
        let timing = parse_and_check_timing(raw_start, raw_end, true, "", &mut errors);
        assert!(timing.is_none());
        errors
    }

    #[test]
    fn all_day_start_whose_date_cut_splits_a_letter_is_refused() {
        // Byte 10 falls inside the "ş".
        let errors = all_day_errors("2026-12-0ş", "2026-12-02");
        assert_eq!(
            errors,
            BTreeMap::from([("start".to_owned(), "Choose a start date".to_owned())])
        );
    }

    #[test]
    fn all_day_end_typed_as_turkish_text_is_refused() {
        // Byte 10 falls inside the "ğ".
        let errors = all_day_errors("2026-12-01", "Gönderdiğiniz kod");
        assert_eq!(
            errors,
            BTreeMap::from([("end".to_owned(), "Choose an end date".to_owned())])
        );
    }
}
