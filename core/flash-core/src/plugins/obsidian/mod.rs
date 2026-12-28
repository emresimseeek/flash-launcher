//! Obsidian vaults, daily notes, notes, and Create Note / access tail rows in `Scope::Obsidian`.
//!
//! Reads nothing while disabled, when Obsidian is not installed, or while the Obsidian scope is
//! closed. Vaults and notes are loaded on a short-lived `flash-load` thread on scope entry and
//! released when the scope is left.

mod tail;
pub mod uri;
pub mod vaults;

pub use self::tail::ObsidianTailPlugin;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use arc_swap::ArcSwap;
use flash_index::Blocked;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};
use tracing::info;

use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::apps::AppRecord;
use crate::plugins::projects::IntegrationPresence;
use crate::plugins::projects::loader::ScopeLoader;
use crate::plugins::projects::sources::MACOS_OBSIDIAN_APP_ID;
use crate::row_actions::{
    ActionSpec, ActionsOut, COPY_NAME, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace,
    SET_HOTKEY, SHORTCUT_MOD_ALT, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule};
use crate::sync::lock;

use self::uri::{daily_note_uri, open_note_uri, open_vault_uri};
use self::vaults::{NoteEntry, VaultInfo, load_obsidian_default};

/// Setting key under `[obsidian]` enabling the Search Obsidian Notes integration.
pub const OBSIDIAN_ENABLED_KEY: &str = "enabled";

/// Schema for the `[obsidian]` section in `config.toml`.
pub static OBSIDIAN_SCHEMA: Schema = Schema {
    section: "obsidian",
    settings: &[SettingDescriptor {
        key: OBSIDIAN_ENABLED_KEY,
        kind: SettingKind::Bool,
        default: "false",
        doc: "Lists Obsidian vaults, daily notes and notes in a Search Obsidian Notes scope.",
        check: None,
        sync: SyncRule::Offer,
    }],
    check: None,
};

const LOADING_STABLE_ID: &str = "__loading__";
const ACCESS_STABLE_ID: &str = "access";

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "macOS row-action table is swept by cross-OS tests"
    )
)]
pub(crate) const MAC_NOTE_ACTIONS: [ActionSpec; 6] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Note",
        "Open Note",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in Finder",
        "Show in Finder",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::QuickLook,
        Some(Shortcut::primary(ShortcutKey::Letter(b'Y'), 0)),
        "Quick Look",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::CopyPath,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_ALT,
        )),
        "Copy Path",
    )),
    ActionSpec::Fixed(COPY_NAME),
    ActionSpec::Fixed(SET_HOTKEY),
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "Windows row-action table is swept by cross-OS tests"
    )
)]
pub(crate) const WINDOWS_NOTE_ACTIONS: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Note",
        "Open Note",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in File Explorer",
        "Show in File Explorer",
    )),
    ActionSpec::Fixed(RowAction::other(RowActionKind::CopyPath, None, "Copy Path")),
    ActionSpec::Fixed(COPY_NAME),
    ActionSpec::Fixed(SET_HOTKEY),
];

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "macOS row-action table is swept by cross-OS tests"
    )
)]
pub(crate) const MAC_VAULT_ACTIONS: [ActionSpec; 4] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Vault",
        "Open Vault",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in Finder",
        "Show in Finder",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::CopyPath,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_ALT,
        )),
        "Copy Path",
    )),
    ActionSpec::Fixed(SET_HOTKEY),
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "Windows row-action table is swept by cross-OS tests"
    )
)]
pub(crate) const WINDOWS_VAULT_ACTIONS: [ActionSpec; 4] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Vault",
        "Open Vault",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in File Explorer",
        "Show in File Explorer",
    )),
    ActionSpec::Fixed(RowAction::other(RowActionKind::CopyPath, None, "Copy Path")),
    ActionSpec::Fixed(SET_HOTKEY),
];

#[cfg(not(target_os = "windows"))]
const NOTE_ACTIONS: &[ActionSpec] = &MAC_NOTE_ACTIONS;
#[cfg(target_os = "windows")]
const NOTE_ACTIONS: &[ActionSpec] = &WINDOWS_NOTE_ACTIONS;
#[cfg(not(target_os = "windows"))]
const VAULT_ACTIONS: &[ActionSpec] = &MAC_VAULT_ACTIONS;
#[cfg(target_os = "windows")]
const VAULT_ACTIONS: &[ActionSpec] = &WINDOWS_VAULT_ACTIONS;

pub(crate) const DAILY_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Daily Note",
        "Open Daily Note",
    )),
    ActionSpec::Fixed(SET_HOTKEY),
];

pub(crate) const CREATE_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Create Note",
    "Create Note",
))];

pub(crate) const ACCESS_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Files Settings",
    "Open Files Settings",
))];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopePhase {
    Closed,
    Loading,
    Loaded,
}

#[derive(Debug, Clone)]
enum ObsidianItem {
    Daily {
        stable_id: String,
        subtitle: String,
        vault_name: String,
    },
    Vault {
        stable_id: String,
        title: String,
        subtitle: String,
        path: String,
    },
    Note(NoteEntry),
}

impl ObsidianItem {
    fn stable_id(&self) -> &str {
        match self {
            ObsidianItem::Daily { stable_id, .. } | ObsidianItem::Vault { stable_id, .. } => {
                stable_id
            }
            ObsidianItem::Note(n) => &n.stable_id,
        }
    }
}

/// Snapshot of vaults shared with [`ObsidianTailPlugin`].
#[derive(Debug, Default)]
pub struct LoadedVaultsSnapshot {
    /// Vaults currently loaded while the Obsidian scope is open; empty when closed.
    pub vaults: Vec<VaultInfo>,
}

struct ObsidianState {
    enabled: bool,
    obsidian_installed: bool,
    phase: ScopePhase,
    generation: u64,
    home_override: Option<PathBuf>,
    blocked: Blocked,
}

struct ObsidianView {
    loading: bool,
    items: Vec<ObsidianItem>,
    keys: KeySet,
    is_available: bool,
}

impl ObsidianView {
    fn empty(flag_enabled: bool, setting_enabled: bool, obsidian_installed: bool) -> Self {
        Self {
            loading: false,
            items: Vec::new(),
            keys: KeySet::builder().build(),
            is_available: flag_enabled && setting_enabled && obsidian_installed,
        }
    }

    fn loading(flag_enabled: bool, setting_enabled: bool, obsidian_installed: bool) -> Self {
        Self {
            loading: true,
            items: Vec::new(),
            keys: KeySet::builder().build(),
            is_available: flag_enabled && setting_enabled && obsidian_installed,
        }
    }

    fn loaded(
        vaults: &[VaultInfo],
        notes: Vec<NoteEntry>,
        flag_enabled: bool,
        setting_enabled: bool,
        obsidian_installed: bool,
    ) -> Self {
        let multi_vault = vaults.len() >= 2;
        let mut items = Vec::with_capacity(vaults.len() * 2 + notes.len());
        for vault in vaults {
            items.push(ObsidianItem::Daily {
                stable_id: format!("daily/{}", vault.id),
                subtitle: if multi_vault {
                    vault.name.clone()
                } else {
                    String::new()
                },
                vault_name: vault.name.clone(),
            });
            items.push(ObsidianItem::Vault {
                stable_id: format!("vault/{}", vault.id),
                title: format!("Open Vault {}", vault.name),
                subtitle: vault.subtitle.clone(),
                path: vault.path.clone(),
            });
        }
        for note in notes {
            items.push(ObsidianItem::Note(note));
        }

        let mut builder = KeySet::builder();
        for item in &items {
            match item {
                ObsidianItem::Daily { vault_name, .. } => {
                    builder.push_item("Open Daily Note", &[vault_name.as_str()]);
                }
                ObsidianItem::Vault { title, .. } => {
                    builder.push_item(title, &["Open Vault"]);
                }
                ObsidianItem::Note(n) => {
                    builder.push_item(&n.title, &[n.vault_name.as_str()]);
                }
            }
        }
        Self {
            loading: false,
            items,
            keys: builder.build(),
            is_available: flag_enabled && setting_enabled && obsidian_installed,
        }
    }
}

fn is_valid_obsidian_stable_id(stable_id: &str) -> bool {
    if stable_id.chars().any(char::is_control) {
        return false;
    }
    if let Some(rest) = stable_id.strip_prefix("daily/") {
        return !rest.is_empty() && !rest.contains('/');
    }
    if let Some(rest) = stable_id.strip_prefix("vault/") {
        return !rest.is_empty() && !rest.contains('/');
    }
    if let Some(rest) = stable_id.strip_prefix("note/")
        && let Some((vault_id, rel)) = rest.split_once('/')
    {
        return !vault_id.is_empty() && !rel.is_empty();
    }
    false
}

impl PluginView for ObsidianView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.loading {
            out.push(Hit {
                plugin: PluginId::OBSIDIAN,
                slot: 0,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            return;
        }
        if q.folded.is_empty() {
            for idx in 0..self.items.len() {
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::OBSIDIAN,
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
        search_keys(&self.keys, PluginId::OBSIDIAN, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if self.loading {
            return Some(Row {
                kind: RecordKind::Command,
                title: "Reading notes\u{2026}",
                subtitle: "",
                icon_key: "obsidian.loading",
                accessory: "",
                stable_id: LOADING_STABLE_ID,
                title_is_key: false,
                arg: "",
            });
        }
        let item = self.items.get(hit.slot as usize)?;
        let title_is_key = hit.key_index == self.keys.title_key(hit.slot);
        Some(match item {
            ObsidianItem::Daily {
                stable_id,
                subtitle,
                ..
            } => Row {
                kind: RecordKind::Command,
                title: "Open Daily Note",
                subtitle,
                icon_key: "obsidian.daily",
                accessory: "",
                stable_id,
                title_is_key,
                arg: "",
            },
            ObsidianItem::Vault {
                stable_id,
                title,
                subtitle,
                path,
            } => Row {
                kind: RecordKind::Project,
                title,
                subtitle,
                icon_key: path,
                accessory: "",
                stable_id,
                title_is_key,
                arg: "",
            },
            ObsidianItem::Note(note) => Row {
                kind: RecordKind::Note,
                title: &note.title,
                subtitle: &note.subtitle,
                icon_key: &note.abs_path,
                accessory: "",
                stable_id: &note.stable_id,
                title_is_key,
                arg: "",
            },
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        if self.loading || stable_id == LOADING_STABLE_ID {
            return None;
        }
        self.items
            .iter()
            .position(|item| item.stable_id() == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }

    fn has_item(&self, stable_id: &str) -> bool {
        self.is_available && is_valid_obsidian_stable_id(stable_id)
    }
}

/// Built-in plugin listing Obsidian vaults, daily notes, and notes in `Scope::Obsidian`.
pub struct ObsidianPlugin {
    flag_enabled: bool,
    default_home: Option<PathBuf>,
    state: Arc<Mutex<ObsidianState>>,
    view: Arc<ArcSwap<ObsidianView>>,
    loaded_vaults: Arc<ArcSwap<LoadedVaultsSnapshot>>,
    loader: ScopeLoader,
    search: Arc<Shared>,
    presence: Arc<IntegrationPresence>,
    on_presence_changed: Arc<dyn Fn() + Send + Sync>,
}

impl ObsidianPlugin {
    /// Creates a new Obsidian plugin and returns a shared handle for [`ObsidianTailPlugin`].
    #[must_use]
    pub(crate) fn new(
        flag_enabled: bool,
        default_home: Option<PathBuf>,
        closing: Arc<AtomicBool>,
        search: Arc<Shared>,
        presence: Arc<IntegrationPresence>,
        on_presence_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> (Self, Arc<ArcSwap<LoadedVaultsSnapshot>>) {
        let initial = ObsidianView::empty(flag_enabled, false, false);
        let loaded_vaults = Arc::new(ArcSwap::from_pointee(LoadedVaultsSnapshot::default()));
        let plugin = Self {
            flag_enabled,
            default_home,
            state: Arc::new(Mutex::new(ObsidianState {
                enabled: false,
                obsidian_installed: false,
                phase: ScopePhase::Closed,
                generation: 0,
                home_override: None,
                blocked: Blocked::default(),
            })),
            view: Arc::new(ArcSwap::from_pointee(initial)),
            loaded_vaults: Arc::clone(&loaded_vaults),
            loader: ScopeLoader::new(closing),
            search,
            presence,
            on_presence_changed,
        };
        (plugin, loaded_vaults)
    }

    /// Sets the integration home directory override (test hook only).
    pub fn set_home_override(&self, home: PathBuf) {
        let mut st = lock(&self.state);
        st.home_override = Some(home);
    }

    /// Updates the blocked path list (mirrors `flash_files_set_blocked`).
    pub fn set_blocked(&self, blocked: Blocked) {
        let mut st = lock(&self.state);
        st.blocked = blocked;
    }

    /// Applies persisted `[obsidian]` settings at core startup.
    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) {
        let enabled = values
            .get(OBSIDIAN_ENABLED_KEY)
            .and_then(crate::settings::Value::as_bool)
            .unwrap_or(false);
        let changed = {
            let mut st = lock(&self.state);
            st.enabled = enabled;
            let c = self.sync_presence(&st);
            self.refresh_idle_view(&st);
            c
        };
        if changed {
            (self.on_presence_changed)();
        }
    }

    /// Starts a scope load if the scope is currently closed and the plugin is active.
    pub fn ensure_loading(&self) {
        if !self.flag_enabled {
            return;
        }
        let mut st = lock(&self.state);
        if !st.enabled || !st.obsidian_installed || st.phase != ScopePhase::Closed {
            return;
        }
        st.phase = ScopePhase::Loading;
        st.generation = st.generation.wrapping_add(1);
        let old = self.view.swap(Arc::new(ObsidianView::loading(
            self.flag_enabled,
            st.enabled,
            st.obsidian_installed,
        )));
        self.loader.defer_drop(old);
        self.trigger_loader();
    }

    /// Releases the loaded vaults and notes and cancels any running load.
    pub fn leave_scope(&self) {
        let dropped = {
            let mut st = lock(&self.state);
            self.loader.cancel();
            st.generation = st.generation.wrapping_add(1);
            if st.phase == ScopePhase::Closed {
                return;
            }
            st.phase = ScopePhase::Closed;
            let old_v = self.view.swap(Arc::new(ObsidianView::empty(
                self.flag_enabled,
                st.enabled,
                st.obsidian_installed,
            )));
            let old_vaults = self
                .loaded_vaults
                .swap(Arc::new(LoadedVaultsSnapshot::default()));
            (old_v, old_vaults)
        };
        self.loader.defer_drop(dropped);
    }

    /// Cancels and joins the loader thread on core shutdown.
    pub fn shutdown(&self) {
        self.loader.shutdown();
    }

    fn sync_presence(&self, st: &ObsidianState) -> bool {
        let present = self.flag_enabled && st.enabled && st.obsidian_installed;
        self.presence.set_obsidian(present)
    }

    fn refresh_idle_view(&self, st: &ObsidianState) {
        if st.phase != ScopePhase::Closed {
            return;
        }
        let old = self.view.swap(Arc::new(ObsidianView::empty(
            self.flag_enabled,
            st.enabled,
            st.obsidian_installed,
        )));
        self.loader.defer_drop(old);
    }

    fn trigger_loader(&self) {
        let state = Arc::clone(&self.state);
        let view = Arc::clone(&self.view);
        let loaded_vaults = Arc::clone(&self.loaded_vaults);
        let search = Arc::clone(&self.search);
        let flag_enabled = self.flag_enabled;
        let default_home = self.default_home.clone();

        self.loader.trigger(move |cancel| {
            let started = Instant::now();
            let (run_gen, home_opt, blocked) = {
                let st = lock(&state);
                if !st.enabled || st.phase == ScopePhase::Closed || cancel.load(Ordering::Acquire) {
                    return;
                }
                let home = st
                    .home_override
                    .clone()
                    .or_else(|| default_home.clone())
                    .or_else(std::env::home_dir);
                (st.generation, home, st.blocked.clone())
            };
            let Some(home) = home_opt else {
                return;
            };
            #[cfg(target_os = "linux")]
            let app_support = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map_or_else(|| home.join(".config"), PathBuf::from);
            #[cfg(not(target_os = "linux"))]
            let app_support = home.join("Library").join("Application Support");
            let loaded = load_obsidian_default(&home, &app_support, &blocked, cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let vault_count = loaded.vaults.len();
            let note_count = loaded.notes.len();
            let truncated = loaded.truncated;

            let swapped = {
                let mut st = lock(&state);
                if !st.enabled
                    || st.phase == ScopePhase::Closed
                    || st.generation != run_gen
                    || cancel.load(Ordering::Acquire)
                {
                    None
                } else {
                    st.phase = ScopePhase::Loaded;
                    let new_view = ObsidianView::loaded(
                        &loaded.vaults,
                        loaded.notes,
                        flag_enabled,
                        st.enabled,
                        st.obsidian_installed,
                    );
                    let old_view = view.swap(Arc::new(new_view));
                    let old_vaults = loaded_vaults.swap(Arc::new(LoadedVaultsSnapshot {
                        vaults: loaded.vaults,
                    }));
                    Some((old_view, old_vaults))
                }
            };
            if let Some(old) = swapped {
                drop(old);
                info!(
                    target: "flash::core",
                    vaults = vault_count,
                    notes = note_count,
                    truncated,
                    elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "obsidian scope loaded"
                );
                search.mark_stale();
            }
        });
    }
}

fn has_obsidian_app(records: &[AppRecord]) -> bool {
    #[cfg(target_os = "macos")]
    {
        records.iter().any(|r| r.stable_id == MACOS_OBSIDIAN_APP_ID)
    }
    #[cfg(target_os = "linux")]
    {
        use crate::plugins::projects::sources::LINUX_OBSIDIAN_APP_IDS;
        let _ = MACOS_OBSIDIAN_APP_ID;
        records
            .iter()
            .any(|r| LINUX_OBSIDIAN_APP_IDS.contains(&r.stable_id.as_str()))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (records, MACOS_OBSIDIAN_APP_ID);
        false
    }
}

impl Plugin for ObsidianPlugin {
    fn id(&self) -> u16 {
        PluginId::OBSIDIAN
    }

    fn name(&self) -> &'static str {
        "obsidian"
    }

    fn scope(&self) -> Scope {
        Scope::Obsidian
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        if scope != Scope::Obsidian || !self.flag_enabled {
            return false;
        }
        let st = lock(&self.state);
        st.enabled && st.obsidian_installed
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full() as Arc<dyn PluginView>
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::Obsidian {
            self.ensure_loading();
        }
        self.view()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled
            || stable_id == LOADING_STABLE_ID
            || stable_id.chars().any(char::is_control)
        {
            return Err(Error::NotFound { what: "obsidian" });
        }
        {
            let st = lock(&self.state);
            if !st.enabled || !st.obsidian_installed {
                return Err(Error::NotFound { what: "obsidian" });
            }
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }

        if let Some(vault_id) = stable_id.strip_prefix("daily/") {
            if vault_id.is_empty() || vault_id.contains('/') {
                return Err(Error::NotFound { what: "obsidian" });
            }
            return Ok(Action::OpenUrl(daily_note_uri(vault_id)));
        }

        if let Some(vault_id) = stable_id.strip_prefix("vault/") {
            if vault_id.is_empty() || vault_id.contains('/') {
                return Err(Error::NotFound { what: "obsidian" });
            }
            if pick == Pick::Alternate {
                let snap = self.loaded_vaults.load();
                if let Some(vault) = snap.vaults.iter().find(|v| v.id == vault_id) {
                    return Ok(Action::RevealFile(vault.path.clone()));
                }
            }
            return Ok(Action::OpenUrl(open_vault_uri(vault_id)));
        }

        if let Some(rest) = stable_id.strip_prefix("note/")
            && let Some((vault_id, rel)) = rest.split_once('/')
            && !vault_id.is_empty()
            && !rel.is_empty()
        {
            if pick == Pick::Alternate {
                let snap = self.loaded_vaults.load();
                if let Some(vault) = snap.vaults.iter().find(|v| v.id == vault_id) {
                    let mut abs = PathBuf::from(&vault.path);
                    for part in rel.split('/') {
                        abs.push(part);
                    }
                    return Ok(Action::RevealFile(abs.to_string_lossy().into_owned()));
                }
            }
            return Ok(Action::OpenUrl(open_note_uri(vault_id, rel)));
        }

        Err(Error::NotFound { what: "obsidian" })
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&OBSIDIAN_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        let mut presence_changed = false;
        let mut turned_off = false;
        match event {
            PluginEvent::AppsSync(records) => {
                let mut st = lock(&self.state);
                st.obsidian_installed = has_obsidian_app(records);
                presence_changed = self.sync_presence(&st);
                self.refresh_idle_view(&st);
            }
            PluginEvent::AppsChanged { added, removed } => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                let mut st = lock(&self.state);
                #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                let st = lock(&self.state);
                #[cfg(target_os = "macos")]
                {
                    if removed.contains(&MACOS_OBSIDIAN_APP_ID) {
                        st.obsidian_installed = false;
                    }
                    if has_obsidian_app(added) {
                        st.obsidian_installed = true;
                    }
                }
                #[cfg(target_os = "linux")]
                {
                    use crate::plugins::projects::sources::LINUX_OBSIDIAN_APP_IDS;
                    if removed.iter().any(|id| LINUX_OBSIDIAN_APP_IDS.contains(id)) {
                        st.obsidian_installed = false;
                    }
                    if has_obsidian_app(added) {
                        st.obsidian_installed = true;
                    }
                }
                #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                {
                    let _ = (added, removed);
                }
                presence_changed = self.sync_presence(&st);
                self.refresh_idle_view(&st);
            }
            PluginEvent::SettingsChanged { section, values }
                if *section == OBSIDIAN_SCHEMA.section =>
            {
                let enabled = values
                    .get(OBSIDIAN_ENABLED_KEY)
                    .and_then(crate::settings::Value::as_bool)
                    .unwrap_or(false);
                let mut st = lock(&self.state);
                let was_enabled = st.enabled;
                st.enabled = enabled;
                presence_changed = self.sync_presence(&st);
                if was_enabled && !enabled {
                    turned_off = true;
                }
                self.refresh_idle_view(&st);
            }
            _ => {}
        }
        if turned_off {
            self.leave_scope();
        }
        if presence_changed {
            (self.on_presence_changed)();
            return Ok(Reply::Changed);
        }
        Ok(Reply::None)
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == LOADING_STABLE_ID {
            return;
        }
        if stable_id.starts_with("daily/") {
            out.extend(&DAILY_ACTIONS);
        } else if stable_id.starts_with("vault/") {
            out.extend_for_os(VAULT_ACTIONS);
        } else {
            out.extend_for_os(NOTE_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(NOTE_ACTIONS, out);
        shortcuts_of(VAULT_ACTIONS, out);
        shortcuts_of(&DAILY_ACTIONS, out);
    }
}
