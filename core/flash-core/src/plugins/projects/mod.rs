//! Recent projects of installed editors (VS Code family, Zed, `JetBrains` IDEs, and Xcode).
//!
//! Reads nothing while disabled, when no supported editor is installed, or while the Projects
//! scope is closed. When the scope opens, a short-lived `flash-load` thread reads each present
//! source without locking or modifying its files, merges entries by position, and publishes an
//! immutable view. Leaving the scope releases the loaded view.

pub mod limits;
pub mod loader;
pub mod normalize;
pub mod readers;
pub mod sources;
pub mod uri;
pub(crate) use crate::xml;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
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
use crate::row_actions::{
    ActionSpec, ActionsOut, COPY_NAME, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace,
    SET_HOTKEY, SHORTCUT_MOD_ALT, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule};
use crate::sync::lock;

use self::loader::ScopeLoader;
use self::normalize::{
    NormalizeCounts, NormalizedProject, interleave_sources, normalize_source, parse_stable_id,
};
use self::readers::{
    filter_xcode_paths, read_jetbrains_source, read_vscode_source, read_zed_source,
};
use self::sources::{ACTIVE_SOURCES, SourceFamily, SourceSpec, find_source};

/// Setting key under `[projects]` enabling the Search Projects integration.
pub const PROJECTS_ENABLED_KEY: &str = "enabled";

/// Schema for the `[projects]` section in `config.toml`.
pub static PROJECTS_SCHEMA: Schema = Schema {
    section: "projects",
    settings: &[SettingDescriptor {
        key: PROJECTS_ENABLED_KEY,
        kind: SettingKind::Bool,
        default: "false",
        doc: "Lists the recent projects of installed editors in a Search Projects scope.",
        check: None,
        sync: SyncRule::Offer,
    }],
    check: None,
};

const LOADING_STABLE_ID: &str = "__loading__";

#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(
        dead_code,
        reason = "macOS row-action table is swept by cross-OS tests"
    )
)]
pub(crate) const MAC_ACTIONS: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Project",
        "Open Project",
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
    ActionSpec::Fixed(COPY_NAME),
    ActionSpec::Fixed(SET_HOTKEY),
];

#[cfg_attr(
    all(target_os = "macos", not(test)),
    expect(
        dead_code,
        reason = "Windows row-action table is swept by cross-OS tests"
    )
)]
pub(crate) const WINDOWS_ACTIONS: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Project",
        "Open Project",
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

#[cfg(target_os = "macos")]
const PROJECT_ACTIONS: &[ActionSpec] = &MAC_ACTIONS;

#[cfg(not(target_os = "macos"))]
const PROJECT_ACTIONS: &[ActionSpec] = &WINDOWS_ACTIONS;

/// Shared presence flags for the integration entry commands (`projects.search`, `obsidian.search`).
#[derive(Debug, Default)]
pub struct IntegrationPresence {
    projects: AtomicBool,
    obsidian: AtomicBool,
}

impl IntegrationPresence {
    /// Updates whether `projects.search` is present and returns true if the state changed.
    pub fn set_projects(&self, present: bool) -> bool {
        self.projects.swap(present, Ordering::AcqRel) != present
    }

    /// Updates whether `obsidian.search` is present and returns true if the state changed.
    pub fn set_obsidian(&self, present: bool) -> bool {
        self.obsidian.swap(present, Ordering::AcqRel) != present
    }

    /// True when `projects.search` should be present in the commands view.
    #[must_use]
    pub fn projects_present(&self) -> bool {
        self.projects.load(Ordering::Acquire)
    }

    /// True when `obsidian.search` should be present in the commands view.
    #[must_use]
    pub fn obsidian_present(&self) -> bool {
        self.obsidian.load(Ordering::Acquire)
    }
}

/// One currently installed editor matched to a source table entry.
#[derive(Debug, Clone)]
pub struct PresentSource {
    /// Static source specification.
    pub spec: SourceSpec,
    /// App launch value (bundle path on macOS).
    pub launch: String,
    /// App reveal path (executable path on Windows when populated).
    pub reveal_path: String,
    /// App display name shown in row subtitles.
    pub name: String,
}

impl PresentSource {
    pub(crate) fn app_path(&self) -> Option<&str> {
        #[cfg(target_os = "macos")]
        {
            (!self.launch.is_empty()).then_some(self.launch.as_str())
        }
        #[cfg(not(target_os = "macos"))]
        {
            (!self.reveal_path.is_empty()).then_some(self.reveal_path.as_str())
        }
    }
}

/// Current lifecycle phase of the projects scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopePhase {
    Closed,
    Loading,
    Loaded,
}

/// Mutable state guarded by one short-held mutex.
struct ProjectsState {
    enabled: bool,
    phase: ScopePhase,
    generation: u64,
    present: Vec<PresentSource>,
    home_override: Option<PathBuf>,
    blocked: Blocked,
    /// Per-source normalized rows kept only while `phase == Loaded` so a late Xcode supply can
    /// re-merge without re-reading the other editors.
    per_source: Vec<(usize, Vec<NormalizedProject>)>,
    pending_xcode: Option<Vec<String>>,
}

/// Immutable snapshot of the projects scope for one search.
struct ProjectsView {
    loading: bool,
    rows: Vec<NormalizedProject>,
    keys: KeySet,
    // Snapshot of existence checks so `has_item` works without a load.
    flag_enabled: bool,
    setting_enabled: bool,
    present_ids: Vec<String>,
}

impl ProjectsView {
    fn empty(flag_enabled: bool, setting_enabled: bool, present_ids: Vec<String>) -> Self {
        Self {
            loading: false,
            rows: Vec::new(),
            keys: KeySet::builder().build(),
            flag_enabled,
            setting_enabled,
            present_ids,
        }
    }

    fn loading(flag_enabled: bool, setting_enabled: bool, present_ids: Vec<String>) -> Self {
        Self {
            loading: true,
            rows: Vec::new(),
            keys: KeySet::builder().build(),
            flag_enabled,
            setting_enabled,
            present_ids,
        }
    }

    fn loaded(
        rows: Vec<NormalizedProject>,
        flag_enabled: bool,
        setting_enabled: bool,
        present_ids: Vec<String>,
    ) -> Self {
        let mut builder = KeySet::builder();
        for row in &rows {
            builder.push_item(&row.title, &[row.editor_name.as_str()]);
        }
        Self {
            loading: false,
            rows,
            keys: builder.build(),
            flag_enabled,
            setting_enabled,
            present_ids,
        }
    }
}

impl PluginView for ProjectsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.loading {
            out.push(Hit {
                plugin: PluginId::PROJECTS,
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
            for idx in 0..self.rows.len() {
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::PROJECTS,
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
        search_keys(&self.keys, PluginId::PROJECTS, q, out);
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
                title: "Reading recent projects\u{2026}",
                subtitle: "",
                icon_key: "projects.loading",
                accessory: "",
                stable_id: LOADING_STABLE_ID,
                title_is_key: false,
                arg: "",
            });
        }
        let item = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Project,
            title: &item.title,
            subtitle: &item.subtitle,
            icon_key: &item.icon_key,
            accessory: "",
            stable_id: &item.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        if self.loading || stable_id == LOADING_STABLE_ID {
            return None;
        }
        self.rows
            .iter()
            .position(|r| r.stable_id == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }

    fn has_item(&self, stable_id: &str) -> bool {
        if !self.flag_enabled || !self.setting_enabled || stable_id == LOADING_STABLE_ID {
            return false;
        }
        let Some((app_id, _paths)) = parse_stable_id(stable_id) else {
            return false;
        };
        self.present_ids.iter().any(|id| id == app_id)
    }
}

/// Built-in plugin listing recent projects of installed editors in `Scope::Projects`.
pub struct ProjectsPlugin {
    flag_enabled: bool,
    default_home: Option<PathBuf>,
    state: Arc<Mutex<ProjectsState>>,
    view: Arc<ArcSwap<ProjectsView>>,
    loader: ScopeLoader,
    search: Arc<Shared>,
    presence: Arc<IntegrationPresence>,
    on_presence_changed: Arc<dyn Fn() + Send + Sync>,
}

impl ProjectsPlugin {
    /// Creates a new projects plugin.
    #[must_use]
    pub(crate) fn new(
        flag_enabled: bool,
        default_home: Option<PathBuf>,
        closing: Arc<AtomicBool>,
        search: Arc<Shared>,
        presence: Arc<IntegrationPresence>,
        on_presence_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let initial = ProjectsView::empty(flag_enabled, false, Vec::new());
        Self {
            flag_enabled,
            default_home,
            state: Arc::new(Mutex::new(ProjectsState {
                enabled: false,
                phase: ScopePhase::Closed,
                generation: 0,
                present: Vec::new(),
                home_override: None,
                blocked: Blocked::default(),
                per_source: Vec::new(),
                pending_xcode: None,
            })),
            view: Arc::new(ArcSwap::from_pointee(initial)),
            loader: ScopeLoader::new(closing),
            search,
            presence,
            on_presence_changed,
        }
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

    /// Applies persisted `[projects]` settings at core startup.
    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) {
        let enabled = values
            .get(PROJECTS_ENABLED_KEY)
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

    /// True when the flag, setting, and at least one installed editor hold.
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.presence.projects_present()
    }

    /// Reads recent editor projects for `ctx.projects.list` without modifying scope phase,
    /// applying blocked-path filtering and `with_materialization_off`.
    #[must_use]
    pub(crate) fn snapshot_for_plugin(
        &self,
        query: &str,
        limit: usize,
    ) -> Vec<flash_plugin_protocol::data_caps::ProjectInfo> {
        if !self.flag_enabled || limit == 0 {
            return Vec::new();
        }
        let (present, home_opt, blocked, pending_xcode) = {
            let st = lock(&self.state);
            if !st.enabled || st.present.is_empty() {
                return Vec::new();
            }
            let home = st
                .home_override
                .clone()
                .or_else(|| self.default_home.clone())
                .or_else(std::env::home_dir);
            (
                st.present.clone(),
                home,
                st.blocked.clone(),
                st.pending_xcode.clone(),
            )
        };
        let Some(home) = home_opt else {
            return Vec::new();
        };
        let app_support = home.join("Library").join("Application Support");
        let cancel = AtomicBool::new(false);
        let mut counts = NormalizeCounts::default();
        let per_source = flash_index::qos::with_materialization_off(|| {
            load_all_sources(
                &present,
                pending_xcode.as_deref(),
                &home,
                &app_support,
                &blocked,
                &cancel,
                &mut counts,
            )
        });
        let slices: Vec<Vec<NormalizedProject>> = per_source.into_iter().map(|(_, v)| v).collect();
        let rows = interleave_sources(&slices, &mut counts);
        let needle = flash_search::fold(query.trim());
        rows.into_iter()
            .filter(|r| {
                needle.is_empty()
                    || flash_search::fold(&r.title).contains(&needle)
                    || flash_search::fold(&r.editor_name).contains(&needle)
                    || flash_search::fold(&r.subtitle).contains(&needle)
            })
            .take(limit)
            .map(|r| flash_plugin_protocol::data_caps::ProjectInfo {
                name: r.title,
                path: r.icon_key,
                editor: r.editor_name,
            })
            .collect()
    }

    /// Starts a scope load if the scope is currently closed and the plugin is active.
    pub fn ensure_loading(&self) {
        if !self.flag_enabled {
            return;
        }
        let mut st = lock(&self.state);
        if !st.enabled || st.present.is_empty() || st.phase != ScopePhase::Closed {
            return;
        }
        st.phase = ScopePhase::Loading;
        st.generation = st.generation.wrapping_add(1);
        let ids = st
            .present
            .iter()
            .map(|p| p.spec.app_id.to_owned())
            .collect();
        let old = self.view.swap(Arc::new(ProjectsView::loading(
            self.flag_enabled,
            st.enabled,
            ids,
        )));
        self.loader.defer_drop(old);
        self.trigger_loader();
    }

    /// Accepts app-supplied Xcode recent paths.
    pub fn supply_xcode(&self, paths: Vec<String>) {
        if !self.flag_enabled {
            return;
        }
        let mut st = lock(&self.state);
        if !st.enabled || st.phase == ScopePhase::Closed {
            return;
        }
        st.pending_xcode = Some(paths);
        self.trigger_loader();
    }

    /// Releases the loaded project list and cancels any running load.
    pub fn leave_scope(&self) {
        let dropped = {
            let mut st = lock(&self.state);
            self.loader.cancel();
            st.generation = st.generation.wrapping_add(1);
            if st.phase == ScopePhase::Closed {
                return;
            }
            st.phase = ScopePhase::Closed;
            st.pending_xcode = None;
            let per_source = std::mem::take(&mut st.per_source);
            let ids = st
                .present
                .iter()
                .map(|p| p.spec.app_id.to_owned())
                .collect();
            let old = self.view.swap(Arc::new(ProjectsView::empty(
                self.flag_enabled,
                st.enabled,
                ids,
            )));
            (old, per_source)
        };
        self.loader.defer_drop(dropped);
    }

    /// Cancels and joins the loader thread on core shutdown.
    pub fn shutdown(&self) {
        self.loader.shutdown();
    }

    fn sync_presence(&self, st: &ProjectsState) -> bool {
        let present = self.flag_enabled && st.enabled && !st.present.is_empty();
        self.presence.set_projects(present)
    }

    fn refresh_idle_view(&self, st: &ProjectsState) {
        if st.phase != ScopePhase::Closed {
            return;
        }
        let ids = st
            .present
            .iter()
            .map(|p| p.spec.app_id.to_owned())
            .collect();
        let old = self.view.swap(Arc::new(ProjectsView::empty(
            self.flag_enabled,
            st.enabled,
            ids,
        )));
        self.loader.defer_drop(old);
    }

    fn trigger_loader(&self) {
        let state = Arc::clone(&self.state);
        let view = Arc::clone(&self.view);
        let search = Arc::clone(&self.search);
        let flag_enabled = self.flag_enabled;
        let default_home = self.default_home.clone();

        self.loader.trigger(move |cancel| {
            run_projects_load(
                &state,
                &view,
                &search,
                flag_enabled,
                default_home.as_ref(),
                cancel,
            );
        });
    }
}

fn merge_late_xcode(
    mut existing: Vec<(usize, Vec<NormalizedProject>)>,
    present: &[PresentSource],
    xcode_paths: Option<Vec<String>>,
    home: &Path,
    blocked: &Blocked,
    counts: &mut NormalizeCounts,
) -> Vec<(usize, Vec<NormalizedProject>)> {
    if let Some(xcode_paths) = xcode_paths
        && let Some(xcode_src) = present
            .iter()
            .find(|s| matches!(s.spec.family, SourceFamily::Xcode))
    {
        let raw = filter_xcode_paths(&xcode_paths);
        let norm = normalize_source(
            xcode_src.spec.app_id,
            &xcode_src.name,
            &raw,
            home,
            blocked,
            counts,
        );
        if let Some(slot) = existing
            .iter_mut()
            .find(|(idx, _)| *idx == xcode_src.spec.index)
        {
            slot.1 = norm;
        } else {
            existing.push((xcode_src.spec.index, norm));
            existing.sort_by_key(|(idx, _)| *idx);
        }
    }
    existing
}

fn load_all_sources(
    present: &[PresentSource],
    pending_xcode: Option<&[String]>,
    home: &Path,
    app_support: &Path,
    blocked: &Blocked,
    cancel: &AtomicBool,
    counts: &mut NormalizeCounts,
) -> Vec<(usize, Vec<NormalizedProject>)> {
    let mut seen_dbs = HashSet::new();
    let mut collected = Vec::with_capacity(present.len());
    for src in present {
        if cancel.load(Ordering::Acquire) {
            return collected;
        }
        let raw = match src.spec.family {
            SourceFamily::VsCode => {
                let bundle = PathBuf::from(&src.launch);
                match read_vscode_source(&bundle, home, app_support, &mut seen_dbs, blocked) {
                    Ok(r) => r,
                    Err(_) => continue,
                }
            }
            SourceFamily::Zed { channel } => match read_zed_source(channel, app_support, blocked) {
                Ok(r) => r,
                Err(_) => continue,
            },
            SourceFamily::JetBrains { recent_file } => {
                let bundle = PathBuf::from(&src.launch);
                match read_jetbrains_source(&bundle, recent_file, home, app_support, blocked) {
                    Ok(r) => r,
                    Err(_) => continue,
                }
            }
            SourceFamily::Xcode => match pending_xcode {
                Some(paths) => filter_xcode_paths(paths),
                None => Vec::new(),
            },
        };
        let norm = normalize_source(src.spec.app_id, &src.name, &raw, home, blocked, counts);
        collected.push((src.spec.index, norm));
    }
    collected
}

fn run_projects_load(
    state: &Arc<Mutex<ProjectsState>>,
    view: &Arc<ArcSwap<ProjectsView>>,
    search: &Arc<Shared>,
    flag_enabled: bool,
    default_home: Option<&PathBuf>,
    cancel: &AtomicBool,
) {
    let started = Instant::now();
    let (run_gen, present, home_opt, blocked, pending_xcode, existing_per_source) = {
        let mut st = lock(state);
        if !st.enabled || st.phase == ScopePhase::Closed || cancel.load(Ordering::Acquire) {
            return;
        }
        let home = st
            .home_override
            .clone()
            .or_else(|| default_home.cloned())
            .or_else(std::env::home_dir);
        let xcode = st.pending_xcode.take();
        let existing = if st.phase == ScopePhase::Loaded && xcode.is_some() {
            Some(st.per_source.clone())
        } else {
            None
        };
        (
            st.generation,
            st.present.clone(),
            home,
            st.blocked.clone(),
            xcode,
            existing,
        )
    };

    let Some(home) = home_opt else {
        return;
    };
    let app_support = home.join("Library").join("Application Support");
    let mut counts = NormalizeCounts::default();

    let per_source = flash_index::qos::with_materialization_off(|| {
        if let Some(existing) = existing_per_source {
            merge_late_xcode(
                existing,
                &present,
                pending_xcode,
                &home,
                &blocked,
                &mut counts,
            )
        } else {
            load_all_sources(
                &present,
                pending_xcode.as_deref(),
                &home,
                &app_support,
                &blocked,
                cancel,
                &mut counts,
            )
        }
    });

    if cancel.load(Ordering::Acquire) {
        return;
    }

    let lists: Vec<Vec<NormalizedProject>> = per_source.iter().map(|(_, v)| v.clone()).collect();
    let merged = interleave_sources(&lists, &mut counts);
    let row_count = merged.len();

    let old_view = {
        let mut st = lock(state);
        if !st.enabled
            || st.phase == ScopePhase::Closed
            || st.generation != run_gen
            || cancel.load(Ordering::Acquire)
        {
            None
        } else {
            let ids = st
                .present
                .iter()
                .map(|p| p.spec.app_id.to_owned())
                .collect();
            st.phase = ScopePhase::Loaded;
            st.per_source = per_source;
            Some(view.swap(Arc::new(ProjectsView::loaded(
                merged,
                flag_enabled,
                st.enabled,
                ids,
            ))))
        }
    };

    if let Some(old) = old_view {
        drop(old);
        info!(
            target: "flash::core",
            sources = present.len(),
            rows = row_count,
            skipped_invalid = counts.invalid_path,
            skipped_long = counts.key_too_long,
            skipped_missing = counts.missing,
            skipped_capped = counts.capped,
            elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            "projects scope loaded"
        );
        search.mark_stale();
    }
}

pub(crate) fn update_present_from_sync(records: &[AppRecord]) -> Vec<PresentSource> {
    let mut out = Vec::new();
    for app in records {
        if let Some(spec) = find_source(ACTIVE_SOURCES, &app.stable_id) {
            out.push(PresentSource {
                spec,
                launch: app.launch.clone(),
                reveal_path: app.reveal_path.clone(),
                name: app.name.clone(),
            });
        }
    }
    out.sort_by_key(|p| p.spec.index);
    out
}

pub(crate) fn update_present_from_delta(
    present: &mut Vec<PresentSource>,
    added: &[AppRecord],
    removed: &[&str],
) {
    if !removed.is_empty() {
        present.retain(|p| !removed.contains(&p.spec.app_id));
    }
    for app in added {
        if let Some(spec) = find_source(ACTIVE_SOURCES, &app.stable_id) {
            present.retain(|p| p.spec.app_id != spec.app_id);
            present.push(PresentSource {
                spec,
                launch: app.launch.clone(),
                reveal_path: app.reveal_path.clone(),
                name: app.name.clone(),
            });
        }
    }
    present.sort_by_key(|p| p.spec.index);
}

impl Plugin for ProjectsPlugin {
    fn id(&self) -> u16 {
        PluginId::PROJECTS
    }

    fn name(&self) -> &'static str {
        "projects"
    }

    fn scope(&self) -> Scope {
        Scope::Projects
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        if scope != Scope::Projects || !self.flag_enabled {
            return false;
        }
        let st = lock(&self.state);
        st.enabled && !st.present.is_empty()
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
        if scope == Scope::Projects {
            self.ensure_loading();
        }
        self.view()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || stable_id == LOADING_STABLE_ID {
            return Err(Error::NotFound { what: "project" });
        }
        let (app_id, paths) =
            parse_stable_id(stable_id).ok_or(Error::NotFound { what: "project" })?;
        let (app_path, mode) = {
            let st = lock(&self.state);
            if !st.enabled {
                return Err(Error::NotFound { what: "project" });
            }
            let src = st
                .present
                .iter()
                .find(|s| s.spec.app_id == app_id)
                .ok_or(Error::NotFound { what: "project" })?;
            let path = src
                .app_path()
                .ok_or(Error::NotFound { what: "project" })?
                .to_owned();
            (path, src.spec.family.open_mode())
        };
        match pick {
            Pick::Primary => {
                let mut arg = String::with_capacity(app_path.len() + 64);
                arg.push_str(mode.as_str());
                arg.push('\n');
                arg.push_str(&app_path);
                for path in &paths {
                    arg.push('\n');
                    arg.push_str(path);
                }
                Ok(Action::OpenInApp(arg))
            }
            Pick::Alternate => Ok(Action::RevealFile(paths[0].clone())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&PROJECTS_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        let mut presence_changed = false;
        let mut turned_off = false;
        match event {
            PluginEvent::AppsSync(records) => {
                let mut st = lock(&self.state);
                st.present = update_present_from_sync(records);
                presence_changed = self.sync_presence(&st);
                self.refresh_idle_view(&st);
            }
            PluginEvent::AppsChanged { added, removed } => {
                let mut st = lock(&self.state);
                update_present_from_delta(&mut st.present, added, removed);
                presence_changed = self.sync_presence(&st);
                self.refresh_idle_view(&st);
            }
            PluginEvent::SettingsChanged { section, values }
                if *section == PROJECTS_SCHEMA.section =>
            {
                let enabled = values
                    .get(PROJECTS_ENABLED_KEY)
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
        out.extend(PROJECT_ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(PROJECT_ACTIONS, out);
    }
}

#[cfg(test)]
mod tests;
