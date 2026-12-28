//! The root list's entry rows: one per installed plugin with a known manifest, and one per
//! runnable script command in each installed script folder.

use std::collections::HashMap;
use std::sync::Arc;

use flash_plugin_check::ScriptMode;
use flash_plugin_host::ProcessHost;
use flash_plugin_protocol::commands::{CommandMode, CommandTrigger};
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use super::commands_meta::CommandRowEntry;
use super::installed::{PluginEntry, ScriptRowEntry};
use super::scripts::{InlineOutputCache, prepare_script_args};
use super::service::ExternalPlugins;
use crate::abi::{Pick, PluginId, PluginState, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, ENTER, RowAction, RowPlace, SET_HOTKEY, Shortcut,
    ShortcutKey, shortcuts_of,
};
use crate::settings::Schema;

/// The item-key prefix of entry rows: `plugins:<plugin id>` or `plugins:scripts/<slug>#<file>`.
pub const ENTRIES_NAME: &str = "plugins";

const OPEN: RowAction = RowAction::activate(Pick::Primary, ENTER, "Open", "Open");
const SET_UP: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Set Up Plugin", "Set Up Plugin");
const REVIEW_CHANGES: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Review Changes", "Review Changes");
#[cfg(not(target_os = "linux"))]
const CONFIGURE_PLUGIN: RowAction = RowAction {
    kind: crate::row_actions::RowActionKind::ConfigurePlugin,
    pick: Pick::Primary,
    shortcut: None,
    flags: 0,
    title: std::borrow::Cow::Borrowed("Configure Plugin"),
    footer: std::borrow::Cow::Borrowed(""),
    title_with_app: "",
    footer_with_app: "",
    extra: None,
};
// ConfigurePlugin is omitted on Linux until external plugins exist on Linux.
#[cfg(not(target_os = "linux"))]
const ENTRY_TABLE: [ActionSpec; 4] = [
    ActionSpec::Fixed(OPEN),
    ActionSpec::Fixed(CONFIGURE_PLUGIN),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
#[cfg(target_os = "linux")]
const ENTRY_TABLE: [ActionSpec; 3] = [
    ActionSpec::Fixed(OPEN),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
#[cfg(not(target_os = "linux"))]
const SETUP_ENTRY_TABLE: [ActionSpec; 4] = [
    ActionSpec::Fixed(SET_UP),
    ActionSpec::Fixed(CONFIGURE_PLUGIN),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
#[cfg(target_os = "linux")]
const SETUP_ENTRY_TABLE: [ActionSpec; 3] = [
    ActionSpec::Fixed(SET_UP),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
#[cfg(not(target_os = "linux"))]
const CHANGED_ENTRY_TABLE: [ActionSpec; 4] = [
    ActionSpec::Fixed(REVIEW_CHANGES),
    ActionSpec::Fixed(CONFIGURE_PLUGIN),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
#[cfg(target_os = "linux")]
const CHANGED_ENTRY_TABLE: [ActionSpec; 3] = [
    ActionSpec::Fixed(REVIEW_CHANGES),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];

const RUN_COMMAND: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Run Command", "Run Command");
#[cfg(not(target_os = "linux"))]
const NO_VIEW_ENTRY_TABLE: [ActionSpec; 4] = [
    ActionSpec::Fixed(RUN_COMMAND),
    ActionSpec::Fixed(CONFIGURE_PLUGIN),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
#[cfg(target_os = "linux")]
const NO_VIEW_ENTRY_TABLE: [ActionSpec; 3] = [
    ActionSpec::Fixed(RUN_COMMAND),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];

const RUN_SCRIPT: RowAction = RowAction::activate(Pick::Primary, ENTER, "Run Script", "Run Script");
const REVEAL_SCRIPT: RowAction = RowAction::activate(
    Pick::Alternate,
    Shortcut::primary(ShortcutKey::Enter, 0),
    "Reveal Script",
    "Reveal Script",
);
const SCRIPT_TABLE: [ActionSpec; 4] = [
    ActionSpec::Fixed(RUN_SCRIPT),
    ActionSpec::Fixed(REVEAL_SCRIPT),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];

#[derive(Debug, Clone, Copy)]
enum SlotTarget {
    Plugin(usize),
    Script(usize),
    Command(usize),
}

/// The installed set as one immutable view: the plugin entries, script command rows, declared
/// plugin command rows, and O(1) lookup tables for name/keyword/stable-id resolution.
pub struct InstalledView {
    /// Every installed plugin and script folder in config order.
    pub entries: Vec<PluginEntry>,
    /// Every runnable script command row across installed script folders.
    pub script_rows: Vec<ScriptRowEntry>,
    /// Every declared plugin command row (`api >= 1.11`, `commands[]`).
    pub command_rows: Vec<CommandRowEntry>,
    keys: KeySet,
    targets: Vec<SlotTarget>,
    slot_by_id: HashMap<String, u32>,
    keyword_to_slot: HashMap<String, (u32, bool)>,
    plugin_by_id: HashMap<String, usize>,
    script_by_id_map: HashMap<String, usize>,
    command_by_id_map: HashMap<String, usize>,
    host: Option<Arc<dyn ProcessHost>>,
    inline_cache: Arc<InlineOutputCache>,
    clock: Option<Arc<CoreClock>>,
}

impl std::fmt::Debug for InstalledView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstalledView")
            .field("entries", &self.entries.len())
            .field("script_rows", &self.script_rows.len())
            .field("command_rows", &self.command_rows.len())
            .finish_non_exhaustive()
    }
}

impl InstalledView {
    /// The view of `entries` and `script_rows`; `host` is told about plugin keywords typed in the
    /// root list.
    #[must_use]
    pub fn build(
        entries: Vec<PluginEntry>,
        script_rows: Vec<ScriptRowEntry>,
        host: Option<Arc<dyn ProcessHost>>,
    ) -> InstalledView {
        Self::build_with_commands(entries, script_rows, Vec::new(), host)
    }

    /// The view of `entries`, `script_rows`, and `command_rows`.
    #[must_use]
    pub fn build_with_commands(
        entries: Vec<PluginEntry>,
        script_rows: Vec<ScriptRowEntry>,
        command_rows: Vec<CommandRowEntry>,
        host: Option<Arc<dyn ProcessHost>>,
    ) -> InstalledView {
        Self::build_full(
            entries,
            script_rows,
            command_rows,
            host,
            Arc::new(InlineOutputCache::default()),
            None,
        )
    }

    /// Full builder attaching the live inline-script output cache and core clock.
    #[must_use]
    pub fn build_full(
        entries: Vec<PluginEntry>,
        script_rows: Vec<ScriptRowEntry>,
        command_rows: Vec<CommandRowEntry>,
        host: Option<Arc<dyn ProcessHost>>,
        inline_cache: Arc<InlineOutputCache>,
        clock: Option<Arc<CoreClock>>,
    ) -> InstalledView {
        let mut builder = KeySet::builder();
        let mut targets = Vec::new();
        let mut slot_by_id = HashMap::new();
        let mut keyword_to_slot = HashMap::new();
        let mut plugin_by_id = HashMap::new();
        let mut script_by_id_map = HashMap::new();
        let mut command_by_id_map = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            if !entry.is_scripts && !entry.id.is_empty() && entry.state != PluginState::Duplicate {
                plugin_by_id.entry(entry.id.clone()).or_insert(index);
            }
            if entry.has_entry_row() {
                if let Ok(slot) = u32::try_from(targets.len()) {
                    slot_by_id.insert(entry.id.clone(), slot);
                    if !entry.keyword_folded.is_empty() {
                        keyword_to_slot.insert(entry.keyword_folded.clone(), (slot, true));
                    }
                }
                builder.push_item(&entry.name, &[]);
                targets.push(SlotTarget::Plugin(index));
            }
        }
        for (index, script) in script_rows.iter().enumerate() {
            script_by_id_map.insert(script.stable_id.clone(), index);
            if let Ok(slot) = u32::try_from(targets.len()) {
                slot_by_id.insert(script.stable_id.clone(), slot);
                if !script.keyword_folded.is_empty() {
                    keyword_to_slot
                        .insert(script.keyword_folded.clone(), (slot, script.has_argument));
                }
            }
            builder.push_item(&script.title, &[]);
            targets.push(SlotTarget::Script(index));
        }
        for (index, cmd) in command_rows.iter().enumerate() {
            command_by_id_map.insert(cmd.stable_id.clone(), index);
            if let Ok(slot) = u32::try_from(targets.len()) {
                slot_by_id.insert(cmd.stable_id.clone(), slot);
                slot_by_id.entry(cmd.plugin_id.clone()).or_insert(slot);
                if !cmd.keyword_folded.is_empty() {
                    let takes_arg = cmd.mode == CommandMode::View || !cmd.arguments.is_empty();
                    keyword_to_slot.insert(cmd.keyword_folded.clone(), (slot, takes_arg));
                }
            }
            builder.push_item(&cmd.title, &[]);
            targets.push(SlotTarget::Command(index));
        }
        InstalledView {
            entries,
            script_rows,
            command_rows,
            keys: builder.build(),
            targets,
            slot_by_id,
            keyword_to_slot,
            plugin_by_id,
            script_by_id_map,
            command_by_id_map,
            host,
            inline_cache,
            clock,
        }
    }

    /// Whether the root list has any plugin, script, or command row to offer.
    #[must_use]
    pub fn has_entry_rows(&self) -> bool {
        !self.targets.is_empty()
    }

    /// The plugin entry with this id (the first, when a duplicate came later).
    #[must_use]
    pub fn by_id(&self, id: &str) -> Option<&PluginEntry> {
        let &idx = self.plugin_by_id.get(id)?;
        self.entries.get(idx)
    }

    /// Any installed plugin or script folder entry with this id (excluding duplicates).
    #[must_use]
    pub(super) fn any_by_id(&self, id: &str) -> Option<&PluginEntry> {
        self.entries
            .iter()
            .find(|e| e.id == id && e.state != PluginState::Duplicate)
    }

    /// All installed entries in config order.
    #[must_use]
    pub(super) fn entries(&self) -> &[PluginEntry] {
        &self.entries
    }

    /// All runnable script command rows.
    #[must_use]
    pub(super) fn script_rows(&self) -> &[ScriptRowEntry] {
        &self.script_rows
    }

    /// All declared plugin command rows (`api >= 1.11`).
    #[must_use]
    pub fn command_rows(&self) -> &[CommandRowEntry] {
        &self.command_rows
    }

    /// The script row with this stable id (`scripts/<slug>#<file>`).
    #[must_use]
    pub fn script_by_id(&self, stable_id: &str) -> Option<&ScriptRowEntry> {
        let &idx = self.script_by_id_map.get(stable_id)?;
        self.script_rows.get(idx)
    }

    /// The plugin command row with this stable id (`<plugin_id>#<cmd_id>`).
    #[must_use]
    pub fn command_by_id(&self, stable_id: &str) -> Option<&CommandRowEntry> {
        let &idx = self.command_by_id_map.get(stable_id)?;
        self.command_rows.get(idx)
    }

    /// The first root command row of `plugin_id`, if this plugin exposes multi-command rows.
    #[must_use]
    pub fn first_command_for_plugin(&self, plugin_id: &str) -> Option<&CommandRowEntry> {
        let &slot = self.slot_by_id.get(plugin_id)?;
        match self.target_of(slot)? {
            SlotTarget::Command(i) => self.command_rows.get(i),
            SlotTarget::Plugin(_) | SlotTarget::Script(_) => None,
        }
    }

    fn target_of(&self, slot: u32) -> Option<SlotTarget> {
        self.targets.get(slot as usize).copied()
    }

    fn keyword_of(&self, slot: u32) -> (&str, bool) {
        match self.target_of(slot) {
            Some(SlotTarget::Plugin(i)) => (
                self.entries
                    .get(i)
                    .map_or("", |e| e.keyword_folded.as_str()),
                true,
            ),
            Some(SlotTarget::Script(i)) => self
                .script_rows
                .get(i)
                .map_or(("", false), |s| (s.keyword_folded.as_str(), s.has_argument)),
            Some(SlotTarget::Command(i)) => self.command_rows.get(i).map_or(("", false), |c| {
                (
                    c.keyword_folded.as_str(),
                    c.mode == CommandMode::View || !c.arguments.is_empty(),
                )
            }),
            None => ("", false),
        }
    }

    fn keyword_hit<'v>(&'v self, slot: u32, tier: Tier, q: &Query<'_>, out: &mut Sink<'v>) {
        let (pick, frecency) = q.boosts.get(slot);
        out.push(Hit {
            tier,
            score: 0,
            title_len: self.keys.title_len(slot),
            key: self.keys.key(self.keys.title_key(slot)),
            plugin: PluginId::EXTERNAL,
            slot,
            key_index: NO_KEY,
            pick,
            frecency,
            exactness: 0,
        });
    }

    /// The slot whose keyword the query's first word is, whether more text follows, and whether
    /// it accepts an inline argument.
    fn keyword_slot(&self, q: &Query<'_>) -> Option<(u32, bool, bool)> {
        let first = q.folded.atoms().next()?;
        let &(slot, takes_arg) = self.keyword_to_slot.get(first)?;
        Some((slot, q.folded.atom_count() >= 2, takes_arg))
    }

    fn prewarm(&self, slot: u32) {
        let plugin_id = match self.target_of(slot) {
            Some(SlotTarget::Plugin(i)) => self
                .entries
                .get(i)
                .filter(|e| e.takes_queries())
                .map(|e| e.id.as_str()),
            Some(SlotTarget::Command(i)) => self
                .command_rows
                .get(i)
                .and_then(|c| self.by_id(&c.plugin_id))
                .filter(|e| e.takes_queries())
                .map(|e| e.id.as_str()),
            _ => None,
        };
        if let (Some(id), Some(host)) = (plugin_id, &self.host) {
            host.prewarm(id);
        }
    }
}

/// The text after the query's first word, which `kw text` hands to a plugin or argument script.
fn inline_argument(raw: &str) -> &str {
    let rest = raw.trim_start();
    let at = rest.find(char::is_whitespace).unwrap_or(rest.len());
    rest.get(at..).unwrap_or("").trim()
}

impl PluginView for InstalledView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if let Some((slot, with_text, takes_arg)) = self.keyword_slot(q) {
            self.prewarm(slot);
            if with_text && takes_arg {
                self.keyword_hit(slot, Tier::Alias, q, out);
                return;
            }
        }
        search_keys(&self.keys, PluginId::EXTERNAL, q, out);
        let text = q.folded.text();
        if q.folded.atom_count() != 1 {
            return;
        }
        for slot in 0..u32::try_from(self.targets.len()).unwrap_or(0) {
            let (kw, _) = self.keyword_of(slot);
            if kw.is_empty() || !kw.starts_with(text) {
                continue;
            }
            let tier = if kw == text {
                Tier::Alias
            } else {
                Tier::Prefix
            };
            if !out.lift(PluginId::EXTERNAL, slot, tier) {
                self.keyword_hit(slot, tier, q, out);
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let title_is_key = hit.key_index == self.keys.title_key(hit.slot);
        let with_text = hit.key_index == NO_KEY && input.folded.atom_count() >= 2;
        let arg = if with_text {
            inline_argument(input.raw)
        } else {
            ""
        };
        match self.target_of(hit.slot)? {
            SlotTarget::Plugin(i) => {
                Some(plugin_entry_row(self.entries.get(i)?, arg, title_is_key))
            }
            SlotTarget::Script(i) => {
                let script = self.script_rows.get(i)?;
                let script_arg = if script.has_argument { arg } else { "" };
                Some(self.render_script_row(script, script_arg, title_is_key, scratch))
            }
            SlotTarget::Command(i) => {
                let cmd = self.command_rows.get(i)?;
                let cmd_arg = if cmd.mode == CommandMode::View || !cmd.arguments.is_empty() {
                    arg
                } else {
                    ""
                };
                Some(command_entry_row(cmd, cmd_arg, title_is_key))
            }
        }
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.slot_by_id.get(stable_id).copied()
    }

    fn is_dangling_ready(&self) -> bool {
        !self.entries.iter().any(|e| e.state == PluginState::Loading)
    }

    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.item_row_with_arg(slot, "", scratch)
    }

    fn item_row_with_arg<'a>(
        &'a self,
        slot: u32,
        arg: &'a str,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        match self.target_of(slot)? {
            SlotTarget::Plugin(i) => Some(plugin_entry_row(self.entries.get(i)?, arg, false)),
            SlotTarget::Script(i) => {
                let script = self.script_rows.get(i)?;
                let script_arg = if script.has_argument { arg } else { "" };
                Some(self.render_script_row(script, script_arg, false, scratch))
            }
            SlotTarget::Command(i) => {
                let cmd = self.command_rows.get(i)?;
                Some(command_entry_row(cmd, arg, false))
            }
        }
    }
}

fn command_entry_row<'a>(cmd: &'a CommandRowEntry, arg: &'a str, title_is_key: bool) -> Row<'a> {
    let subtitle = if cmd.state == PluginState::Ready {
        &cmd.subtitle
    } else {
        &cmd.state_detail
    };
    Row {
        kind: RecordKind::Plugin,
        title: &cmd.title,
        subtitle,
        icon_key: &cmd.plugin_id,
        accessory: &cmd.keyword,
        stable_id: &cmd.stable_id,
        title_is_key,
        arg,
    }
}

fn plugin_entry_row<'a>(entry: &'a PluginEntry, arg: &'a str, title_is_key: bool) -> Row<'a> {
    let subtitle = if entry.detail.is_empty() {
        &entry.description
    } else {
        &entry.detail
    };
    Row {
        kind: RecordKind::Plugin,
        title: &entry.name,
        subtitle,
        icon_key: &entry.id,
        accessory: &entry.keyword,
        stable_id: &entry.id,
        title_is_key,
        arg,
    }
}

impl InstalledView {
    fn render_script_row<'a>(
        &'a self,
        script: &'a ScriptRowEntry,
        arg: &'a str,
        title_is_key: bool,
        scratch: &'a mut RowScratch,
    ) -> Row<'a> {
        let subtitle = if script.state == PluginState::Ready {
            &script.subtitle
        } else {
            &script.state_detail
        };
        let accessory: &'a str =
            if script.mode == ScriptMode::Inline && script.state == PluginState::Ready {
                let now_ms = self.clock.as_ref().map_or(1, |c| c.now_ms());
                let (cached, should_refresh) =
                    self.inline_cache
                        .lookup(&script.stable_id, script.refresh_time_secs, now_ms);
                if should_refresh
                    && script.arguments.is_empty()
                    && let Some(host) = &self.host
                {
                    host.run_script_args(&script.folder_id, &script.file, &[]);
                }
                if let Some(line) = cached {
                    scratch.accessory.push_str(&line);
                    let scratch: &'a RowScratch = scratch;
                    scratch.accessory.as_str()
                } else {
                    &script.keyword
                }
            } else {
                &script.keyword
            };
        Row {
            kind: RecordKind::Script,
            title: &script.title,
            subtitle,
            icon_key: &script.folder_id,
            accessory,
            stable_id: &script.stable_id,
            title_is_key,
            arg,
        }
    }
}

/// The root list's plugin and script command entries.
pub struct ExternalEntries {
    service: Arc<ExternalPlugins>,
}

impl ExternalEntries {
    /// The entries of `service`'s installed set.
    #[must_use]
    pub fn new(service: Arc<ExternalPlugins>) -> ExternalEntries {
        ExternalEntries { service }
    }
}

impl Plugin for ExternalEntries {
    fn id(&self) -> u16 {
        PluginId::EXTERNAL
    }

    fn name(&self) -> &'static str {
        ENTRIES_NAME
    }

    fn linkable(&self) -> bool {
        true
    }

    fn runs_for(&self, _scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        self.service.view().has_entry_rows()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.service.view()
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if pick == Pick::PlainText {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.service.view();
        if let Some(script) = view.script_by_id(stable_id) {
            if pick == Pick::Alternate {
                return Ok(Action::RevealFile(script.script_path.clone()));
            }
            if script.state != PluginState::Ready {
                return Ok(self.service.script_not_ready(script));
            }
            let Some(parsed_args) = prepare_script_args(arg, &script.arguments) else {
                if !script.keyword.is_empty() {
                    return Ok(Action::SetQuery(format!("{} ", script.keyword)));
                }
                return Ok(Action::ShowMessage(
                    "Enter required script arguments".to_owned(),
                ));
            };
            if script.mode == ScriptMode::Inline {
                self.service.inline_cache.mark_in_flight(&script.stable_id);
            }
            self.service
                .run_script_args(&script.folder_id, &script.file, &parsed_args);
            return Ok(match script.mode {
                ScriptMode::Compact | ScriptMode::FullOutput | ScriptMode::Inline => {
                    Action::Pending
                }
                ScriptMode::Silent => Action::None,
            });
        }
        if let Some(cmd) = view
            .command_by_id(stable_id)
            .or_else(|| view.first_command_for_plugin(stable_id))
        {
            if matches!(cmd.state, PluginState::NeedsSetup | PluginState::Changed) {
                return Ok(Action::OpenPluginSettings(cmd.plugin_id.clone()));
            }
            return match cmd.mode {
                CommandMode::View => Ok(Action::OpenPlugin(format!("{}\n{arg}", cmd.stable_id))),
                CommandMode::NoView => {
                    if cmd.state != PluginState::Ready {
                        return Ok(Action::ShowMessage(cmd.state_detail.clone()));
                    }
                    let args = if arg.is_empty() {
                        Vec::new()
                    } else {
                        vec![arg.to_owned()]
                    };
                    if let Some(host) = self.service.host() {
                        host.run_command(
                            &cmd.plugin_id,
                            &cmd.command_id,
                            args,
                            CommandTrigger::User,
                        );
                    }
                    Ok(Action::Pending)
                }
                CommandMode::MenuBar => Err(Error::NotFound { what: "command" }),
            };
        }
        let entry = view
            .by_id(stable_id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        if matches!(entry.state, PluginState::NeedsSetup | PluginState::Changed) {
            return Ok(Action::OpenPluginSettings(entry.id.clone()));
        }
        Ok(Action::OpenPlugin(format!("{}\n{arg}", entry.id)))
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&super::config::PLUGINS_SCHEMA)
    }

    fn source_title(&self) -> Option<&'static str> {
        Some("Plugins")
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event {
            if *section == "plugin_settings" {
                self.service.plugin_settings_reloaded();
            } else {
                self.service.config_changed(values);
            }
        }
        Ok(Reply::None)
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.service.view();
        if view.script_by_id(stable_id).is_some() {
            out.extend(&SCRIPT_TABLE);
            return;
        }
        if let Some(cmd) = view
            .command_by_id(stable_id)
            .or_else(|| view.first_command_for_plugin(stable_id))
        {
            if cmd.state == PluginState::NeedsSetup {
                out.extend(&SETUP_ENTRY_TABLE);
            } else if cmd.state == PluginState::Changed {
                out.extend(&CHANGED_ENTRY_TABLE);
            } else if cmd.mode == CommandMode::NoView {
                out.extend(&NO_VIEW_ENTRY_TABLE);
            } else {
                out.extend(&ENTRY_TABLE);
            }
            if self.service.menu_bar_enabled()
                && let Some(e) = view.by_id(&cmd.plugin_id)
                && e.has_menu_bar
            {
                let title = if e.menu_bar_on {
                    "Hide from Menu Bar"
                } else {
                    "Show in Menu Bar"
                };
                out.push(RowAction::other(
                    crate::row_actions::RowActionKind::ToggleMenuBar,
                    None,
                    title,
                ));
            }
            return;
        }
        let entry = view.by_id(stable_id);
        if entry.is_some_and(|e| e.state == PluginState::NeedsSetup) {
            out.extend(&SETUP_ENTRY_TABLE);
        } else if entry.is_some_and(|e| e.state == PluginState::Changed) {
            out.extend(&CHANGED_ENTRY_TABLE);
        } else {
            out.extend(&ENTRY_TABLE);
        }
        if self.service.menu_bar_enabled()
            && let Some(e) = entry
            && e.has_menu_bar
        {
            let title = if e.menu_bar_on {
                "Hide from Menu Bar"
            } else {
                "Show in Menu Bar"
            };
            out.push(RowAction::other(
                crate::row_actions::RowActionKind::ToggleMenuBar,
                None,
                title,
            ));
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&ENTRY_TABLE, out);
        shortcuts_of(&SCRIPT_TABLE, out);
    }
}
