//! Index RAM, measured rather than estimated: the live heap of an opened
//! 1 M-entry index is a failing budget (`[[heap]]` in tests/budgets/budgets.toml); file size,
//! peaks and RSS are printed for the report only.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

#[path = "support/mod.rs"]
#[expect(
    dead_code,
    reason = "the heap test needs the tree and the builder only"
)]
mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};

use flash_index::{Base, IndexView, Overlay, base_path};
use flash_search::Sink;

struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);

fn grow(by: usize) {
    let by = isize::try_from(by).unwrap_or(isize::MAX);
    let now = LIVE.fetch_add(by, Ordering::Relaxed) + by;
    PEAK.fetch_max(now, Ordering::Relaxed);
}

fn shrink(by: usize) {
    LIVE.fetch_sub(isize::try_from(by).unwrap_or(isize::MAX), Ordering::Relaxed);
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged; the counters
// are side effects that never touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract, which `System` shares.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        shrink(layout.size());
        // SAFETY: `ptr` came from this allocator, which got it from `System` with `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        shrink(layout.size());
        grow(new_size);
        // SAFETY: `ptr` and `layout` describe a block from `System`; the caller upholds the rest.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn live() -> isize {
    LIVE.load(Ordering::Relaxed)
}

fn reset_peak() {
    PEAK.store(live(), Ordering::Relaxed);
}

fn peak() -> isize {
    PEAK.load(Ordering::Relaxed)
}

#[derive(serde::Deserialize)]
struct Budgets {
    #[serde(default)]
    heap: Vec<Heap>,
}

#[derive(serde::Deserialize)]
struct Heap {
    id: String,
    max_bytes: u64,
}

fn heap_budget(id: &str) -> u64 {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/budgets/budgets.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let budgets: Budgets = toml_edit::de::from_str(&text).unwrap();
    budgets
        .heap
        .into_iter()
        .find(|h| h.id == id)
        .unwrap_or_else(|| panic!("budgets.toml has no [[heap]] entry {id}"))
        .max_bytes
}

#[cfg(unix)]
fn rss_kib() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(not(unix))]
fn rss_kib() -> Option<u64> {
    None
}

fn mib(bytes: isize) -> f64 {
    f64::from(i32::try_from(bytes / 1024).unwrap_or(i32::MAX)) / 1024.0
}

#[test]
fn heavy_an_opened_1m_index_keeps_its_names_off_the_heap() {
    let scratch = flash_testkit::Scratch::new("flash-index-heap", "heap");
    let dir = scratch.path().to_path_buf();
    let file_len;
    let build_peak;
    {
        let tree = support::tree(1_000_000);
        let builder = support::builder(&tree);
        drop(tree);
        let before = live();
        reset_peak();
        let built = builder.finish(0, 0, 1);
        build_peak = peak() - before;
        file_len = built.bytes().len();
        built.write_atomic(&dir).unwrap();
    }
    let start = live();
    let base = Arc::new(Base::open(&base_path(&dir)).unwrap());
    let rss_open = rss_kib();
    let names = base.names_bytes().len();
    let table = base.table_bytes();
    let entries = base.len();
    let view = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
    let mut buffers = support::SearchBuffers::new();
    let mut sink = Sink::new(support::SEARCH_SINK_CAP);
    reset_peak();
    let found = {
        let keys = view.keys(&[]);
        support::search_once(&keys, view.len(), "bdgt", &mut buffers, &mut sink)
    };
    let search_peak = peak() - start;
    let held = live() - start;
    let rss_search = rss_kib();
    println!(
        "index heap: entries {entries}, file {file_len} B ({:.1} MiB, {:.1} B/entry), arena {names} B, \
         table {table} B; live heap after open + view + search {held} B ({:.3} MiB); peak during the \
         search {search_peak} B ({:.2} MiB); Builder::finish peak {build_peak} B ({:.1} MiB); RSS after \
         open {rss_open:?} KiB, after search {rss_search:?} KiB; hits {found}",
        mib(isize::try_from(file_len).unwrap()),
        f64::from(u32::try_from(file_len).unwrap()) / f64::from(entries),
        mib(held),
        mib(search_peak),
        mib(build_peak),
    );
    assert!(found > 0, "bdgt finds the budget files");
    let max = heap_budget("index/open_1m_heap");
    assert!(
        u64::try_from(held).unwrap_or(0) <= max,
        "index/open_1m_heap: live heap {held} B over its budget {max} B"
    );
}
