//! Shared state between the files plugin, the indexer thread, the search thread and the core.

use std::path::PathBuf;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_index::{
    Blocked, HiddenIds, IndexView, Pace, RootRecord, RootState, SystemProbe, VolumeProbe,
};

use super::settings::{FilesSettings, fingerprint};
use super::{FilesView, app_dirs, indexer, search};

/// Where the index is in its life. Numbers are the bridge's `FlashIndexState`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndexState {
    /// The indexer has not opened the index yet.
    Loading = 0,
    /// There is no index: never scanned, or a damaged one was deleted.
    Empty = 1,
    /// A scan is walking the folders; searches use the previous index.
    Scanning = 2,
    /// The index is ready.
    Ready = 3,
}

impl IndexState {
    fn from_u32(value: u32) -> IndexState {
        match value {
            1 => IndexState::Empty,
            2 => IndexState::Scanning,
            3 => IndexState::Ready,
            _ => IndexState::Loading,
        }
    }
}

/// The index is older than the `[files]` settings: scan again.
pub const INDEX_FLAG_STALE: u32 = 1;
/// A damaged index, or one in another format, was deleted at start.
pub const INDEX_FLAG_DISCARDED: u32 = 2;
/// The last scan stopped at the entry cap.
pub const INDEX_FLAG_TRUNCATED: u32 = 4;
/// A root cannot be reached (its volume is absent): its entries are kept, hidden from search and
/// left out of `entries`, until it has been unreachable for 30 days.
pub const INDEX_FLAG_UNREACHABLE: u32 = 8;

/// A root as the core spells it, with its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexRoot {
    /// The root, `~` expanded, as change paths must start with it.
    pub path: String,
    /// What the last look found, or BLOCKED from the current blocked list.
    pub state: RootState,
}

/// The index's state as `flash_index_status` and `INDEX_PROGRESS` report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexStatus {
    /// Where the index is.
    pub state: IndexState,
    /// The OS cursor of the last applied batch (0 = none).
    pub cursor: u64,
    /// Live files and folders.
    pub entries: u64,
    /// Entries the running scan has recorded; 0 when no scan runs.
    pub scanned: u64,
    /// Names and changes skipped since the core started.
    pub skipped: u64,
    /// `INDEX_FLAG_*` bits.
    pub flags: u32,
}

/// What the plugin, the indexer and the core share.
pub(crate) struct FilesShared {
    pub(crate) view: ArcSwap<FilesView>,
    pub(crate) settings: ArcSwap<FilesSettings>,
    // Folders the app cannot read without a prompt; set at run time, never written to config.toml.
    pub(crate) blocked: ArcSwap<Blocked>,
    // The priority the indexer thread and every walk follow.
    pub(crate) pace: Arc<Pace>,
    pub(super) state: AtomicU32,
    pub(super) cursor: AtomicU64,
    pub(super) entries: AtomicU64,
    pub(super) scanned: AtomicU64,
    pub(super) skipped: AtomicU64,
    pub(super) flags: AtomicU32,
    pub(crate) search: Arc<SearchKit>,
    pub(crate) home: Option<PathBuf>,
    pub(crate) notices: std::sync::OnceLock<Arc<crate::search::Shared>>,
    // Runs on the indexer thread after an applied batch or a finished scan was published: the
    // dangling-shortcut trigger for `files:` keys. Set once by the core.
    pub(crate) on_published: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    // A scan owed for lost events was cut by a quit; STALE asks the app for it again.
    pub(crate) is_scan_owed: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub(crate) compact_at: AtomicUsize,
    // The scan's walking threads; 0 keeps `default_search_threads`, which follows the core count.
    #[cfg(test)]
    pub(crate) walk_threads: AtomicUsize,
    // The class the indexer thread itself had after it followed the priority for its last op, so
    // a test can tell it from what a walk applies on the same thread.
    #[cfg(test)]
    pub(crate) indexer_class: AtomicU32,
    // A real write failure (a full disk) cannot be caused on demand.
    #[cfg(test)]
    pub(crate) fail_journal: std::sync::atomic::AtomicBool,
    // Every state the indexer posted, in order: the notice queue folds a waiting progress into the
    // next one, so the app's events cannot show whether each scan closed with its own.
    #[cfg(test)]
    pub(crate) posted: Mutex<Vec<IndexState>>,
    // Every read of the disk a change batch made (stats, link checks, folder walks), so a test can
    // see that a blocked path costs none.
    #[cfg(test)]
    pub(crate) disk_reads: AtomicU64,
    // A folder name every walk fails to read, as a cloud folder does with downloads off; also
    // shows whether a walk ever reached a folder.
    #[cfg(test)]
    pub(crate) refuse_dir: Mutex<Option<String>>,
    // A hook every scan's walk runs before each folder below a root (`WalkRules::test_hook`).
    #[cfg(test)]
    pub(crate) walk_hook: Mutex<Option<flash_index::TestHook>>,
    // Each root's state, anchor and unreachable stamp as the indexer last set them; RAM only, so
    // the root list never reads the disk.
    pub(crate) roots: ArcSwap<Vec<RootRecord>>,
    // A volume cannot be pulled on demand, so tests answer the probe's calls themselves.
    #[cfg(test)]
    pub(crate) volume_probe: Mutex<Option<Arc<dyn VolumeProbe>>>,
    #[cfg(test)]
    pub(crate) probe_calls: AtomicU64,
    // Whole seconds since the epoch the 30-day count reads instead of the system clock; 0 = the
    // system clock.
    #[cfg(test)]
    pub(crate) wall_clock_secs: AtomicU64,
    // Builds of the hidden-id set, so a test can see when one is reused.
    #[cfg(test)]
    pub(crate) hidden_builds: AtomicU64,
    // Counters for deferred rescan runs, so tests can verify coalesced kill passes and skipped walks.
    #[cfg(test)]
    pub(crate) rescan_seams: indexer::RescanTestSeams,
}

impl FilesShared {
    pub(crate) fn status(&self) -> IndexStatus {
        IndexStatus {
            state: IndexState::from_u32(self.state.load(Ordering::Acquire)),
            cursor: self.cursor.load(Ordering::Acquire),
            entries: self.entries.load(Ordering::Acquire),
            scanned: self.scanned.load(Ordering::Acquire),
            skipped: self.skipped.load(Ordering::Acquire),
            flags: self.flags.load(Ordering::Acquire),
        }
    }

    pub(crate) fn set_state(&self, state: IndexState) {
        self.state.store(state as u32, Ordering::Release);
    }

    pub(crate) fn set_cursor(&self, cursor: u64) {
        self.cursor.store(cursor, Ordering::Release);
    }

    pub(crate) fn set_entries(&self, entries: u64) {
        self.entries.store(entries, Ordering::Release);
    }

    pub(crate) fn set_scanned(&self, scanned: u64) {
        self.scanned.store(scanned, Ordering::Release);
    }

    pub(crate) fn add_skipped(&self, n: u64) {
        self.skipped.fetch_add(n, Ordering::AcqRel);
    }

    pub(crate) fn set_flag(&self, flag: u32, on: bool) {
        if on {
            self.flags.fetch_or(flag, Ordering::AcqRel);
        } else {
            self.flags.fetch_and(!flag, Ordering::AcqRel);
        }
    }

    pub(crate) fn has_flag(&self, flag: u32) -> bool {
        self.flags.load(Ordering::Acquire) & flag != 0
    }

    /// Publishes `index` as the view every new query pins, with the roots of `hidden_roots` (bit r
    /// = root id r) and their ids in `hidden` left out of search.
    pub(crate) fn publish(
        &self,
        index: IndexView,
        hidden_roots: u64,
        hidden: Option<Arc<HiddenIds>>,
    ) {
        let app_dirs = app_dirs(&index, self.home.as_deref());
        self.view.store(Arc::new(FilesView {
            index,
            search: Arc::clone(&self.search),
            app_dirs,
            hidden_roots,
            hidden,
        }));
    }

    /// The disk calls that tell an absent volume from a gone folder.
    pub(crate) fn probe(&self) -> Arc<dyn VolumeProbe> {
        #[cfg(not(test))]
        let _ = self;
        #[cfg(test)]
        {
            if let Some(fake) = crate::sync::lock(&self.volume_probe).as_ref() {
                return Arc::clone(fake);
            }
        }
        Arc::new(SystemProbe)
    }

    /// Classifies one root, the one look a scan or a root rescan makes of it.
    pub(crate) fn look_at_root(
        &self,
        root: &str,
        stored: Option<&str>,
    ) -> (flash_index::RootLook, flash_index::Reach) {
        #[cfg(test)]
        self.probe_calls.fetch_add(1, Ordering::AcqRel);
        flash_index::look_and_classify(&*self.probe(), root, stored)
    }

    /// Whole seconds since `UNIX_EPOCH` on the wall clock, which keeps counting while the machine
    /// sleeps and survives a restart through the roots file; 0 before the epoch.
    pub(crate) fn wall_now_secs(&self) -> u64 {
        #[cfg(not(test))]
        let _ = self;
        #[cfg(test)]
        {
            let fake = self.wall_clock_secs.load(Ordering::Acquire);
            if fake > 0 {
                return fake;
            }
        }
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    /// Every root `[files] roots` expands to, in config order and the core's spelling, with its
    /// state: BLOCKED from the current list first, then the indexer's, else UNREAD. RAM only.
    pub(crate) fn index_roots(&self) -> Vec<IndexRoot> {
        let settings = self.settings.load();
        let blocked = self.blocked.load();
        let records = self.roots.load();
        settings
            .roots
            .iter()
            .map(|path| {
                let state = if blocked.covers(path) {
                    RootState::Blocked
                } else {
                    indexer::record_of(&records, path).map_or(RootState::Unread, |r| r.state)
                };
                IndexRoot {
                    path: path.clone(),
                    state,
                }
            })
            .collect()
    }

    /// True when the view's base was built with other settings than the current ones, or
    /// when a scan owed for lost events never finished.
    pub(crate) fn stale_now(&self) -> bool {
        let view = self.view.load();
        view.index.base().is_some_and(|b| {
            b.settings_hash() != fingerprint(&self.settings.load(), &self.blocked.load())
                || self.is_scan_owed.load(Ordering::Acquire)
        })
    }

    /// Recomputes STALE and posts progress when it changed.
    pub(super) fn restale(&self) {
        let was = self.has_flag(INDEX_FLAG_STALE);
        let stale = self.stale_now();
        self.set_flag(INDEX_FLAG_STALE, stale);
        if stale != was {
            indexer::post_progress(self);
        }
    }
}

/// Matchers and buffers for the parallel search, pooled so a query reuses them. Locked by
/// the search thread only.
pub(crate) struct SearchKit {
    pub(crate) workers: usize,
    pub(crate) pool: Mutex<Vec<search::WorkerKit>>,
    // Names of the threads that searched chunks, so a test can see where the work ran.
    #[cfg(test)]
    pub(crate) threads_seen: Mutex<Vec<String>>,
    // Path lookups of the ranking boosts, so a test can see when the boost cache rebuilds.
    #[cfg(test)]
    pub(crate) slot_lookups: AtomicUsize,
}

#[cfg(test)]
impl SearchKit {
    pub(crate) fn seen_threads(&self) -> Vec<String> {
        let mut names = crate::sync::lock(&self.threads_seen).clone();
        names.sort();
        names.dedup();
        names
    }
}
