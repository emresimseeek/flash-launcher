//! Built-in OS notes plugins (`Scope::AppNotes` and `Scope::AppNoteCreate`): RAM-only
//! note metadata feed, newest-first browse sorting, open/copy actions, and Create Note rows.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};
use tracing::debug;

use super::day_words::{NO_LOCAL_DAY, NO_LOCAL_MINUTE, push_age_words};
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

/// Settings key controlling whether OS notes search and create commands appear.
pub const APP_NOTES_ENABLED_KEY: &str = "enabled";

/// Maximum note records accepted in one `flash_app_notes_set` feed; large Notes libraries hold
/// a few thousand notes, and the cap bounds one RAM copy.
pub const MAX_APP_NOTES: usize = 50_000;

/// Maximum UTF-8 byte length of a note title or typed create text; the launcher input is one
/// line, and the cap bounds both the row display and the create event payload.
pub const MAX_APP_NOTE_TEXT_BYTES: usize = 1024;

/// Maximum UTF-8 byte length of a note folder name or `default_folder` (`512`, matching personal
/// field caps so subtitles stay compact).
pub const MAX_APP_NOTE_LIST_BYTES: usize = 512;

/// Maximum ASCII byte length of a per-show note token (`32`).
pub const MAX_APP_NOTE_TOKEN_BYTES: usize = MAX_PERSONAL_TOKEN_BYTES;

/// Maximum day distance from `today_local_day` (`100` years) kept to bound calendar arithmetic.
pub const MAX_DAY_DISTANCE: i32 = 36_525;

/// `AppNoteInput.flags` bit marking a password-protected note.
pub const APP_NOTE_FLAG_LOCKED: u16 = 1;

const MINUTES_PER_DAY: u16 = 24 * 60;
const CREATE_STABLE_ID: &str = "create";

#[cfg(target_os = "macos")]
mod words {
    pub(super) const SETTING_DOC: &str =
        "Lists Apple Notes by title in a Search Apple Notes scope and creates new notes.";
    pub(super) const UNTITLED_NOTE: &str = "Untitled Note";
    pub(super) const LOCKED_SUFFIX: &str = "Locked";
    pub(super) const CREATE_PREFIX: &str = "Create Apple Note \u{201C}";
    pub(super) const CREATE_SUFFIX: &str = "\u{201D}";
}

#[cfg(target_os = "windows")]
mod words {
    pub(super) const SETTING_DOC: &str = "Lists OneNote pages by title in a Search OneNote scope.";
    pub(super) const UNTITLED_NOTE: &str = "Untitled Note";
    pub(super) const LOCKED_SUFFIX: &str = "Locked";
    pub(super) const CREATE_PREFIX: &str = "Create Note \u{201C}";
    pub(super) const CREATE_SUFFIX: &str = "\u{201D}";
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod words {
    pub(super) const SETTING_DOC: &str = "Notes integration is not available on this platform.";
    pub(super) const UNTITLED_NOTE: &str = "Untitled Note";
    pub(super) const LOCKED_SUFFIX: &str = "Locked";
    pub(super) const CREATE_PREFIX: &str = "Create Note \u{201C}";
    pub(super) const CREATE_SUFFIX: &str = "\u{201D}";
}

/// `[app_notes]` settings section schema; defaults to off until enabled in Integrations or Store.
pub const APP_NOTES_SCHEMA: Schema = Schema {
    section: "app_notes",
    settings: &[SettingDescriptor {
        key: APP_NOTES_ENABLED_KEY,
        kind: SettingKind::Bool,
        default: "false",
        doc: words::SETTING_DOC,
        check: None,
        sync: SyncRule::Sync {
            refs: ItemRefs::None,
        },
    }],
    check: None,
};

pub(crate) const NOTE_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Note",
        "Open Note",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Title",
        "Copy Title",
    )),
];

pub(crate) const CREATE_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Create Note",
    "Create Note",
))];

/// One note record supplied by the host app in a `flash_app_notes_set` feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppNoteInput<'a> {
    /// Ephemeral per-show handle (`1..=32` ASCII bytes of `[a-z0-9.]`, unique within one feed).
    pub token: &'a str,
    /// Note title (`0..=MAX_APP_NOTE_TEXT_BYTES` UTF-8 bytes; empty displays as
    /// `"Untitled Note"`).
    pub title: &'a str,
    /// Folder name (`0..=MAX_APP_NOTE_LIST_BYTES` UTF-8 bytes; may be empty).
    pub folder: &'a str,
    /// Modified day as days since 1970-01-01 in the user's local calendar, or [`NO_LOCAL_DAY`].
    pub modified_local_day: i32,
    /// Minute of day (`0..=1439`), or [`NO_LOCAL_MINUTE`].
    pub modified_local_minute: u16,
    /// Bitmask of `APP_NOTE_FLAG_*` bits.
    pub flags: u16,
}

/// Complete replacement feed passed to [`crate::Core::set_app_notes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppNoteFeedInput<'a> {
    /// Host app's local calendar day (days since 1970-01-01; never [`NO_LOCAL_DAY`]).
    pub today_local_day: i32,
    /// Host app's local minute of day (`0..=1439`).
    pub now_local_minute: u16,
    /// Default folder name (`0..=MAX_APP_NOTE_LIST_BYTES` UTF-8 bytes) shown under Create Note.
    pub default_folder: &'a str,
    /// Note records to display; an empty slice clears cached note rows.
    pub records: &'a [AppNoteInput<'a>],
}

#[derive(Debug, Clone)]
struct AppNoteEntry {
    token: Box<str>,
    title: Box<str>,
    subtitle: Box<str>,
    locked: bool,
}

/// Shared state between `AppNotesPlugin` and `AppNotesTailPlugin` so both observe the active
/// switch and the feed's `default_folder` lock-free without copying.
pub(crate) struct AppNotesState {
    shared: Arc<Shared>,
    enabled: AtomicBool,
    view: ArcSwap<AppNotesView>,
    view_lock: Mutex<()>,
}

impl AppNotesState {
    fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            enabled: AtomicBool::new(false),
            view: ArcSwap::from_pointee(AppNotesView::empty()),
            view_lock: Mutex::new(()),
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub(crate) fn view_arc(&self) -> Arc<AppNotesView> {
        self.view.load_full()
    }

    pub(crate) fn clear_view(&self) {
        let _guard = lock(&self.view_lock);
        let prev = self.view.load();
        if prev.is_empty() {
            return;
        }
        self.view.store(Arc::new(AppNotesView::empty()));
        self.shared.mark_stale();
    }
}

/// Immutable RAM snapshot of cached notes and the active default folder name.
pub struct AppNotesView {
    default_folder: Box<str>,
    entries: Vec<AppNoteEntry>,
    keys: KeySet,
    by_token: HashMap<Box<str>, usize>,
}

impl AppNotesView {
    /// Empty view holding zero notes and no default folder name.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            default_folder: Box::from(""),
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            by_token: HashMap::new(),
        }
    }

    /// True when neither note records nor a default folder name are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.default_folder.is_empty()
    }

    /// Validates `feed` and builds an immutable, newest-first [`AppNotesView`].
    pub fn build(feed: &AppNoteFeedInput<'_>) -> Result<Self, Error> {
        validate_feed(feed)?;
        if feed.records.is_empty() {
            return Ok(Self {
                default_folder: Box::from(feed.default_folder),
                entries: Vec::new(),
                keys: KeySet::builder().build(),
                by_token: HashMap::new(),
            });
        }
        let mut order: Vec<usize> = (0..feed.records.len()).collect();
        order.sort_unstable_by_key(|&idx| browse_sort_key(&feed.records[idx], idx));
        let mut entries = Vec::with_capacity(order.len());
        let mut by_token = HashMap::with_capacity(order.len());
        let mut keys = KeySet::builder();
        for (slot, &feed_idx) in order.iter().enumerate() {
            let rec = &feed.records[feed_idx];
            let locked = (rec.flags & APP_NOTE_FLAG_LOCKED) != 0;
            let display_title = if rec.title.is_empty() {
                words::UNTITLED_NOTE
            } else {
                rec.title
            };
            let subtitle = format_subtitle(rec, locked, feed.today_local_day);
            if rec.folder.is_empty() {
                keys.push_item(display_title, &[]);
            } else {
                keys.push_item(display_title, &[rec.folder]);
            }
            let token: Box<str> = Box::from(rec.token);
            by_token.insert(token.clone(), slot);
            entries.push(AppNoteEntry {
                token,
                title: Box::from(display_title),
                subtitle: subtitle.into_boxed_str(),
                locked,
            });
        }
        Ok(Self {
            default_folder: Box::from(feed.default_folder),
            entries,
            keys: keys.build(),
            by_token,
        })
    }

    fn clear_records_only(&self) -> Self {
        Self {
            default_folder: self.default_folder.clone(),
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            by_token: HashMap::new(),
        }
    }

    fn find(&self, token: &str) -> Option<&AppNoteEntry> {
        self.by_token
            .get(token)
            .and_then(|&slot| self.entries.get(slot))
    }
}

const fn browse_sort_key(
    rec: &AppNoteInput<'_>,
    feed_idx: usize,
) -> (u8, Reverse<i32>, Reverse<i32>, usize) {
    if rec.modified_local_day == NO_LOCAL_DAY {
        return (1, Reverse(0), Reverse(0), feed_idx);
    }
    let minute_key = if rec.modified_local_minute < MINUTES_PER_DAY {
        rec.modified_local_minute as i32
    } else {
        -1
    };
    (
        0,
        Reverse(rec.modified_local_day),
        Reverse(minute_key),
        feed_idx,
    )
}

fn push_sep_part(out: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push_str(" \u{00B7} ");
    }
    out.push_str(part);
}

fn format_subtitle(rec: &AppNoteInput<'_>, locked: bool, today: i32) -> String {
    let mut out = String::with_capacity(rec.folder.len() + 24);
    push_sep_part(&mut out, rec.folder);
    if rec.modified_local_day != NO_LOCAL_DAY {
        if !out.is_empty() {
            out.push_str(" \u{00B7} ");
        }
        push_age_words(
            rec.modified_local_day,
            rec.modified_local_minute,
            today,
            &mut out,
        );
    }
    if locked {
        push_sep_part(&mut out, words::LOCKED_SUFFIX);
    }
    out
}

fn validate_feed(feed: &AppNoteFeedInput<'_>) -> Result<(), Error> {
    if feed.records.len() > MAX_APP_NOTES {
        return Err(Error::InvalidArgument { what: "count" });
    }
    if feed.default_folder.len() > MAX_APP_NOTE_LIST_BYTES {
        return Err(Error::InvalidArgument {
            what: "default_folder",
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
    rec: &AppNoteInput<'a>,
    today_local_day: i32,
    seen_tokens: &mut HashSet<&'a str>,
) -> Result<(), Error> {
    if !is_personal_token(rec.token) || !seen_tokens.insert(rec.token) {
        return Err(Error::InvalidArgument {
            what: "record.token",
        });
    }
    if rec.title.len() > MAX_APP_NOTE_TEXT_BYTES {
        return Err(Error::InvalidArgument {
            what: "record.title",
        });
    }
    if rec.folder.len() > MAX_APP_NOTE_LIST_BYTES {
        return Err(Error::InvalidArgument {
            what: "record.folder",
        });
    }
    if rec.modified_local_day == NO_LOCAL_DAY {
        if rec.modified_local_minute != NO_LOCAL_MINUTE {
            return Err(Error::InvalidArgument {
                what: "record.modified_local_minute",
            });
        }
    } else {
        let distance = (i64::from(rec.modified_local_day) - i64::from(today_local_day)).abs();
        if distance > i64::from(MAX_DAY_DISTANCE) {
            return Err(Error::InvalidArgument {
                what: "record.modified_local_day",
            });
        }
        if rec.modified_local_minute >= MINUTES_PER_DAY
            && rec.modified_local_minute != NO_LOCAL_MINUTE
        {
            return Err(Error::InvalidArgument {
                what: "record.modified_local_minute",
            });
        }
    }
    if (rec.flags & !APP_NOTE_FLAG_LOCKED) != 0 {
        return Err(Error::InvalidArgument {
            what: "record.flags",
        });
    }
    Ok(())
}

impl PluginView for AppNotesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entries.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            for idx in 0..self.entries.len() {
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::APP_NOTES,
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
        search_keys(&self.keys, PluginId::APP_NOTES, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::AppNote,
            title: &entry.title,
            subtitle: &entry.subtitle,
            icon_key: if entry.locked {
                "app_notes.locked"
            } else {
                "app_notes.note"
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

/// Built-in OS notes search plugin (`PluginId::APP_NOTES`, `Scope::AppNotes`).
pub struct AppNotesPlugin {
    flag_enabled: bool,
    state: Arc<AppNotesState>,
    commands: Mutex<Option<Arc<CommandsPlugin>>>,
}

impl AppNotesPlugin {
    pub(crate) fn new(shared: Arc<Shared>, flag_enabled: bool) -> Self {
        Self {
            flag_enabled,
            state: Arc::new(AppNotesState::new(shared)),
            commands: Mutex::new(None),
        }
    }

    /// Creates the companion [`AppNotesTailPlugin`] sharing this plugin's state.
    #[must_use]
    pub(crate) fn tail_plugin(&self, create_flag_enabled: bool) -> AppNotesTailPlugin {
        AppNotesTailPlugin {
            flag_enabled: self.flag_enabled && create_flag_enabled,
            state: Arc::clone(&self.state),
        }
    }

    pub(crate) fn attach_commands(&self, commands: Arc<CommandsPlugin>) {
        let mut slot = lock(&self.commands);
        if self.flag_enabled {
            commands.set_app_notes_enabled(self.state.is_enabled());
        }
        *slot = Some(commands);
    }

    pub(crate) fn apply_settings(&self, values: &Table) {
        let enabled = values
            .get(APP_NOTES_ENABLED_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let was_enabled = self.state.enabled.swap(enabled, Ordering::AcqRel);
        let cmds = lock(&self.commands).clone();
        if let Some(cmds) = cmds {
            cmds.set_app_notes_enabled(enabled);
        }
        if was_enabled && !enabled {
            self.state.clear_view();
        } else if was_enabled != enabled {
            self.state.shared.mark_stale();
        }
    }

    /// Validates and replaces the entire RAM note feed (and default folder name).
    pub fn set(&self, feed: &AppNoteFeedInput<'_>) -> Result<(), Error> {
        let next = Arc::new(AppNotesView::build(feed)?);
        let count = next.entries.len();
        let _guard = lock(&self.state.view_lock);
        let prev = self.state.view.load();
        let unchanged_empty = prev.is_empty() && next.is_empty();
        self.state.view.store(next);
        debug!(count, "app_notes feed set");
        if !unchanged_empty {
            self.state.shared.mark_stale();
        }
        Ok(())
    }

    /// Drops both records and default folder from RAM; posts `ResultsStale` if non-empty.
    pub fn clear_view(&self) {
        self.state.clear_view();
    }

    /// Drops cached note records when entering `Scope::AppNoteCreate` while retaining
    /// `default_folder`.
    pub fn clear_records_only(&self) {
        let _guard = lock(&self.state.view_lock);
        let prev = self.state.view.load();
        if prev.entries.is_empty() {
            return;
        }
        self.state.view.store(Arc::new(prev.clear_records_only()));
        self.state.shared.mark_stale();
    }

    /// True when at least one note record is cached in RAM.
    #[must_use]
    pub fn has_entries(&self) -> bool {
        !self.state.view.load().entries.is_empty()
    }
}

impl Plugin for AppNotesPlugin {
    fn id(&self) -> u16 {
        PluginId::APP_NOTES
    }

    fn name(&self) -> &'static str {
        "app_notes"
    }

    fn learns(&self) -> bool {
        false
    }

    fn scope(&self) -> Scope {
        Scope::AppNotes
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::AppNotes
            && self.flag_enabled
            && self.state.is_enabled()
            && !self.state.view.load().entries.is_empty()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.state.view_arc() as Arc<dyn PluginView>
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&APP_NOTES_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == APP_NOTES_SCHEMA.section
        {
            self.apply_settings(values);
        }
        Ok(Reply::None)
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || !self.state.is_enabled() {
            return Err(Error::NotFound { what: "app_note" });
        }
        let view = self.state.view.load();
        let entry = view
            .find(stable_id)
            .ok_or(Error::NotFound { what: "app_note" })?;
        match pick {
            Pick::Primary => Ok(Action::ShowAppNote(entry.token.as_ref().to_owned())),
            Pick::Alternate => Ok(Action::CopyText(entry.title.as_ref().to_owned())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(&NOTE_ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&NOTE_ACTIONS, out);
    }

    fn scope_left(&self, scope: Scope) {
        if matches!(scope, Scope::AppNotes | Scope::AppNoteCreate) {
            self.clear_view();
        }
    }
}

/// Tail plugin appending `Create Apple Note “<text>”` (or `Create Note “<text>”` on Windows)
/// to `Scope::AppNotes` and serving as the sole row in `Scope::AppNoteCreate` whenever typed text
/// is non-empty.
pub struct AppNotesTailPlugin {
    flag_enabled: bool,
    state: Arc<AppNotesState>,
}

struct AppNotesTailView {
    view: Arc<AppNotesView>,
}

impl PluginView for AppNotesTailView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.raw.trim().is_empty() {
            return;
        }
        out.push(Hit {
            plugin: PluginId::APP_NOTES_TAIL,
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
        let cut = truncate_utf8(trimmed, MAX_APP_NOTE_TEXT_BYTES);
        if cut.is_empty() {
            return None;
        }
        scratch.title.clear();
        scratch.title.push_str(words::CREATE_PREFIX);
        scratch.title.push_str(cut);
        scratch.title.push_str(words::CREATE_SUFFIX);
        scratch.arg.clear();
        scratch.arg.push_str(cut);
        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &self.view.default_folder,
            icon_key: "app_notes.create",
            accessory: "",
            stable_id: CREATE_STABLE_ID,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }
}

impl Plugin for AppNotesTailPlugin {
    fn id(&self) -> u16 {
        PluginId::APP_NOTES_TAIL
    }

    fn name(&self) -> &'static str {
        "app_notes_tail"
    }

    fn tail(&self) -> bool {
        true
    }

    fn learns(&self) -> bool {
        false
    }

    fn scope(&self) -> Scope {
        Scope::AppNoteCreate
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::AppNotes | Scope::AppNoteCreate)
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        self.flag_enabled
            && matches!(scope, Scope::AppNotes | Scope::AppNoteCreate)
            && self.state.is_enabled()
            && !folded.is_empty()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(AppNotesTailView {
            view: self.state.view_arc(),
        })
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || !self.state.is_enabled() || stable_id != CREATE_STABLE_ID {
            return Err(Error::NotFound {
                what: "app_notes_tail",
            });
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let cut = truncate_utf8(arg.trim(), MAX_APP_NOTE_TEXT_BYTES);
        if cut.is_empty() {
            return Err(Error::InvalidArgument { what: "arg" });
        }
        Ok(Action::CreateAppNote(cut.to_owned()))
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(&CREATE_ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&CREATE_ACTIONS, out);
    }

    fn scope_left(&self, scope: Scope) {
        if matches!(scope, Scope::AppNotes | Scope::AppNoteCreate) {
            self.state.clear_view();
        }
    }
}
