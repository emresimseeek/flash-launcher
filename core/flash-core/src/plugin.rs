//! The plugin contract. Every feature, built-in or later external, is a
//! plugin; the built-ins are simply the first ones.
//!
//! Rules every plugin obeys:
//! - It never touches the OS: it returns an [`Action`] and the app does the work.
//! - `search` allocates nothing per item (one buffer per ~2048-key chunk at most).
//! - `search` checks `out.cancelled()` at least once per chunk and returns when it is true.
//! - `search` never logs the query or item text.

use std::sync::Arc;
use std::time::Duration;

use flash_search::{FoldedQuery, Hit, Key, Query, Sink, Tier};

use crate::abi::{ExpandMode, Pick, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugins::apps::AppRecord;
use crate::plugins::clipboard::ClipItem;
use crate::row_actions::{ActionsOut, DEFAULT_ACTIONS, RowPlace, Shortcut, shortcuts_of};
use crate::settings::{Schema, Table};

/// How long a plugin may take per query. Slow plugins answer in a second block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// Answers from RAM within 30 ms; its rows go out in the first block.
    Fast,
    /// May take up to 100 ms (disk, large indexes); its rows replace the first block.
    Slow,
    /// Answers from RAM in the first block, then adds disk results in the second.
    FastThenSlow,
}

/// The time budget of one plugin in the fast phase: keeps first-block search interactive on every keystroke.
pub const FAST_BUDGET: Duration = Duration::from_millis(30);
/// The time budget of one plugin in the slow phase: bounds disk or external work per query.
pub const SLOW_BUDGET: Duration = Duration::from_millis(100);

impl Speed {
    /// True when the plugin has a second, slow phase, so its scope gets two blocks.
    #[must_use]
    pub fn has_slow_phase(self) -> bool {
        !matches!(self, Speed::Fast)
    }
}

/// An event the core routes to every plugin.
#[derive(Debug, Clone, Copy)]
pub enum PluginEvent<'a> {
    /// The app's full list of installed apps (start-up, re-scan).
    AppsSync(&'a [AppRecord]),
    /// Single installs and removals.
    AppsChanged {
        /// Added or updated apps, matched by stable id.
        added: &'a [AppRecord],
        /// Stable ids of removed apps.
        removed: &'a [&'a str],
    },
    /// The app saw a copy. The bytes are lent for the call only.
    ClipboardChanged(&'a ClipItem<'a>),
    /// The effective values of the plugin's own section changed; routed to the
    /// owning plugin only. Kinds and checks are already validated by the core.
    SettingsChanged {
        /// The section, as the plugin's `Schema` names it.
        section: &'static str,
        /// Every key of the section, defaults included.
        values: &'a Table,
    },
    /// One key the user typed, from the app's key-monitor thread. Only plugins
    /// whose [`Plugin::hears_keys`] is true get it, in registry order, and the first one that
    /// answers [`Reply::Expand`] decides that key.
    KeyTyped(Key),
}

/// A plugin's answer to an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Nothing visible changed.
    None,
    /// Search results may be stale; the core tells the app to re-search.
    Changed,
    /// The key completed a trigger: the app erases and inserts; only for `KeyTyped`.
    Expand(Expansion),
    /// The key completed a template snippet trigger: the app erases `erase` chars, renders `text`
    /// off the key thread, and inserts it; only for `KeyTyped`.
    ExpandTemplate {
        /// Chars to delete before the caret, in Unicode scalars.
        erase: u32,
        /// The unrendered template text, pinned until the next key.
        text: Arc<str>,
    },
    /// Like [`Reply::Expand`], then the app re-inserts the delimiter char that triggered it.
    ExpandThenKey(Expansion),
    /// Like [`Reply::ExpandTemplate`], then the app re-inserts the delimiter char that triggered it.
    ExpandTemplateThenKey {
        /// Chars to delete before the caret, in Unicode scalars.
        erase: u32,
        /// The unrendered template text, pinned until the next key.
        text: Arc<str>,
    },
    /// The key completed a snippet with `{argument}` placeholders: the app opens the arguments
    /// prompt for `snippet_id` without erasing yet, then erases `erase` chars and inserts on Enter.
    ExpandArguments {
        /// Chars to delete before the caret once confirmed, in Unicode scalars.
        erase: u32,
        /// Stable id of the snippet (decimal id string), pinned until the next key.
        snippet_id: Arc<str>,
    },
    /// Like [`Reply::ExpandArguments`], then re-inserts the delimiter char that triggered it.
    ExpandArgumentsThenKey {
        /// Chars to delete before the caret once confirmed, in Unicode scalars.
        erase: u32,
        /// Stable id of the snippet (decimal id string), pinned until the next key.
        snippet_id: Arc<str>,
    },
}

/// An expansion decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    /// Chars to delete before the caret, in Unicode scalars.
    pub erase: u32,
    /// The plain text to insert. The plugin keeps this same `Arc` until the next key, so a bridge
    /// may lend its bytes to the app until then.
    pub text: Arc<str>,
    /// How the app inserts it; never [`ExpandMode::None`].
    pub mode: ExpandMode,
}

/// What a row may borrow besides its view: the query of the block being built.
#[derive(Debug, Clone, Copy)]
pub struct RowInput<'a> {
    /// The text exactly as typed.
    pub raw: &'a str,
    /// The folded query.
    pub folded: &'a FoldedQuery,
    /// The query number of the block being built, so query-pinned rows stay identical across
    /// the fast and slow blocks of one search.
    pub query_no: u64,
}

/// Reused text buffers for rows whose text depends on the query. The search thread owns
/// one and clears it before every row, so such rows allocate nothing once warm.
#[derive(Debug, Default)]
pub struct RowScratch {
    /// Main text.
    pub title: String,
    /// Second line.
    pub subtitle: String,
    /// Right-side hint.
    pub accessory: String,
    /// The activation argument.
    pub arg: String,
    /// The stable id, for rows whose id is not stored in the view (disk rows).
    pub stable_id: String,
    /// The icon key, for rows whose icon key is not stored in the view (disk rows).
    pub icon_key: String,
}

impl RowScratch {
    /// Empties every buffer and keeps its capacity.
    pub fn clear(&mut self) {
        self.title.clear();
        self.subtitle.clear();
        self.accessory.clear();
        self.arg.clear();
        self.stable_id.clear();
        self.icon_key.clear();
    }
}

/// What a result row shows, borrowed from the plugin's view or its row scratch.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    /// What the row is.
    pub kind: RecordKind,
    /// Main text (highlighted when `title_is_key`).
    pub title: &'a str,
    /// Second line.
    pub subtitle: &'a str,
    /// Key of the icon in the app's own cache.
    pub icon_key: &'a str,
    /// Right-side hint.
    pub accessory: &'a str,
    /// The item's id within the plugin; the item key is `"<plugin name>:<stable_id>"`.
    pub stable_id: &'a str,
    /// True when the hit's key is the title's own key, so ranges describe visible text.
    pub title_is_key: bool,
    /// What `activate` receives back when this row is picked; `""` for most rows.
    pub arg: &'a str,
}

/// A search plugin.
pub trait Plugin: Send + Sync {
    /// The fixed `PluginId` stored in result records.
    fn id(&self) -> u16;
    /// The item-key prefix, for example `"apps"`.
    fn name(&self) -> &'static str;
    /// Its time budget class.
    fn speed(&self) -> Speed {
        Speed::Fast
    }
    /// Whether this plugin needs its slow phase on an empty browse query (for example, to lazily
    /// load its RAM mirror from disk on the first scope entry). Default `false`.
    fn slow_on_browse(&self) -> bool {
        false
    }
    /// The plugin's home scope.
    fn scope(&self) -> Scope {
        Scope::Root
    }
    /// Whether it answers in `scope`; by default only in its home scope. The files
    /// plugin answers in the root list and in its own scope.
    fn answers_in(&self, scope: Scope) -> bool {
        self.scope() == scope
    }
    /// Whether it takes part in this query at all; the core skips it in both phases and
    /// counts no block for it when false. Asked once per query, so it must be cheap.
    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        let _ = (scope, folded);
        true
    }
    /// Most rows it may hold in `scope`; the core caps it in the sink around its
    /// search. `None`, the default, is only the request's limit.
    fn row_cap(&self, scope: Scope) -> Option<usize> {
        let _ = scope;
        None
    }
    /// The weakest tier its hits may have in `scope`; the core sets it on the sink around its
    /// search, so weaker hits never enter and their passes are skipped. `None`, the default, takes
    /// every tier.
    fn min_tier(&self, scope: Scope) -> Option<Tier> {
        let _ = scope;
        None
    }
    /// True for a plugin whose rows end a block instead of competing for its places: the core
    /// leaves it out of the ranked phases and appends its rows, in the order it pushed them, to
    /// every block of the query at offset 0. Its view's `search` gets the query once, before the
    /// first block, with the first word's alias target in `q.boosts.keyword()` as its own slot.
    fn tail(&self) -> bool {
        false
    }
    /// A pinned snapshot of its data for one query; cheap (a reference-count bump).
    fn view(&self) -> Arc<dyn PluginView>;
    /// The view for query `query_no` in `scope`; `plugin` names the installed plugin a plugin
    /// scope searches and is empty in every other scope, `clip_kinds` narrows clipboard queries
    /// (0 means every kind), and `tag` is the folded tag filter for snippets/quicklinks scopes
    /// (empty means all items).
    fn view_in(
        &self,
        scope: Scope,
        plugin: &str,
        clip_kinds: u32,
        tag: &str,
        query_no: u64,
    ) -> Arc<dyn PluginView> {
        let _ = (scope, plugin, clip_kinds, tag, query_no);
        self.view()
    }
    /// The action for one of its items, picked by the user; `arg` is the picked row's `arg`,
    /// `""` for a hotkey launch.
    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error>;
    /// Whether picks teach ranking and whether aliases and hotkeys may name its items.
    /// A plugin whose items have no stable id says false.
    fn learns(&self) -> bool {
        true
    }
    /// Whether picking `stable_id` records query-to-item picks in addition to frecency.
    /// Plugins whose items must never be linked to typed queries answer false.
    fn learns_queries(&self, _stable_id: &str) -> bool {
        self.learns()
    }
    /// Whether aliases and hotkeys may target `stable_id`. Defaults to [`Self::learns`].
    fn allows_shortcut(&self, _stable_id: &str) -> bool {
        self.learns()
    }
    /// Whether firing an item by hotkey records a frecency use. Default `true`.
    fn learns_from_hotkeys(&self) -> bool {
        true
    }
    /// Its `[section]` in config.toml; `None` when it has no settings.
    fn settings(&self) -> Option<&'static Schema> {
        None
    }
    /// Display title for Settings > Search when this plugin is a toggleable root source.
    /// `None` for non-root plugins, tail plugins, and always-on root plugins (`apps`, `commands`).
    fn source_title(&self) -> Option<&'static str> {
        None
    }
    /// Whether this plugin's items may be targeted by `flash://item/...` links and offered
    /// `Copy Link` in the action list. Opt-in per plugin so sensitive or side-effectful scopes
    /// stay out unless explicitly approved.
    fn linkable(&self) -> bool {
        false
    }
    /// True when the plugin wants [`PluginEvent::KeyTyped`]. The core asks once, when it is
    /// created, so a key costs nothing for the plugins that say false.
    fn hears_keys(&self) -> bool {
        false
    }
    /// Reacts to an app event; the default ignores it.
    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        let _ = event;
        Ok(Reply::None)
    }
    /// Writes the action list of its item `stable_id` for a row at `place` into `out`, in display
    /// order. The first entry with footer words for each pick is what the footer names. The default
    /// offers only Open. Called on the app's thread for one row at a time: RAM only, no disk.
    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        let _ = (stable_id, place);
        out.extend(&DEFAULT_ACTIONS);
    }
    /// The action list of a row whose block gave it the argument `arg`: only plugin rows need it,
    /// because their argument names the reply the row came from.
    fn row_actions_at(&self, stable_id: &str, arg: &str, place: RowPlace, out: &mut ActionsOut) {
        let _ = arg;
        self.row_actions(stable_id, place, out);
    }
    /// Returns true when `stable_id` names a valid program key owned by this plugin, without
    /// mutating any state. Used by `Core::cancel_program` when no run is currently live.
    fn has_program(&self, stable_id: &str) -> bool {
        self.program(stable_id).is_some()
    }
    /// Returns the program specification to run when `flash_program_run` is called for `stable_id`.
    /// Only built-in plugins whose items map to fixed executables override this.
    fn program(&self, stable_id: &str) -> Option<flash_plugin_host::RunSpec> {
        let _ = stable_id;
        None
    }
    /// Called when `flash_program_run` could not start a program that `program()` prepared
    /// (concurrent limit reached, already running, or worker spawn failure), so the plugin can
    /// update or release any state reserved in `program()`.
    fn on_program_start_failed(&self, stable_id: &str, outcome: crate::abi::ProgramOutcome) {
        let _ = (stable_id, outcome);
    }
    /// Called on the runner worker thread when a program started for `stable_id` finishes, before
    /// `Event::ProgramDone` is posted. Returns optional status words carried on `ProgramDone`.
    fn on_program_done(
        &self,
        stable_id: &str,
        result: &flash_plugin_host::RunResult,
        duration_ms: u64,
    ) -> String {
        let _ = (stable_id, result, duration_ms);
        String::new()
    }
    /// Called when the app reports entering or refreshing `scope` (for plugins whose home scope
    /// matches). Runs on the caller's thread and touches RAM only; any I/O starts on a worker.
    fn scope_entered(&self, scope: Scope) {
        let _ = scope;
    }
    /// Called when the app reports leaving `scope` (for plugins whose home scope matches). Runs on
    /// the caller's thread and frees RAM-only scope state or stops a scoped run.
    fn scope_left(&self, scope: Scope) {
        let _ = scope;
    }
    /// Pushes every shortcut its [`Plugin::row_actions`] can list, read from the same tables, so
    /// the hotkey recorders can refuse them. The default pushes the default list's.
    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&DEFAULT_ACTIONS, out);
    }
}

/// One snapshot of a plugin's data. Search and row building of one query use the same snapshot,
/// so no lock is held while typing.
pub trait PluginView: Send + Sync {
    /// Pushes this view's matches for the query into `out`.
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>);
    /// The second phase of a `FastThenSlow` plugin, on the same view, sink and query.
    /// The default adds nothing.
    fn search_slow<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let _ = (q, out);
    }
    /// The row for one of this view's hits; `None` skips it. Text that depends on the query goes
    /// into `scratch`, never into a per-query allocation.
    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>>;
    /// True when the rows' titles are not their matched keys but should still show where the
    /// query's words occur in them (clip previews); the default highlights only rows whose
    /// title is their key.
    fn marks_atoms_in_title(&self) -> bool {
        false
    }
    /// The slot of the item with this stable id, so ranking data keyed by item keys reaches the
    /// hits; the default knows none.
    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        let _ = stable_id;
        None
    }
    /// True when the item with `stable_id` currently exists (for dangling-shortcut counts and
    /// `Core::item_exists`). Defaults to `self.slot_of(stable_id).is_some()`, so loaded views
    /// behave unchanged while on-demand scopes can validate keys without loading.
    fn has_item(&self, stable_id: &str) -> bool {
        self.slot_of(stable_id).is_some()
    }
    /// True when the view has loaded its catalog and unknown ids should count as dangling.
    /// Plugins whose catalog loads asynchronously return false before the first list publishes.
    fn is_dangling_ready(&self) -> bool {
        true
    }
    /// The row of the item in `slot` without any query, for the empty window's pinned and
    /// suggested rows: the same fields as its search row, nothing highlighted, an empty argument.
    /// The default shows none, so a plugin's items only reach the empty window once it says how.
    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let _ = (slot, scratch);
        None
    }
    /// The row of the item in `slot` with an explicit activation argument for item links.
    /// The default ignores `arg` and delegates to [`PluginView::item_row`].
    fn item_row_with_arg<'a>(
        &'a self,
        slot: u32,
        arg: &'a str,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let _ = arg;
        self.item_row(slot, scratch)
    }
}
