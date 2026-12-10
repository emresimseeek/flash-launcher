//! Built-in calendar plugin (`PluginId::CALENDAR = 52`) answering in `Scope::Root` (Up Next) and
//! `Scope::Calendar` (My Schedule).

use std::collections::BTreeMap;
use std::sync::Arc;

use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_source};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::abi_pages::{
    BlockLayoutInfo, LAYOUT_ITEM_ALL_DAY, LAYOUT_ITEM_NOW, LAYOUT_ITEM_PAST, LayoutKind,
    LayoutRecord, LayoutRecordKind,
};
use crate::action::Action;
use crate::calendar::model::{
    CalendarAccountState, CalendarEvent, CalendarReason, build_mailto_attendees, format_clock_hm,
    format_copy_details, format_up_next_subtitle, parse_ymd, unix_to_local_parts,
};
use crate::calendar::window::select_up_next;
use crate::calendar::{CALENDAR_SCHEMA, CALENDAR_SCOPE_ROWS, CalendarService};
use crate::clock::days_from_civil;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::plugins::commands::CommandsPlugin;
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowActionKind,
    RowPlace, Shortcut, shortcuts_of_actions,
};
use crate::settings::{Schema, Value};

/// Prefix for notice rows in `Scope::Calendar` (account issues or empty window).
const NOTICE_PREFIX: &str = "notice:";
/// Row argument marking calendar rows shown in `Scope::Root` or the Home Up Next section.
pub(crate) const CALENDAR_ROOT_ARG: &str = "root";
/// Maximum notice rows placed above events in My Schedule.
const MAX_NOTICES: usize = 3;

const JOIN_PRIMARY: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Join Meeting", "Join Meeting");
const OPEN_SCHEDULE_PRIMARY: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Show in My Schedule",
    "Show in My Schedule",
);
const OPEN_WINDOW_PRIMARY: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Open in Calendar", "Open in Calendar");
const OPEN_WINDOW_ALT: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open in Calendar",
    "Open in Calendar",
);
const OPEN_WEB_GOOGLE: RowAction = RowAction::activate_unkeyed(
    Pick::Action3,
    "Open in Google Calendar",
    "Open in Google Calendar",
);
const OPEN_WEB_OUTLOOK: RowAction =
    RowAction::activate_unkeyed(Pick::Action3, "Open in Outlook", "Open in Outlook");
const COPY_JOIN_LINK: RowAction =
    RowAction::activate_unkeyed(Pick::Action4, "Copy Meeting Link", "Copy Meeting Link");
const COPY_DETAILS: RowAction =
    RowAction::activate_unkeyed(Pick::Action5, "Copy Details", "Copy Details");
const EMAIL_ATTENDEES: RowAction =
    RowAction::activate_unkeyed(Pick::Action6, "Email Attendees", "Email Attendees");
const REFRESH_CALENDARS: RowAction =
    RowAction::activate_unkeyed(Pick::Action7, "Refresh Calendars", "Refresh Calendars");
const OPEN_SETTINGS_NOTICE: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Calendar Settings",
    "Open Calendar Settings",
);
const EDIT_EVENT: RowAction =
    RowAction::other(RowActionKind::CalendarEditEvent, None, "Edit Event\u{2026}");
const EDIT_THIS_EVENT: RowAction = RowAction::other(
    RowActionKind::CalendarEditEvent,
    None,
    "Edit This Event\u{2026}",
);
const EDIT_ALL_EVENTS: RowAction = RowAction::other(
    RowActionKind::CalendarEditAll,
    None,
    "Edit All Events\u{2026}",
);
const DELETE_EVENT: RowAction =
    RowAction::other(RowActionKind::CalendarDeleteEvent, None, "Delete Event")
        .with_flag(ROW_ACTION_FLAG_DESTRUCTIVE);
const DELETE_THIS_EVENT: RowAction = RowAction::other(
    RowActionKind::CalendarDeleteEvent,
    None,
    "Delete This Event",
)
.with_flag(ROW_ACTION_FLAG_DESTRUCTIVE);
const DELETE_ALL_EVENTS: RowAction =
    RowAction::other(RowActionKind::CalendarDeleteAll, None, "Delete All Events")
        .with_flag(ROW_ACTION_FLAG_DESTRUCTIVE);
const CANCEL_MEETING: RowAction = RowAction::other(
    RowActionKind::CalendarDeleteEvent,
    None,
    "Cancel Meeting\u{2026}",
)
.with_flag(ROW_ACTION_FLAG_DESTRUCTIVE);
const CANCEL_THIS_MEETING: RowAction = RowAction::other(
    RowActionKind::CalendarDeleteEvent,
    None,
    "Cancel This Meeting\u{2026}",
)
.with_flag(ROW_ACTION_FLAG_DESTRUCTIVE);
const CANCEL_ALL_MEETINGS: RowAction = RowAction::other(
    RowActionKind::CalendarDeleteAll,
    None,
    "Cancel All Meetings\u{2026}",
)
.with_flag(ROW_ACTION_FLAG_DESTRUCTIVE);
const ACCEPT_INVITE: RowAction =
    RowAction::other(RowActionKind::CalendarRespondAccept, None, "Accept");
const MAYBE_INVITE: RowAction =
    RowAction::other(RowActionKind::CalendarRespondTentative, None, "Maybe");
const DECLINE_INVITE: RowAction =
    RowAction::other(RowActionKind::CalendarRespondDecline, None, "Decline");

const SHORTCUT_ACTIONS: &[RowAction] = &[JOIN_PRIMARY, OPEN_WINDOW_ALT];

/// Built-in calendar plugin serving Up Next rows in `Scope::Root` and My Schedule in
/// `Scope::Calendar`.
pub struct CalendarPlugin {
    service: Arc<CalendarService>,
    commands: Arc<CommandsPlugin>,
    calendar_feature: bool,
}

impl CalendarPlugin {
    /// Creates a new calendar plugin backed by `service`.
    #[must_use]
    pub fn new(
        service: Arc<CalendarService>,
        commands: Arc<CommandsPlugin>,
        calendar_feature: bool,
    ) -> Self {
        Self {
            service,
            commands,
            calendar_feature,
        }
    }

    fn find_event(&self, stable_id: &str) -> Option<Arc<CalendarEvent>> {
        let snap = self.service.snapshot();
        snap.events
            .iter()
            .find(|e| e.item_key == stable_id)
            .cloned()
    }
}

#[derive(Clone)]
enum ViewItem {
    Notice {
        id: String,
        title: String,
        subtitle: String,
    },
    Event {
        event: Arc<CalendarEvent>,
        subtitle: String,
        is_root: bool,
    },
}

struct CalendarView {
    scope: Scope,
    items: Vec<ViewItem>,
    keys: KeySet,
}

impl CalendarView {
    fn build(service: &CalendarService, scope: Scope) -> Self {
        let now_s = service.now_secs();
        let (zone, hour_12) = service.locale_parts();
        let snap = service.snapshot();
        let mut items = Vec::new();

        if service.is_enabled() {
            if scope == Scope::Root {
                let upcoming =
                    select_up_next(&snap, now_s, zone.as_ref(), service.upcoming_minutes());
                for ev in upcoming {
                    let subtitle = format_up_next_subtitle(&ev, now_s, zone.as_ref(), hour_12);
                    items.push(ViewItem::Event {
                        event: ev,
                        subtitle,
                        is_root: true,
                    });
                }
            } else if scope == Scope::Calendar {
                Self::push_calendar_scope_items(service, &snap, zone.as_ref(), hour_12, &mut items);
            }
        }

        let mut builder = KeySet::builder();
        for item in &items {
            match item {
                ViewItem::Notice { title, .. } => {
                    builder.push_item(title, &[]);
                }
                ViewItem::Event { event, is_root, .. } => {
                    if *is_root {
                        builder.push_item(&event.title, &["join", "meeting", "next"]);
                    } else {
                        let mut alts: Vec<&str> = Vec::new();
                        if !event.calendar_name.is_empty() {
                            alts.push(&event.calendar_name);
                        }
                        if !event.location.is_empty() {
                            alts.push(&event.location);
                        }
                        builder.push_item(&event.title, &alts);
                    }
                }
            }
        }
        Self {
            scope,
            items,
            keys: builder.build(),
        }
    }

    fn push_calendar_scope_items(
        service: &CalendarService,
        snap: &crate::calendar::CalendarSnapshot,
        zone: Option<&crate::plugins::calculator::zones::Zone>,
        hour_12: bool,
        items: &mut Vec<ViewItem>,
    ) {
        let accounts = service.accounts();
        if accounts.is_empty() {
            items.push(ViewItem::Notice {
                id: format!("{NOTICE_PREFIX}connect"),
                title: "Connect a Calendar Account".to_owned(),
                subtitle: "Open Settings > Calendar to sign in with Google, Outlook, or iCloud"
                    .to_owned(),
            });
        } else {
            let mut notice_count = 0;
            for acc in accounts.iter() {
                if notice_count >= MAX_NOTICES {
                    break;
                }
                let problem = matches!(
                    acc.state,
                    CalendarAccountState::NeedsSignIn | CalendarAccountState::NeedsPassword
                ) || acc.reason != CalendarReason::None;
                if problem {
                    let subtitle = if acc.synced_at > 0 {
                        let (_, _, _, h, min) = unix_to_local_parts(acc.synced_at, zone);
                        format!("Showing events from {}.", format_clock_hm(h, min, hour_12))
                    } else {
                        "Press Enter to open Calendar Settings".to_owned()
                    };
                    items.push(ViewItem::Notice {
                        id: format!("{NOTICE_PREFIX}acc:{}", acc.account_id),
                        title: if acc.status_line.is_empty() {
                            format!("Sign in to {} again", acc.provider.display_name())
                        } else {
                            acc.status_line.clone()
                        },
                        subtitle,
                    });
                    notice_count += 1;
                }
            }
        }
        if snap.events.is_empty() && !accounts.is_empty() {
            items.push(ViewItem::Notice {
                id: format!("{NOTICE_PREFIX}empty"),
                title: "No events in the next 14 days".to_owned(),
                subtitle: "Open Calendar Settings or press Refresh".to_owned(),
            });
        } else {
            for ev in &snap.events {
                let subtitle = if ev.location.is_empty() {
                    ev.calendar_name.clone()
                } else if ev.calendar_name.is_empty() {
                    ev.location.clone()
                } else {
                    format!("{} \u{00B7} {}", ev.calendar_name, ev.location)
                };
                items.push(ViewItem::Event {
                    event: Arc::clone(ev),
                    subtitle,
                    is_root: false,
                });
            }
        }
    }
}

impl PluginView for CalendarView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.items.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            let cap = if self.scope == Scope::Calendar {
                CALENDAR_SCOPE_ROWS
            } else {
                self.items.len()
            };
            let total = self.items.len().min(cap);
            for (idx, item) in self.items.iter().take(total).enumerate() {
                if out.cancelled() {
                    return;
                }
                let Ok(slot) = u32::try_from(idx) else {
                    break;
                };
                let tier = match item {
                    ViewItem::Notice { .. } => Tier::Exact,
                    ViewItem::Event { .. } => Tier::Prefix,
                };
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "CALENDAR_SCOPE_ROWS is 500, exact in f64"
                )]
                let recency = (total - idx) as f64;
                out.push(Hit {
                    plugin: PluginId::CALENDAR,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier,
                    score: u16::MAX,
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: recency,
                    exactness: 0,
                });
            }
            return;
        }
        let keys = &self.keys;
        let end = u32::try_from(self.items.len()).unwrap_or(u32::MAX);
        search_source(&keys, PluginId::CALENDAR, 0..end, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let item = self.items.get(usize::try_from(hit.slot).ok()?)?;
        match item {
            ViewItem::Notice {
                id,
                title,
                subtitle,
            } => Some(Row {
                stable_id: id.as_str(),
                kind: RecordKind::CalendarEvent,
                title: title.as_str(),
                subtitle: subtitle.as_str(),
                icon_key: "calendar.event",
                arg: id.as_str(),
                accessory: "",
                title_is_key: true,
            }),
            ViewItem::Event {
                event,
                subtitle,
                is_root,
            } => {
                let accessory = if *is_root {
                    ""
                } else {
                    event.response.accessory_label()
                };
                Some(Row {
                    stable_id: event.item_key.as_str(),
                    kind: RecordKind::CalendarEvent,
                    title: event.title.as_str(),
                    subtitle: subtitle.as_str(),
                    icon_key: event.icon_key(),
                    arg: if *is_root { CALENDAR_ROOT_ARG } else { "" },
                    accessory,
                    title_is_key: hit.key_index == 0,
                })
            }
        }
    }
}

impl Plugin for CalendarPlugin {
    fn id(&self) -> u16 {
        PluginId::CALENDAR
    }

    fn name(&self) -> &'static str {
        "calendar"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn scope(&self) -> Scope {
        Scope::Calendar
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Root || scope == Scope::Calendar
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        if !self.service.is_enabled() {
            return false;
        }
        if scope == Scope::Calendar {
            return true;
        }
        if scope == Scope::Root {
            let snap = self.service.snapshot();
            let (zone, _) = self.service.locale_parts();
            return !select_up_next(
                &snap,
                self.service.now_secs(),
                zone.as_ref(),
                self.service.upcoming_minutes(),
            )
            .is_empty();
        }
        false
    }

    fn row_cap(&self, scope: Scope) -> Option<usize> {
        if scope == Scope::Calendar {
            Some(CALENDAR_SCOPE_ROWS)
        } else {
            None
        }
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&CALENDAR_SCHEMA)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(CalendarView::build(&self.service, Scope::Calendar))
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        Arc::new(CalendarView::build(&self.service, scope))
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if stable_id.starts_with(NOTICE_PREFIX) {
            return Ok(Action::OpenPluginSettings("native.calendar".to_owned()));
        }
        let ev = self.find_event(stable_id).ok_or(Error::NotFound {
            what: "calendar event",
        })?;
        let (zone, hour_12) = self.service.locale_parts();
        match pick {
            Pick::Primary => {
                if !ev.join_url.is_empty() {
                    Ok(Action::OpenUrl(ev.join_url.clone()))
                } else if arg == CALENDAR_ROOT_ARG {
                    Ok(Action::ShowList("calendar".to_owned()))
                } else {
                    Ok(Action::OpenCalendarWindow(ev.item_key.clone()))
                }
            }
            Pick::Alternate => Ok(Action::OpenCalendarWindow(ev.item_key.clone())),
            Pick::Action3 => {
                if ev.web_url.is_empty() {
                    Err(Error::InvalidArgument { what: "pick" })
                } else {
                    Ok(Action::OpenUrl(ev.web_url.clone()))
                }
            }
            Pick::Action4 => {
                if ev.join_url.is_empty() {
                    Err(Error::InvalidArgument { what: "pick" })
                } else {
                    Ok(Action::CopyText(ev.join_url.clone()))
                }
            }
            Pick::Action5 => Ok(Action::CopyText(format_copy_details(
                &ev,
                zone.as_ref(),
                hour_12,
            ))),
            Pick::Action6 => {
                let mailto =
                    build_mailto_attendees(&ev).ok_or(Error::InvalidArgument { what: "pick" })?;
                Ok(Action::OpenUrl(mailto))
            }
            Pick::Action7 => {
                self.service.refresh();
                Ok(Action::CalendarTask("refresh".to_owned()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        let arg = if place == RowPlace::Flash {
            CALENDAR_ROOT_ARG
        } else {
            ""
        };
        self.row_actions_at(stable_id, arg, place, out);
    }

    fn row_actions_at(&self, stable_id: &str, arg: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id.starts_with(NOTICE_PREFIX) {
            out.push(OPEN_SETTINGS_NOTICE);
            return;
        }
        let Some(ev) = self.find_event(stable_id) else {
            return;
        };
        if !ev.join_url.is_empty() {
            out.push(JOIN_PRIMARY);
            out.push(OPEN_WINDOW_ALT);
        } else if arg == CALENDAR_ROOT_ARG {
            out.push(OPEN_SCHEDULE_PRIMARY);
            out.push(OPEN_WINDOW_ALT);
        } else {
            out.push(OPEN_WINDOW_PRIMARY);
        }
        if !ev.web_url.is_empty()
            && let Some(label) = ev.provider.open_web_label()
        {
            if label.contains("Google") {
                out.push(OPEN_WEB_GOOGLE);
            } else {
                out.push(OPEN_WEB_OUTLOOK);
            }
        }
        if !ev.join_url.is_empty() {
            out.push(COPY_JOIN_LINK);
        }
        out.push(COPY_DETAILS);
        if build_mailto_attendees(&ev).is_some() {
            out.push(EMAIL_ATTENDEES);
        }
        if ev.can_respond() {
            out.push(ACCEPT_INVITE);
            out.push(MAYBE_INVITE);
            out.push(DECLINE_INVITE);
        }
        if ev.can_edit() {
            if ev.is_recurring() {
                out.push(EDIT_THIS_EVENT);
                out.push(EDIT_ALL_EVENTS);
            } else {
                out.push(EDIT_EVENT);
            }
        }
        if ev.can_delete() {
            if ev.delete_requires_confirmation() {
                if ev.is_recurring() {
                    out.push(CANCEL_THIS_MEETING);
                    out.push(CANCEL_ALL_MEETINGS);
                } else {
                    out.push(CANCEL_MEETING);
                }
            } else if ev.is_recurring() {
                out.push(DELETE_THIS_EVENT);
                out.push(DELETE_ALL_EVENTS);
            } else {
                out.push(DELETE_EVENT);
            }
        }
        out.push(REFRESH_CALENDARS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of_actions(SHORTCUT_ACTIONS, out);
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        let PluginEvent::SettingsChanged { section, values } = event else {
            return Ok(Reply::None);
        };
        if *section != "calendar" || !self.calendar_feature {
            return Ok(Reply::None);
        }
        let enabled = values
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let upcoming_minutes = values
            .get("upcoming_minutes")
            .and_then(Value::as_integer)
            .unwrap_or(crate::calendar::DEFAULT_UPCOMING_MINUTES);
        self.commands.set_calendar_enabled(enabled);
        self.service
            .apply_settings(enabled, upcoming_minutes, None, false);
        Ok(Reply::Changed)
    }
}

/// Builds a `LayoutKind::Agenda` day-grouped layout for a `Scope::Calendar` search block using
/// the exact same `SECTION` + `ITEM` record layout as plugin agenda views.
#[must_use]
pub fn build_calendar_agenda_layout(
    service: &CalendarService,
    row_stable_ids: &[String],
) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    let info = BlockLayoutInfo {
        kind: LayoutKind::Agenda,
        columns: 0,
        aspect_w: 0,
        aspect_h: 0,
        flags: 0,
    };
    let snap = service.snapshot();
    let now_s = service.now_secs();
    let (zone, hour_12) = service.locale_parts();
    let (ty, tm, td, _, _) = unix_to_local_parts(now_s, zone.as_ref());
    let today = (
        ty,
        u8::try_from(tm).unwrap_or(1),
        u8::try_from(td).unwrap_or(1),
    );
    let today_days = days_from_civil(ty, tm, td);

    let mut sections: BTreeMap<(i32, u8, u8), Vec<LayoutRecord>> = BTreeMap::new();
    for (idx, stable_id) in row_stable_ids.iter().enumerate() {
        if stable_id.starts_with(NOTICE_PREFIX) {
            continue;
        }
        let Some(ev) = snap.events.iter().find(|e| e.item_key == *stable_id) else {
            continue;
        };
        let row_idx = u32::try_from(idx).unwrap_or(u32::MAX);
        let (date_key, time_text, flags) = if ev.all_day {
            let d = parse_ymd(&ev.start_date).unwrap_or(crate::clock::CivilDate {
                year: ty,
                month: tm,
                day: td,
            });
            (
                (
                    d.year,
                    u8::try_from(d.month).unwrap_or(1),
                    u8::try_from(d.day).unwrap_or(1),
                ),
                "All day".to_owned(),
                LAYOUT_ITEM_ALL_DAY,
            )
        } else {
            let (sy, sm, sd, sh, smin) = unix_to_local_parts(ev.start_s, zone.as_ref());
            let (_, _, _, eh, emin) = unix_to_local_parts(ev.end_s.max(ev.start_s), zone.as_ref());
            let date = (
                sy,
                u8::try_from(sm).unwrap_or(1),
                u8::try_from(sd).unwrap_or(1),
            );
            let mut flags = 0_u32;
            if ev.start_s <= now_s && now_s < ev.end_s {
                flags |= LAYOUT_ITEM_NOW;
            } else if date == today && ev.end_s <= now_s {
                flags |= LAYOUT_ITEM_PAST;
            }
            let text = format!(
                "{} \u{2013} {}",
                format_clock_hm(sh, smin, hour_12),
                format_clock_hm(eh, emin, hour_12)
            );
            (date, text, flags)
        };
        sections.entry(date_key).or_default().push(LayoutRecord {
            kind: LayoutRecordKind::Item,
            flags,
            row: row_idx,
            count: 0,
            text: time_text,
            image_ref: String::new(),
        });
    }

    let mut out_sections = Vec::with_capacity(sections.len());
    let mut out_items = Vec::new();
    for (date, items) in sections {
        let title = format_day_section_title(date, today_days);
        let first_row = items.first().map_or(0, |r| r.row);
        let count = u32::try_from(items.len()).unwrap_or(0);
        out_sections.push(LayoutRecord {
            kind: LayoutRecordKind::Section,
            flags: 0,
            row: first_row,
            count,
            text: title,
            image_ref: String::new(),
        });
        out_items.extend(items);
    }
    out_sections.extend(out_items);
    (info, out_sections)
}

fn format_day_section_title(date: (i32, u8, u8), today_days: i64) -> String {
    let d_days = days_from_civil(date.0, u32::from(date.1), u32::from(date.2));
    if d_days == today_days {
        return "Today".to_owned();
    }
    if d_days == today_days + 1 {
        return "Tomorrow".to_owned();
    }
    let weekday = match (d_days + 3).rem_euclid(7) {
        0 => "Monday",
        1 => "Tuesday",
        2 => "Wednesday",
        3 => "Thursday",
        4 => "Friday",
        5 => "Saturday",
        _ => "Sunday",
    };
    let month = match date.1 {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    };
    format!("{weekday} {} {month}", date.2)
}
