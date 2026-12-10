//! Built-in `browser_history` plugin (`Scope::BrowserHistory`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use arc_swap::ArcSwap;
use flash_index::Blocked;
use flash_search::{
    FoldedQuery, Hit, KeySet, NO_KEY, Query, RecencyKeys, Sink, Tier, search_keys_by_recency,
};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::clock::{CoreClock, age_of};
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::apps::AppRecord;
use crate::plugins::commands::CommandsPlugin;
use crate::plugins::front_tab::markdown_link;
use crate::plugins::projects::loader::ScopeLoader;
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of};
use crate::search::Shared;
use crate::settings::{Schema, Table, Value};
use crate::sync::lock;

use super::limits::{MAX_BROWSER_RESULTS, MAX_HISTORY_DAYS, MAX_KEY_URL_BYTES, MAX_TITLE_BYTES};
use super::profiles::{SkipCounts, discover_profiles};
use super::readers::{
    RawHistoryEntry, ReadTimings, capped_url_key, merge_history, read_profile_history,
};
use super::sources::{ACTIVE_SOURCES, resolve_data_dir};
use super::{
    BROWSER_ROW_ACTIONS, BROWSERS_ENABLED_KEY, BROWSERS_SCHEMA, BrowsersTailFlags, ScopePhase,
    check_safari_blocked, format_browser_subtitle, log_browser_load, open_url_for_source,
    resolve_effective_home,
};

const MS_PER_DAY: i64 = 86_400_000;

struct HistoryEntry {
    stable_id: String,
    source_id: &'static str,
    title: String,
    subtitle: String,
    url: String,
    last_visit_ms: i64,
}

struct HistoryView {
    rows: Vec<HistoryEntry>,
    recency: Vec<f64>,
    keys: KeySet,
    clock: Arc<CoreClock>,
}

impl HistoryView {
    fn empty(clock: Arc<CoreClock>) -> Self {
        Self {
            rows: Vec::new(),
            recency: Vec::new(),
            keys: KeySet::builder().build(),
            clock,
        }
    }

    fn from_merged(merged: Vec<RawHistoryEntry>, clock: Arc<CoreClock>) -> Self {
        let mut builder = KeySet::builder();
        let total = merged.len();
        #[expect(
            clippy::cast_precision_loss,
            reason = "MAX_HISTORY_ROWS is 20_000, exact in f64"
        )]
        let recency: Vec<f64> = (0..total).map(|idx| (total - idx) as f64).collect();
        let mut rows = Vec::with_capacity(total);
        for entry in merged {
            let url_key = capped_url_key(&entry.host_and_path);
            let mut alts: Vec<&str> = Vec::with_capacity(3);
            alts.push(url_key.as_str());
            alts.push(entry.source_name);
            if let Some(ref prof) = entry.profile_display {
                alts.push(prof.as_str());
            }
            builder.push_item(&entry.title, &alts);
            let subtitle = format_browser_subtitle(
                entry.source_name,
                entry.profile_display.as_deref(),
                &entry.host_and_path,
            );
            let stable_id = format!(
                "{}/{}/{}",
                entry.source_id, entry.profile_folder, entry.row_id
            );
            rows.push(HistoryEntry {
                stable_id,
                source_id: entry.source_id,
                title: entry.title,
                subtitle,
                url: entry.url,
                last_visit_ms: entry.last_visit_ms,
            });
        }
        Self {
            rows,
            recency,
            keys: builder.build(),
            clock,
        }
    }
}

impl PluginView for HistoryView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (idx, _) in self.rows.iter().take(MAX_BROWSER_RESULTS).enumerate() {
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::BROWSER_HISTORY,
                        slot,
                        key_index: NO_KEY,
                        key: "",
                        tier: Tier::Exact,
                        score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                        title_len: 0,
                        pick: f64::NEG_INFINITY,
                        frecency: f64::NEG_INFINITY,
                        exactness: 0,
                    });
                }
            }
            return;
        }
        search_keys_by_recency(
            &self.keys,
            PluginId::BROWSER_HISTORY,
            RecencyKeys {
                recency: &self.recency,
                max_key_bytes: MAX_TITLE_BYTES.max(MAX_KEY_URL_BYTES),
            },
            q,
            out,
        );
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.rows.get(hit.slot as usize)?;
        scratch.accessory.clear();
        age_of(
            self.clock.now_ms(),
            entry.last_visit_ms,
            &mut scratch.accessory,
        );
        Some(Row {
            kind: RecordKind::WebPage,
            title: &entry.title,
            subtitle: &entry.subtitle,
            icon_key: &entry.url,
            accessory: &scratch.accessory,
            stable_id: &entry.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }
}

struct HistoryState {
    phase: ScopePhase,
    generation: u64,
    home_override: Option<PathBuf>,
    blocked: Blocked,
    apps: Vec<AppRecord>,
}

/// Built-in plugin listing visited browser pages in `Scope::BrowserHistory`.
pub struct BrowserHistoryPlugin {
    flag_enabled: bool,
    setting_enabled: Arc<AtomicBool>,
    tail_flags: Arc<BrowsersTailFlags>,
    commands: Arc<CommandsPlugin>,
    config_home: Option<PathBuf>,
    cache_root: PathBuf,
    clock: Arc<CoreClock>,
    shared: Arc<Shared>,
    state: Arc<Mutex<HistoryState>>,
    view: Arc<ArcSwap<HistoryView>>,
    loader: ScopeLoader,
}

impl BrowserHistoryPlugin {
    /// Creates the browser history plugin. Starts no thread and reads no files until the scope opens.
    #[expect(
        clippy::too_many_arguments,
        reason = "plugin wiring takes feature flag, shared atomic switches, commands handle, paths, clock, and shutdown signal"
    )]
    #[must_use]
    pub(crate) fn new(
        flag_enabled: bool,
        setting_enabled: Arc<AtomicBool>,
        tail_flags: Arc<BrowsersTailFlags>,
        commands: Arc<CommandsPlugin>,
        config_home: Option<PathBuf>,
        cache_root: PathBuf,
        clock: Arc<CoreClock>,
        shared: Arc<Shared>,
        closing: Arc<AtomicBool>,
    ) -> Self {
        let view = Arc::new(ArcSwap::from_pointee(HistoryView::empty(Arc::clone(
            &clock,
        ))));
        Self {
            flag_enabled,
            setting_enabled,
            tail_flags,
            commands,
            config_home,
            cache_root,
            clock,
            shared,
            state: Arc::new(Mutex::new(HistoryState {
                phase: ScopePhase::Closed,
                generation: 0,
                home_override: None,
                blocked: Blocked::default(),
                apps: Vec::new(),
            })),
            view,
            loader: ScopeLoader::new(closing),
        }
    }

    /// Sets the test-only integration home directory override.
    pub fn set_home_override(&self, home: PathBuf) {
        lock(&self.state).home_override = Some(home);
    }

    /// Updates the blocked path list (e.g., `~/Library/Safari` without Full Disk Access).
    pub fn set_blocked(&self, blocked: Blocked) {
        lock(&self.state).blocked = blocked;
    }

    /// Applies the `[browsers]` settings table (initial load or live update).
    pub fn apply_settings(&self, values: &Table) {
        let on = matches!(values.get(BROWSERS_ENABLED_KEY), Some(Value::Boolean(true)));
        self.set_enabled(on);
    }

    /// Updates whether `[browsers] enabled` is turned on.
    pub fn set_enabled(&self, enabled: bool) {
        self.setting_enabled.store(enabled, Ordering::Release);
        let _ = self.commands.set_browsers_enabled(enabled);
        if !enabled {
            self.leave_scope();
        }
    }

    /// Triggers an on-demand history load if the scope is currently closed.
    pub fn ensure_loading(&self) {
        if !self.flag_enabled || !self.setting_enabled.load(Ordering::Acquire) {
            return;
        }
        let mut st = lock(&self.state);
        if st.phase != ScopePhase::Closed {
            return;
        }
        st.generation = st.generation.wrapping_add(1);
        let run_gen = st.generation;
        let (home, is_override) =
            resolve_effective_home(st.home_override.as_deref(), self.config_home.as_deref());
        let Some(home) = home else {
            st.phase = ScopePhase::Loaded;
            self.tail_flags
                .history_loading
                .store(false, Ordering::Release);
            self.tail_flags
                .safari_blocked
                .store(false, Ordering::Release);
            drop(st);
            self.shared.mark_stale();
            return;
        };
        st.phase = ScopePhase::Loading;
        self.tail_flags
            .history_loading
            .store(true, Ordering::Release);
        let blocked = st.blocked.clone();

        let state = Arc::clone(&self.state);
        let view_slot = Arc::clone(&self.view);
        let tail_flags = Arc::clone(&self.tail_flags);
        let shared = Arc::clone(&self.shared);
        let clock = Arc::clone(&self.clock);
        let cache_root = self.cache_root.clone();

        self.loader.trigger(move |cancel| {
            run_history_load(
                cancel,
                run_gen,
                &home,
                is_override,
                &blocked,
                &cache_root,
                &clock,
                &state,
                &view_slot,
                &tail_flags,
                &shared,
            );
        });
    }

    /// Cancels any running load and releases the loaded history view off the caller's thread.
    pub fn leave_scope(&self) {
        let old = {
            let mut st = lock(&self.state);
            self.loader.cancel();
            st.generation = st.generation.wrapping_add(1);
            let was_open = st.phase != ScopePhase::Closed;
            st.phase = ScopePhase::Closed;
            self.tail_flags
                .history_loading
                .store(false, Ordering::Release);
            if was_open {
                Some(
                    self.view
                        .swap(Arc::new(HistoryView::empty(Arc::clone(&self.clock)))),
                )
            } else {
                None
            }
        };
        if let Some(old) = old {
            self.loader.defer_drop(old);
        }
    }

    /// Joins any running loader thread during core shutdown.
    pub fn shutdown(&self) {
        self.leave_scope();
        self.loader.shutdown();
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "loader worker closure carries snapshot inputs and shared handles"
)]
fn run_history_load(
    cancel: &AtomicBool,
    run_gen: u64,
    home: &Path,
    is_override: bool,
    blocked: &Blocked,
    cache_root: &Path,
    clock: &Arc<CoreClock>,
    state: &Arc<Mutex<HistoryState>>,
    view_slot: &Arc<ArcSwap<HistoryView>>,
    tail_flags: &Arc<BrowsersTailFlags>,
    shared: &Shared,
) {
    let safari_blocked = check_safari_blocked(home, is_override, blocked);
    {
        let st = lock(state);
        if st.phase != ScopePhase::Loading
            || st.generation != run_gen
            || cancel.load(Ordering::Acquire)
        {
            return;
        }
        tail_flags
            .safari_blocked
            .store(safari_blocked, Ordering::Release);
    }

    let cutoff_unix_ms = clock.now_ms().saturating_sub(MAX_HISTORY_DAYS * MS_PER_DAY);
    let mut timings = ReadTimings::default();
    let mut skips = SkipCounts::default();
    let mut all_entries: Vec<RawHistoryEntry> = Vec::new();
    let mut sources_read = 0usize;
    let mut profiles_read = 0usize;

    for source in ACTIVE_SOURCES {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let data_dir = resolve_data_dir(source, home, is_override);
        let profiles = discover_profiles(source, &data_dir, home, blocked, &mut skips);
        if profiles.is_empty() {
            continue;
        }
        sources_read += 1;
        let show_profile = profiles.len() >= 2;
        for profile in &profiles {
            if cancel.load(Ordering::Acquire) {
                return;
            }
            profiles_read += 1;
            let mut rows = read_profile_history(
                source,
                profile,
                show_profile,
                cutoff_unix_ms,
                home,
                cache_root,
                blocked,
                &mut timings,
                &mut skips,
            );
            all_entries.append(&mut rows);
        }
    }

    if cancel.load(Ordering::Acquire) {
        return;
    }
    let raw_count = all_entries.len();
    let build_start = Instant::now();
    let merged = merge_history(all_entries, &mut skips);
    let merged_count = merged.len();
    let new_view = Arc::new(HistoryView::from_merged(merged, Arc::clone(clock)));
    let build_ms = u64::try_from(build_start.elapsed().as_millis()).unwrap_or(u64::MAX);

    #[cfg(test)]
    crate::test_support::load_hold::wait(home);

    let old_view = {
        let mut st = lock(state);
        if st.phase != ScopePhase::Loading
            || st.generation != run_gen
            || cancel.load(Ordering::Acquire)
        {
            None
        } else {
            st.phase = ScopePhase::Loaded;
            tail_flags.history_loading.store(false, Ordering::Release);
            Some(view_slot.swap(new_view))
        }
    };
    let Some(old_view) = old_view else {
        return;
    };
    drop(old_view);
    log_browser_load(
        "history",
        sources_read,
        profiles_read,
        raw_count,
        merged_count,
        timings,
        build_ms,
        &skips,
    );
    shared.mark_stale();
}

impl Plugin for BrowserHistoryPlugin {
    fn id(&self) -> u16 {
        PluginId::BROWSER_HISTORY
    }

    fn name(&self) -> &'static str {
        "browser_history"
    }

    fn scope(&self) -> Scope {
        Scope::BrowserHistory
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::BrowserHistory
            && self.flag_enabled
            && self.setting_enabled.load(Ordering::Acquire)
    }

    fn row_cap(&self, _scope: Scope) -> Option<usize> {
        Some(MAX_BROWSER_RESULTS)
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&BROWSERS_SCHEMA)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::BrowserHistory {
            self.ensure_loading();
        }
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || !self.setting_enabled.load(Ordering::Acquire) {
            return Err(Error::NotFound {
                what: "browser_history",
            });
        }
        let view = self.view.load();
        let Some(entry) = view.rows.iter().find(|r| r.stable_id == stable_id) else {
            return Err(Error::NotFound {
                what: "browser_history",
            });
        };
        match pick {
            Pick::Primary => {
                let apps = lock(&self.state).apps.clone();
                Ok(open_url_for_source(entry.source_id, &entry.url, &apps))
            }
            Pick::Alternate => Ok(Action::OpenUrl(entry.url.clone())),
            Pick::Action3 => Ok(Action::CopyText(markdown_link(&entry.title, &entry.url))),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::AppsSync(apps) => {
                lock(&self.state).apps = (*apps).to_vec();
            }
            PluginEvent::AppsChanged { added, removed } => {
                let mut st = lock(&self.state);
                st.apps.retain(|a| !removed.contains(&a.stable_id.as_str()));
                for app in *added {
                    if let Some(slot) = st.apps.iter_mut().find(|a| a.stable_id == app.stable_id) {
                        *slot = app.clone();
                    } else {
                        st.apps.push(app.clone());
                    }
                }
            }
            PluginEvent::SettingsChanged { section, values }
                if *section == BROWSERS_SCHEMA.section =>
            {
                self.apply_settings(values);
                return Ok(Reply::Changed);
            }
            _ => {}
        }
        Ok(Reply::None)
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(BROWSER_ROW_ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(BROWSER_ROW_ACTIONS, out);
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::BrowserHistory {
            self.leave_scope();
        }
    }
}
