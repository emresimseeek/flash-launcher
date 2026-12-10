//! Apple Shortcuts as root rows (macOS only, opt-in via `CoreConfig::apple_shortcuts`).

mod parse;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arc_swap::ArcSwap;
use flash_plugin_host::{Capture, RunOutcome, RunResult, RunSpec};
use flash_search::{FoldedQuery, Hit, KeySet, Query, Sink, search_keys};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tracing::{info, warn};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::dangling::Dangling;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::program_runs::ProgramRuns;
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, ENTER, RowAction, RowActionKind, RowPlace, SET_HOTKEY,
    SHORTCUT_MOD_PRIMARY, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::search::Shared;
use crate::sync::lock;

pub use parse::{MAX_APPLE_SHORTCUTS, ParsedShortcuts, ShortcutEntry, parse_list};

/// Absolute path to macOS's `shortcuts` CLI; never resolved through `PATH`.
pub const SHORTCUTS_BIN: &str = "/usr/bin/shortcuts";
/// Deadline for `shortcuts list --show-identifiers` (measured ~10 ms; 10 s ends a hang).
pub const APPLE_SHORTCUTS_LIST_DEADLINE: Duration = Duration::from_secs(10);
/// Maximum captured bytes for `shortcuts list` (covers 5000 shortcuts at ~200 bytes each).
pub const APPLE_SHORTCUTS_LIST_CAP: usize = 1024 * 1024;
/// Deadline for `shortcuts run <id>` (covers interactive dialogs or multi-minute flows).
pub const APPLE_SHORTCUT_RUN_DEADLINE: Duration = Duration::from_mins(10);

const RUN_VERB: &str = "Run Shortcut";
const OPEN_VERB: &str = "Open in Shortcuts";
const STOP_VERB: &str = "Stop Shortcut";

const PRIMARY_ENTER: Shortcut = Shortcut {
    key: ShortcutKey::Enter,
    mods: SHORTCUT_MOD_PRIMARY,
};

const SHORTCUT_ACTIONS: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        RUN_VERB,
        RUN_VERB,
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        OPEN_VERB,
        OPEN_VERB,
    )),
    ActionSpec::PinToggle,
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];

const STOP_ACTION: RowAction = RowAction::other(RowActionKind::StopProgram, None, STOP_VERB);

struct AppleShortcutsView {
    enabled: bool,
    loaded: bool,
    items: Vec<ShortcutEntry>,
    keys: KeySet,
}

impl AppleShortcutsView {
    fn empty(enabled: bool, loaded: bool) -> Self {
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        Self {
            enabled,
            loaded,
            items: Vec::new(),
            keys: builder.build(),
        }
    }

    fn from_items(items: Vec<ShortcutEntry>) -> Self {
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        for item in &items {
            builder.push_item(&item.name, &[]);
        }
        Self {
            enabled: true,
            loaded: true,
            items,
            keys: builder.build(),
        }
    }

    fn row_for(&self, slot: u32, title_is_key: bool) -> Option<Row<'_>> {
        let item = self.items.get(slot as usize)?;
        Some(Row {
            kind: RecordKind::AppleShortcut,
            title: &item.name,
            subtitle: "",
            icon_key: "",
            accessory: "",
            stable_id: &item.id,
            title_is_key,
            arg: "",
        })
    }
}

impl PluginView for AppleShortcutsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.enabled && !self.items.is_empty() {
            search_keys(&self.keys, PluginId::APPLE_SHORTCUTS, q, out);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        self.row_for(hit.slot, true)
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.items
            .iter()
            .position(|item| item.id == stable_id)
            .and_then(|idx| u32::try_from(idx).ok())
    }

    fn is_dangling_ready(&self) -> bool {
        !self.enabled || self.loaded
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.row_for(slot, false)
    }
}

#[derive(Default)]
struct RefreshState {
    in_flight: bool,
    pending_again: bool,
}

/// Built-in plugin listing macOS Apple Shortcuts in the root list.
pub struct AppleShortcutsPlugin {
    enabled: bool,
    view: ArcSwap<AppleShortcutsView>,
    refresh: Mutex<RefreshState>,
    runs: Arc<ProgramRuns>,
}

impl AppleShortcutsPlugin {
    /// Creates the plugin. When `enabled` is false, it never runs and all keys are dangling.
    #[must_use]
    pub(crate) fn new(enabled: bool, runs: Arc<ProgramRuns>) -> Self {
        Self {
            enabled,
            view: ArcSwap::from_pointee(AppleShortcutsView::empty(enabled, false)),
            refresh: Mutex::new(RefreshState::default()),
            runs,
        }
    }

    /// True when the core was started with the Apple Shortcuts opt-in bit.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Starts or coalesces a list refresh through [`ProgramRuns`].
    pub(crate) fn refresh(
        self: &Arc<Self>,
        search: &Arc<Shared>,
        dangling: &Arc<Dangling>,
    ) -> Result<(), Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "apple_shortcuts",
            });
        }
        {
            let mut state = lock(&self.refresh);
            if state.in_flight {
                state.pending_again = true;
                return Ok(());
            }
            state.in_flight = true;
        }
        if let Err(err) = self.launch_list(search, dangling) {
            let mut state = lock(&self.refresh);
            state.in_flight = false;
            state.pending_again = false;
            return Err(err);
        }
        Ok(())
    }

    fn launch_list(
        self: &Arc<Self>,
        search: &Arc<Shared>,
        dangling: &Arc<Dangling>,
    ) -> Result<(), Error> {
        let plugin = Arc::clone(self);
        let search = Arc::clone(search);
        let dangling = Arc::clone(dangling);
        let spec = list_spec();
        self.runs.start_list(spec, move |result| {
            plugin.finish_list(&result, &search, &dangling);
        })
    }

    fn finish_list(
        self: &Arc<Self>,
        result: &RunResult,
        search: &Arc<Shared>,
        dangling: &Arc<Dangling>,
    ) {
        self.apply_list_result(result, search, dangling);
        let run_again = {
            let mut state = lock(&self.refresh);
            if state.pending_again {
                state.pending_again = false;
                true
            } else {
                state.in_flight = false;
                false
            }
        };
        if run_again && self.launch_list(search, dangling).is_err() {
            let mut state = lock(&self.refresh);
            state.in_flight = false;
            state.pending_again = false;
        }
    }

    fn apply_list_result(&self, result: &RunResult, search: &Shared, dangling: &Dangling) {
        if result.outcome != RunOutcome::Exited(0) {
            warn!(
                target: "flash::core",
                plugin = "apple_shortcuts",
                bytes = result.output.len(),
                "apple shortcuts list failed; keeping previous catalog"
            );
            return;
        }
        let parsed = parse_list(&result.output);
        if parsed.had_non_empty_lines && parsed.items.is_empty() {
            warn!(
                target: "flash::core",
                plugin = "apple_shortcuts",
                skipped = parsed.skipped,
                "apple shortcuts list had no parseable lines; keeping previous catalog"
            );
            return;
        }
        if parsed.skipped > 0 || parsed.overflow > 0 {
            warn!(
                target: "flash::core",
                plugin = "apple_shortcuts",
                skipped = parsed.skipped,
                overflow = parsed.overflow,
                "apple shortcuts list skipped or truncated entries"
            );
        }
        let current = self.view.load();
        let was_loaded = current.loaded;
        let same_items = was_loaded && current.items == parsed.items;
        if same_items {
            return;
        }
        let count = parsed.items.len();
        self.view
            .store(Arc::new(AppleShortcutsView::from_items(parsed.items)));
        info!(
            target: "flash::core",
            plugin = "apple_shortcuts",
            rows = count,
            "apple shortcuts catalog published"
        );
        search.mark_stale();
        dangling.recount();
    }
}

fn list_spec() -> RunSpec {
    RunSpec {
        program: PathBuf::from(SHORTCUTS_BIN),
        args: vec![OsString::from("list"), OsString::from("--show-identifiers")],
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline: APPLE_SHORTCUTS_LIST_DEADLINE,
        capture: Some(Capture::plain(APPLE_SHORTCUTS_LIST_CAP, false)),
        purpose: "apple_shortcuts.list",
        is_secret: false,
    }
}

impl Plugin for AppleShortcutsPlugin {
    fn id(&self) -> u16 {
        PluginId::APPLE_SHORTCUTS
    }

    fn name(&self) -> &'static str {
        "apple_shortcuts"
    }

    fn source_title(&self) -> Option<&'static str> {
        self.enabled.then_some("Shortcuts")
    }

    fn scope(&self) -> Scope {
        Scope::Root
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Root
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "apple shortcut",
            });
        }
        let current = self.view.load();
        let item = current
            .items
            .iter()
            .find(|item| item.id == stable_id)
            .ok_or(Error::NotFound {
                what: "apple shortcut",
            })?;
        match pick {
            Pick::Alternate => {
                let encoded = utf8_percent_encode(&item.name, NON_ALPHANUMERIC);
                Ok(Action::OpenUrl(format!(
                    "shortcuts://open-shortcut?name={encoded}"
                )))
            }
            _ => Ok(Action::RunProgram(format!("apple_shortcuts:{}", item.id))),
        }
    }

    fn program(&self, stable_id: &str) -> Option<RunSpec> {
        if !self.enabled {
            return None;
        }
        let current = self.view.load();
        if !current.items.iter().any(|item| item.id == stable_id) {
            return None;
        }
        Some(RunSpec {
            program: PathBuf::from(SHORTCUTS_BIN),
            args: vec![OsString::from("run"), OsString::from(stable_id)],
            cwd: None,
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline: APPLE_SHORTCUT_RUN_DEADLINE,
            capture: None,
            purpose: "apple_shortcuts.run",
            is_secret: false,
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(&SHORTCUT_ACTIONS[..2]);
        let item_key = format!("apple_shortcuts:{stable_id}");
        if self.runs.is_running(&item_key) {
            out.push(STOP_ACTION);
        }
        out.extend(&SHORTCUT_ACTIONS[2..]);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&SHORTCUT_ACTIONS, out);
    }
}
