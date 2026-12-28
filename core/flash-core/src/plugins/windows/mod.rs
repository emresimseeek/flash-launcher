//! Window management plugin: built-in commands, user-defined custom commands, named window
//! layouts, `[windows]` settings and the placement engine.

pub mod builtins;
pub mod place;
#[cfg(test)]
mod tests;
mod types;

use std::borrow::Cow;
use std::sync::{Arc, Mutex, RwLock};

use flash_search::{FoldedQuery, Hit, KeySet, Query, Sink, search_keys};
use flash_store::{WindowCommandRow, WindowLayoutEntryRow, WindowLayoutRow, WriteOp};

use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::plugins::user_items::{IdCounter, id_floor, next_after, parse_id};
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, ENTER, RowAction, RowActionKind, RowPlace, SET_HOTKEY,
    Shortcut, shortcuts_of,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};
use crate::sync::lock;

pub use builtins::{BUILTINS, BuiltinCommand, BuiltinId, builtin_by_id};
pub use place::{
    CustomGeometry, LayoutEntryGeometry, MAX_LAYOUT_ENTRIES, MAX_LAYOUT_ENTRIES_PER_DISPLAY,
    MAX_SCREENS, MEMORY_CAP, PLACEMENT_FLAG_NO_OTHER_SCREEN, PLACEMENT_FLAG_NOTHING_TO_RESTORE,
    PLACEMENT_FLAG_UNCHANGED, PlacementMemory, RepeatMode, WindowAnchor, WindowLength,
    WindowPlacement, WindowRect, WindowScreen, WindowUnit, choose_screen, draft_entries,
    sorted_screen_indices,
};
pub use types::{
    PlaceTarget, WindowCommandEntry, WindowCommandSpec, WindowLayout, WindowLayoutDraft,
    WindowLayoutDraftWindow, WindowLayoutEntry, WindowPlaceRequest,
};
use types::{
    check_window_name, custom_from_row, layout_from_row, row_from_spec, validate_command_spec,
    validate_layout_draft, validate_screens,
};

/// Longest custom window command or layout name in Unicode scalars.
pub const MAX_WINDOW_COMMAND_NAME_CHARS: usize = 64;
/// Maximum number of custom window commands stored per database.
pub const MAX_WINDOW_COMMANDS: usize = 200;
/// Maximum number of saved window layouts stored per database.
pub const MAX_WINDOW_LAYOUTS: usize = 100;
/// Maximum windows accepted in one layout save draft.
pub const MAX_LAYOUT_DRAFT_WINDOWS: usize = 64;
/// Longest app identity in a layout entry, in UTF-8 bytes.
pub const MAX_LAYOUT_APP_BYTES: usize = 1024;
/// Maximum `[windows] gap` in points.
pub const MAX_GAP_POINTS: i64 = 64;
/// Maximum percentage value for custom command size/offset.
pub(super) const MAX_PERCENT: f64 = 100.0;
/// Maximum points value for custom command size/offset.
pub(super) const MAX_POINTS: f64 = 100_000.0;

/// Flag on `FlashWindowCommandRecord.flags`: the command is user-defined.
pub const WINDOW_COMMAND_FLAG_CUSTOM: u32 = 1;
/// Layout `others` mode: leave other windows alone.
pub const LAYOUT_OTHERS_LEAVE: u32 = 0;
/// Layout `others` mode: minimize other windows on screens used by the layout.
pub const LAYOUT_OTHERS_MINIMIZE: u32 = 1;
/// Layout entry flag: open the app if it is not running.
pub const LAYOUT_ENTRY_FLAG_OPENS_APP: u32 = 1;

const MOVE_WINDOW: &str = "Move Window";
const CUSTOM_ICON_KEY: &str = "custom";
const LAYOUT_ICON_KEY: &str = "layout";
pub(super) const LAYOUT_KEY_PREFIX: &str = "layout.";

/// The `[windows]` settings schema.
pub const WINDOWS_SCHEMA: Schema = Schema {
    section: "windows",
    settings: &[
        SettingDescriptor {
            key: "gap",
            kind: SettingKind::Integer,
            default: "0",
            doc: "Space in points between placed windows and around them; custom commands and layouts ignore it.",
            check: Some(check_gap),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "repeat",
            kind: SettingKind::String,
            default: "\"none\"",
            doc: "What pressing a half or third again does.",
            check: Some(check_repeat),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "screen_gap",
            kind: SettingKind::Integer,
            default: "0",
            doc: "Outer margin in points around screen edges (0 falls back to gap).",
            check: Some(check_gap),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "respect_stage_manager",
            kind: SettingKind::Bool,
            default: "true",
            doc: if cfg!(target_os = "linux") {
                "Ignored on this computer (kept for config compatibility)."
            } else {
                "Keep placed windows clear of the macOS Stage Manager strip when visible."
            },
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_gap(value: &Value) -> Result<(), &'static str> {
    match value {
        Value::Integer(n) if (0..=MAX_GAP_POINTS).contains(n) => Ok(()),
        _ => Err("gap must be between 0 and 64"),
    }
}

fn check_repeat(value: &Value) -> Result<(), &'static str> {
    match value {
        Value::String(s) if RepeatMode::parse(s).is_some() => Ok(()),
        _ => Err("repeat must be none, sizes or displays"),
    }
}

#[derive(Debug, Clone, Copy)]
struct WindowSettings {
    gap: u32,
    screen_gap: u32,
    respect_stage_manager: bool,
    repeat: RepeatMode,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            gap: 0,
            screen_gap: 0,
            respect_stage_manager: true,
            repeat: RepeatMode::None,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct CustomCommand {
    pub(super) id: i64,
    pub(super) stable_id: Box<str>,
    pub(super) name: String,
    pub(super) geometry: CustomGeometry,
}

#[derive(Debug, Clone)]
enum ViewRow {
    Builtin(&'static BuiltinCommand),
    Custom {
        stable_id: Box<str>,
        title: Box<str>,
    },
    Layout {
        stable_id: Box<str>,
        title: Box<str>,
    },
}

impl ViewRow {
    fn stable_id(&self) -> &str {
        match self {
            ViewRow::Builtin(b) => b.id,
            ViewRow::Custom { stable_id, .. } | ViewRow::Layout { stable_id, .. } => stable_id,
        }
    }

    fn title(&self) -> &str {
        match self {
            ViewRow::Builtin(b) => b.title,
            ViewRow::Custom { title, .. } | ViewRow::Layout { title, .. } => title,
        }
    }

    fn icon_key(&self) -> &str {
        match self {
            ViewRow::Builtin(b) => b.id,
            ViewRow::Custom { .. } => CUSTOM_ICON_KEY,
            ViewRow::Layout { .. } => LAYOUT_ICON_KEY,
        }
    }

    fn accessory(&self) -> &str {
        match self {
            ViewRow::Builtin(_) | ViewRow::Custom { .. } => "",
            ViewRow::Layout { .. } => "Layout",
        }
    }
}

struct WindowsView {
    rows: Vec<ViewRow>,
    keys: KeySet,
}

impl WindowsView {
    fn build(
        windows_enabled: bool,
        layouts_enabled: bool,
        custom: &[CustomCommand],
        layouts: &[WindowLayout],
    ) -> WindowsView {
        let mut rows = Vec::new();
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        if windows_enabled {
            for builtin in BUILTINS {
                builder.push_item(builtin.title, builtin.alt_names);
                rows.push(ViewRow::Builtin(builtin));
            }
            for cmd in custom {
                builder.push_item(&cmd.name, &[]);
                rows.push(ViewRow::Custom {
                    stable_id: cmd.stable_id.clone(),
                    title: cmd.name.clone().into_boxed_str(),
                });
            }
        }
        if layouts_enabled {
            for layout in layouts {
                let stable_id = format!("{LAYOUT_KEY_PREFIX}{}", layout.id).into_boxed_str();
                builder.push_item(&layout.name, &[]);
                rows.push(ViewRow::Layout {
                    stable_id,
                    title: layout.name.clone().into_boxed_str(),
                });
            }
        }
        WindowsView {
            rows,
            keys: builder.build(),
        }
    }

    fn row_of(row: &ViewRow, title_is_key: bool) -> Row<'_> {
        Row {
            kind: RecordKind::Command,
            title: row.title(),
            subtitle: "",
            icon_key: row.icon_key(),
            accessory: row.accessory(),
            stable_id: row.stable_id(),
            title_is_key,
            arg: "",
        }
    }
}

impl PluginView for WindowsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.rows.is_empty() {
            return;
        }
        search_keys(&self.keys, PluginId::WINDOWS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let row = self.rows.get(hit.slot as usize)?;
        Some(Self::row_of(
            row,
            hit.key_index == self.keys.title_key(hit.slot),
        ))
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.rows
            .get(slot as usize)
            .map(|row| Self::row_of(row, false))
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.rows
            .iter()
            .position(|row| row.stable_id() == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

struct WindowsState {
    custom: Vec<CustomCommand>,
    layouts: Vec<WindowLayout>,
    view: Arc<WindowsView>,
}

/// The built-in window management plugin.
pub struct WindowsPlugin {
    windows_enabled: bool,
    layouts_enabled: bool,
    state: RwLock<WindowsState>,
    settings: Mutex<WindowSettings>,
    memory: Mutex<PlacementMemory>,
    command_ids: IdCounter,
    layout_ids: IdCounter,
}

impl WindowsPlugin {
    /// Creates the plugin with the given opt-in flags.
    #[must_use]
    pub fn new(windows_enabled: bool, layouts_enabled: bool) -> Self {
        let view = Arc::new(WindowsView::build(
            windows_enabled,
            layouts_enabled,
            &[],
            &[],
        ));
        Self {
            windows_enabled,
            layouts_enabled,
            state: RwLock::new(WindowsState {
                custom: Vec::new(),
                layouts: Vec::new(),
                view,
            }),
            settings: Mutex::new(WindowSettings::default()),
            memory: Mutex::new(PlacementMemory::new()),
            command_ids: IdCounter::new(),
            layout_ids: IdCounter::new(),
        }
    }

    /// Loads persisted custom commands and layouts at start-up.
    pub fn load(
        &self,
        commands: Vec<WindowCommandRow>,
        next_command_id: i64,
        layouts: Vec<WindowLayoutRow>,
        next_layout_id: i64,
    ) {
        self.command_ids.store_loaded(next_command_id);
        self.layout_ids.store_loaded(next_layout_id);
        let mut custom: Vec<CustomCommand> =
            commands.into_iter().filter_map(custom_from_row).collect();
        custom.sort_by_key(|c| c.id);
        let mut parsed_layouts: Vec<WindowLayout> =
            layouts.into_iter().map(layout_from_row).collect();
        parsed_layouts.sort_by_key(|l| l.id);
        let view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &custom,
            &parsed_layouts,
        ));
        let mut guard = self.write_state();
        guard.custom = custom;
        guard.layouts = parsed_layouts;
        guard.view = view;
    }

    /// Applies `[windows]` settings from a snapshot or `SettingsChanged` event.
    pub fn apply_settings(&self, values: &Table) {
        let gap = match values.get("gap") {
            Some(Value::Integer(n)) if (0..=MAX_GAP_POINTS).contains(n) => {
                u32::try_from(*n).unwrap_or(0)
            }
            _ => 0,
        };
        let repeat = match values.get("repeat") {
            Some(Value::String(s)) => RepeatMode::parse(s).unwrap_or(RepeatMode::None),
            _ => RepeatMode::None,
        };
        let screen_gap = match values.get("screen_gap") {
            Some(Value::Integer(n)) if (0..=MAX_GAP_POINTS).contains(n) => {
                u32::try_from(*n).unwrap_or(0)
            }
            _ => 0,
        };
        let respect_stage_manager = match values.get("respect_stage_manager") {
            Some(Value::Boolean(b)) => *b,
            _ => true,
        };
        let mut guard = lock(&self.settings);
        guard.gap = gap;
        guard.screen_gap = screen_gap;
        guard.respect_stage_manager = respect_stage_manager;
        guard.repeat = repeat;
    }

    /// Places a window for a built-in command, custom command or layout entry.
    pub fn place(&self, req: &WindowPlaceRequest<'_>) -> Result<WindowPlacement, Error> {
        validate_screens(req.screens)?;
        if !req.window.is_valid() {
            return Err(Error::InvalidArgument { what: "window" });
        }
        let settings = *lock(&self.settings);
        match req.target {
            PlaceTarget::Command(id) => {
                if let Some(builtin) = builtin_by_id(id) {
                    let mut adjusted = [WindowScreen {
                        frame: WindowRect {
                            x: 0.0,
                            y: 0.0,
                            width: 1.0,
                            height: 1.0,
                        },
                        visible: WindowRect {
                            x: 0.0,
                            y: 0.0,
                            width: 1.0,
                            height: 1.0,
                        },
                        scale: 1.0,
                    }; MAX_SCREENS];
                    let screens_ref = apply_screen_gap(req.screens, settings, &mut adjusted);
                    let mut mem = lock(&self.memory);
                    return Ok(mem.place_builtin(
                        builtin.kind,
                        screens_ref,
                        req.window,
                        req.window_token,
                        settings.gap,
                        settings.repeat,
                    ));
                }
                let custom_id = parse_id(id).ok_or(Error::NotFound {
                    what: "window command",
                })?;
                let geom = {
                    let guard = self.read_state();
                    guard
                        .custom
                        .iter()
                        .find(|c| c.id == custom_id)
                        .map(|c| c.geometry)
                }
                .ok_or(Error::NotFound {
                    what: "window command",
                })?;
                let mut mem = lock(&self.memory);
                Ok(mem.place_custom(custom_id, geom, req.screens, req.window, req.window_token))
            }
            PlaceTarget::LayoutEntry { layout_id, entry } => {
                let geom = {
                    let guard = self.read_state();
                    let layout = guard.layouts.iter().find(|l| l.id == layout_id).ok_or(
                        Error::NotFound {
                            what: "window layout",
                        },
                    )?;
                    layout
                        .entries
                        .get(entry as usize)
                        .map(|e| e.geometry)
                        .ok_or(Error::NotFound {
                            what: "window layout entry",
                        })?
                };
                let mut mem = lock(&self.memory);
                Ok(mem.place_layout_entry(
                    layout_id,
                    entry,
                    geom,
                    req.screens,
                    req.window,
                    req.window_token,
                ))
            }
        }
    }

    /// Every window command: built-ins in table order, then custom commands by id.
    #[must_use]
    pub fn commands(&self) -> Vec<WindowCommandEntry> {
        let guard = self.read_state();
        let mut out = Vec::with_capacity(BUILTINS.len() + guard.custom.len());
        for b in BUILTINS {
            out.push(WindowCommandEntry {
                item_key: format!("windows:{}", b.id),
                title: b.title.to_owned(),
                icon_key: b.id.to_owned(),
                flags: 0,
                geometry: None,
            });
        }
        for c in &guard.custom {
            out.push(WindowCommandEntry {
                item_key: format!("windows:{}", c.id),
                title: c.name.clone(),
                icon_key: CUSTOM_ICON_KEY.to_owned(),
                flags: WINDOW_COMMAND_FLAG_CUSTOM,
                geometry: Some(c.geometry),
            });
        }
        out
    }

    /// Adds a custom window command after committing it to SQLite.
    pub fn add_command<'k>(
        &self,
        spec: &WindowCommandSpec,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        let name = validate_command_spec(spec)?;
        let mut next = self.command_ids.lock();
        if self.read_state().custom.len() >= MAX_WINDOW_COMMANDS {
            return Err(Error::InvalidArgument {
                what: "too many window commands",
            });
        }
        let floor = id_floor(named, "windows:", "no window command id left")?;
        let id = (*next).max(floor);
        let after = next_after(id, "no window command id left")?;
        let row = row_from_spec(id, name, spec);
        commit(vec![WriteOp::WindowCommandPut(row)])?;
        *next = after;
        let cmd = CustomCommand {
            id,
            stable_id: id.to_string().into_boxed_str(),
            name: name.to_owned(),
            geometry: spec.geometry(),
        };
        let mut guard = self.write_state();
        guard.custom.push(cmd);
        guard.custom.sort_by_key(|c| c.id);
        guard.view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &guard.custom,
            &guard.layouts,
        ));
        Ok(id)
    }

    /// Updates an existing custom window command.
    pub fn update_command(
        &self,
        id: i64,
        spec: &WindowCommandSpec,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let name = validate_command_spec(spec)?;
        let _lock = self.command_ids.lock();
        if !self.read_state().custom.iter().any(|c| c.id == id) {
            return Err(Error::NotFound {
                what: "window command",
            });
        }
        let row = row_from_spec(id, name, spec);
        commit(vec![WriteOp::WindowCommandPut(row)])?;
        let mut guard = self.write_state();
        if let Some(cmd) = guard.custom.iter_mut().find(|c| c.id == id) {
            name.clone_into(&mut cmd.name);
            cmd.geometry = spec.geometry();
        }
        guard.view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &guard.custom,
            &guard.layouts,
        ));
        Ok(())
    }

    /// Removes a custom window command.
    pub fn remove_command(
        &self,
        id: i64,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _lock = self.command_ids.lock();
        if !self.read_state().custom.iter().any(|c| c.id == id) {
            return Err(Error::NotFound {
                what: "window command",
            });
        }
        commit(vec![WriteOp::WindowCommandDelete { id }])?;
        let mut guard = self.write_state();
        guard.custom.retain(|c| c.id != id);
        guard.view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &guard.custom,
            &guard.layouts,
        ));
        Ok(())
    }

    /// Saves a new layout (`draft.layout_id == 0`) or replaces an existing layout's entries.
    /// Returns `(id, dropped_window_count)`.
    pub fn save_layout<'k>(
        &self,
        draft: &WindowLayoutDraft,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(i64, u32), Error> {
        let name = validate_layout_draft(draft)?;
        let raw_windows: Vec<(&str, WindowRect)> = draft
            .windows
            .iter()
            .map(|w| (w.app.as_str(), w.frame))
            .collect();
        let (kept, dropped) = draft_entries(&draft.screens, &raw_windows);
        let mut next = self.layout_ids.lock();
        let (id, after) = if draft.layout_id == 0 {
            if self.read_state().layouts.len() >= MAX_WINDOW_LAYOUTS {
                return Err(Error::InvalidArgument {
                    what: "too many window layouts",
                });
            }
            let floor = id_floor(named, "windows:layout.", "no window layout id left")?;
            let new_id = (*next).max(floor);
            let next_val = next_after(new_id, "no window layout id left")?;
            (new_id, Some(next_val))
        } else {
            if !self
                .read_state()
                .layouts
                .iter()
                .any(|l| l.id == draft.layout_id)
            {
                return Err(Error::NotFound {
                    what: "window layout",
                });
            }
            (draft.layout_id, None)
        };
        let entries: Vec<WindowLayoutEntryRow> = kept
            .iter()
            .enumerate()
            .map(|(idx, (app, geom))| WindowLayoutEntryRow {
                position: u32::try_from(idx).unwrap_or(0),
                app: (*app).to_owned(),
                display: geom.display,
                x: geom.x,
                y: geom.y,
                width: geom.width,
                height: geom.height,
                opens_app: true,
            })
            .collect();
        let row = WindowLayoutRow {
            id,
            name: name.to_owned(),
            others: draft.others,
            entries,
        };
        let layout = layout_from_row(row.clone());
        commit(vec![WriteOp::WindowLayoutPut(row)])?;
        if let Some(next_val) = after {
            *next = next_val;
        }
        let mut guard = self.write_state();
        if let Some(existing) = guard.layouts.iter_mut().find(|l| l.id == id) {
            *existing = layout;
        } else {
            guard.layouts.push(layout);
            guard.layouts.sort_by_key(|l| l.id);
        }
        guard.view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &guard.custom,
            &guard.layouts,
        ));
        Ok((id, dropped))
    }

    /// Renames a saved window layout.
    pub fn rename_layout(
        &self,
        id: i64,
        name: &str,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let trimmed = check_window_name(name, "name")?;
        let _lock = self.layout_ids.lock();
        if !self.read_state().layouts.iter().any(|l| l.id == id) {
            return Err(Error::NotFound {
                what: "window layout",
            });
        }
        commit(vec![WriteOp::WindowLayoutRename {
            id,
            name: trimmed.to_owned(),
        }])?;
        let mut guard = self.write_state();
        if let Some(layout) = guard.layouts.iter_mut().find(|l| l.id == id) {
            trimmed.clone_into(&mut layout.name);
        }
        guard.view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &guard.custom,
            &guard.layouts,
        ));
        Ok(())
    }

    /// Removes a saved window layout.
    pub fn remove_layout(
        &self,
        id: i64,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _lock = self.layout_ids.lock();
        if !self.read_state().layouts.iter().any(|l| l.id == id) {
            return Err(Error::NotFound {
                what: "window layout",
            });
        }
        commit(vec![WriteOp::WindowLayoutDelete { id }])?;
        let mut guard = self.write_state();
        guard.layouts.retain(|l| l.id != id);
        guard.view = Arc::new(WindowsView::build(
            self.windows_enabled,
            self.layouts_enabled,
            &guard.custom,
            &guard.layouts,
        ));
        Ok(())
    }

    /// Every saved window layout in id order.
    #[must_use]
    pub fn layouts(&self) -> Vec<WindowLayout> {
        self.read_state().layouts.clone()
    }

    fn read_state(&self) -> std::sync::RwLockReadGuard<'_, WindowsState> {
        self.state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn write_state(&self) -> std::sync::RwLockWriteGuard<'_, WindowsState> {
        self.state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Plugin for WindowsPlugin {
    fn id(&self) -> u16 {
        PluginId::WINDOWS
    }

    fn name(&self) -> &'static str {
        "windows"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&WINDOWS_SCHEMA)
    }

    fn source_title(&self) -> Option<&'static str> {
        (self.windows_enabled || self.layouts_enabled).then_some("Window Management")
    }

    fn learns(&self) -> bool {
        true
    }

    fn learns_from_hotkeys(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        scope == Scope::Root && !folded.is_empty() && (self.windows_enabled || self.layouts_enabled)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.read_state().view) as Arc<dyn PluginView>
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == WINDOWS_SCHEMA.section
        {
            self.apply_settings(values);
        }
        Ok(Reply::None)
    }

    fn activate(&self, stable_id: &str, _raw_query: &str, pick: Pick) -> Result<Action, Error> {
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if let Some(rest) = stable_id.strip_prefix(LAYOUT_KEY_PREFIX) {
            if !self.layouts_enabled {
                return Err(Error::NotFound {
                    what: "window layout",
                });
            }
            let id = parse_id(rest).ok_or(Error::NotFound {
                what: "window layout",
            })?;
            let exists = self.read_state().layouts.iter().any(|l| l.id == id);
            if !exists {
                return Err(Error::NotFound {
                    what: "window layout",
                });
            }
            return Ok(Action::WindowLayout(id.to_string()));
        }
        if !self.windows_enabled {
            return Err(Error::NotFound {
                what: "window command",
            });
        }
        if builtin_by_id(stable_id).is_some() {
            return Ok(Action::Window(stable_id.to_owned()));
        }
        let id = parse_id(stable_id).ok_or(Error::NotFound {
            what: "window command",
        })?;
        let exists = self.read_state().custom.iter().any(|c| c.id == id);
        if !exists {
            return Err(Error::NotFound {
                what: "window command",
            });
        }
        Ok(Action::Window(stable_id.to_owned()))
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.push(RowAction {
            kind: RowActionKind::Activate,
            pick: Pick::Primary,
            shortcut: Some(ENTER),
            title: Cow::Borrowed(MOVE_WINDOW),
            footer: Cow::Borrowed(MOVE_WINDOW),
            title_with_app: "",
            footer_with_app: "",
            flags: 0,
            extra: None,
        });
        out.push(ADD_ALIAS);
        out.push(SET_HOTKEY);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(
            &[
                ActionSpec::Fixed(RowAction {
                    kind: RowActionKind::Activate,
                    pick: Pick::Primary,
                    shortcut: Some(ENTER),
                    title: Cow::Borrowed(MOVE_WINDOW),
                    footer: Cow::Borrowed(MOVE_WINDOW),
                    title_with_app: "",
                    footer_with_app: "",
                    flags: 0,
                    extra: None,
                }),
                ActionSpec::Fixed(ADD_ALIAS),
                ActionSpec::Fixed(SET_HOTKEY),
            ],
            out,
        );
    }
}

fn apply_screen_gap<'a>(
    screens: &'a [WindowScreen],
    settings: WindowSettings,
    adjusted: &'a mut [WindowScreen; MAX_SCREENS],
) -> &'a [WindowScreen] {
    if settings.screen_gap == 0 || settings.screen_gap == settings.gap {
        return screens;
    }
    let delta_pts = f64::from(settings.screen_gap) - f64::from(settings.gap);
    for (dst, src) in adjusted.iter_mut().zip(screens.iter()) {
        let d = delta_pts * src.scale;
        let max_x = ((src.visible.width - 1.0) / 2.0).max(0.0);
        let max_y = ((src.visible.height - 1.0) / 2.0).max(0.0);
        let dx = d.clamp(-max_x, max_x);
        let dy = d.clamp(-max_y, max_y);
        *dst = WindowScreen {
            frame: src.frame,
            visible: WindowRect {
                x: src.visible.x + dx,
                y: src.visible.y + dy,
                width: (src.visible.width - 2.0 * dx).max(1.0),
                height: (src.visible.height - 2.0 * dy).max(1.0),
            },
            scale: src.scale,
        };
    }
    &adjusted[..screens.len()]
}
