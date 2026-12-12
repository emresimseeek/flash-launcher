//! Allocation tests for clipboard RAM and FTS search through the C ABI.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use alloc_support::{
    ALLOCS_PER_EXTRA_CHUNK, SERIAL, allocs_of, allocs_of_one_search, chunks, free, store_writer,
    synthetic,
};
use common::{events_core_at, request_in, sync, wait_results, wait_stale};
use flash_ffi::{FlashClipKind, FlashScope, FlashStatus};

/// A core over a data folder whose flash.db already holds `texts`, oldest first, so the mirror is
/// built from them at start-up (seeding through captures would rebuild it once per copy).
fn clip_core(
    name: &str,
    texts: &[String],
) -> (
    *mut flash_ffi::FlashCore,
    Box<common::Events>,
    std::sync::mpsc::Receiver<common::Ev>,
) {
    use flash_core::ClipKind;
    use flash_core::plugins::clipboard::content_hash;
    let dir = common::temp_dir(name);
    {
        let mut writer = store_writer(&dir);
        let base_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1_764_000_000_000_i64, |d| {
                i64::try_from(d.as_millis()).unwrap_or(1_764_000_000_000)
            })
            - 100_000;
        let puts: Vec<flash_store::ClipPut> = (0_i64..)
            .zip(texts)
            .map(|(i, text)| flash_store::ClipPut {
                hash: content_hash(ClipKind::Text, text, &[], &[]),
                kind: FlashClipKind::Text as u8,
                text: text.clone(),
                fts_body: Some(flash_search::fold(text)),
                formats: 0,
                source_app: String::new(),
                at_ms: base_ms + i,
                width: 0,
                height: 0,
                image_text_wanted: false,
                tags: String::new(),
            })
            .collect();
        writer.put_clips(&puts).unwrap();
    }
    events_core_at(&dir)
}

/// Allocations of one clipboard-scope search, until its second block was received and freed.
fn allocs_of_one_clip_search(
    core: *mut flash_ffi::FlashCore,
    rx: &std::sync::mpsc::Receiver<common::Ev>,
    query: &str,
) -> usize {
    let req = request_in(query, FlashScope::Clipboard);
    allocs_of(|| {
        let n = common::search_req(core, &req).unwrap();
        wait_results(rx, n);
        wait_results(rx, n);
    })
}

/// Texts over 1024 bytes, so a matcher fed the whole key would take frizbee's greedy path, which
/// allocates per matched item; "qbfx" occurs in none of them but matches each fuzzily.
fn long_clips(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            let mut text = format!("item {i} alpha ");
            while text.len() < 1500 {
                text.push_str("the quick brown fox jumps over the lazy dog ");
            }
            text
        })
        .collect()
}

#[test]
fn the_clipboard_ram_phase_allocates_nothing_per_item() {
    let _serial = SERIAL.lock().unwrap();
    let (small_core, small_events, small_rx) = clip_core("alloc-clip-500", &long_clips(500));
    let (large_core, large_events, large_rx) = clip_core("alloc-clip-2000", &long_clips(2000));
    // Both mirrors fit in one 2048-key chunk. frizbee returns a fresh result Vec
    // per call that doubles as matches come in, so 4x the matches may cost two more doublings per
    // pass (exact, typo): logarithmic, never per item. A per-item allocation would add
    // about 1500 here.
    let doublings = 2 * (2000_usize / 500).ilog2() as usize;
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(2000) - chunks(500)) + doublings;
    // "alpha" is the substring pass; "qbfx" has no substring hit, so the fuzzy fallback runs.
    for query in ["alpha", "qbfx"] {
        let a_small = allocs_of_one_clip_search(small_core, &small_rx, query);
        let a_large = allocs_of_one_clip_search(large_core, &large_rx, query);
        println!("clipboard {query:?}: {a_small} allocations at 500 clips, {a_large} at 2000");
        assert!(
            a_large.saturating_sub(a_small) <= allowed,
            "{query:?}: {a_small} allocations at 500 clips, {a_large} at 2000; allowed growth {allowed}"
        );
    }
    free(small_core, small_events);
    free(large_core, large_events);
}

#[test]
fn the_fts_phase_allocates_the_same_for_any_number_of_rows() {
    let _serial = SERIAL.lock().unwrap();
    let texts = |n: usize| -> Vec<String> { (0..n).map(|i| format!("common word {i}")).collect() };
    let mut counts = Vec::new();
    for (name, rows) in [("alloc-fts-1k", 1_000), ("alloc-fts-10k", 10_000)] {
        let (core, events, rx) = clip_core(name, &texts(rows));
        let mut err = std::ptr::null_mut();
        // SAFETY: live core; the mirror keeps one clip, so the matches come from disk.
        let s = unsafe { flash_ffi::flash_test_set_clip_mirror_cap(core, 1, &raw mut err) };
        assert_eq!(s, FlashStatus::Ok);
        wait_stale(&rx);
        // Bundled SQLite allocates with its own malloc, outside this counting allocator, so this
        // checks the Rust side only: rows stream through borrowed values, never per-row buffers.
        counts.push(allocs_of_one_clip_search(core, &rx, "common"));
        free(core, events);
    }
    println!(
        "FTS phase: {} allocations at 1k rows, {} at 10k",
        counts[0], counts[1]
    );
    assert!(counts[1] <= counts[0], "{counts:?}");
}

#[test]
fn a_root_keystroke_costs_the_same_with_2000_clips() {
    let _serial = SERIAL.lock().unwrap();
    let apps = synthetic("App", 2_000);
    let mut counts = Vec::new();
    for (name, clips) in [("alloc-root-0", 0), ("alloc-root-2000", 2000)] {
        let (core, events, rx) = clip_core(name, &long_clips(clips));
        assert_eq!(sync(core, &apps).0, FlashStatus::Ok);
        wait_stale(&rx);
        counts.push(allocs_of_one_search(core, &rx, "a"));
        free(core, events);
    }
    println!(
        "root \"a\": {} allocations with no clips, {} with 2000",
        counts[0], counts[1]
    );
    assert_eq!(
        counts[0], counts[1],
        "the scope skip costs one compare, no allocation"
    );
}
