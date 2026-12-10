//! Built-in Reminders plugins (`Scope::Reminders` and `Scope::ReminderAdd`): RAM-only
//! open-reminder feed, overdue-first browse sorting, completion actions, and Add Reminder rows.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use super::day_words::{NO_LOCAL_DAY, NO_LOCAL_MINUTE, push_due_words};
use super::{MAX_PERSONAL_TOKEN_BYTES, is_personal_token};
use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::browsers::readers::truncate_utf8;
use crate::plugins::commands::CommandsPlugin;
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};
use crate::search::Shared;
use crate::settings::{ItemRefs, Schema, SettingDescriptor, SyncRule, Table, Value};
use crate::sync::lock;

/// Settings key controlling whether Reminders search and Add Reminder commands appear.
pub const REMINDERS_ENABLED_KEY: &str = "enabled";

/// Maximum reminder records accepted in one `flash_reminders_set` feed; bounds one RAM copy even
/// for heavy Reminders libraries.
pub const MAX_REMINDERS: usize = 20_000;

/// Maximum UTF-8 byte length of a reminder title (`Add Reminder` cuts longer queries at a
/// character boundary before display and save).
pub const MAX_REMINDER_TITLE_BYTES: usize = 1024;

/// Maximum UTF-8 byte length of a reminder list name or `default_list` (`512`, matching personal
/// field caps so subtitles stay compact).
pub const MAX_REMINDER_LIST_BYTES: usize = 512;

/// Maximum ASCII byte length of a per-show reminder token (`32`).
pub const MAX_REMINDER_TOKEN_BYTES: usize = MAX_PERSONAL_TOKEN_BYTES;

/// Maximum day distance from `today_local_day` (`100` years) kept to bound calendar arithmetic.
pub const MAX_DAY_DISTANCE: i32 = 36_525;

/// `ReminderInput.flags` bit marking a reminder completed while the launcher panel stays open.
pub const REMINDER_FLAG_COMPLETED: u16 = 1;

const MINUTES_PER_DAY: u16 = 24 * 60;
const UNTITLED_REMINDER: &str = "Untitled Reminder";
const ADD_STABLE_ID: &str = "add";

/// `[reminders]` settings section schema; defaults to off until the user enables Reminders.
pub const REMINDERS_SCHEMA: Schema = Schema {
    section: "reminders",
    settings: &[SettingDescriptor {
        key: REMINDERS_ENABLED_KEY,
        kind: SettingKind::Bool,
        default: "false",
        doc: "Lists open reminders in a Search Reminders scope and adds new ones.",
        check: None,
        sync: SyncRule::Sync {
            refs: ItemRefs::None,
        },
    }],
    check: None,
};

pub(crate) const OPEN_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Complete Reminder",
        "Complete Reminder",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Title",
        "Copy Title",
    )),
];

pub(crate) const COMPLETED_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Mark as Incomplete",
        "Mark as Incomplete",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Title",
        "Copy Title",
    )),
];

pub(crate) const ADD_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Add Reminder",
    "Add Reminder",
))];

/// One reminder record supplied by the host app in a `flash_reminders_set` feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReminderInput<'a> {
    /// Ephemeral per-show handle (`1..=32` ASCII bytes of `[a-z0-9.]`, unique within one feed).
    pub token: &'a str,
    /// Reminder title (`0..=MAX_REMINDER_TITLE_BYTES` UTF-8 bytes; empty displays as
    /// `"Untitled Reminder"`).
    pub title: &'a str,
    /// List name (`1..=MAX_REMINDER_LIST_BYTES` UTF-8 bytes).
    pub list_name: &'a str,
    /// Due day as days since 1970-01-01 in the user's local calendar, or [`NO_LOCAL_DAY`].
    pub due_local_day: i32,
    /// Minute of day (`0..=1439`), or [`NO_LOCAL_MINUTE`].
    pub due_local_minute: u16,
    /// Bitmask of `REMINDER_FLAG_*` bits.
    pub flags: u16,
}

/// Complete replacement feed passed to [`crate::Core::set_reminders`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReminderFeedInput<'a> {
    /// Host app's local calendar day (days since 1970-01-01; never [`NO_LOCAL_DAY`]).
    pub today_local_day: i32,
    /// Host app's local minute of day (`0..=1439`).
    pub now_local_minute: u16,
    /// Default list name (`0..=MAX_REMINDER_LIST_BYTES` UTF-8 bytes) shown under Add Reminder.
    pub default_list: &'a str,
    /// Open reminders (plus any completed during this show); empty slice clears open items.
    pub records: &'a [ReminderInput<'a>],
}

#[derive(Debug, Clone)]
struct ReminderEntry {
    token: Box<str>,
    title: Box<str>,
    subtitle: Box<str>,
    completed: bool,
}

/// Shared state between `RemindersPlugin` and `RemindersTailPlugin` so both observe the active
/// switch and the feed's `default_list` lock-free without copying.
pub(crate) struct RemindersState {
    shared: Arc<Shared>,
    enabled: AtomicBool,
    view: ArcSwap<RemindersView>,
    view_lock: Mutex<()>,
}

impl RemindersState {
    fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            enabled: AtomicBool::new(false),
            view: ArcSwap::from_pointee(RemindersView::empty()),
            view_lock: Mutex::new(()),
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub(crate) fn view_arc(&self) -> Arc<RemindersView> {
        self.view.load_full()
    }

    pub(crate) fn clear_view(&self) {
        let _guard = lock(&self.view_lock);
        let prev = self.view.load();
        if prev.is_empty() {
            return;
        }
        self.view.store(Arc::new(RemindersView::empty()));
        self.shared.mark_stale();
    }
}

/// Immutable RAM snapshot of open/session-completed reminders and the active default list name.
pub struct RemindersView {
    default_list: Box<str>,
    entries: Vec<ReminderEntry>,
    keys: KeySet,
    by_token: HashMap<Box<str>, usize>,
}

impl RemindersView {
    /// Empty view holding zero reminders and no default list name.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            default_list: Box::from(""),
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            by_token: HashMap::new(),
        }
    }

    /// True when neither reminder records nor a default list name are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.default_list.is_empty()
    }

    /// Validates `feed` and builds an immutable, browse-sorted [`RemindersView`].
    pub fn build(feed: &ReminderFeedInput<'_>) -> Result<Self, Error> {
        validate_feed(feed)?;
        if feed.records.is_empty() {
            return Ok(Self {
                default_list: Box::from(feed.default_list),
                entries: Vec::new(),
                keys: KeySet::builder().build(),
                by_token: HashMap::new(),
            });
        }
        let mut order: Vec<usize> = (0..feed.records.len()).collect();
        order.sort_unstable_by_key(|&idx| {
            browse_sort_key(
                &feed.records[idx],
                idx,
                feed.today_local_day,
                feed.now_local_minute,
            )
        });
        let mut entries = Vec::with_capacity(order.len());
        let mut by_token = HashMap::with_capacity(order.len());
        let mut keys = KeySet::builder();
        for (slot, &feed_idx) in order.iter().enumerate() {
            let rec = &feed.records[feed_idx];
            let completed = (rec.flags & REMINDER_FLAG_COMPLETED) != 0;
            let display_title = if rec.title.is_empty() {
                UNTITLED_REMINDER
            } else {
                rec.title
            };
            let subtitle =
                format_subtitle(rec, completed, feed.today_local_day, feed.now_local_minute);
            keys.push_item(display_title, &[rec.list_name]);
            let token: Box<str> = Box::from(rec.token);
            by_token.insert(token.clone(), slot);
            entries.push(ReminderEntry {
                token,
                title: Box::from(display_title),
                subtitle: subtitle.into_boxed_str(),
                completed,
            });
        }
        Ok(Self {
            default_list: Box::from(feed.default_list),
            entries,
            keys: keys.build(),
            by_token,
        })
    }

    fn clear_records_only(&self) -> Self {
        Self {
            default_list: self.default_list.clone(),
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            by_token: HashMap::new(),
        }
    }

    fn find(&self, token: &str) -> Option<&ReminderEntry> {
        self.by_token
            .get(token)
            .and_then(|&slot| self.entries.get(slot))
    }
}

const fn is_overdue(due_day: i32, due_minute: u16, today: i32, now_minute: u16) -> bool {
    if due_day == NO_LOCAL_DAY {
        return false;
    }
    due_day < today || (due_day == today && due_minute < MINUTES_PER_DAY && due_minute < now_minute)
}

const fn browse_sort_key(
    rec: &ReminderInput<'_>,
    feed_idx: usize,
    today: i32,
    now_minute: u16,
) -> (u8, i32, i32, usize) {
    if rec.due_local_day == NO_LOCAL_DAY {
        return (2, 0, 0, feed_idx);
    }
    let bucket = if is_overdue(rec.due_local_day, rec.due_local_minute, today, now_minute) {
        0
    } else {
        1
    };
    let minute_key = if rec.due_local_minute < MINUTES_PER_DAY {
        rec.due_local_minute as i32
    } else {
        -1
    };
    (bucket, rec.due_local_day, minute_key, feed_idx)
}

fn format_subtitle(
    rec: &ReminderInput<'_>,
    completed: bool,
    today: i32,
    now_minute: u16,
) -> String {
    let mut out = String::with_capacity(rec.list_name.len() + 20);
    out.push_str(rec.list_name);
    if completed {
        out.push_str(" \u{00B7} Completed");
        return out;
    }
    if rec.due_local_day != NO_LOCAL_DAY {
        out.push_str(" \u{00B7} ");
        push_due_words(
            rec.due_local_day,
            rec.due_local_minute,
            today,
            now_minute,
            &mut out,
        );
    }
    out
}

fn validate_feed(feed: &ReminderFeedInput<'_>) -> Result<(), Error> {
    if feed.records.len() > MAX_REMINDERS {
        return Err(Error::InvalidArgument { what: "count" });
    }
    if feed.default_list.len() > MAX_REMINDER_LIST_BYTES {
        return Err(Error::InvalidArgument {
            what: "default_list",
        });
    }
    if feed.today_local_day == NO_LOCAL_DAY {
        return Err(Error::InvalidArgument {
            what: "today_local_day",
        });
    }
    if feed.now_local_minute >= MINUTES_PER_DAY {
        return Err(Error::InvalidArgument {
            what: "now_local_minute",
        });
    }
    let mut seen_tokens = HashSet::with_capacity(feed.records.len());
    for rec in feed.records {
        validate_record(rec, feed.today_local_day, &mut seen_tokens)?;
    }
    Ok(())
}

fn validate_record<'a>(
    rec: &ReminderInput<'a>,
    today_local_day: i32,
    seen_tokens: &mut HashSet<&'a str>,
) -> Result<(), Error> {
    if !is_personal_token(rec.token) || !seen_tokens.insert(rec.token) {
        return Err(Error::InvalidArgument {
            what: "record.token",
        });
    }
    if rec.title.len() > MAX_REMINDER_TITLE_BYTES {
        return Err(Error::InvalidArgument {
            what: "record.title",
        });
    }
    if rec.list_name.is_empty() || rec.list_name.len() > MAX_REMINDER_LIST_BYTES {
        return Err(Error::InvalidArgument {
            what: "record.list_name",
        });
    }
    if rec.due_local_day == NO_LOCAL_DAY {
        if rec.due_local_minute != NO_LOCAL_MINUTE {
            return Err(Error::InvalidArgument {
                what: "record.due_local_minute",
            });
        }
    } else {
        let distance = (i64::from(rec.due_local_day) - i64::from(today_local_day)).abs();
        if distance > i64::from(MAX_DAY_DISTANCE) {
            return Err(Error::InvalidArgument {
                what: "record.due_local_day",
            });
        }
        if rec.due_local_minute >= MINUTES_PER_DAY && rec.due_local_minute != NO_LOCAL_MINUTE {
            return Err(Error::InvalidArgument {
                what: "record.due_local_minute",
            });
        }
    }
    if (rec.flags & !REMINDER_FLAG_COMPLETED) != 0 {
        return Err(Error::InvalidArgument {
            what: "record.flags",
        });
    }
    Ok(())
}

impl PluginView for RemindersView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entries.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            for idx in 0..self.entries.len() {
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::REMINDERS,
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
            }
            return;
        }
        search_keys(&self.keys, PluginId::REMINDERS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Reminder,
            title: &entry.title,
            subtitle: &entry.subtitle,
            icon_key: if entry.completed {
                "reminders.completed"
            } else {
                "reminders.open"
            },
            accessory: "",
            stable_id: &entry.token,
            title_is_key: true,
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.by_token
            .get(stable_id)
            .and_then(|&slot| u32::try_from(slot).ok())
    }
}

/// Built-in Reminders search plugin (`PluginId::REMINDERS`, `Scope::Reminders`).
pub struct RemindersPlugin {
    flag_enabled: bool,
    state: Arc<RemindersState>,
    commands: ArcSwap<Option<Arc<CommandsPlugin>>>,
}

impl RemindersPlugin {
    /// Creates the plugin with `flag_enabled` from `CoreConfig.reminders` (`[reminders] enabled`
    /// starts off until settings are applied).
    #[must_use]
    pub(crate) fn new(shared: Arc<Shared>, flag_enabled: bool) -> Self {
        Self {
            flag_enabled,
            state: Arc::new(RemindersState::new(shared)),
            commands: ArcSwap::from_pointee(None),
        }
    }

    /// Creates the companion [`RemindersTailPlugin`] reading the same state and view handle.
    #[must_use]
    pub(crate) fn tail_plugin(&self) -> RemindersTailPlugin {
        RemindersTailPlugin {
            flag_enabled: self.flag_enabled,
            state: Arc::clone(&self.state),
        }
    }

    /// Wires `commands` so flipping `[reminders] enabled` updates command visibility.
    pub(crate) fn attach_commands(&self, commands: Arc<CommandsPlugin>) {
        self.commands.store(Arc::new(Some(commands)));
        if let Some(cmds) = self.commands.load().as_ref() {
            cmds.set_reminders_enabled(self.state.is_enabled());
        }
    }

    /// Applies `[reminders]` settings on startup or change without clearing already-open feeds
    /// unless the switch turned off.
    pub(crate) fn apply_settings(&self, values: &Table) {
        let enabled = values
            .get(REMINDERS_ENABLED_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let was_enabled = self.state.enabled.swap(enabled, Ordering::AcqRel);
        if let Some(cmds) = self.commands.load().as_ref() {
            cmds.set_reminders_enabled(enabled);
        }
        if was_enabled && !enabled {
            self.clear_view();
        } else if was_enabled != enabled {
            self.state.shared.mark_stale();
        }
    }

    /// Validates and replaces the entire RAM reminder feed (and default list name).
    pub fn set(&self, feed: &ReminderFeedInput<'_>) -> Result<(), Error> {
        let next = Arc::new(RemindersView::build(feed)?);
        let _guard = lock(&self.state.view_lock);
        let prev = self.state.view.load();
        let unchanged_empty = prev.is_empty() && next.is_empty();
        self.state.view.store(next);
        if !unchanged_empty {
            self.state.shared.mark_stale();
        }
        Ok(())
    }

    /// Drops both records and default list from RAM; posts `ResultsStale` if non-empty.
    pub fn clear_view(&self) {
        self.state.clear_view();
    }

    /// Drops cached reminder records when entering `Scope::ReminderAdd` while retaining
    /// `default_list`.
    pub fn clear_records_only(&self) {
        let _guard = lock(&self.state.view_lock);
        let prev = self.state.view.load();
        if prev.entries.is_empty() {
            return;
        }
        self.state.view.store(Arc::new(prev.clear_records_only()));
        self.state.shared.mark_stale();
    }

    /// True when at least one reminder record is cached in RAM.
    #[must_use]
    pub fn has_entries(&self) -> bool {
        !self.state.view.load().entries.is_empty()
    }
}

impl Plugin for RemindersPlugin {
    fn id(&self) -> u16 {
        PluginId::REMINDERS
    }

    fn name(&self) -> &'static str {
        "reminders"
    }

    fn learns(&self) -> bool {
        false
    }

    fn scope(&self) -> Scope {
        Scope::Reminders
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::Reminders
            && self.flag_enabled
            && self.state.is_enabled()
            && !self.state.view.load().entries.is_empty()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.state.view_arc() as Arc<dyn PluginView>
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&REMINDERS_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == REMINDERS_SCHEMA.section
        {
            self.apply_settings(values);
        }
        Ok(Reply::None)
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || !self.state.is_enabled() {
            return Err(Error::NotFound { what: "reminder" });
        }
        let view = self.state.view.load();
        let entry = view
            .find(stable_id)
            .ok_or(Error::NotFound { what: "reminder" })?;
        match pick {
            Pick::Primary => {
                let token = entry.token.as_ref().to_owned();
                if entry.completed {
                    Ok(Action::ReopenReminder(token))
                } else {
                    Ok(Action::CompleteReminder(token))
                }
            }
            Pick::Alternate => Ok(Action::CopyText(entry.title.as_ref().to_owned())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.state.view.load();
        if view.find(stable_id).is_some_and(|e| e.completed) {
            out.extend(&COMPLETED_ACTIONS);
        } else {
            out.extend(&OPEN_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&OPEN_ACTIONS, out);
        shortcuts_of(&COMPLETED_ACTIONS, out);
    }

    fn scope_left(&self, scope: Scope) {
        if matches!(scope, Scope::Reminders | Scope::ReminderAdd) {
            self.clear_view();
        }
    }
}

/// Tail plugin appending the `Add Reminder “<text>”` row to `Scope::Reminders` and serving as the
/// sole row in `Scope::ReminderAdd` whenever typed text is non-empty.
pub struct RemindersTailPlugin {
    flag_enabled: bool,
    state: Arc<RemindersState>,
}

struct RemindersTailView {
    view: Arc<RemindersView>,
}

impl PluginView for RemindersTailView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.raw.trim().is_empty() {
            return;
        }
        out.push(Hit {
            plugin: PluginId::REMINDERS_TAIL,
            slot: 0,
            key_index: NO_KEY,
            key: "",
            tier: Tier::Exact,
            score: 1,
            title_len: 0,
            pick: f64::NEG_INFINITY,
            frecency: f64::NEG_INFINITY,
            exactness: 0,
        });
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot != 0 {
            return None;
        }
        let trimmed = input.raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let cut = truncate_utf8(trimmed, MAX_REMINDER_TITLE_BYTES);
        if cut.is_empty() {
            return None;
        }
        scratch.title.clear();
        scratch.title.push_str("Add Reminder \u{201C}");
        scratch.title.push_str(cut);
        scratch.title.push('\u{201D}');
        scratch.arg.clear();
        scratch.arg.push_str(cut);
        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &self.view.default_list,
            icon_key: "reminders.add",
            accessory: "",
            stable_id: ADD_STABLE_ID,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }
}

impl Plugin for RemindersTailPlugin {
    fn id(&self) -> u16 {
        PluginId::REMINDERS_TAIL
    }

    fn name(&self) -> &'static str {
        "reminders_tail"
    }

    fn tail(&self) -> bool {
        true
    }

    fn learns(&self) -> bool {
        false
    }

    fn scope(&self) -> Scope {
        Scope::ReminderAdd
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::Reminders | Scope::ReminderAdd)
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        self.flag_enabled
            && matches!(scope, Scope::Reminders | Scope::ReminderAdd)
            && self.state.is_enabled()
            && !folded.is_empty()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(RemindersTailView {
            view: self.state.view_arc(),
        })
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || !self.state.is_enabled() || stable_id != ADD_STABLE_ID {
            return Err(Error::NotFound {
                what: "reminders_tail",
            });
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let cut = truncate_utf8(arg.trim(), MAX_REMINDER_TITLE_BYTES);
        if cut.is_empty() {
            return Err(Error::InvalidArgument { what: "arg" });
        }
        Ok(Action::AddReminder(cut.to_owned()))
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(&ADD_ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&ADD_ACTIONS, out);
    }

    fn scope_left(&self, scope: Scope) {
        if matches!(scope, Scope::Reminders | Scope::ReminderAdd) {
            self.state.clear_view();
        }
    }
}
