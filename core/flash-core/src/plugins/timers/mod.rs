//! Timers, pomodoro and keep awake: two plugins sharing one [`TimerState`].
//!
//! `TimersPlugin` (`PluginId::TIMERS`, learns) provides root rows for starting a timer (when a
//! duration is typed), toggling/stopping the pomodoro, and toggling keep awake, and also offers
//! the quick-start timer row inside `Scope::Timers`.
//! `TimerListPlugin` (`PluginId::TIMER_LIST`, does not learn) lists the active items in
//! `Scope::Timers`.

pub mod parse;
pub mod state;

use std::fmt::Write as _;
use std::sync::Arc;

use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::timers::parse::{ParsedQuery, parse_root_query, parse_scope_query};
use crate::plugins::timers::state::{
    KEEP_AWAKE_ID, RootSummary, TIMER_EDIT_PAUSE, TIMER_EDIT_RESUME, TIMER_EDIT_STOP,
    TIMER_KIND_KEEP_AWAKE, TIMER_KIND_POMODORO, TIMER_STATE_PAUSED, TimerListItem, TimerSettings,
    TimerState, format_duration_words,
};
use crate::row_actions::{
    ADD_ALIAS, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, SET_HOTKEY, Shortcut,
    shortcuts_of_actions,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};

const FOCUS_KEY: &str = "pomodoro_focus_minutes";
const SHORT_BREAK_KEY: &str = "pomodoro_short_break_minutes";
const LONG_BREAK_KEY: &str = "pomodoro_long_break_minutes";
const ROUNDS_KEY: &str = "pomodoro_rounds";
const KEEP_DISPLAY_KEY: &str = "keep_awake_display";

const SLOT_TIMER: u32 = 0;
const SLOT_POMODORO: u32 = 1;
const SLOT_POMODORO_STOP: u32 = 2;
const SLOT_KEEP_AWAKE: u32 = 3;

const START_TIMER_ACTIONS: [RowAction; 1] =
    [RowAction::activate(Pick::Primary, ENTER, "Start Timer", "")];
const STOP_POMODORO_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Stop Pomodoro",
    "",
)];
const LEARNABLE_POMODORO_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Toggle Pomodoro", ""),
    ADD_ALIAS,
    SET_HOTKEY,
];
const LEARNABLE_KEEP_AWAKE_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Keep Awake", ""),
    ADD_ALIAS,
    SET_HOTKEY,
];

const TIMER_LIST_RUNNING_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Pause Timer", "Pause Timer"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Cancel Timer",
        "Cancel Timer",
    ),
];
const TIMER_LIST_PAUSED_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Resume Timer", "Resume Timer"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Cancel Timer",
        "Cancel Timer",
    ),
];
const POMO_LIST_RUNNING_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Pause Pomodoro", "Pause Pomodoro"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Stop Pomodoro",
        "Stop Pomodoro",
    ),
];
const POMO_LIST_PAUSED_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Resume Pomodoro", "Resume Pomodoro"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Stop Pomodoro",
        "Stop Pomodoro",
    ),
];
const KEEP_AWAKE_LIST_ACTIONS: [RowAction; 2] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Stop Keeping Awake",
        "Stop Keeping Awake",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Stop Keeping Awake",
        "Stop Keeping Awake",
    ),
];

fn check_range(min: i64, max: i64, value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(v) if (min..=max).contains(&v) => Ok(()),
        _ => Err("value is outside the allowed range"),
    }
}

fn check_focus(v: &Value) -> Result<(), &'static str> {
    check_range(1, 180, v)
}
fn check_short_break(v: &Value) -> Result<(), &'static str> {
    check_range(1, 60, v)
}
fn check_long_break(v: &Value) -> Result<(), &'static str> {
    check_range(1, 120, v)
}
fn check_rounds(v: &Value) -> Result<(), &'static str> {
    check_range(2, 12, v)
}

/// The `[timers]` settings section, described after the core's own sections.
pub static TIMERS_SCHEMA: Schema = Schema {
    section: "timers",
    settings: &[
        SettingDescriptor {
            key: FOCUS_KEY,
            kind: SettingKind::Integer,
            default: "25",
            doc: "Pomodoro focus length in minutes (1-180).",
            check: Some(check_focus),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: SHORT_BREAK_KEY,
            kind: SettingKind::Integer,
            default: "5",
            doc: "Pomodoro short break length in minutes (1-60).",
            check: Some(check_short_break),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: LONG_BREAK_KEY,
            kind: SettingKind::Integer,
            default: "15",
            doc: "Pomodoro long break length in minutes (1-120).",
            check: Some(check_long_break),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: ROUNDS_KEY,
            kind: SettingKind::Integer,
            default: "4",
            doc: "Focus rounds before a long break (2-12).",
            check: Some(check_rounds),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: KEEP_DISPLAY_KEY,
            kind: SettingKind::Bool,
            default: "true",
            doc: "Keep Awake also keeps the display on.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn build_root_keys() -> KeySet {
    let mut b = KeySet::builder();
    // Slot 0: dynamic timer row (never matched via KeySet; matched by parse_root_query).
    b.push_item("", &[]);
    // Slot 1: pomodoro.
    b.push_item(
        "Start Pomodoro",
        &["Pomodoro", "Pomo", "Pause Pomodoro", "Resume Pomodoro"],
    );
    // Slot 2: stop pomodoro.
    b.push_item("Stop Pomodoro", &["Cancel Pomodoro", "End Pomodoro"]);
    // Slot 3: keep awake.
    b.push_item("Keep Awake", &["Awake", "Stop Keeping Awake", "Caffeinate"]);
    b.build()
}

struct TimersRootView {
    scope: Scope,
    summary: RootSummary,
    keys: Arc<KeySet>,
}

impl PluginView for TimersRootView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.scope == Scope::Timers {
            if parse_scope_query(q.raw).is_some() {
                out.push(Hit {
                    plugin: PluginId::TIMERS,
                    slot: SLOT_TIMER,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Pinned,
                    score: u16::MAX,
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        if q.folded.is_empty() {
            return;
        }
        if let Some(parsed) = parse_root_query(q.raw) {
            let slot = match parsed {
                ParsedQuery::Timer { .. } => SLOT_TIMER,
                ParsedQuery::KeepAwake { .. } => SLOT_KEEP_AWAKE,
            };
            out.push(Hit {
                plugin: PluginId::TIMERS,
                slot,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Alias,
                score: u16::MAX,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            return;
        }
        search_keys(&self.keys, PluginId::TIMERS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        match hit.slot {
            SLOT_TIMER => {
                let (duration_ms, label) = if self.scope == Scope::Timers {
                    parse_scope_query(input.raw)?
                } else {
                    match parse_root_query(input.raw)? {
                        ParsedQuery::Timer { duration_ms, label } => (duration_ms, label),
                        ParsedQuery::KeepAwake { .. } => return None,
                    }
                };
                let words = format_duration_words(duration_ms);
                if label.is_empty() {
                    let _ = write!(scratch.title, "Start Timer for {words}");
                } else {
                    let _ = write!(scratch.title, "Start Timer for {words}: {label}");
                }
                let _ = write!(scratch.arg, "{duration_ms}\n{label}");
                Some(Row {
                    kind: RecordKind::Timer,
                    title: &scratch.title,
                    subtitle: "",
                    icon_key: "timers.timer",
                    accessory: "",
                    stable_id: "timer",
                    title_is_key: false,
                    arg: &scratch.arg,
                })
            }
            SLOT_POMODORO => {
                let title = match self.summary.pomodoro_paused {
                    None => "Start Pomodoro",
                    Some(false) => "Pause Pomodoro",
                    Some(true) => "Resume Pomodoro",
                };
                scratch.title.push_str(title);
                Some(Row {
                    kind: RecordKind::Timer,
                    title: &scratch.title,
                    subtitle: "",
                    icon_key: "timers.focus",
                    accessory: "",
                    stable_id: "pomodoro",
                    title_is_key: false,
                    arg: "",
                })
            }
            SLOT_POMODORO_STOP => {
                self.summary.pomodoro_paused?;
                scratch.title.push_str("Stop Pomodoro");
                Some(Row {
                    kind: RecordKind::Timer,
                    title: &scratch.title,
                    subtitle: "",
                    icon_key: "timers.focus",
                    accessory: "",
                    stable_id: "pomodoro.stop",
                    title_is_key: false,
                    arg: "",
                })
            }
            SLOT_KEEP_AWAKE => {
                if self.summary.keep_awake_active {
                    scratch.title.push_str("Stop Keeping Awake");
                } else if let Some(ParsedQuery::KeepAwake {
                    duration_ms: Some(ms),
                }) = parse_root_query(input.raw)
                {
                    let words = format_duration_words(ms);
                    let _ = write!(scratch.title, "Keep Awake for {words}");
                    let _ = write!(scratch.arg, "{ms}");
                } else {
                    scratch.title.push_str("Keep Awake");
                }
                Some(Row {
                    kind: RecordKind::Timer,
                    title: &scratch.title,
                    subtitle: "",
                    icon_key: "timers.keep_awake",
                    accessory: "",
                    stable_id: "keep_awake",
                    title_is_key: false,
                    arg: &scratch.arg,
                })
            }
            _ => None,
        }
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        match stable_id {
            "pomodoro" => Some(SLOT_POMODORO),
            "keep_awake" => Some(SLOT_KEEP_AWAKE),
            _ => None,
        }
    }

    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        match slot {
            SLOT_POMODORO => {
                let title = match self.summary.pomodoro_paused {
                    None => "Start Pomodoro",
                    Some(false) => "Pause Pomodoro",
                    Some(true) => "Resume Pomodoro",
                };
                scratch.title.push_str(title);
                Some(Row {
                    kind: RecordKind::Timer,
                    title: &scratch.title,
                    subtitle: "",
                    icon_key: "timers.focus",
                    accessory: "",
                    stable_id: "pomodoro",
                    title_is_key: false,
                    arg: "",
                })
            }
            SLOT_KEEP_AWAKE => {
                scratch.title.push_str(if self.summary.keep_awake_active {
                    "Stop Keeping Awake"
                } else {
                    "Keep Awake"
                });
                Some(Row {
                    kind: RecordKind::Timer,
                    title: &scratch.title,
                    subtitle: "",
                    icon_key: "timers.keep_awake",
                    accessory: "",
                    stable_id: "keep_awake",
                    title_is_key: false,
                    arg: "",
                })
            }
            _ => None,
        }
    }
}

/// Root-scope timers plugin (`PluginId::TIMERS`).
pub struct TimersPlugin {
    state: Arc<TimerState>,
    keys: Arc<KeySet>,
    enabled: bool,
}

impl TimersPlugin {
    /// Creates the timers root plugin sharing `state`; disabled unless `enabled` is true.
    #[must_use]
    pub fn new(state: Arc<TimerState>, enabled: bool) -> TimersPlugin {
        TimersPlugin {
            state,
            keys: Arc::new(build_root_keys()),
            enabled,
        }
    }

    /// Applies `[timers]` settings from `values`.
    pub fn apply_settings(&self, values: &Table) {
        let mut s = TimerSettings::default();
        if let Some(v) = values.get(FOCUS_KEY).and_then(Value::as_integer) {
            s.pomodoro_focus_minutes = v;
        }
        if let Some(v) = values.get(SHORT_BREAK_KEY).and_then(Value::as_integer) {
            s.pomodoro_short_break_minutes = v;
        }
        if let Some(v) = values.get(LONG_BREAK_KEY).and_then(Value::as_integer) {
            s.pomodoro_long_break_minutes = v;
        }
        if let Some(v) = values.get(ROUNDS_KEY).and_then(Value::as_integer) {
            s.pomodoro_rounds = v;
        }
        if let Some(v) = values.get(KEEP_DISPLAY_KEY).and_then(Value::as_bool) {
            s.keep_awake_display = v;
        }
        self.state.set_settings(s);
    }
}

impl Plugin for TimersPlugin {
    fn id(&self) -> u16 {
        PluginId::TIMERS
    }

    fn name(&self) -> &'static str {
        "timers"
    }

    fn scope(&self) -> Scope {
        Scope::Root
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.enabled && matches!(scope, Scope::Root | Scope::Timers)
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        self.enabled && (scope == Scope::Timers || !folded.is_empty())
    }

    fn learns(&self) -> bool {
        true
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&TIMERS_SCHEMA)
    }

    fn source_title(&self) -> Option<&'static str> {
        self.enabled.then_some("Timers")
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == TIMERS_SCHEMA.section
        {
            self.apply_settings(values);
        }
        Ok(Reply::None)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(TimersRootView {
            scope: Scope::Root,
            summary: self.state.root_summary(),
            keys: Arc::clone(&self.keys),
        })
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        Arc::new(TimersRootView {
            scope,
            summary: self.state.root_summary(),
            keys: Arc::clone(&self.keys),
        })
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "timers are not enabled on this core",
            });
        }
        if pick != Pick::Primary {
            return Err(Error::InvalidArgument {
                what: "unsupported pick for timers row",
            });
        }
        match stable_id {
            "timer" => {
                let (dur_str, label) = arg.split_once('\n').unwrap_or((arg, ""));
                let duration_ms: i64 = dur_str.parse().map_err(|_| Error::InvalidArgument {
                    what: "invalid timer duration",
                })?;
                self.state.start_timer(duration_ms, label)?;
                Ok(Action::TimersChanged)
            }
            "pomodoro" => {
                self.state.toggle_pomodoro()?;
                Ok(Action::TimersChanged)
            }
            "pomodoro.stop" => {
                self.state.stop_pomodoro()?;
                Ok(Action::TimersChanged)
            }
            "keep_awake" => {
                let duration_ms = if arg.is_empty() {
                    None
                } else {
                    let ms: i64 = arg.parse().map_err(|_| Error::InvalidArgument {
                        what: "invalid keep awake duration",
                    })?;
                    Some(ms)
                };
                self.state.toggle_keep_awake(duration_ms)?;
                Ok(Action::TimersChanged)
            }
            _ => Err(Error::NotFound {
                what: "unknown timer row",
            }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = match stable_id {
            "timer" => &START_TIMER_ACTIONS,
            "pomodoro" => &LEARNABLE_POMODORO_ACTIONS,
            "pomodoro.stop" => &STOP_POMODORO_ACTIONS,
            "keep_awake" => &LEARNABLE_KEEP_AWAKE_ACTIONS,
            _ => &[],
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of_actions(&LEARNABLE_POMODORO_ACTIONS, out);
    }
}

struct TimerListView {
    items: Vec<TimerListItem>,
    keys: KeySet,
}

impl TimerListView {
    fn build(items: Vec<TimerListItem>) -> TimerListView {
        let mut b = KeySet::builder();
        for item in &items {
            b.push_item(&item.title, &[&item.subtitle]);
        }
        TimerListView {
            items,
            keys: b.build(),
        }
    }
}

impl PluginView for TimerListView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let cap = out.capacity();
            for (slot, _item) in (0_u32..).zip(&self.items).take(cap) {
                if out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::TIMER_LIST,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::TIMER_LIST, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let item = self.items.get(hit.slot as usize)?;
        match item.kind {
            TIMER_KIND_POMODORO => scratch.stable_id.push_str("pomodoro"),
            TIMER_KIND_KEEP_AWAKE => scratch.stable_id.push_str("keep_awake"),
            _ => {
                let _ = write!(scratch.stable_id, "timer.{}", item.id);
            }
        }
        Some(Row {
            kind: RecordKind::Timer,
            title: &item.title,
            subtitle: &item.subtitle,
            icon_key: &item.icon_key,
            accessory: &item.short_text,
            stable_id: &scratch.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }
}

/// Active-items plugin answering in [`Scope::Timers`].
pub struct TimerListPlugin {
    state: Arc<TimerState>,
}

impl TimerListPlugin {
    /// Creates the Timers-scope list plugin sharing `state`.
    #[must_use]
    pub fn new(state: Arc<TimerState>) -> TimerListPlugin {
        TimerListPlugin { state }
    }

    fn resolve_id(&self, stable_id: &str) -> Option<(u64, u32, u32)> {
        let items = self.state.snapshot_items();
        for item in items {
            let matches = match item.kind {
                TIMER_KIND_POMODORO => stable_id == "pomodoro",
                TIMER_KIND_KEEP_AWAKE => stable_id == "keep_awake",
                _ => {
                    stable_id
                        .strip_prefix("timer.")
                        .and_then(|s| s.parse::<u64>().ok())
                        == Some(item.id)
                }
            };
            if matches {
                return Some((item.id, item.kind, item.state));
            }
        }
        None
    }
}

impl Plugin for TimerListPlugin {
    fn id(&self) -> u16 {
        PluginId::TIMER_LIST
    }

    fn name(&self) -> &'static str {
        "timerlist"
    }

    fn scope(&self) -> Scope {
        Scope::Timers
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(TimerListView::build(self.state.snapshot_items()))
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let Some((id, kind, state)) = self.resolve_id(stable_id) else {
            return Err(Error::NotFound {
                what: "that timer is no longer running",
            });
        };
        let edit = match pick {
            Pick::Primary => {
                if kind == TIMER_KIND_KEEP_AWAKE {
                    TIMER_EDIT_STOP
                } else if state == TIMER_STATE_PAUSED {
                    TIMER_EDIT_RESUME
                } else {
                    TIMER_EDIT_PAUSE
                }
            }
            Pick::Alternate => TIMER_EDIT_STOP,
            _ => {
                return Err(Error::InvalidArgument {
                    what: "unsupported pick for timer list row",
                });
            }
        };
        self.state.edit(id, edit)?;
        Ok(Action::TimersChanged)
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let Some((_, kind, state)) = self.resolve_id(stable_id) else {
            return;
        };
        let actions: &[RowAction] = match (kind, state == TIMER_STATE_PAUSED) {
            (TIMER_KIND_KEEP_AWAKE, _) => &KEEP_AWAKE_LIST_ACTIONS,
            (TIMER_KIND_POMODORO, true) => &POMO_LIST_PAUSED_ACTIONS,
            (TIMER_KIND_POMODORO, false) => &POMO_LIST_RUNNING_ACTIONS,
            (_, true) => &TIMER_LIST_PAUSED_ACTIONS,
            (_, false) => &TIMER_LIST_RUNNING_ACTIONS,
        };
        for action in actions {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of_actions(&TIMER_LIST_RUNNING_ACTIONS, out);
    }
}

/// Ensures `KEEP_AWAKE_ID` stays reachable for edit tests.
#[must_use]
pub const fn keep_awake_id() -> u64 {
    KEEP_AWAKE_ID
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{TimerListPlugin, TimersPlugin};
    use crate::abi::Pick;
    use crate::action::Action;
    use crate::clock::CoreClock;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::plugins::timers::state::{
        KEEP_AWAKE_ID, MAX_TIMERS, TIMER_EDIT_PAUSE, TIMER_EDIT_RESUME, TIMER_EDIT_SKIP,
        TIMER_EDIT_STOP, TIMER_PHASE_FOCUS, TIMER_PHASE_LONG_BREAK, TIMER_PHASE_SHORT_BREAK,
        TIMER_STATE_PAUSED, TIMER_STATE_RUNNING, TimerSettings, TimerState,
    };
    use crate::row_actions::{ActionsOut, RowPlace};
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    const START_MS: i64 = 1_795_600_800_000; // 2026-11-25 10:00:00 UTC

    fn state_at(ms: i64) -> (Arc<CoreClock>, Arc<TimerState>) {
        let clock = Arc::new(CoreClock::fixed(ms));
        let state = Arc::new(TimerState::new(Arc::clone(&clock)));
        (clock, state)
    }

    #[test]
    fn start_pause_resume_cancel_move_the_end() {
        let (clock, state) = state_at(START_MS);
        let id = state.start_timer(600_000, "tea").unwrap();
        let list = state.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ends_at_ms, START_MS + 600_000);
        assert_eq!(list[0].subtitle, "Ends at 10:10");
        state.set_time_zone(Some(jiff::tz::TimeZone::get("Europe/Istanbul").unwrap()));
        assert_eq!(state.list()[0].subtitle, "Ends at 13:10");

        clock.set_fake(START_MS + 120_000);
        state.edit(id, TIMER_EDIT_PAUSE).unwrap();
        let paused = state.list();
        assert_eq!(paused[0].state, TIMER_STATE_PAUSED);
        assert_eq!(paused[0].remaining_ms, 480_000);
        assert_eq!(paused[0].subtitle, "Paused, 8 min left");

        clock.set_fake(START_MS + 300_000);
        state.edit(id, TIMER_EDIT_RESUME).unwrap();
        let resumed = state.list();
        assert_eq!(resumed[0].state, TIMER_STATE_RUNNING);
        assert_eq!(resumed[0].ends_at_ms, START_MS + 780_000);

        state.edit(id, TIMER_EDIT_STOP).unwrap();
        assert_eq!(state.list().len(), 0);
    }

    #[test]
    fn the_twenty_first_timer_is_refused() {
        let (_clock, state) = state_at(START_MS);
        for i in 0..MAX_TIMERS {
            state.start_timer(60_000, &format!("t{i}")).unwrap();
        }
        assert!(matches!(
            state.start_timer(60_000, "overflow"),
            Err(Error::InvalidArgument { .. })
        ));
    }

    #[test]
    fn pomodoro_phases_over_two_cycles_with_pause_and_skip() {
        let (clock, state) = state_at(START_MS);
        state.set_settings(TimerSettings {
            pomodoro_focus_minutes: 25,
            pomodoro_short_break_minutes: 5,
            pomodoro_long_break_minutes: 15,
            pomodoro_rounds: 2,
            keep_awake_display: true,
        });
        state.toggle_pomodoro().unwrap();
        let pomo_id = state.list()[0].id;

        // Round 1 focus
        let item = &state.list()[0];
        assert_eq!(item.phase, TIMER_PHASE_FOCUS);
        assert_eq!(item.round, 1);

        // Advance 25m -> short break
        clock.set_fake(START_MS + 25 * 60_000);
        assert_eq!(state.list()[0].phase, TIMER_PHASE_SHORT_BREAK);

        // Advance 5m -> round 2 focus
        clock.set_fake(START_MS + 30 * 60_000);
        let item = &state.list()[0];
        assert_eq!(item.phase, TIMER_PHASE_FOCUS);
        assert_eq!(item.round, 2);

        // Pause for 10m, resume -> still round 2 focus
        state.edit(pomo_id, TIMER_EDIT_PAUSE).unwrap();
        clock.set_fake(START_MS + 40 * 60_000);
        state.edit(pomo_id, TIMER_EDIT_RESUME).unwrap();
        assert_eq!(state.list()[0].phase, TIMER_PHASE_FOCUS);
        assert_eq!(state.list()[0].round, 2);

        // Skip -> long break
        state.edit(pomo_id, TIMER_EDIT_SKIP).unwrap();
        assert_eq!(state.list()[0].phase, TIMER_PHASE_LONG_BREAK);

        // Advance 15m -> cycle 2 round 1 focus
        clock.set_fake(START_MS + 55 * 60_000);
        let item = &state.list()[0];
        assert_eq!(item.phase, TIMER_PHASE_FOCUS);
        assert_eq!(item.round, 1);
    }

    #[test]
    fn settings_change_applies_at_the_next_pomodoro() {
        let (_clock, state) = state_at(START_MS);
        state.toggle_pomodoro().unwrap();
        let first_rem = state.list()[0].remaining_ms;
        assert_eq!(first_rem, 25 * 60_000);

        state.set_settings(TimerSettings {
            pomodoro_focus_minutes: 50,
            ..TimerSettings::default()
        });
        assert_eq!(state.list()[0].remaining_ms, 25 * 60_000);

        state.stop_pomodoro().unwrap();
        state.toggle_pomodoro().unwrap();
        assert_eq!(state.list()[0].remaining_ms, 50 * 60_000);
    }

    #[test]
    fn an_ended_timer_is_dropped_at_list_and_at_start() {
        let (clock, state) = state_at(START_MS);
        state.start_timer(60_000, "short").unwrap();
        clock.set_fake(START_MS + 60_001);
        assert_eq!(state.list().len(), 0);
    }

    #[test]
    fn list_words_match_the_row_entries() {
        let (_clock, state) = state_at(START_MS);
        let id = state.start_timer(600_000, "tea").unwrap();
        let list = state.list();
        let list_plugin = TimerListPlugin::new(Arc::clone(&state));
        let mut out = ActionsOut::new(RowPlace::Search, false);
        list_plugin.row_actions(&format!("timer.{id}"), RowPlace::Search, &mut out);
        let items = out.finish();
        assert_eq!(items[0].title, list[0].primary_verb);
        assert_eq!(items[1].title, list[0].stop_verb);
    }

    #[test]
    fn rows_follow_state() {
        let (_clock, state) = state_at(START_MS);
        let plugin = TimersPlugin::new(Arc::clone(&state), true);
        let search_title = |q_raw: &str| -> String {
            let view = plugin.view();
            let mut folded = FoldedQuery::new();
            folded.set(q_raw);
            let mut matcher = DefaultMatcher::default();
            matcher.prepare(&folded);
            let mut candidates = Vec::new();
            let boosts = Boosts::default();
            let mut q = Query {
                raw: q_raw,
                folded: &folded,
                matcher: &mut matcher,
                candidates: &mut candidates,
                chunk: CHUNK,
                boosts: &boosts,
            };
            let mut sink = Sink::new(10);
            view.search(&mut q, &mut sink);
            let input = RowInput {
                raw: q_raw,
                folded: &folded,
                query_no: 1,
            };
            let mut scratch = RowScratch::default();
            let hit = sink.finish().iter().next().unwrap();
            view.row(hit, &input, &mut scratch)
                .unwrap()
                .title
                .to_owned()
        };
        assert_eq!(search_title("pomodoro"), "Start Pomodoro");
        assert_eq!(
            plugin.activate("pomodoro", "", Pick::Primary).unwrap(),
            Action::TimersChanged
        );
        assert_eq!(search_title("pomodoro"), "Pause Pomodoro");
    }

    #[test]
    fn edit_rules() {
        let (_clock, state) = state_at(START_MS);
        let tid = state.start_timer(60_000, "t").unwrap();
        state.toggle_keep_awake(None).unwrap();
        assert!(matches!(
            state.edit(9999, TIMER_EDIT_STOP),
            Err(Error::NotFound { .. })
        ));
        assert!(matches!(
            state.edit(tid, TIMER_EDIT_SKIP),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            state.edit(KEEP_AWAKE_ID, TIMER_EDIT_PAUSE),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            state.edit(KEEP_AWAKE_ID, TIMER_EDIT_SKIP),
            Err(Error::InvalidArgument { .. })
        ));
        state.edit(KEEP_AWAKE_ID, TIMER_EDIT_STOP).unwrap();
    }

    #[test]
    fn keep_awake_queries_emit_one_row_only() {
        let (_clock, state) = state_at(START_MS);
        let plugin = TimersPlugin::new(Arc::clone(&state), true);
        let view = plugin.view();
        for q_raw in ["keep awake", "awake", "keep awake 1h"] {
            let mut folded = FoldedQuery::new();
            folded.set(q_raw);
            let mut matcher = DefaultMatcher::default();
            matcher.prepare(&folded);
            let mut candidates = Vec::new();
            let boosts = Boosts::default();
            let mut q = Query {
                raw: q_raw,
                folded: &folded,
                matcher: &mut matcher,
                candidates: &mut candidates,
                chunk: CHUNK,
                boosts: &boosts,
            };
            let mut sink = Sink::new(10);
            view.search(&mut q, &mut sink);
            let hits = sink.finish();
            assert_eq!(hits.len(), 1, "expected 1 hit for {q_raw:?}, got {hits:?}");
            assert_eq!(hits[0].slot, super::SLOT_KEEP_AWAKE);
        }
    }
}
