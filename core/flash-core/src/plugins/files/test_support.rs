//! Shared fixture, fakes and helpers for the files plugin tests (and `e2e_tests` / `fallbacks_tests`).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use flash_index::{Builder, DIR, RootLook, RootRecord, RootState, SystemProbe, VolumeProbe};

use super::{
    FileChange, FileChangeKind, FilesShared, INDEX_FLAG_STALE, INDEX_FLAG_UNREACHABLE, IndexState,
    IndexStatus, index_dir,
};
use crate::abi::{Pick, PluginId, Scope};
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::notice::Notice;
use crate::search::SearchRequest;
use crate::test_support::block::read_block;
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::{EVENT_WAIT, NOTICE_BARRIER_SECTION, wait_until};

/// Upper bound for flushing a scan or change batch in files tests.
pub(crate) const FLUSH: Duration = Duration::from_secs(60);
pub(crate) const NONE: [&str; 0] = [];
/// Any fixed wall-clock second for the 30-day expiry tests.
pub(crate) const T0_SECS: u64 = 1_900_000_000;
/// A's entries in `two()`: quokka-a.txt, docs, a-notes.md.
pub(crate) const A_ENTRIES: u64 = 3;
/// B's entries in `two()`: quokka-b.txt, rename-me.txt, inner, b-deep.md.
pub(crate) const B_ENTRIES: u64 = 4;

pub(crate) fn root(name: &str) -> PathBuf {
    let d = temp_dir_in("flash-core-files", name);
    // Change paths must be clean absolute paths, so no "..".
    std::fs::canonicalize(&d).unwrap()
}

/// Joins `parts` onto `base` one component at a time using the OS path separator.
pub(crate) fn path(base: &Path, parts: &[&str]) -> PathBuf {
    let mut out = base.to_path_buf();
    out.extend(parts);
    out
}

pub(crate) fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"").unwrap();
}

/// One row as the block shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowOut {
    pub(crate) plugin: u16,
    pub(crate) kind: u16,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) matches: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum Seen {
    Block {
        query_no: u64,
        block_no: u64,
        rows: Vec<RowOut>,
    },
    Progress(IndexStatus),
    Stale,
    Settings(&'static str),
    Error,
    Dangling(crate::dangling::DanglingShortcuts),
}

fn decode(raw: &[u8]) -> Seen {
    let block = read_block(raw);
    let rows = block
        .rows
        .into_iter()
        .map(|r| RowOut {
            plugin: r.plugin,
            kind: r.kind,
            title: r.title,
            subtitle: r.subtitle,
            matches: r.matches.len() * 4,
        })
        .collect();
    Seen::Block {
        query_no: block.query_no,
        block_no: block.block_no,
        rows,
    }
}

pub(crate) fn sink() -> (EventSink, Receiver<Seen>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        let seen = match event {
            Event::Results(block) => decode(&block),
            Event::IndexProgress(s) => Seen::Progress(s),
            Event::ResultsStale => Seen::Stale,
            Event::SettingsChanged(section) => Seen::Settings(section),
            Event::Error(_) => Seen::Error,
            Event::ShortcutsDanglingChanged(pair) => Seen::Dangling(pair),
            Event::PluginAction { .. }
            | Event::PluginsChanged
            | Event::ProgramDone(_)
            | Event::SecretReady(_)
            | Event::VaultState(_)
            | Event::AccountChanged(_)
            | Event::PluginSecretsWanted(_)
            | Event::SyncChanged
            | Event::StoreChanged
            | Event::StoreNotice(_)
            | Event::PageState { .. }
            | Event::PluginImage { .. }
            | Event::PluginMenuChanged(_)
            | Event::OAuthChanged(_)
            | Event::ImageTextWanted(_)
            | Event::CalendarChanged { .. }
            | Event::NotesChanged
            | Event::FocusChanged
            | Event::DictationChanged
            | Event::AiChanged
            | Event::McpChanged
            | Event::BrowserBridgeChanged
            | Event::StudioChanged
            | Event::AgentsChanged
            | Event::PluginHostCall(_)
            | Event::PluginToast(_) => return,
        };
        let _ = tx.lock().unwrap().send(seen);
    });
    (sink, rx)
}

/// A core over `data` whose `[files]` roots are `roots`, written before it starts.
pub(crate) struct Fixture {
    pub(crate) core: Core,
    pub(crate) rx: Receiver<Seen>,
}

pub(crate) fn config_text(roots: &[&Path]) -> String {
    let list: Vec<String> = roots
        .iter()
        .map(|r| format!("{:?}", r.to_str().unwrap()))
        .collect();
    format!("[files]\nroots = [{}]\n", list.join(", "))
}

/// Single core-construction helper for every files fixture variant.
pub(crate) fn start_with(
    data: &Path,
    roots: Option<&[&Path]>,
    threads: Option<usize>,
    home: Option<PathBuf>,
    (fallbacks, seed_web_searches): (bool, bool),
) -> Fixture {
    std::fs::create_dir_all(data).unwrap();
    if let Some(roots) = roots {
        std::fs::write(data.join("config.toml"), config_text(roots)).unwrap();
    }
    let (events, rx) = sink();
    let core = Core::new(CoreConfig {
        data_dir: data.to_owned(),
        events: Some(events),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        file_search_threads: threads,
        home_dir: home,
        fallbacks,
        seed_web_searches,
        ..CoreConfig::default()
    })
    .unwrap();
    Fixture { core, rx }
}

pub(crate) fn start(data: &Path, roots: &[&Path], threads: Option<usize>) -> Fixture {
    start_with(
        data,
        Some(roots),
        threads,
        Some(data.join("no-home")),
        (false, false),
    )
}

/// [`start`] with the core's `(fallbacks, seed_web_searches)` switches.
pub(crate) fn start_flagged(
    data: &Path,
    roots: &[&Path],
    threads: Option<usize>,
    flags: (bool, bool),
) -> Fixture {
    start_with(
        data,
        Some(roots),
        threads,
        Some(data.join("no-home")),
        flags,
    )
}

/// A core whose home folder is `home`, so `~/Applications` lies inside the scratch tree.
pub(crate) fn start_with_home(data: &Path, roots: &[&Path], home: &Path) -> Fixture {
    start_with(
        data,
        Some(roots),
        None,
        Some(home.to_owned()),
        (false, false),
    )
}

impl Fixture {
    pub(crate) fn scan(&self) {
        self.core.index_scan().unwrap();
        self.core.flush(FLUSH).unwrap();
    }

    pub(crate) fn status(&self) -> IndexStatus {
        self.core.index_status().unwrap()
    }

    pub(crate) fn changes(&self, changes: &[FileChange<'_>], cursor: u64) {
        self.core.files_changed(changes, cursor).unwrap();
        self.core.flush(FLUSH).unwrap();
    }

    /// The last of `blocks` blocks of a search; panics when fewer arrive in `EVENT_WAIT`.
    pub(crate) fn search_in(
        &self,
        text: &str,
        scope: Scope,
        blocks: usize,
    ) -> (u64, u64, Vec<RowOut>) {
        let n = self
            .core
            .search(&SearchRequest {
                text,
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        let deadline = Instant::now() + EVENT_WAIT;
        let mut got = 0;
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Seen::Block {
                    query_no,
                    block_no,
                    rows,
                }) if query_no == n => {
                    got += 1;
                    if got == blocks {
                        return (query_no, block_no, rows);
                    }
                }
                Ok(_) => {}
                Err(e) => panic!("{got} of {blocks} blocks for {text:?}: {e}"),
            }
        }
    }

    pub(crate) fn files(&self, text: &str) -> Vec<RowOut> {
        self.search_in(text, Scope::Files, 1).2
    }

    pub(crate) fn titles(&self, text: &str) -> Vec<String> {
        self.files(text).into_iter().map(|r| r.title).collect()
    }

    /// Every block of one root query, collected deterministically via a notice barrier after the
    /// first block arrives (without superseding the query or replacing its kept block).
    pub(crate) fn root_numbered(&self, text: &str) -> Vec<(u64, u64, Vec<RowOut>)> {
        self.root_page(text, 0, 0)
    }

    /// [`Fixture::root_numbered`] for one page of the list.
    pub(crate) fn root_page(
        &self,
        text: &str,
        limit: u32,
        offset: u32,
    ) -> Vec<(u64, u64, Vec<RowOut>)> {
        let n = self
            .core
            .search(&SearchRequest {
                text,
                scope: Scope::Root,
                limit,
                offset,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        let mut out = Vec::new();
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Seen::Block {
                    query_no,
                    block_no,
                    rows,
                }) if query_no == n => {
                    out.push((query_no, block_no, rows));
                    break;
                }
                Ok(_) => {}
                Err(e) => panic!("no first root block for {text:?}: {e}"),
            }
        }
        // Notices fire only after the whole running query (including its slow phase) finishes.
        self.core
            .test_post(Notice::SettingsChanged(NOTICE_BARRIER_SECTION));
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Seen::Settings(s)) if s == NOTICE_BARRIER_SECTION => return out,
                Ok(Seen::Block {
                    query_no,
                    block_no,
                    rows,
                }) if query_no == n => {
                    out.push((query_no, block_no, rows));
                }
                Ok(_) => {}
                Err(e) => panic!("notice barrier did not arrive for {text:?}: {e}"),
            }
        }
    }

    pub(crate) fn root_blocks(&self, text: &str) -> Vec<Vec<RowOut>> {
        self.root_numbered(text)
            .into_iter()
            .map(|(_, _, rows)| rows)
            .collect()
    }

    /// Waits up to `EVENT_WAIT` for one background error event; other events are dropped.
    pub(crate) fn wait_error(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        while let Ok(seen) = self
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            if matches!(seen, Seen::Error) {
                return true;
            }
        }
        false
    }

    /// Every event up to a barrier: a flush, then one root search waited for, so anything posted
    /// before the barrier has fired by then.
    pub(crate) fn barrier(&self) -> Vec<Seen> {
        self.core.flush(FLUSH).unwrap();
        let n = self
            .core
            .search(&SearchRequest {
                text: "zq",
                scope: Scope::Root,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        let deadline = Instant::now() + EVENT_WAIT;
        let mut out = Vec::new();
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Seen::Block { query_no, .. }) if query_no == n => return out,
                Ok(seen) => out.push(seen),
                Err(e) => panic!("the barrier search never answered: {e}"),
            }
        }
    }

    /// Every `IndexProgress` event that fired up to a barrier.
    pub(crate) fn progress_up_to_barrier(&self) -> Vec<IndexStatus> {
        self.barrier()
            .into_iter()
            .filter_map(|seen| match seen {
                Seen::Progress(s) => Some(s),
                _ => None,
            })
            .collect()
    }
}

pub(crate) fn created(path: &str, is_dir: bool) -> FileChange<'_> {
    FileChange {
        kind: FileChangeKind::Created,
        is_dir,
        path,
        old_path: "",
    }
}

pub(crate) fn removed(path: &str) -> FileChange<'_> {
    FileChange {
        kind: FileChangeKind::Removed,
        is_dir: false,
        path,
        old_path: "",
    }
}

pub(crate) fn renamed<'a>(old: &'a str, new: &'a str, is_dir: bool) -> FileChange<'a> {
    FileChange {
        kind: FileChangeKind::Renamed,
        is_dir,
        path: new,
        old_path: old,
    }
}

pub(crate) fn rescan_dir(path: &str) -> FileChange<'_> {
    FileChange {
        kind: FileChangeKind::RescanDir,
        is_dir: false,
        path,
        old_path: "",
    }
}

pub(crate) fn rescan_all() -> FileChange<'static> {
    FileChange {
        kind: FileChangeKind::RescanAll,
        is_dir: false,
        path: "",
        old_path: "",
    }
}

pub(crate) fn s(p: &Path) -> String {
    p.to_str().unwrap().to_owned()
}

/// A root written with slashes, as the core keeps it: on Windows it spells every root with
/// backslashes, so the expected value differs per OS just like the input does.
pub(crate) fn kept_root(root: &str) -> String {
    if cfg!(windows) {
        root.replace('/', "\\")
    } else {
        root.to_owned()
    }
}

/// A small tree: Documents/budget-2026.xlsx among distractors, projects/flash/budget-notes.md.
pub(crate) fn tree(name: &str) -> (PathBuf, PathBuf) {
    let base = root(name);
    let t = base.join("tree");
    for parts in [
        &["Documents", "budget-2026.xlsx"][..],
        &["Documents", "bridget-letter.md"],
        &["Documents", "archive", "budget-2025-draft.docx"],
        &["Documents", "Çağrı.txt"],
        &["projects", "flash", "budget-notes.md"],
        &["projects", "app", "node_modules", "budget-2026.xlsx"],
        &[".hidden", "budget-2026.xlsx"],
        &["README.md"],
    ] {
        touch(&path(&t, parts));
    }
    (base.join("data"), t)
}

/// Writes a synthetic base file of `entries` files under `<data>/index/`, so multi-worker search
/// can be tested without touching the real filesystem with thousands of files.
pub(crate) fn synthetic_index(data: &Path, entries: usize) {
    let dir = index_dir(data);
    std::fs::create_dir_all(&dir).unwrap();
    let mut b = Builder::new(&["/Users/me".to_owned()]);
    let mut folders = vec![0_u32];
    let words = ["budget", "notes", "report", "photo", "draft", "invoice"];
    let mut i = 0_usize;
    while b.len() < entries {
        let parent = folders[i % folders.len()];
        if i.is_multiple_of(12) {
            folders.push(b.add(parent, &format!("folder-{i}"), DIR).unwrap());
        } else {
            b.add(parent, &format!("{}-{i}.txt", words[i % words.len()]), 0)
                .unwrap();
        }
        i += 1;
    }
    b.finish(0, 0, 1).write_atomic(&dir).unwrap();
}

/// Holds every walk at its first subfolder until `open()` is called.
#[derive(Default)]
pub(crate) struct WalkHold {
    state: Mutex<(bool, usize)>,
    changed: Condvar,
}

impl WalkHold {
    pub(crate) fn install(files: &FilesShared) -> Arc<Self> {
        let hold = Arc::new(Self::default());
        let hook_hold = Arc::clone(&hold);
        *crate::sync::lock(&files.walk_hook) = Some(flash_index::TestHook(Arc::new(move |_| {
            hook_hold.enter();
        })));
        hold
    }

    pub(crate) fn clear(files: &FilesShared) {
        *crate::sync::lock(&files.walk_hook) = None;
    }

    fn enter(&self) {
        let mut state = crate::sync::lock(&self.state);
        if state.0 {
            return;
        }
        state.1 += 1;
        self.changed.notify_all();
        while !state.0 {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    pub(crate) fn wait_entered(&self) {
        let mut state = crate::sync::lock(&self.state);
        while state.1 == 0 {
            let (next, timeout) = self
                .changed
                .wait_timeout(state, FLUSH)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert!(!timeout.timed_out(), "the walk never reached the hold");
            state = next;
        }
    }

    pub(crate) fn open(&self) {
        crate::sync::lock(&self.state).0 = true;
        self.changed.notify_all();
    }

    /// Shuts `core` down while a walk is held, releasing the hold once the indexer has signalled
    /// walks to stop.
    pub(crate) fn shutdown_while_held(&self, core: &Core) {
        let indexer = core.test_indexer().expect("core has an indexer");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                wait_until("indexer to stop walks", || indexer.is_stopping_walks());
                self.open();
            });
            core.shutdown();
        });
    }
}

/// A core whose next scan pauses at its first subfolder through a [`WalkHold`].
pub(crate) fn slow_scan(name: &str) -> (Fixture, Arc<FilesShared>, Arc<WalkHold>) {
    let (data, t) = tree(name);
    for i in 0..8 {
        touch(&path(&t, &["slow", &format!("d{i}"), "f.txt"]));
    }
    let f = start(&data, &[&t], Some(1));
    f.core.flush(FLUSH).unwrap();
    let files = shared_of(&f);
    let hold = WalkHold::install(&files);
    (f, files, hold)
}

/// The states the indexer posted, each run of SCANNING (the start and its counts) as one.
pub(crate) fn posted(files: &FilesShared) -> Vec<IndexState> {
    let mut out: Vec<IndexState> = Vec::new();
    for &state in files.posted.lock().unwrap().iter() {
        if !(state == IndexState::Scanning && out.last() == Some(&IndexState::Scanning)) {
            out.push(state);
        }
    }
    out
}

pub(crate) fn row(f: &Fixture, text: &str, title: &str) -> RowOut {
    f.files(text)
        .into_iter()
        .find(|r| r.title == title)
        .unwrap_or_else(|| panic!("{title:?} not in {:?}", f.titles(text)))
}

pub(crate) fn restart(data: &Path, t: &Path) -> Fixture {
    let f = start(data, &[t], None);
    f.core.flush(FLUSH).unwrap();
    f
}

pub(crate) fn block(f: &Fixture, paths: &[String]) {
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    f.core.files_set_blocked(&refs).unwrap();
    f.core.flush(FLUSH).unwrap();
}

pub(crate) fn shared_of(f: &Fixture) -> Arc<FilesShared> {
    Arc::clone(f.core.test_files().unwrap().shared())
}

pub(crate) fn refuse(f: &Fixture, name: &str) {
    *shared_of(f).refuse_dir.lock().unwrap() = Some(name.to_owned());
}

pub(crate) fn disk_reads(f: &Fixture) -> u64 {
    shared_of(f).disk_reads.load(Ordering::Acquire)
}

pub(crate) fn stale(f: &Fixture) -> bool {
    f.status().flags & INDEX_FLAG_STALE != 0
}

/// Drains events up to a barrier and says whether a stale-results notice was among them.
pub(crate) fn saw_stale(f: &Fixture) -> bool {
    f.barrier()
        .into_iter()
        .any(|event| matches!(event, Seen::Stale))
}

pub(crate) fn recorded_scan(f: &Fixture) -> Vec<flash_index::qos::ThreadSeen> {
    let files = shared_of(f);
    files.pace.record(true);
    f.scan();
    files.pace.record(false);
    files.pace.seen()
}

#[derive(Default)]
struct GateState {
    is_open: bool,
    has_helper_passed: bool,
    waiting: usize,
}

/// Holds a walk: the first folder a helper takes passes, every other one waits until `open`.
#[derive(Default)]
pub(crate) struct WalkGate {
    state: Mutex<GateState>,
    changed: Condvar,
}

impl WalkGate {
    pub(crate) fn pass(&self, is_helper: bool) {
        let mut state = self.state.lock().unwrap();
        if state.is_open {
            return;
        }
        if is_helper && !state.has_helper_passed {
            state.has_helper_passed = true;
            self.changed.notify_all();
            return;
        }
        state.waiting += 1;
        self.changed.notify_all();
        while !state.is_open {
            state = self.changed.wait(state).unwrap();
        }
    }

    // Until a helper went through and another folder waits.
    pub(crate) fn wait_held(&self) {
        let mut state = self.state.lock().unwrap();
        while !(state.has_helper_passed && state.waiting > 0) {
            let (next, timeout) = self.changed.wait_timeout(state, FLUSH).unwrap();
            assert!(!timeout.timed_out(), "the walk never reached the gate");
            state = next;
        }
    }

    pub(crate) fn open(&self) {
        self.state.lock().unwrap().is_open = true;
        self.changed.notify_all();
    }
}

pub(crate) fn app_tree(name: &str) -> (PathBuf, PathBuf) {
    let base = root(name);
    let home = base.join("home");
    for parts in [
        &["Applications", "Quokkamail.app", "Contents", "Info.plist"][..],
        &[
            "Applications",
            "Utilities",
            "Quokkatool.app",
            "Contents",
            "Info.plist",
        ],
        &["Downloads", "Quokkabeta.app", "Contents", "Info.plist"],
        &["Applications", "quokka-notes.txt"],
    ] {
        touch(&path(&home, parts));
    }
    (base.join("data"), home)
}

pub(crate) fn root_titles(f: &Fixture, text: &str) -> Vec<String> {
    f.root_blocks(text)
        .into_iter()
        .flatten()
        .filter(|r| r.plugin == PluginId::FILES)
        .map(|r| r.title)
        .collect()
}

/// A held scan over an index that already exists, so the owed marker has a folder to live in;
/// the posted states start empty.
pub(crate) fn slow_rescan(name: &str) -> (Fixture, Arc<FilesShared>, Arc<WalkHold>) {
    let (f, files, hold) = slow_scan(name);
    hold.open();
    WalkHold::clear(&files);
    f.scan();
    let hold = WalkHold::install(&files);
    crate::sync::lock(&files.posted).clear();
    (f, files, hold)
}

pub(crate) fn base_generation(f: &Fixture) -> u64 {
    shared_of(f)
        .view
        .load()
        .index
        .base()
        .map_or(0, |b| b.generation())
}

pub(crate) fn overflow(f: &Fixture, t: &Path) {
    f.core.test_set_index_text_cap(8).unwrap();
    let p = s(&t.join("overflowing-name.txt"));
    f.core.files_changed(&[created(&p, false)], 0).unwrap();
}

pub(crate) fn owed_marker(data: &Path) -> PathBuf {
    index_dir(data).join(super::indexer::SCAN_OWED_FILE)
}

/// What the fake answers for one root: its look and whether its anchor is a volume's top now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Vol {
    pub(crate) look: RootLook,
    pub(crate) top: bool,
}

/// A folder on a mounted volume.
pub(crate) const THERE: Vol = Vol {
    look: RootLook::Folder,
    top: true,
};
/// A stick pulled: the folder and its volume's top are gone.
pub(crate) const PULLED: Vol = Vol {
    look: RootLook::Gone,
    top: false,
};

/// Plays a volume per root the test names; every other root gets the real calls. A named root's
/// anchors are `fake:<root>`, so its top answer follows the test whatever was stored.
#[derive(Default)]
pub(crate) struct Volumes {
    roots: Mutex<HashMap<String, Vol>>,
    queued: Mutex<HashMap<String, VecDeque<Vol>>>,
}

impl Volumes {
    pub(crate) fn set(&self, root: &Path, vol: Vol) {
        self.roots.lock().unwrap().insert(s(root), vol);
    }

    /// Answers for the next looks of `root`, one per look; the last one stays.
    pub(crate) fn queue(&self, root: &Path, vols: &[Vol]) {
        self.queued
            .lock()
            .unwrap()
            .insert(s(root), vols.iter().copied().collect());
    }

    fn get(&self, root: &str) -> Option<Vol> {
        self.roots.lock().unwrap().get(root).copied()
    }
}

impl VolumeProbe for Volumes {
    fn look(&self, root: &str) -> RootLook {
        let next = self
            .queued
            .lock()
            .unwrap()
            .get_mut(root)
            .and_then(VecDeque::pop_front);
        if let Some(vol) = next {
            self.roots.lock().unwrap().insert(root.to_owned(), vol);
        }
        self.get(root)
            .map_or_else(|| SystemProbe.look(root), |v| v.look)
    }
    fn is_empty_folder(&self, root: &str) -> bool {
        SystemProbe.is_empty_folder(root)
    }
    fn anchor_of(&self, root: &str) -> Option<String> {
        match self.get(root) {
            Some(_) => Some(format!("fake:{root}")),
            None => SystemProbe.anchor_of(root),
        }
    }
    fn lexical_anchor(&self, root: &str) -> Option<String> {
        match self.get(root) {
            Some(_) => Some(format!("fake:{root}")),
            None => SystemProbe.lexical_anchor(root),
        }
    }
    fn is_volume_top(&self, anchor: &str) -> bool {
        match anchor.strip_prefix("fake:").and_then(|r| self.get(r)) {
            Some(v) => v.top,
            None => SystemProbe.is_volume_top(anchor),
        }
    }
}

pub(crate) fn volumes(f: &Fixture) -> Arc<Volumes> {
    let v = Arc::new(Volumes::default());
    *shared_of(f).volume_probe.lock().unwrap() = Some(Arc::clone(&v) as Arc<dyn VolumeProbe>);
    v
}

pub(crate) fn probes(f: &Fixture) -> u64 {
    shared_of(f).probe_calls.load(Ordering::Acquire)
}

pub(crate) fn hidden_builds(f: &Fixture) -> u64 {
    shared_of(f).hidden_builds.load(Ordering::Acquire)
}

pub(crate) fn kill_passes(f: &Fixture) -> u64 {
    shared_of(f)
        .rescan_seams
        .kill_passes
        .load(Ordering::Acquire)
}

pub(crate) fn walks_skipped(f: &Fixture) -> u64 {
    shared_of(f)
        .rescan_seams
        .walks_skipped
        .load(Ordering::Acquire)
}

pub(crate) fn set_clock(f: &Fixture, secs: u64) {
    shared_of(f).wall_clock_secs.store(secs, Ordering::Release);
}

pub(crate) fn posted_count(f: &Fixture) -> usize {
    shared_of(f).posted.lock().unwrap().len()
}

pub(crate) fn states(f: &Fixture) -> Vec<RootState> {
    f.core
        .index_roots()
        .unwrap()
        .into_iter()
        .map(|r| r.state)
        .collect()
}

pub(crate) fn unreachable_flag(f: &Fixture) -> bool {
    f.status().flags & INDEX_FLAG_UNREACHABLE != 0
}

pub(crate) fn id_of(f: &Fixture, path: &Path) -> Option<u32> {
    shared_of(f).view.load().index.resolve(&s(path))
}

pub(crate) fn look_at(f: &Fixture, root: &Path, cursor: u64) {
    f.changes(&[rescan_dir(&s(root))], cursor);
}

pub(crate) fn roots_file(data: &Path) -> Option<Vec<RootRecord>> {
    flash_index::roots::read(&index_dir(data))
}

/// Roots A and B: A holds quokka-a.txt and docs/a-notes.md; B holds quokka-b.txt,
/// rename-me.txt and inner/b-deep.md.
pub(crate) fn two(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let base = root(name);
    let (a, b) = (base.join("A"), base.join("B"));
    for p in [
        path(&a, &["quokka-a.txt"]),
        path(&a, &["docs", "a-notes.md"]),
        path(&b, &["quokka-b.txt"]),
        path(&b, &["rename-me.txt"]),
        path(&b, &["inner", "b-deep.md"]),
    ] {
        touch(&p);
    }
    (base.join("data"), a, b)
}

/// Two roots scanned with B on a fake volume that is there.
pub(crate) fn two_scanned(name: &str) -> (Fixture, Arc<Volumes>, PathBuf, PathBuf, PathBuf) {
    let (data, a, b) = two(name);
    let f = start(&data, &[&a, &b], None);
    let v = volumes(&f);
    v.set(&b, THERE);
    f.scan();
    assert_eq!(f.status().entries, A_ENTRIES + B_ENTRIES);
    (f, v, data, a, b)
}

/// Uses quokka-b.txt once, so it ranks ahead of quokka-a.txt.
pub(crate) fn use_quokka_b(f: &Fixture) {
    let (q, blk, rows) = f.search_in("quokka", Scope::Files, 1);
    let at = rows.iter().position(|r| r.title == "quokka-b.txt").unwrap();
    f.core
        .activate(q, blk, u32::try_from(at).unwrap(), Pick::Primary)
        .unwrap();
    f.core.flush(FLUSH).unwrap();
}

pub(crate) fn dangling_events(events: &[Seen]) -> Vec<crate::dangling::DanglingShortcuts> {
    events
        .iter()
        .filter_map(|e| match e {
            Seen::Dangling(pair) => Some(*pair),
            _ => None,
        })
        .collect()
}

/// Two roots scanned, B used and given an alias, then B pulled and looked at, at `T0_SECS`.
pub(crate) fn pulled_at_t0(name: &str) -> (Fixture, Arc<Volumes>, PathBuf, PathBuf, PathBuf) {
    let (f, v, data, a, b) = two_scanned(name);
    use_quokka_b(&f);
    let deep = s(&path(&b, &["inner", "b-deep.md"]));
    f.core
        .alias_add(&format!("files:{deep}"), "bdeepq")
        .unwrap();
    // The first apps sync arms the dangling report, as the app does after start.
    f.core.apps_sync(&[]).unwrap();
    set_clock(&f, T0_SECS);
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    let _ = f.barrier();
    (f, v, data, a, b)
}

pub(crate) fn stamp_of(data: &Path, root: &Path) -> u64 {
    roots_file(data)
        .unwrap()
        .into_iter()
        .find(|r| r.path == s(root))
        .unwrap()
        .since
}

/// Rewrites `root`'s unreachable-since timestamp in `files.roots`.
pub(crate) fn set_stamp(data: &Path, root: &Path, since: u64) {
    let mut records = roots_file(data).unwrap();
    let rec = records.iter_mut().find(|r| r.path == s(root)).unwrap();
    rec.since = since;
    flash_index::roots::write(&index_dir(data), &records).unwrap();
}

#[test]
fn path_helper_joins_components_with_os_separator() {
    let base = PathBuf::from(if cfg!(windows) { r"C:\root" } else { "/root" });
    let joined = path(&base, &["Documents", "budget-2026.xlsx"]);
    let expected = format!(
        "{}{}Documents{}budget-2026.xlsx",
        base.display(),
        std::path::MAIN_SEPARATOR,
        std::path::MAIN_SEPARATOR
    );
    assert_eq!(joined.to_str().unwrap(), expected);
    if cfg!(windows) {
        assert!(!joined.to_str().unwrap().contains('/'));
    }
}
