//! Counting global allocator and shared helpers for the `alloc_*` integration test binaries.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::mem::offset_of;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
use std::time::Duration;

use crate::common::{self, OwnedApp, search, wait_results};
use flash_ffi::{FlashResultHeader, FlashStatus, flash_core_flush, flash_core_free};

/// Upper bound on extra allocations per additional search chunk (2048 keys): covers chunk scratch
/// and matcher result buffers while catching any per-item allocation immediately.
pub const ALLOCS_PER_EXTRA_CHUNK: usize = 16;
/// Warm-up runs before the measured run, so lazy per-thread state and caches settle first.
pub const WARM_UP_RUNS: usize = 3;
/// Flush timeout for settling writer state in allocation tests.
pub const FLUSH_WAIT_MS: u32 = 10_000;
/// Flush timeout when waiting on a 1M-entry synthetic index load.
pub const INDEX_FLUSH_WAIT: Duration = Duration::from_secs(60);
/// Fixed date for seeding a fresh database (only names a moved-aside file on corruption).
pub const SEED_DAY: flash_store::CivilDate = flash_store::CivilDate {
    year: 2026,
    month: 11,
    day: 25,
};

struct Counting;

pub static ALLOCS: AtomicUsize = AtomicUsize::new(0);
pub static LIVE: AtomicIsize = AtomicIsize::new(0);

/// An absolute folder on this OS; the core refuses relative paths in file batches.
pub const ABSOLUTE_HOME: &str = if cfg!(windows) {
    r"C:\Users\me\"
} else {
    "/Users/me/"
};

/// `ABSOLUTE_HOME` as a `[files]` root: no trailing separator, as the core stores roots.
pub fn home_root() -> &'static str {
    ABSOLUTE_HOME.trim_end_matches(['/', '\\'])
}

/// The config that makes `home_root()` the only root, TOML-escaped for Windows backslashes.
pub fn home_root_config() -> String {
    format!(
        "[files]\nroots = [\"{}\"]\n",
        home_root().replace('\\', "\\\\")
    )
}

fn grow(bytes: usize) -> isize {
    isize::try_from(bytes).unwrap_or(isize::MAX)
}

thread_local! {
    // 0 = not classified yet, 1 = a notify thread, otherwise 2 + its role in `BY_ROLE`.
    // Const-initialised with no destructor, so reading it inside the allocator can never allocate
    // or run a destructor.
    static CLASS: Cell<u8> = const { Cell::new(0) };
    // Set by a test around the call it measures, so that thread's own allocations can be told
    // from the core's background threads. Const-initialised for the same reason as `CLASS`.
    static WATCH: Cell<bool> = const { Cell::new(false) };
}

/// Who allocated: the watched caller, the core's three named workers, or anything else counted.
const ROLE_NAMES: [&str; 5] = [
    "caller",
    "flash-index",
    "flash-writer",
    "flash-search",
    "other",
];
pub const ROLE_CALLER: u8 = 0;
pub const ROLE_INDEX: u8 = 1;
const ROLE_OTHER: u8 = 4;
static BY_ROLE: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];

// notify's FSEvents and debouncer threads grow their own queues once, by an amount that depends on
// timing. They never touch the memory of the search path or the bridge calls, so their allocations
// are left out of both counters; everything else is counted exactly.
fn role() -> Option<u8> {
    if WATCH.try_with(Cell::get).unwrap_or(false) {
        return Some(ROLE_CALLER);
    }
    CLASS
        .try_with(|class| match class.get() {
            0 => {
                // Marked first: an allocation while the name is resolved is counted as `other`
                // and does not come back here.
                class.set(2 + ROLE_OTHER);
                let current = std::thread::current();
                let name = current.name().unwrap_or("");
                if name.starts_with("notify-rs") {
                    class.set(1);
                    return None;
                }
                let role = (ROLE_INDEX..ROLE_OTHER)
                    .find(|r| ROLE_NAMES[usize::from(*r)] == name)
                    .unwrap_or(ROLE_OTHER);
                class.set(2 + role);
                Some(role)
            }
            1 => None,
            known => Some(known - 2),
        })
        .unwrap_or(Some(ROLE_OTHER))
}

fn count(bytes: isize) {
    if let Some(role) = role() {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BY_ROLE[usize::from(role)].fetch_add(1, Ordering::Relaxed);
        LIVE.fetch_add(bytes, Ordering::Relaxed);
    }
}

/// Allocations per role since `before` (a `by_role()` reading).
pub fn by_role() -> [usize; 5] {
    std::array::from_fn(|i| BY_ROLE[i].load(Ordering::SeqCst))
}

pub fn since(before: [usize; 5]) -> [usize; 5] {
    let now = by_role();
    std::array::from_fn(|i| now[i] - before[i])
}

pub fn roles_text(counts: [usize; 5]) -> String {
    ROLE_NAMES
        .iter()
        .zip(counts)
        .map(|(name, n)| format!("{name}={n}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Runs `body` with this thread's allocations counted as the caller's.
pub fn watched<T>(body: impl FnOnce() -> T) -> T {
    WATCH.with(|w| w.set(true));
    let out = body();
    WATCH.with(|w| w.set(false));
    out
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged; the counters
// are side effects that never touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(grow(layout.size()));
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract, which `System` shares.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(grow(layout.size()));
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if role().is_some() {
            LIVE.fetch_sub(grow(layout.size()), Ordering::Relaxed);
        }
        // SAFETY: `ptr` came from this allocator with `layout`, as the caller guarantees.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(grow(new_size) - grow(layout.size()));
        // SAFETY: as for `dealloc`, and `new_size` is the caller's valid request.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

// Under `cargo test` the tests of one binary share a process; the counters must not mix.
pub static SERIAL: Mutex<()> = Mutex::new(());

/// Opens a fresh `flash_store` writer under `dir/db` for seeding before a core starts.
pub fn store_writer(dir: &Path) -> flash_store::WriterConn {
    let db = flash_core::db_dir(dir);
    std::fs::create_dir_all(&db).unwrap();
    flash_store::open(&db, SEED_DAY).unwrap().writer
}

/// Synthetic apps with `prefix` in their ids and names.
pub fn synthetic(prefix: &str, n: usize) -> Vec<OwnedApp> {
    (0..n)
        .map(|i| OwnedApp {
            id: format!("synthetic.{prefix}{i}"),
            name: format!("{prefix} {i} Studio"),
            alts: Vec::new(),
            launch: format!("/Applications/{prefix} {i}.app"),
            icon: String::new(),
        })
        .collect()
}

pub fn chunks(keys: usize) -> usize {
    keys.div_ceil(flash_search::CHUNK)
}

/// Warms up `run` [`WARM_UP_RUNS`] times, then measures three runs and returns the minimum so a
/// stray background-thread allocation (for example Windows `ReadDirectoryChangesW`) does not flake
/// an exact count while any real per-call regression still shows up on every run.
pub fn allocs_of(mut run: impl FnMut()) -> usize {
    for _ in 0..WARM_UP_RUNS {
        run();
    }
    let mut best = usize::MAX;
    for _ in 0..3 {
        let before = ALLOCS.load(Ordering::SeqCst);
        run();
        best = best.min(ALLOCS.load(Ordering::SeqCst) - before);
    }
    best
}

/// Allocations of one search from the call until its block has been received and freed.
pub fn allocs_of_one_search(
    core: *mut flash_ffi::FlashCore,
    rx: &std::sync::mpsc::Receiver<common::Ev>,
    query: &str,
) -> usize {
    allocs_of(|| {
        let n = search(core, query).unwrap();
        wait_results(rx, n);
    })
}

pub fn free(core: *mut flash_ffi::FlashCore, events: Box<common::Events>) {
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

/// Live bytes once the writer is idle. The writer frees each flush's answer channel just after it
/// answers, so the count is read again (up to 2 s) until it equals `target` or stops moving.
pub fn settled_after_flush(core: *mut flash_ffi::FlashCore, target: Option<isize>) -> isize {
    // SAFETY: live core; NULL out_err is allowed.
    let status = unsafe { flash_core_flush(core, FLUSH_WAIT_MS, std::ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut last = LIVE.load(Ordering::SeqCst);
    loop {
        std::thread::sleep(Duration::from_millis(20));
        let now = LIVE.load(Ordering::SeqCst);
        if Some(now) == target
            || (target.is_none() && now == last)
            || std::time::Instant::now() > deadline
        {
            return now;
        }
        last = now;
    }
}

/// A synthetic index of `entries` entries under `home_root()`, written before a core opens it.
pub fn write_index(data: &Path, entries: usize) {
    let dir = data.join("index");
    std::fs::create_dir_all(&dir).unwrap();
    let mut b = flash_index::Builder::new(&[home_root().to_owned()]);
    let mut folders = vec![0_u32];
    let words = ["budget", "notes", "report", "photo", "draft", "invoice"];
    let mut i = 0_usize;
    while b.len() < entries {
        let parent = folders[i % folders.len()];
        if i.is_multiple_of(12) {
            folders.push(
                b.add(parent, &format!("folder-{i}"), flash_index::DIR)
                    .unwrap(),
            );
        } else {
            b.add(parent, &format!("{}-{i}.txt", words[i % words.len()]), 0)
                .unwrap();
        }
        i += 1;
    }
    b.finish(0, 0, 1).write_atomic(&dir).unwrap();
}

pub struct RustCore {
    pub core: flash_core::Core,
    pub rx: std::sync::mpsc::Receiver<flash_core::AlignedBytes>,
}

pub fn rust_core(name: &str, entries: usize, threads: usize) -> RustCore {
    let data = common::temp_dir(name);
    if entries > 0 {
        write_index(&data, entries);
    }
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("config.toml"), home_root_config()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: flash_core::EventSink = std::sync::Arc::new(move |event| {
        if let flash_core::Event::Results(block) = event {
            let _ = tx.lock().unwrap().send(block);
        }
    });
    let core = flash_core::Core::new(flash_core::CoreConfig {
        data_dir: data.clone(),
        events: Some(sink),
        file_search_threads: Some(threads),
        home_dir: Some(data),
        ..flash_core::CoreConfig::default()
    })
    .unwrap();
    core.flush(INDEX_FLUSH_WAIT).unwrap();
    RustCore { core, rx }
}

/// Allocations of one search until its last block arrived: `blocks` blocks per query.
pub fn allocs_of_rust_search(
    c: &RustCore,
    text: &str,
    scope: flash_core::abi::Scope,
    blocks: usize,
) -> usize {
    const QUERY_NO_AT: usize = offset_of!(FlashResultHeader, query_no);
    allocs_of(|| {
        let req = flash_core::SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        };
        let n = c.core.search(&req).unwrap();
        let mut got = 0;
        while got < blocks {
            let block = c.rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let q = u64::from_le_bytes(block[QUERY_NO_AT..QUERY_NO_AT + 8].try_into().unwrap());
            if q == n {
                got += 1;
            }
        }
    })
}

/// Asserts that file-change batch allocations do not grow with path length on either the calling
/// thread or the indexer thread.
pub fn assert_path_length_free(
    label: &str,
    short: [usize; 5],
    long: [usize; 5],
    short_applied: [usize; 5],
    long_applied: [usize; 5],
) {
    println!(
        "{label}: call short: {}; long: {}; applied short: {}; long: {}",
        roles_text(short),
        roles_text(long),
        roles_text(short_applied),
        roles_text(long_applied)
    );
    assert_eq!(
        short[usize::from(ROLE_CALLER)],
        long[usize::from(ROLE_CALLER)]
    );
    assert!(
        short[usize::from(ROLE_CALLER)] <= 3,
        "at most one change vector, one text copy and one record vector per call: {}",
        short[usize::from(ROLE_CALLER)]
    );
    assert_eq!(
        short_applied[usize::from(ROLE_INDEX)],
        long_applied[usize::from(ROLE_INDEX)],
        "flash-index applies a batch at a cost that does not grow with the path lengths"
    );
}
