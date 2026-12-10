//! Heap allocation check for searching the screenshots scope over 5000 items.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use flash_core::abi::MAX_WINDOW;
use flash_core::plugins::screenshots::MAX_SCREENSHOTS;
use flash_core::{CoreClock, ScreenshotInput, ScreenshotsView};
use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

struct Counting;

static RECORDING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicIsize = AtomicIsize::new(0);

// SAFETY: Counting wraps System and delegates every allocation unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if RECORDING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: caller upholds GlobalAlloc contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if RECORDING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: caller upholds GlobalAlloc contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System` with `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if RECORDING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `ptr` and `layout` came from `System`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn measure_search(view: &ScreenshotsView, raw: &str) -> isize {
    let mut matcher = DefaultMatcher::new();
    let mut folded_query = FoldedQuery::new();
    folded_query.set(raw);
    matcher.prepare(&folded_query);
    let mut candidates = Vec::with_capacity(CHUNK);
    let mut sink = Sink::new(MAX_WINDOW as usize);
    let mut query = Query {
        raw,
        folded: &folded_query,
        matcher: &mut matcher,
        candidates: &mut candidates,
        chunk: CHUNK,
        boosts: Boosts::EMPTY,
    };
    view.search_loaded(&mut query, &mut sink);
    assert!(!sink.is_empty());
    sink.clear();

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    RECORDING.store(true, Ordering::SeqCst);
    view.search_loaded(&mut query, &mut sink);
    RECORDING.store(false, Ordering::SeqCst);
    assert!(!sink.is_empty());
    ALLOC_COUNT.load(Ordering::SeqCst)
}

#[test]
fn screenshot_scope_keys_allocate_per_chunk_not_per_item() {
    let base: PathBuf = flash_testkit::held("flash-core", "screenshots_heap");
    let paths: Vec<String> = (0..MAX_SCREENSHOTS)
        .map(|i| {
            base.join(format!("Screenshot 2026-11-29 at 14.{i:04}.png"))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let inputs: Vec<ScreenshotInput<'_>> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| ScreenshotInput {
            created_ms: 1_795_593_600_000 - i64::try_from(i).unwrap() * 1000,
            size_bytes: 1024,
            path: p,
        })
        .collect();
    let clock = Arc::new(CoreClock::fixed(1_795_593_600_000));
    let small_view = ScreenshotsView::view_for_records(&inputs[..500], Arc::clone(&clock)).unwrap();
    let large_view = ScreenshotsView::view_for_records(&inputs, clock).unwrap();

    let browse_allocs = measure_search(&large_view, "");
    assert_eq!(browse_allocs, 0, "browse must allocate nothing");

    let small_allocs = measure_search(&small_view, "11-29");
    let large_allocs = measure_search(&large_view, "11-29");
    let growth = large_allocs - small_allocs;
    assert!(
        growth <= 32 && large_allocs < 100,
        "10x more items (500 -> {MAX_SCREENSHOTS}) grew allocs from {small_allocs} to {large_allocs} (delta {growth})"
    );
}
