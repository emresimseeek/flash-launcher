//! The fallback rows: the `Use "x" with…` section that ends every root list. Each row hands the
//! whole typed text to a target: the files scope, the clipboard scope, or a quicklink whose
//! template takes the text.
//!
//! The rows never compete with ranked hits ([`Plugin::tail`]): they follow the Results and Files
//! parts of every root block at offset 0, in the order `[fallbacks]` gives them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwap;
use flash_plugin_protocol::commands::{CommandMode, is_valid_command_id, split_plugin_command};
use flash_plugin_protocol::manifest::id_ok;
use flash_search::{Hit, NO_KEY, Query, Sink, Tier, fold};

use crate::abi::SettingKind;
use crate::abi::{Pick, PluginId, PluginState, QUICKLINK_OPENS_IN_FLASH, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::commands::{self, CommandsPlugin, CommandsView};
use crate::plugins::external::ExternalPlugins;
use crate::plugins::external::entries::InstalledView;
use crate::plugins::quicklinks::{QuicklinksPlugin, QuicklinksView};
use crate::plugins::user_items::parse_id;
use crate::root::RootRulesHolder;
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};
use crate::settings::{
    ItemRefs, MAX_HIDDEN, Schema, SettingDescriptor, SyncRule, Table, Value, check_key_list,
    string_list,
};
use crate::text_input::TextInputHolder;

/// Most fallback rows one block shows: one screen and a half of the launcher.
pub const MAX_FALLBACK_ROWS: usize = 12;
/// Most entries each `[fallbacks]` list holds, the cap `[home] hidden` uses: a user may keep
/// thousands of `{query}` quicklinks, so the eligible set can be long.
pub const MAX_FALLBACK_KEYS: usize = MAX_HIDDEN;

/// The item key of the files scope's entry.
pub const SEARCH_FILES: &str = "commands:files.search";
/// The item key of the clipboard scope's entry.
pub const CLIPBOARD_HISTORY: &str = "commands:clipboard.history";
/// The item key of the Add Reminder fallback entry.
pub const ADD_REMINDER: &str = "commands:reminders.add";
/// The item key of the Create Apple Note / Create Note fallback entry.
pub const ADD_APP_NOTE: &str = "commands:app_notes.create";

const QUICKLINK_PREFIX: &str = "quicklinks:";
const PLUGIN_PREFIX: &str = "plugins:";

// What the footer and the action list say Enter does on a quicklink row.
const OPEN_LINK: &str = "Open Link";

// One entry per row: Enter, named like the target's own footer. Pins, aliases and hotkeys are
// refused by the core's rules for a plugin that does not learn and is not pinnable.
const TABLE: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    OPEN_LINK,
    OPEN_LINK,
))];

/// The plugin's `[fallbacks]` section.
pub const FALLBACKS_SCHEMA: Schema = Schema {
    section: "fallbacks",
    settings: &[
        SettingDescriptor {
            key: "order",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Fallback entries shown first, in this order, as item keys.",
            check: Some(check_list),
            sync: SyncRule::Sync {
                refs: ItemRefs::ListValues,
            },
        },
        SettingDescriptor {
            key: "hidden",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Fallback entries never shown, as item keys.",
            check: Some(check_list),
            sync: SyncRule::Sync {
                refs: ItemRefs::ListValues,
            },
        },
    ],
    check: None,
};

// An entry is one of the two commands or a quicklink in its canonical spelling; a key naming a
// quicklink that is gone or takes no text is accepted and ignored, so a removal elsewhere never
// makes the file invalid.
fn check_list(value: &Value) -> Result<(), &'static str> {
    check_key_list(
        value,
        MAX_FALLBACK_KEYS,
        "at most 500 fallback entries",
        is_fallback_key,
        "an entry is not a fallback item key",
    )
}

pub(crate) fn is_fallback_key(key: &str) -> bool {
    key == SEARCH_FILES
        || key == CLIPBOARD_HISTORY
        || key == ADD_REMINDER
        || key == ADD_APP_NOTE
        || key
            .strip_prefix(QUICKLINK_PREFIX)
            .and_then(parse_id)
            .is_some()
        || key.strip_prefix(PLUGIN_PREFIX).is_some_and(|rest| {
            let (plugin, cmd) = split_plugin_command(rest);
            id_ok(plugin) && cmd.is_some_and(is_valid_command_id)
        })
}

/// The keys `[fallbacks] order` and `hidden` name in a settings table, in file order.
#[must_use]
pub fn lists_of(values: &Table) -> (Vec<&str>, Vec<&str>) {
    (string_list(values, "order"), string_list(values, "hidden"))
}

/// One entry of the fallback list.
#[derive(Debug, Clone)]
pub struct FallbackEntry {
    /// The target's item key, which is also the row's stable id.
    pub item_key: Box<str>,
    /// What the row shows.
    pub title: Box<str>,
    /// `Command` or `Quicklink`, so both apps' kind labels and icons apply unchanged.
    pub kind: RecordKind,
    /// The target's own icon key.
    pub icon_key: Box<str>,
    /// True for an entry `[fallbacks] hidden` keeps out of the rows.
    pub hidden: bool,
    // The folded one-word name of a quicklink: a query whose first word is it means the keyword
    // row, which already leads, so the fallback row is left out.
    single_word: Option<Box<str>>,
    // The words the action list and the footer show for Enter.
    verb: &'static str,
}

/// The resolved list of one settings state and one quicklinks view: the shown entries in shown
/// order, then the hidden ones in default order.
pub struct FallbacksView {
    entries: Vec<FallbackEntry>,
    shown: usize,
    // The quicklinks view this was built from; another one means a quicklink changed.
    source: Arc<QuicklinksView>,
    // The commands view this was built from; another one means optional lookup commands toggled.
    commands_view: Option<Arc<CommandsView>>,
    external_view: Option<Arc<InstalledView>>,
    root_rules: Option<Arc<RootRulesHolder>>,
}

#[derive(Debug, Clone, Copy)]
struct FallbackPresence {
    reminders: bool,
    app_note_create: bool,
}

impl FallbacksView {
    fn build(
        source: Arc<QuicklinksView>,
        commands_view: Option<Arc<CommandsView>>,
        external_view: Option<Arc<InstalledView>>,
        presence: FallbackPresence,
        order: &[Box<str>],
        hidden: &[Box<str>],
        root_rules: Option<Arc<RootRulesHolder>>,
    ) -> Self {
        let eligible = Self::eligible(&source, external_view.as_deref(), presence);
        let keys: Vec<&str> = eligible.iter().map(|e| &*e.item_key).collect();
        let order: Vec<&str> = order.iter().map(|k| &**k).collect();
        let hidden: Vec<&str> = hidden.iter().map(|k| &**k).collect();
        let (sequence, shown) = arrange(&keys, &order, &hidden);
        let mut slots: Vec<Option<FallbackEntry>> = eligible.into_iter().map(Some).collect();
        let entries = sequence
            .into_iter()
            .enumerate()
            .filter_map(|(at, i)| {
                slots[i].take().map(|mut e| {
                    e.hidden = at >= shown;
                    e
                })
            })
            .collect();
        FallbacksView {
            entries,
            shown,
            source,
            commands_view,
            external_view,
            root_rules,
        }
    }

    /// Every target a fallback row can have, in default order: Search Files, Clipboard History,
    /// optionally Translate and Define Word, each quicklink that takes the typed text, then
    /// optionally Add Reminder, Create Apple Note / Create Note, and fallback plugin commands.
    fn eligible(
        source: &QuicklinksView,
        external_view: Option<&InstalledView>,
        presence: FallbackPresence,
    ) -> Vec<FallbackEntry> {
        let mut eligible: Vec<FallbackEntry> = Vec::new();
        let command_entry = |key: &str,
                             stable_id: &str,
                             fallback_title: &'static str,
                             fallback_verb: &'static str| {
            let command = commands::commands()
                .iter()
                .find(|c| c.stable_id == stable_id);
            FallbackEntry {
                item_key: key.into(),
                title: command.map_or(fallback_title, |c| c.title).into(),
                kind: RecordKind::Command,
                icon_key: stable_id.into(),
                hidden: false,
                single_word: None,
                verb: command.map_or(fallback_verb, |c| c.verb),
            }
        };
        eligible.push(command_entry(
            SEARCH_FILES,
            "files.search",
            "Search Files",
            "Search Files",
        ));
        eligible.push(command_entry(
            CLIPBOARD_HISTORY,
            "clipboard.history",
            "Clipboard History",
            "Open Clipboard History",
        ));
        for link in source.query_links() {
            let folded = fold(&link.name);
            eligible.push(FallbackEntry {
                item_key: format!("{QUICKLINK_PREFIX}{}", link.id).into(),
                title: link.name.as_str().into(),
                kind: RecordKind::Quicklink,
                icon_key: "".into(),
                hidden: false,
                single_word: (!folded.is_empty() && !folded.contains(' '))
                    .then(|| folded.into_boxed_str()),
                verb: OPEN_LINK,
            });
        }
        if presence.reminders {
            eligible.push(command_entry(
                ADD_REMINDER,
                "reminders.add",
                "Add Reminder",
                "Add Reminder",
            ));
        }
        if presence.app_note_create && !cfg!(target_os = "linux") {
            let fallback_title = if cfg!(target_os = "macos") {
                "Create Apple Note"
            } else {
                "Create Note"
            };
            eligible.push(command_entry(
                ADD_APP_NOTE,
                "app_notes.create",
                fallback_title,
                "Create Note",
            ));
        }
        if let Some(ext) = external_view {
            for cmd in ext.command_rows() {
                if cmd.fallback && cmd.state == PluginState::Ready {
                    eligible.push(FallbackEntry {
                        item_key: format!("{PLUGIN_PREFIX}{}", cmd.stable_id).into(),
                        title: cmd.title.as_str().into(),
                        kind: RecordKind::Plugin,
                        icon_key: cmd.plugin_id.as_str().into(),
                        hidden: false,
                        single_word: None,
                        verb: if cmd.mode == CommandMode::NoView {
                            "Run Command"
                        } else {
                            "Open"
                        },
                    });
                }
            }
        }
        eligible
    }

    /// Every eligible entry once: the shown ones in shown order, then the hidden ones.
    #[must_use]
    pub fn entries(&self) -> &[FallbackEntry] {
        &self.entries
    }
}

/// The places of `keys` (every eligible entry, in default order) under the lists `order` and
/// `hidden`: the shown ones in shown order, then the hidden ones in default order, and how many
/// are shown. An explicit order wins over hidden; the rest keep the default order.
fn arrange(keys: &[&str], order: &[&str], hidden: &[&str]) -> (Vec<usize>, usize) {
    let index: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let mut placed = vec![false; keys.len()];
    let mut sequence: Vec<usize> = Vec::with_capacity(keys.len());
    for key in order {
        if let Some(&i) = index.get(key)
            && !placed[i]
        {
            placed[i] = true;
            sequence.push(i);
        }
    }
    let hidden: HashSet<&str> = hidden.iter().copied().collect();
    for (i, key) in keys.iter().enumerate() {
        if !placed[i] && !hidden.contains(key) {
            placed[i] = true;
            sequence.push(i);
        }
    }
    let shown = sequence.len();
    sequence.extend((0..keys.len()).filter(|&i| !placed[i]));
    (sequence, shown)
}

/// What one edit of the fallback list does to its entry (`flash_fallback_edit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackEdit {
    /// To this index of the shown list, counted without the entry itself (so one up is its index
    /// minus one); at or past the end appends.
    Move(u32),
    /// Out of `[fallbacks] order` and into `hidden`.
    Remove,
    /// Out of `hidden`, so the entry comes back at its default place.
    Add,
}

impl FallbackEdit {
    /// The list a first write of this edit may add to the file.
    pub(crate) fn first_list(self) -> &'static str {
        match self {
            Self::Move(_) => "order",
            Self::Remove | Self::Add => "hidden",
        }
    }
}

/// The `[fallbacks]` lists an edit writes; `None` keeps that list as it is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ListsEdit<'a> {
    pub(crate) order: Option<Vec<&'a str>>,
    pub(crate) hidden: Option<Vec<&'a str>>,
}

/// The lists after `edit` of `key`, from `keys` (every eligible entry, in default order) and the
/// lists `order` and `hidden` as they are. A key no entry has is `NotFound`.
pub(crate) fn edited_lists<'a>(
    keys: &[&'a str],
    order: &[&'a str],
    hidden: &[&'a str],
    key: &'a str,
    edit: FallbackEdit,
) -> Result<ListsEdit<'a>, Error> {
    if !keys.contains(&key) {
        return Err(Error::NotFound { what: "fallback" });
    }
    match edit {
        FallbackEdit::Move(position) => moved(keys, order, hidden, key, position),
        FallbackEdit::Remove => removed(keys, order, hidden, key),
        FallbackEdit::Add => Ok(ListsEdit {
            order: None,
            hidden: hidden
                .contains(&key)
                .then(|| hidden.iter().copied().filter(|k| *k != key).collect()),
        }),
    }
}

// The shown list with `key` at `position`, kept as the shortest order that shows it. An entry that
// is not shown has no place to move from.
fn moved<'a>(
    keys: &[&'a str],
    order: &[&'a str],
    hidden: &[&'a str],
    key: &'a str,
    position: u32,
) -> Result<ListsEdit<'a>, Error> {
    let (sequence, shown) = arrange(keys, order, hidden);
    let mut next: Vec<&'a str> = sequence[..shown]
        .iter()
        .map(|&i| keys[i])
        .filter(|k| *k != key)
        .collect();
    if next.len() == shown {
        return Err(Error::NotFound {
            what: "shown fallback",
        });
    }
    let at = usize::try_from(position).map_or(next.len(), |p| p.min(next.len()));
    next.insert(at, key);
    let order_next = shortest_order(keys, &next, hidden);
    Ok(ListsEdit {
        order: (order_next != order).then_some(order_next),
        hidden: None,
    })
}

// Out of the order and into hidden. At the cap the hidden keys no entry has leave first, in the
// same write, since they keep nothing out of the rows; still full is `InvalidArgument`.
fn removed<'a>(
    keys: &[&'a str],
    order: &[&'a str],
    hidden: &[&'a str],
    key: &'a str,
) -> Result<ListsEdit<'a>, Error> {
    let order_next = order
        .contains(&key)
        .then(|| order.iter().copied().filter(|k| *k != key).collect());
    if hidden.contains(&key) {
        return Ok(ListsEdit {
            order: order_next,
            hidden: None,
        });
    }
    let mut hidden_next = hidden.to_vec();
    if hidden_next.len() >= MAX_FALLBACK_KEYS {
        hidden_next.retain(|k| keys.contains(k));
    }
    if hidden_next.len() >= MAX_FALLBACK_KEYS {
        return Err(Error::InvalidArgument {
            what: "at most 500 fallback entries",
        });
    }
    hidden_next.push(key);
    Ok(ListsEdit {
        order: order_next,
        hidden: Some(hidden_next),
    })
}

/// The shortest `order` that shows `shown` (every shown entry, in shown order): its longest tail
/// that already follows the default order of `keys` and holds no entry `hidden` names is left to
/// the default order, so a long list of quicklinks never fills the list's cap.
fn shortest_order<'a>(keys: &[&str], shown: &[&'a str], hidden: &[&str]) -> Vec<&'a str> {
    let rank: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let mut start = shown.len();
    while let Some(&key) = start.checked_sub(1).and_then(|i| shown.get(i)) {
        let follows = shown
            .get(start)
            .is_none_or(|next| rank.get(key) < rank.get(next));
        if !follows || hidden.contains(&key) {
            break;
        }
        start -= 1;
    }
    shown[..start].to_vec()
}

impl PluginView for FallbacksView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let first = q.folded.atoms().next();
        let keyword = q.boosts.keyword();
        let rules = self.root_rules.as_ref().map(|h| h.load());
        let mut pushed = 0;
        for (slot, entry) in (0_u32..).zip(&self.entries[..self.shown]) {
            if pushed == MAX_FALLBACK_ROWS {
                break;
            }
            // The quicklink the query names by alias always has its row in Results; the one named
            // by single-word name has its row in Results only while Quicklinks answers in root and
            // that quicklink is not disabled. A command an alias names keeps its row: its own row
            // takes no text.
            let quicklink_shown_by_name = rules
                .as_ref()
                .is_none_or(|r| !r.quicklinks_off() && !r.is_disabled(&entry.item_key));
            let named = (Some(slot) == keyword && entry.kind == RecordKind::Quicklink)
                || (quicklink_shown_by_name
                    && entry
                        .single_word
                        .as_deref()
                        .is_some_and(|w| Some(w) == first));
            if named {
                continue;
            }
            out.push(Hit {
                tier: Tier::Pinned,
                // Falling in list order, so the sink's total order is the configured order.
                score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                title_len: 0,
                key: "",
                plugin: PluginId::FALLBACKS,
                slot,
                key_index: NO_KEY,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            pushed += 1;
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        scratch.arg.push_str(input.raw.trim());
        let scratch: &'a RowScratch = scratch;
        Some(Row {
            kind: entry.kind,
            title: &entry.title,
            subtitle: "",
            icon_key: &entry.icon_key,
            accessory: "",
            stable_id: &entry.item_key,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        let at = self.entries[..self.shown]
            .iter()
            .position(|e| &*e.item_key == stable_id)?;
        u32::try_from(at).ok()
    }
}

// The settings lists, kept as owned keys so a rebuild after a quicklink change needs no table.
#[derive(Default)]
struct Lists {
    order: Vec<Box<str>>,
    hidden: Vec<Box<str>>,
}

/// The fallbacks view for [`Scope::Text`]: hands the trimmed text input (up to 1024 bytes) to
/// every shown fallback target without applying root keyword-exclusion rules.
struct TextFallbacksView {
    base: Arc<FallbacksView>,
    arg: Option<Arc<str>>,
}

impl PluginView for TextFallbacksView {
    fn search<'v>(&'v self, _q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.arg.is_none() {
            return;
        }
        for (slot, _entry) in (0_u32..)
            .zip(&self.base.entries[..self.base.shown])
            .take(MAX_FALLBACK_ROWS)
        {
            out.push(Hit {
                tier: Tier::Pinned,
                score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                title_len: 0,
                key: "",
                plugin: PluginId::FALLBACKS,
                slot,
                key_index: NO_KEY,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let arg = self.arg.as_deref()?;
        let entry = self.base.entries.get(hit.slot as usize)?;
        scratch.arg.push_str(arg);
        let scratch: &'a RowScratch = scratch;
        Some(Row {
            kind: entry.kind,
            title: &entry.title,
            subtitle: "",
            icon_key: &entry.icon_key,
            accessory: "",
            stable_id: &entry.item_key,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.base.slot_of(stable_id)
    }
}

/// The fallbacks plugin. It is always registered, so its settings, its list and its activation
/// work on every core; its rows reach root and text blocks only when the core was created with
/// them on.
pub struct FallbacksPlugin {
    quicklinks: Arc<QuicklinksPlugin>,
    text_input: Arc<TextInputHolder>,
    rows_on: bool,
    lists: Mutex<Lists>,
    commands: OnceLock<Arc<CommandsPlugin>>,
    external: OnceLock<Arc<ExternalPlugins>>,
    root_rules: OnceLock<Arc<RootRulesHolder>>,
    // Rebuilt when the settings change, and on the first read after a quicklink or commands change.
    current: ArcSwap<FallbacksView>,
}

impl FallbacksPlugin {
    /// The plugin over the quicklinks plugin's live view; `rows_on` lets its rows into root and
    /// text blocks.
    #[must_use]
    pub fn new(quicklinks: Arc<QuicklinksPlugin>, rows_on: bool) -> Self {
        Self::with_text_input(quicklinks, Arc::new(TextInputHolder::new()), rows_on)
    }

    /// The plugin wired to the core's shared text input holder for text-scope fallbacks.
    #[must_use]
    pub fn with_text_input(
        quicklinks: Arc<QuicklinksPlugin>,
        text_input: Arc<TextInputHolder>,
        rows_on: bool,
    ) -> Self {
        let source = quicklinks.snapshot();
        Self {
            quicklinks,
            text_input,
            rows_on,
            lists: Mutex::new(Lists::default()),
            commands: OnceLock::new(),
            external: OnceLock::new(),
            root_rules: OnceLock::new(),
            current: ArcSwap::from_pointee(FallbacksView::build(
                source,
                None,
                None,
                FallbackPresence {
                    reminders: false,
                    app_note_create: false,
                },
                &[],
                &[],
                None,
            )),
        }
    }

    /// Wires the core's commands plugin so fallback eligibility tracks `[translate] enabled`.
    pub(crate) fn attach_commands(&self, commands: Arc<CommandsPlugin>) {
        let _ = self.commands.set(commands);
        self.rebuild_now();
    }

    /// Wires the core's external plugins so fallback plugin commands (`fallback: true`) appear.
    pub(crate) fn attach_external(&self, external: Arc<ExternalPlugins>) {
        let _ = self.external.set(external);
        self.rebuild_now();
    }

    /// Wires the core's root rules so the tail knows when Quicklinks is off or disabled.
    pub(crate) fn attach_root_rules(&self, rules: Arc<RootRulesHolder>) {
        let _ = self.root_rules.set(rules);
        self.rebuild_now();
    }

    fn reminders_present(&self) -> bool {
        self.commands.get().is_some_and(|c| c.reminders_present())
    }

    fn app_note_create_present(&self) -> bool {
        self.commands
            .get()
            .is_some_and(|c| c.app_note_create_present())
    }

    fn presence(&self) -> FallbackPresence {
        FallbackPresence {
            reminders: self.reminders_present(),
            app_note_create: self.app_note_create_present(),
        }
    }

    fn current_commands_view(&self) -> Option<Arc<CommandsView>> {
        self.commands.get().map(|c| c.current_view())
    }

    fn current_external_view(&self) -> Option<Arc<InstalledView>> {
        self.external.get().map(|e| e.view())
    }

    fn rebuild_now(&self) {
        let lists = crate::sync::lock(&self.lists);
        let view = FallbacksView::build(
            self.quicklinks.snapshot(),
            self.current_commands_view(),
            self.current_external_view(),
            self.presence(),
            &lists.order,
            &lists.hidden,
            self.root_rules.get().cloned(),
        );
        self.current.store(Arc::new(view));
    }

    /// Takes the effective `[fallbacks]` lists, at start and on every change of the section.
    pub(crate) fn apply_settings(&self, values: &Table) {
        let (order, hidden) = lists_of(values);
        let mut lists = crate::sync::lock(&self.lists);
        lists.order = order.into_iter().map(Box::from).collect();
        lists.hidden = hidden.into_iter().map(Box::from).collect();
        let view = FallbacksView::build(
            self.quicklinks.snapshot(),
            self.current_commands_view(),
            self.current_external_view(),
            self.presence(),
            &lists.order,
            &lists.hidden,
            self.root_rules.get().cloned(),
        );
        self.current.store(Arc::new(view));
    }

    fn opt_ptr_eq<T>(cached: Option<&Arc<T>>, live: Option<&Arc<T>>) -> bool {
        match (cached, live) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// The view for the quicklinks, commands, and plugins as they are now. A rebuild happens only
    /// after a change, never per key.
    #[must_use]
    pub fn snapshot(&self) -> Arc<FallbacksView> {
        let view = self.current.load_full();
        let source = self.quicklinks.snapshot();
        let cmd_view = self.current_commands_view();
        let ext_view = self.current_external_view();
        if Arc::ptr_eq(&view.source, &source)
            && Self::opt_ptr_eq(view.commands_view.as_ref(), cmd_view.as_ref())
            && Self::opt_ptr_eq(view.external_view.as_ref(), ext_view.as_ref())
        {
            return view;
        }
        let lists = crate::sync::lock(&self.lists);
        let view = self.current.load_full();
        let source = self.quicklinks.snapshot();
        let cmd_view = self.current_commands_view();
        let ext_view = self.current_external_view();
        if Arc::ptr_eq(&view.source, &source)
            && Self::opt_ptr_eq(view.commands_view.as_ref(), cmd_view.as_ref())
            && Self::opt_ptr_eq(view.external_view.as_ref(), ext_view.as_ref())
        {
            return view;
        }
        let rebuilt = Arc::new(FallbacksView::build(
            source,
            cmd_view,
            ext_view,
            self.presence(),
            &lists.order,
            &lists.hidden,
            self.root_rules.get().cloned(),
        ));
        self.current.store(Arc::clone(&rebuilt));
        rebuilt
    }

    /// Every eligible entry's key in default order, for the quicklinks, commands, and plugins as
    /// they are now.
    pub(crate) fn default_keys(&self) -> Vec<Box<str>> {
        let ext_view = self.current_external_view();
        FallbacksView::eligible(
            &self.quicklinks.snapshot(),
            ext_view.as_deref(),
            self.presence(),
        )
        .into_iter()
        .map(|e| e.item_key)
        .collect()
    }
}

impl Plugin for FallbacksPlugin {
    fn id(&self) -> u16 {
        PluginId::FALLBACKS
    }

    fn name(&self) -> &'static str {
        "fallbacks"
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.rows_on && matches!(scope, Scope::Root | Scope::Text)
    }

    fn runs_for(&self, scope: Scope, folded: &flash_search::FoldedQuery) -> bool {
        if !self.rows_on {
            return false;
        }
        match scope {
            Scope::Root => !folded.is_empty(),
            Scope::Text => self.text_input.has_fallback_arg(),
            _ => false,
        }
    }

    fn tail(&self) -> bool {
        true
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.snapshot() as Arc<dyn PluginView>
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::Text {
            let arg = self
                .text_input
                .snapshot()
                .and_then(|input| input.fallback_arg().map(Arc::<str>::from));
            return Arc::new(TextFallbacksView {
                base: self.snapshot(),
                arg,
            });
        }
        self.snapshot() as Arc<dyn PluginView>
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if matches!(
            pick,
            Pick::PlainText
                | Pick::PasteRtf
                | Pick::PasteHtml
                | Pick::PasteHtmlSource
                | Pick::PastePaths
                | Pick::ImageText
        ) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        // Both Primary and Alternate hand the text to the same target.
        let list = match stable_id {
            SEARCH_FILES => Some("files"),
            CLIPBOARD_HISTORY => Some("clipboard"),
            ADD_REMINDER if self.reminders_present() => Some("reminder_add"),
            ADD_APP_NOTE if self.app_note_create_present() => Some("app_note_create"),
            _ => None,
        };
        if let Some(list) = list {
            return Ok(Action::SearchList(format!("{list}\n{}", arg.trim())));
        }
        if let Some(rest) = stable_id.strip_prefix(PLUGIN_PREFIX) {
            let ext = self
                .external
                .get()
                .ok_or(Error::NotFound { what: "fallback" })?;
            return ext.activate_command_fallback(rest, arg.trim());
        }
        let id = stable_id
            .strip_prefix(QUICKLINK_PREFIX)
            .and_then(parse_id)
            .ok_or(Error::NotFound { what: "fallback" })?;
        // A quicklink removed, or edited to take no text, since the block was built opens nothing.
        let view = self.quicklinks.snapshot();
        let (template, open_with, opens_in, prefer_existing_tab) = view
            .fallback_entry(id)
            .ok_or(Error::NotFound { what: "fallback" })?;
        Ok(self.quicklinks.activate_entry(
            id,
            template,
            open_with,
            opens_in,
            prefer_existing_tab,
            arg.trim(),
            pick,
        ))
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&FALLBACKS_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        let PluginEvent::SettingsChanged { section, values } = event else {
            return Ok(Reply::None);
        };
        if *section != FALLBACKS_SCHEMA.section {
            return Ok(Reply::None);
        }
        self.apply_settings(values);
        Ok(Reply::Changed)
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        let _ = place;
        let view = self.current.load();
        let verb = view
            .entries
            .iter()
            .find(|e| &*e.item_key == stable_id)
            .map_or(OPEN_LINK, |e| e.verb);
        out.push(RowAction::activate(Pick::Primary, ENTER, verb, verb));
        if self.quicklinks.web_panel_enabled()
            && let Some(id) = stable_id.strip_prefix(QUICKLINK_PREFIX).and_then(parse_id)
            && let Some((template, open_with, opens_in, _)) =
                self.quicklinks.snapshot().fallback_entry(id)
            && open_with.is_empty()
            && crate::plugins::quicklinks::is_panel_template(template)
        {
            let alt = if opens_in == QUICKLINK_OPENS_IN_FLASH {
                "Open in Browser"
            } else {
                "Open in Flash"
            };
            out.push(RowAction::activate(
                Pick::Alternate,
                PRIMARY_ENTER,
                alt,
                alt,
            ));
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&TABLE, out);
        if self.quicklinks.web_panel_enabled() {
            out.push(PRIMARY_ENTER);
        }
    }
}
