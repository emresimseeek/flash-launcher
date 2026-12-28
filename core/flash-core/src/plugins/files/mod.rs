//! The files plugin: file and folder names from the index, found
//! by name, and by folder with '/'.
//!
//! The index lives in `<data>/index/`. The indexer thread (`indexer/`) owns every
//! change to it and publishes a new [`FilesView`]; the search thread only loads the latest one.

mod actions;
pub mod batch_rename;
mod batch_rename_engine;
pub mod browse;
pub mod buffer_plugin;
pub mod buffer_state;
mod changes;
mod indexer;
pub mod large;
pub mod recent;
mod search;
mod settings;
mod shared;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
pub(crate) mod tests;
pub mod zip_writer;

use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_index::{Blocked, HiddenIds, IndexView, Pace, Priority};
use flash_search::{FoldedQuery, Hit, Query, Sink, Tier};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of_actions};
use crate::settings::{Schema, Table};

pub(crate) use self::actions::{
    ACTIONS as FILE_ACTIONS, EXTENDED_ACTIONS as FILE_EXTENDED_ACTIONS,
    SHOW_INFO as FILE_SHOW_INFO, file_actions_for_os,
};
#[cfg(test)]
pub(crate) use self::actions::{
    MAC_ACTIONS, MAC_EXTENDED_ACTIONS, MAC_SHOW_INFO, WINDOWS_ACTIONS, WINDOWS_EXTENDED_ACTIONS,
    WINDOWS_SHOW_INFO, file_actions, file_actions_with_options,
};
pub(crate) use self::changes::own_batch;
pub use self::changes::{FileChange, FileChangeKind, check_change_shape, is_clean_absolute};
pub(crate) use self::indexer::{IndexerConfig, IndexerHandle, spawn};
pub use self::settings::FILES_SCHEMA;
pub(crate) use self::settings::trim_end_separators;
pub(crate) use self::settings::{FilesSettings, fingerprint, same_folder_key};
#[cfg(test)]
use self::settings::{MAX_NAME_BYTES, MAX_SKIP_NAMES, backslashed};
pub(crate) use self::shared::{FilesShared, SearchKit};
pub use self::shared::{
    INDEX_FLAG_DISCARDED, INDEX_FLAG_STALE, INDEX_FLAG_TRUNCATED, INDEX_FLAG_UNREACHABLE,
    IndexRoot, IndexState, IndexStatus,
};
#[cfg(test)]
pub(crate) use crate::test_support::load_hold;

/// The folder inside the data folder that holds the index files. The config watcher
/// watches the data folder root only, so index writes never wake it.
pub const INDEX_DIR: &str = "index";

/// Root rows of the files plugin from this many non-space chars.
pub const ROOT_MIN_CHARS: usize = 3;
/// Most file rows in the root list.
pub const ROOT_ROW_CAP: usize = 5;
/// Below this many keys a search runs on the search thread alone.
pub const PARALLEL_FROM: usize = 65_536;

/// Longest path in a change, in bytes.
pub const MAX_CHANGE_PATH_BYTES: usize = 4096;
/// Most blocked paths.
pub const MAX_BLOCKED: usize = 64;
/// Most changes in one batch.
pub const MAX_CHANGES: usize = 65_536;
/// Most path text in one batch, and in all batches waiting for the indexer, in bytes.
pub const MAX_CHANGE_TEXT_BYTES: usize = 64 << 20;
pub use self::indexer::UNREACHABLE_KEEP_DAYS;

/// Cap on worker threads for one large file search: beyond 4 threads the merge overhead outweighs
/// the parallel scan speedup.
const MAX_SEARCH_WORKERS: usize = 4;
/// Cores left free for the UI and OS when choosing default file-search worker count.
const RESERVED_CORES: usize = 2;

/// Bitmask of optional feature toggles enabled on [`FilesPlugin`].
#[derive(Debug, Clone, Copy, Default)]
pub struct FileFeatures(u8);

impl FileFeatures {
    /// Extended file row-action entries.
    pub const FILE_ACTIONS: Self = Self(1 << 0);
    /// Save-as-quicklink row action.
    pub const TEXT_RECORDS: Self = Self(1 << 1);
    /// Show Info / Properties row action.
    pub const FILE_SELECTION: Self = Self(1 << 2);
    /// Pack-16A Browse Inside row action on folders.
    pub const PACK16_A: Self = Self(1 << 3);
    /// Pack-16B File Buffer row actions (`Add to File Buffer` / `Remove from File Buffer`).
    pub const PACK16_B: Self = Self(1 << 4);

    /// Sets or clears `flag` in this bitmask.
    #[must_use]
    pub const fn with(self, flag: Self, enabled: bool) -> Self {
        if enabled {
            Self(self.0 | flag.0)
        } else {
            Self(self.0 & !flag.0)
        }
    }

    pub(crate) const fn file_actions(self) -> bool {
        self.0 & Self::FILE_ACTIONS.0 != 0
    }

    pub(crate) const fn text_records(self) -> bool {
        self.0 & Self::TEXT_RECORDS.0 != 0
    }

    pub(crate) const fn file_selection(self) -> bool {
        self.0 & Self::FILE_SELECTION.0 != 0
    }

    pub(crate) const fn pack16_a(self) -> bool {
        self.0 & Self::PACK16_A.0 != 0
    }

    pub(crate) const fn pack16_b(self) -> bool {
        self.0 & Self::PACK16_B.0 != 0
    }
}

/// The files plugin.
pub struct FilesPlugin {
    shared: Arc<FilesShared>,
    pub(crate) features: FileFeatures,
    indexer: std::sync::OnceLock<IndexerHandle>,
    buffer: std::sync::OnceLock<Arc<buffer_state::FileBufferState>>,
}

impl std::fmt::Debug for FilesPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilesPlugin").finish_non_exhaustive()
    }
}

/// Workers of one large file search: `min(MAX_SEARCH_WORKERS, cores - RESERVED_CORES)`, at least 1.
#[must_use]
pub fn default_search_threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    cores
        .saturating_sub(RESERVED_CORES)
        .clamp(1, MAX_SEARCH_WORKERS)
}

impl FilesPlugin {
    /// A plugin with an empty index and only the base file actions.
    #[must_use]
    pub fn new(threads: Option<usize>, home: Option<PathBuf>) -> FilesPlugin {
        Self::with_actions(threads, home, false)
    }

    /// A plugin with an empty index; `file_actions` turns on the extended file row-action entries.
    #[must_use]
    pub fn with_actions(
        threads: Option<usize>,
        home: Option<PathBuf>,
        file_actions: bool,
    ) -> FilesPlugin {
        Self::with_features(threads, home, file_actions, false)
    }

    /// A plugin with an empty index and explicit feature flags.
    #[must_use]
    pub fn with_features(
        threads: Option<usize>,
        home: Option<PathBuf>,
        file_actions: bool,
        text_records: bool,
    ) -> FilesPlugin {
        Self::with_all_features(threads, home, file_actions, text_records, false)
    }

    /// A plugin with an empty index and all file-row feature toggles.
    #[must_use]
    pub fn with_all_features(
        threads: Option<usize>,
        home: Option<PathBuf>,
        file_actions: bool,
        text_records: bool,
        file_selection: bool,
    ) -> FilesPlugin {
        Self::with_feature_flags(
            threads,
            home,
            FileFeatures::default()
                .with(FileFeatures::FILE_ACTIONS, file_actions)
                .with(FileFeatures::TEXT_RECORDS, text_records)
                .with(FileFeatures::FILE_SELECTION, file_selection),
        )
    }

    /// A plugin with an empty index and explicit [`FileFeatures`] flags.
    #[must_use]
    pub fn with_feature_flags(
        threads: Option<usize>,
        home: Option<PathBuf>,
        features: FileFeatures,
    ) -> FilesPlugin {
        let workers = threads
            .unwrap_or_else(default_search_threads)
            .clamp(1, MAX_SEARCH_WORKERS);
        let search = Arc::new(SearchKit {
            workers,
            pool: Mutex::new(Vec::new()),
            #[cfg(test)]
            threads_seen: Mutex::new(Vec::new()),
            #[cfg(test)]
            slot_lookups: AtomicUsize::new(0),
        });
        let home = home.or_else(std::env::home_dir);
        FilesPlugin {
            shared: Arc::new(FilesShared {
                view: ArcSwap::from_pointee(FilesView {
                    index: IndexView::empty(),
                    search: Arc::clone(&search),
                    app_dirs: [flash_index::NO_PARENT; 2],
                    hidden_roots: 0,
                    hidden: None,
                }),
                settings: ArcSwap::from_pointee(FilesSettings::default()),
                blocked: ArcSwap::from_pointee(Blocked::default()),
                pace: Arc::new(Pace::new(Priority::Normal)),
                state: AtomicU32::new(IndexState::Loading as u32),
                cursor: AtomicU64::new(0),
                entries: AtomicU64::new(0),
                scanned: AtomicU64::new(0),
                skipped: AtomicU64::new(0),
                flags: AtomicU32::new(0),
                search,
                home,
                notices: std::sync::OnceLock::new(),
                on_published: std::sync::OnceLock::new(),
                is_scan_owed: std::sync::atomic::AtomicBool::new(false),
                #[cfg(test)]
                compact_at: AtomicUsize::new(0),
                #[cfg(test)]
                walk_threads: AtomicUsize::new(0),
                #[cfg(test)]
                indexer_class: AtomicU32::new(0),
                #[cfg(test)]
                fail_journal: std::sync::atomic::AtomicBool::new(false),
                #[cfg(test)]
                posted: Mutex::new(Vec::new()),
                #[cfg(test)]
                disk_reads: AtomicU64::new(0),
                #[cfg(test)]
                refuse_dir: Mutex::new(None),
                #[cfg(test)]
                walk_hook: Mutex::new(None),
                roots: ArcSwap::from_pointee(Vec::new()),
                #[cfg(test)]
                volume_probe: Mutex::new(None),
                #[cfg(test)]
                probe_calls: AtomicU64::new(0),
                #[cfg(test)]
                wall_clock_secs: AtomicU64::new(0),
                #[cfg(test)]
                hidden_builds: AtomicU64::new(0),
                #[cfg(test)]
                rescan_seams: indexer::RescanTestSeams::default(),
            }),
            features,
            indexer: std::sync::OnceLock::new(),
            buffer: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn attach_indexer(&self, indexer: IndexerHandle) {
        let _ = self.indexer.set(indexer);
    }

    pub(crate) fn attach_buffer(&self, buffer: Arc<buffer_state::FileBufferState>) {
        let _ = self.buffer.set(buffer);
    }

    pub(crate) fn buffer_row_action(
        &self,
        stable_id: &str,
    ) -> Option<crate::row_actions::RowAction> {
        if !self.features.pack16_b() {
            return None;
        }
        let buf = self.buffer.get()?;
        Some(if buf.contains(Path::new(stable_id)) {
            buffer_plugin::REMOVE_FROM_BUFFER_ACTION
        } else {
            buffer_plugin::ADD_TO_BUFFER_ACTION
        })
    }

    pub(crate) fn toggle_buffer_path(&self, stable_id: &str) -> Result<Action, Error> {
        if !self.features.pack16_b() {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let Some(buf) = self.buffer.get() else {
            return Err(Error::NotFound {
                what: "file_buffer",
            });
        };
        Ok(buffer_plugin::toggle_outcome_action(
            buf.toggle_path(Path::new(stable_id)),
        ))
    }

    pub(crate) fn shared(&self) -> &Arc<FilesShared> {
        &self.shared
    }

    /// Applies `[files]`: the start-up delivery and every change after it.
    pub(crate) fn apply_settings(&self, values: &Table) -> FilesSettings {
        let settings = FilesSettings::from_table(values, self.shared.home.as_deref());
        if settings.homeless > 0 {
            tracing::warn!(target: "flash::core", dropped = settings.homeless, "file index folders under ~ dropped: no home folder");
        }
        if settings.nested > 0 {
            tracing::warn!(target: "flash::core", dropped = settings.nested, "file index folders inside another one dropped");
        }
        self.shared.settings.store(Arc::new(settings.clone()));
        settings
    }

    /// Replaces the blocked list and says whether it changed. STALE follows at once, so a grant
    /// that empties the list asks the app for a scan; the entries below a newly blocked path are
    /// removed by the indexer, which the core asks next.
    pub(crate) fn set_blocked(&self, paths: &[&str]) -> bool {
        let blocked = Blocked::new(paths.iter().map(|p| trim_end_separators(p).to_owned()));
        if **self.shared.blocked.load() == blocked {
            return false;
        }
        self.shared.blocked.store(Arc::new(blocked));
        self.shared.restale();
        true
    }

    /// Sets how hard scans and the indexer work; a running walk takes it at its next folder.
    pub(crate) fn set_priority(&self, priority: Priority) {
        self.shared.pace.set(priority);
    }

    /// Live files and folders in the published view.
    #[must_use]
    pub fn entries(&self) -> u64 {
        self.shared.entries.load(Ordering::Acquire)
    }

    /// Replaces the published index view with an empty one, releasing any open memory map.
    pub(crate) fn clear_view(&self) {
        self.shared.publish(IndexView::empty(), 0, None);
    }

    /// Metadata-only in-RAM search for plugin `files.search` (`permissions.system: ["fileIndex"]`).
    /// Respects `is_alive`, hidden roots, and `blocked` paths; never reads file contents.
    #[must_use]
    pub(crate) fn search_metadata(
        &self,
        query: &str,
        limit: usize,
    ) -> Vec<flash_plugin_protocol::system_caps::IndexedFileInfo> {
        let view = self.shared.view.load();
        if view.index.is_empty() || limit == 0 {
            return Vec::new();
        }
        let blocked = self.shared.blocked.load();
        let mut fq = FoldedQuery::new();
        fq.set(query);
        let needle = fq.text();
        let mut out = Vec::with_capacity(limit.min(32));
        let mut path_buf = String::with_capacity(256);
        let len = view.index.len();
        for id in 0..len {
            if !view.index.is_alive(id) {
                continue;
            }
            if view.hidden_roots != 0 && view.hidden.as_ref().is_some_and(|h| h.contains(id)) {
                continue;
            }
            if !needle.is_empty() {
                let hay = view.index.folded(id).unwrap_or_else(|| view.index.name(id));
                if !hay.contains(needle) {
                    continue;
                }
            }
            path_buf.clear();
            if !view.index.path_into(id, &mut path_buf) || blocked.covers(&path_buf) {
                continue;
            }
            let flags = view.index.flags(id);
            let is_dir = flash_index::view::is_dir(flags);
            out.push(flash_plugin_protocol::system_caps::IndexedFileInfo {
                name: view.index.name(id).to_owned(),
                path: path_buf.clone(),
                kind: if is_dir { "dir" } else { "file" }.to_owned(),
                size_bytes: if is_dir { 0 } else { view.index.size(id) },
                modified_ms: view.index.mtime(id) / 1_000_000,
            });
            if out.len() >= limit {
                break;
            }
        }
        out
    }
}

impl Plugin for FilesPlugin {
    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        // The row's kind comes from the same record flags its search row was built from, so the
        // footer and the kind label can never disagree.
        let view = self.shared.view.load();
        let (is_dir, is_package) = view.index.resolve(stable_id).map_or((false, false), |id| {
            let flags = view.index.flags(id);
            (
                flash_index::view::is_dir(flags),
                flags & flash_index::format::PACKAGE != 0,
            )
        });
        let table = if self.features.file_actions() {
            actions::EXTENDED_ACTIONS
        } else {
            actions::ACTIONS
        };
        file_actions_for_os(
            table,
            is_dir,
            is_package,
            self.features
                .file_selection()
                .then_some(&actions::SHOW_INFO),
            true,
            out,
        );
        if self.features.pack16_a() && is_dir && !is_package {
            out.push(browse::BROWSE_INSIDE_ACTION);
        }
        if let Some(action) = self.buffer_row_action(stable_id) {
            out.push(action);
        }
        if self.features.text_records() {
            out.push(actions::SAVE_AS_QUICKLINK);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        let table = if self.features.file_actions() {
            actions::EXTENDED_ACTIONS
        } else {
            actions::ACTIONS
        };
        shortcuts_of_actions(table, out);
        if self.features.file_selection()
            && let Some(shortcut) = actions::SHOW_INFO.shortcut
        {
            out.push(shortcut);
        }
    }

    fn id(&self) -> u16 {
        PluginId::FILES
    }

    fn name(&self) -> &'static str {
        "files"
    }

    fn source_title(&self) -> Option<&'static str> {
        Some("Files")
    }

    fn speed(&self) -> Speed {
        Speed::Slow
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::Root | Scope::Files)
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        if self.entries() == 0 {
            return false;
        }
        match scope {
            Scope::Files => true,
            Scope::Root => folded
                .text()
                .chars()
                .filter(|c| *c != ' ')
                .nth(ROOT_MIN_CHARS - 1)
                .is_some(),
            Scope::Clipboard
            | Scope::Plugin
            | Scope::Processes
            | Scope::AudioOutput
            | Scope::AudioInput
            | Scope::Timers
            | Scope::Text
            | Scope::OpenWindows
            | Scope::MenuItems
            | Scope::Translate
            | Scope::Define
            | Scope::Calculator
            | Scope::Projects
            | Scope::Obsidian
            | Scope::Output
            | Scope::Packages
            | Scope::OnePassword
            | Scope::Bitwarden
            | Scope::Snippets
            | Scope::Quicklinks
            | Scope::Monitor
            | Scope::IpAddresses
            | Scope::SpeedTest
            | Scope::Bluetooth
            | Scope::Wifi
            | Scope::Store
            | Scope::StoreSource
            | Scope::StorePublish
            | Scope::PluginPage
            | Scope::FileSelection
            | Scope::PluginTemplates
            | Scope::FrontTab
            | Scope::NowPlaying
            | Scope::BrowserHistory
            | Scope::Bookmarks
            | Scope::WebHistory
            | Scope::BrowserTabs
            | Scope::Screenshots
            | Scope::Calendar
            | Scope::Contacts
            | Scope::Reminders
            | Scope::ReminderAdd
            | Scope::AppNotes
            | Scope::AppNoteCreate
            | Scope::Emoji
            | Scope::Downloads
            | Scope::RecentFiles
            | Scope::FlashNotes
            | Scope::FlashTasks
            | Scope::FolderBrowse
            | Scope::LargeFiles
            | Scope::GitRepos
            | Scope::SshHosts
            | Scope::DevTester
            | Scope::FileBuffer
            | Scope::BatchRename
            | Scope::Docker
            | Scope::PasteStack
            | Scope::Workspaces
            | Scope::ShortcutCheatsheet
            | Scope::Otp
            | Scope::FloatingWebDocs
            | Scope::HyperKey
            | Scope::ImageTools
            | Scope::DiskCacheHunter
            | Scope::FileHash
            | Scope::FolderRules
            | Scope::LanDrop
            | Scope::HostsProfiles
            | Scope::EnvManager
            | Scope::DuplicateFinder
            | Scope::DesktopTidy
            | Scope::StartupServices
            | Scope::ArchiveInspector
            | Scope::AppLeftovers
            | Scope::CertInspector
            | Scope::FolderTemplates
            | Scope::PasswordAudit
            | Scope::DirCompare
            | Scope::GitignoreGen
            | Scope::MarkdownTools
            | Scope::SubnetCalc
            | Scope::EnvDiff
            | Scope::HttpInspector => false,
        }
    }

    fn row_cap(&self, scope: Scope) -> Option<usize> {
        (scope == Scope::Root).then_some(ROOT_ROW_CAP)
    }

    // A file name that only shares scattered letters with the query is noise among the app rows;
    // such matches stay in the files scope, where the user asked for files.
    fn min_tier(&self, scope: Scope) -> Option<Tier> {
        (scope == Scope::Root).then_some(Tier::Substring)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.shared.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !(matches!(pick, Pick::Primary | Pick::Alternate)
            || (self.features.pack16_a() && pick == Pick::Action3)
            || (self.features.pack16_b() && pick == Pick::Action4))
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.shared.view.load();
        // A file of a root that cannot be reached is not offered, so a shortcut to it finds
        // nothing either.
        let shown = view.index.resolve(stable_id).filter(|&id| {
            view.hidden_roots == 0 || view.hidden.as_ref().is_none_or(|h| !h.contains(id))
        });
        let Some(id) = shown else {
            return Err(Error::NotFound { what: "file" });
        };
        if pick == Pick::Action4 {
            return self.toggle_buffer_path(stable_id);
        }
        if pick == Pick::Action3 {
            let flags = view.index.flags(id);
            let is_dir_entry =
                flash_index::view::is_dir(flags) && flags & flash_index::format::PACKAGE == 0;
            if !is_dir_entry {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let target = browse::trailing_slash_path(stable_id);
            return Ok(Action::SearchList(format!("folder_browse\n{target}")));
        }
        // Alternate shows the item in the file manager; a package is revealed, not entered, as
        // Finder does.
        Ok(if pick == Pick::Alternate {
            Action::RevealFile(stable_id.to_owned())
        } else {
            Action::OpenFile(stable_id.to_owned())
        })
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&FILES_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == FILES_SCHEMA.section
        {
            let settings = self.apply_settings(values);
            self.shared.restale();
            if !settings.rules.exclude.is_empty()
                && let Some(indexer) = self.indexer.get()
            {
                let _ = indexer.set_excluded();
            }
        }
        Ok(Reply::None)
    }
}

/// One published snapshot of the index: what a query pins.
pub struct FilesView {
    pub(crate) index: IndexView,
    search: Arc<SearchKit>,
    // The two folders whose app bundles the root list leaves out, resolved once per view.
    pub(crate) app_dirs: [u32; 2],
    // Bit r is set while root r cannot be reached; its ids are in `hidden`, which is None while
    // nothing is hidden.
    pub(crate) hidden_roots: u64,
    pub(crate) hidden: Option<Arc<HiddenIds>>,
}

// The macOS app catalog lists the apps of these two folders (one or two levels deep), so their
// bundles would show twice in the root list; a bundle anywhere else is no app row and stays.
pub(super) fn app_dirs(index: &IndexView, home: Option<&Path>) -> [u32; 2] {
    let user = home
        .map(|h| h.join("Applications"))
        .and_then(|p| p.to_str().and_then(|p| index.resolve(p)));
    [
        index
            .resolve("/Applications")
            .unwrap_or(flash_index::NO_PARENT),
        user.unwrap_or(flash_index::NO_PARENT),
    ]
}

impl PluginView for FilesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        search::search(self, &self.search, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let id = hit.slot;
        let index = &self.index;
        if !index.path_into(id, &mut scratch.stable_id) {
            return None;
        }
        let parent = index.parent(id);
        if !index.path_into(parent, &mut scratch.subtitle) {
            return None;
        }
        scratch.icon_key.push_str(&scratch.stable_id);
        let flags = index.flags(id);
        let kind = if flash_index::view::is_dir(flags) {
            RecordKind::Dir
        } else {
            RecordKind::File
        };
        Some(Row {
            kind,
            title: index.name(id),
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: "",
            stable_id: &scratch.stable_id,
            // A '/' query was matched on its name part only, while highlights run on the whole
            // query, so its rows carry none.
            title_is_key: !input.folded.text().contains('/'),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        #[cfg(test)]
        self.search.slot_lookups.fetch_add(1, Ordering::Relaxed);
        self.index.resolve(stable_id)
    }
}

/// The index folder of `data_dir`.
#[must_use]
pub fn index_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(INDEX_DIR)
}
