//! Built-in `bookmarks` plugin (`Scope::Bookmarks`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use arc_swap::ArcSwap;
use flash_index::Blocked;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::apps::AppRecord;
use crate::plugins::front_tab::markdown_link;
use crate::plugins::projects::loader::ScopeLoader;
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of};
use crate::search::Shared;
use crate::settings::Value;
use crate::sync::lock;

use super::limits::MAX_BROWSER_RESULTS;
use super::profiles::{SkipCounts, discover_profiles};
use super::readers::{
    RawBookmarkEntry, ReadTimings, capped_url_key, merge_bookmarks, read_profile_bookmarks,
    validate_http_url, validate_title,
};
use super::sources::{ACTIVE_SOURCES, resolve_data_dir};
use super::{
    BROWSER_ROW_ACTIONS, BROWSERS_ENABLED_KEY, BROWSERS_SCHEMA, BrowsersTailFlags, ScopePhase,
    SuppliedBookmark, check_safari_blocked, format_browser_subtitle, log_browser_load,
    open_url_for_source, resolve_effective_home,
};

struct BookmarkEntry {
    stable_id: String,
    source_id: &'static str,
    title: String,
    subtitle: String,
    host: String,
    url: String,
    in_bar: bool,
}

struct BookmarksView {
    rows: Vec<BookmarkEntry>,
    keys: KeySet,
}

impl BookmarksView {
    fn empty() -> Self {
        Self {
            rows: Vec::new(),
            keys: KeySet::builder().build(),
        }
    }

    fn from_merged(merged: Vec<RawBookmarkEntry>) -> Self {
        let mut builder = KeySet::builder();
        let mut rows = Vec::with_capacity(merged.len());
        for entry in merged {
            let folder_joined = entry.folders.join(" \u{203A} ");
            let url_no_scheme = entry
                .url
                .split_once("://")
                .filter(|(scheme, _)| {
                    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
                })
                .map_or(entry.url.as_str(), |(_, rest)| rest);
            let url_key = capped_url_key(url_no_scheme);

            let mut alts: Vec<&str> = Vec::with_capacity(3 + entry.folders.len());
            alts.push(url_key.as_str());
            alts.push(entry.source_name);
            if let Some(ref prof) = entry.profile_display {
                alts.push(prof.as_str());
            }
            for folder in &entry.folders {
                alts.push(folder.as_str());
            }
            builder.push_item(&entry.title, &alts);

            let detail = if folder_joined.is_empty() {
                entry.host.as_str()
            } else {
                folder_joined.as_str()
            };
            let subtitle = format_browser_subtitle(
                entry.source_name,
                entry.profile_display.as_deref(),
                detail,
            );
            let stable_id = format!(
                "{}/{}/{}",
                entry.source_id, entry.profile_folder, entry.bookmark_id
            );
            rows.push(BookmarkEntry {
                stable_id,
                source_id: entry.source_id,
                title: entry.title,
                subtitle,
                host: entry.host,
                url: entry.url,
                in_bar: entry.in_bar,
            });
        }
        Self {
            rows,
            keys: builder.build(),
        }
    }
}

impl PluginView for BookmarksView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            // Order learned frecency first, then bookmarks bar, then table/folder order.
            let mut order: Vec<(usize, f64)> = (0..self.rows.len())
                .map(|idx| {
                    let frecency = u32::try_from(idx)
                        .ok()
                        .map_or(f64::NEG_INFINITY, |slot| q.boosts.get(slot).1);
                    (idx, frecency)
                })
                .collect();
            order.sort_by(|&(a, fa), &(b, fb)| {
                fb.total_cmp(&fa)
                    .then_with(|| self.rows[b].in_bar.cmp(&self.rows[a].in_bar))
                    .then(a.cmp(&b))
            });
            for (rank, (idx, frecency)) in order.into_iter().take(MAX_BROWSER_RESULTS).enumerate() {
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::BOOKMARKS,
                        slot,
                        key_index: NO_KEY,
                        key: "",
                        tier: Tier::Exact,
                        score: u16::MAX.saturating_sub(u16::try_from(rank).unwrap_or(u16::MAX)),
                        title_len: 0,
                        pick: f64::NEG_INFINITY,
                        frecency,
                        exactness: 0,
                    });
                }
            }
            return;
        }
        search_keys(&self.keys, PluginId::BOOKMARKS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Bookmark,
            title: &entry.title,
            subtitle: &entry.subtitle,
            icon_key: &entry.url,
            accessory: &entry.host,
            stable_id: &entry.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.rows
            .iter()
            .position(|r| r.stable_id == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

struct BookmarksState {
    phase: ScopePhase,
    generation: u64,
    home_override: Option<PathBuf>,
    blocked: Blocked,
    apps: Vec<AppRecord>,
    /// File-read bookmarks kept only while `phase == Loaded` so a late Safari supply can merge.
    disk_entries: Vec<RawBookmarkEntry>,
    /// Safari bookmarks supplied while a load was in flight.
    pending_safari: Option<Vec<SuppliedBookmark>>,
}

/// Built-in plugin listing browser bookmarks in `Scope::Bookmarks`.
pub struct BookmarksPlugin {
    flag_enabled: bool,
    setting_enabled: Arc<AtomicBool>,
    tail_flags: Arc<BrowsersTailFlags>,
    config_home: Option<PathBuf>,
    cache_root: PathBuf,
    shared: Arc<Shared>,
    state: Arc<Mutex<BookmarksState>>,
    view: Arc<ArcSwap<BookmarksView>>,
    loader: ScopeLoader,
}

impl BookmarksPlugin {
    /// Creates the bookmarks plugin. Starts no thread and reads no files until the scope opens.
    #[must_use]
    pub(crate) fn new(
        flag_enabled: bool,
        setting_enabled: Arc<AtomicBool>,
        tail_flags: Arc<BrowsersTailFlags>,
        config_home: Option<PathBuf>,
        cache_root: PathBuf,
        shared: Arc<Shared>,
        closing: Arc<AtomicBool>,
    ) -> Self {
        Self {
            flag_enabled,
            setting_enabled,
            tail_flags,
            config_home,
            cache_root,
            shared,
            state: Arc::new(Mutex::new(BookmarksState {
                phase: ScopePhase::Closed,
                generation: 0,
                home_override: None,
                blocked: Blocked::default(),
                apps: Vec::new(),
                disk_entries: Vec::new(),
                pending_safari: None,
            })),
            view: Arc::new(ArcSwap::from_pointee(BookmarksView::empty())),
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

    /// Updates whether `[browsers] enabled` is turned on.
    pub fn set_enabled(&self, enabled: bool) {
        self.setting_enabled.store(enabled, Ordering::Release);
        if !enabled {
            self.leave_scope();
        }
    }

    /// Supplies Safari bookmarks read by the macOS app.
    ///
    /// During a load they are queued for the load to merge; when already loaded they are merged
    /// immediately into a fresh view and `RESULTS_STALE` is posted; when closed or disabled they
    /// are dropped.
    pub fn supply_safari(&self, supplied: Vec<SuppliedBookmark>) {
        if !self.flag_enabled || !self.setting_enabled.load(Ordering::Acquire) {
            return;
        }
        let merge_now = {
            let mut st = lock(&self.state);
            match st.phase {
                ScopePhase::Closed => None,
                ScopePhase::Loading => {
                    st.pending_safari = Some(supplied);
                    None
                }
                ScopePhase::Loaded => Some((st.generation, st.disk_entries.clone(), supplied)),
            }
        };
        let Some((load_gen, mut combined, supplied)) = merge_now else {
            return;
        };
        let mut skips = SkipCounts::default();
        combined.extend(convert_supplied_safari(supplied, &mut skips));
        let merged = merge_bookmarks(combined, &mut skips);
        let new_view = Arc::new(BookmarksView::from_merged(merged));

        #[cfg(test)]
        crate::test_support::load_hold::wait(&self.cache_root.join("supply"));

        let swapped_old = {
            let st = lock(&self.state);
            if st.phase == ScopePhase::Loaded && st.generation == load_gen {
                Some(self.view.swap(new_view))
            } else {
                None
            }
        };
        if let Some(old) = swapped_old {
            self.loader.defer_drop(old);
            self.shared.mark_stale();
        }
    }

    /// Triggers an on-demand bookmarks load if the scope is currently closed.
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
        st.disk_entries.clear();
        st.pending_safari = None;
        let (home, is_override) =
            resolve_effective_home(st.home_override.as_deref(), self.config_home.as_deref());
        let Some(home) = home else {
            st.phase = ScopePhase::Loaded;
            self.tail_flags
                .bookmarks_loading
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
            .bookmarks_loading
            .store(true, Ordering::Release);
        let blocked = st.blocked.clone();

        let state = Arc::clone(&self.state);
        let view_slot = Arc::clone(&self.view);
        let tail_flags = Arc::clone(&self.tail_flags);
        let shared = Arc::clone(&self.shared);
        let cache_root = self.cache_root.clone();

        self.loader.trigger(move |cancel| {
            run_bookmarks_load(
                cancel,
                run_gen,
                &home,
                is_override,
                &blocked,
                &cache_root,
                &state,
                &view_slot,
                &tail_flags,
                &shared,
            );
        });
    }

    /// Cancels any running load and releases the loaded bookmarks view off the caller's thread.
    pub fn leave_scope(&self) {
        let dropped = {
            let mut st = lock(&self.state);
            self.loader.cancel();
            st.generation = st.generation.wrapping_add(1);
            self.tail_flags
                .bookmarks_loading
                .store(false, Ordering::Release);
            if st.phase == ScopePhase::Closed {
                st.pending_safari = None;
                st.disk_entries.clear();
                None
            } else {
                st.phase = ScopePhase::Closed;
                st.pending_safari = None;
                let old_disk = std::mem::take(&mut st.disk_entries);
                let old = self.view.swap(Arc::new(BookmarksView::empty()));
                Some((old, old_disk))
            }
        };
        if let Some(dropped) = dropped {
            self.loader.defer_drop(dropped);
        }
    }

    /// Joins any running loader thread during core shutdown.
    pub fn shutdown(&self) {
        self.leave_scope();
        self.loader.shutdown();
    }
}

fn convert_supplied_safari(
    supplied: Vec<SuppliedBookmark>,
    skips: &mut SkipCounts,
) -> Vec<RawBookmarkEntry> {
    let mut out = Vec::with_capacity(supplied.len());
    for item in supplied {
        let Some((host, _)) = validate_http_url(&item.url, skips) else {
            continue;
        };
        let Some(title) = validate_title(&item.title, &host, skips) else {
            continue;
        };
        let folders: Vec<String> = item
            .folder
            .split('\n')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let in_bar = folders
            .first()
            .is_some_and(|f| f.eq_ignore_ascii_case("Favorites") || f == "BookmarksBar");
        out.push(RawBookmarkEntry {
            source_id: "safari",
            source_name: "Safari",
            profile_folder: "default".to_owned(),
            profile_display: None,
            bookmark_id: item.id,
            url: item.url,
            host,
            title,
            folders,
            in_bar,
        });
    }
    out
}

fn collect_disk_bookmarks(
    cancel: &AtomicBool,
    home: &Path,
    is_override: bool,
    blocked: &Blocked,
    cache_root: &Path,
    timings: &mut ReadTimings,
    skips: &mut SkipCounts,
) -> Option<(Vec<RawBookmarkEntry>, usize, usize)> {
    let mut disk_entries = Vec::new();
    let mut sources_read = 0usize;
    let mut profiles_read = 0usize;

    for source in ACTIVE_SOURCES {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let data_dir = resolve_data_dir(source, home, is_override);
        let profiles = discover_profiles(source, &data_dir, home, blocked, skips);
        if profiles.is_empty() {
            continue;
        }
        sources_read += 1;
        let show_profile = profiles.len() >= 2;
        for profile in &profiles {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            profiles_read += 1;
            let mut rows = read_profile_bookmarks(
                source,
                profile,
                show_profile,
                home,
                cache_root,
                blocked,
                timings,
                skips,
            );
            disk_entries.append(&mut rows);
        }
    }
    Some((disk_entries, sources_read, profiles_read))
}

#[expect(
    clippy::too_many_arguments,
    reason = "loader worker closure carries snapshot inputs and shared handles"
)]
fn run_bookmarks_load(
    cancel: &AtomicBool,
    run_gen: u64,
    home: &Path,
    is_override: bool,
    blocked: &Blocked,
    cache_root: &Path,
    state: &Arc<Mutex<BookmarksState>>,
    view_slot: &Arc<ArcSwap<BookmarksView>>,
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

    let mut timings = ReadTimings::default();
    let mut skips = SkipCounts::default();
    let Some((disk_entries, sources_read, profiles_read)) = collect_disk_bookmarks(
        cancel,
        home,
        is_override,
        blocked,
        cache_root,
        &mut timings,
        &mut skips,
    ) else {
        return;
    };

    let raw_count = disk_entries.len();
    let disk_merged = merge_bookmarks(disk_entries, &mut skips);
    let mut pending_safari = {
        let mut st = lock(state);
        if st.phase != ScopePhase::Loading
            || st.generation != run_gen
            || cancel.load(Ordering::Acquire)
        {
            return;
        }
        st.disk_entries.clone_from(&disk_merged);
        st.pending_safari.take()
    };

    let (merged_count, build_ms, old_view) = loop {
        let mut combined = disk_merged.clone();
        if let Some(safari_items) = pending_safari.take() {
            combined.extend(convert_supplied_safari(safari_items, &mut skips));
        }

        let build_start = Instant::now();
        let merged = merge_bookmarks(combined, &mut skips);
        let merged_count = merged.len();
        let new_view = Arc::new(BookmarksView::from_merged(merged));
        let build_ms = u64::try_from(build_start.elapsed().as_millis()).unwrap_or(u64::MAX);

        #[cfg(test)]
        crate::test_support::load_hold::wait(home);

        let mut st = lock(state);
        if st.phase != ScopePhase::Loading
            || st.generation != run_gen
            || cancel.load(Ordering::Acquire)
        {
            return;
        }
        if let Some(late_safari) = st.pending_safari.take() {
            drop(st);
            pending_safari = Some(late_safari);
            continue;
        }
        st.phase = ScopePhase::Loaded;
        tail_flags.bookmarks_loading.store(false, Ordering::Release);
        break (merged_count, build_ms, view_slot.swap(new_view));
    };
    drop(old_view);
    log_browser_load(
        "bookmarks",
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

impl Plugin for BookmarksPlugin {
    fn id(&self) -> u16 {
        PluginId::BOOKMARKS
    }

    fn name(&self) -> &'static str {
        "bookmarks"
    }

    fn scope(&self) -> Scope {
        Scope::Bookmarks
    }

    fn learns(&self) -> bool {
        true
    }

    fn learns_queries(&self, _stable_id: &str) -> bool {
        false
    }

    fn allows_shortcut(&self, _stable_id: &str) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::Bookmarks
            && self.flag_enabled
            && self.setting_enabled.load(Ordering::Acquire)
    }

    fn row_cap(&self, _scope: Scope) -> Option<usize> {
        Some(MAX_BROWSER_RESULTS)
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
        if scope == Scope::Bookmarks {
            self.ensure_loading();
        }
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled || !self.setting_enabled.load(Ordering::Acquire) {
            return Err(Error::NotFound { what: "bookmarks" });
        }
        let view = self.view.load();
        let Some(entry) = view.rows.iter().find(|r| r.stable_id == stable_id) else {
            return Err(Error::NotFound { what: "bookmarks" });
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
                let on = matches!(values.get(BROWSERS_ENABLED_KEY), Some(Value::Boolean(true)));
                self.set_enabled(on);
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
        if scope == Scope::Bookmarks {
            self.leave_scope();
        }
    }
}
