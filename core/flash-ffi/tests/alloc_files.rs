//! Allocation tests for file-index search and file-change batches through the C ABI.
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use alloc_support::{
    ABSOLUTE_HOME, ALLOCS_PER_EXTRA_CHUNK, INDEX_FLUSH_WAIT, SERIAL, WARM_UP_RUNS,
    allocs_of_rust_search, assert_path_length_free, by_role, chunks, home_root_config, rust_core,
    since, watched, write_index,
};
use flash_ffi::{
    FlashFileBatch, FlashFileChange, FlashFileChangeKind, FlashIndexState, FlashIndexStatus,
    FlashStatus, FlashTextRef, flash_core_flush, flash_core_free,
};

const FFI_INDEX_FLUSH_MS: u32 = 60_000;

#[test]
fn heavy_a_file_search_allocates_per_chunk_never_per_entry() {
    let _serial = SERIAL.lock().unwrap();
    let (small, large) = (100_000, 1_000_000);
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(large) - chunks(small));
    for threads in [1, 4] {
        let a = rust_core(&format!("alloc-files-small-{threads}"), small, threads);
        let a_small = allocs_of_rust_search(&a, "bdgt", flash_core::abi::Scope::Files, 1);
        drop(a);
        let b = rust_core(&format!("alloc-files-large-{threads}"), large, threads);
        let a_large = allocs_of_rust_search(&b, "bdgt", flash_core::abi::Scope::Files, 1);
        drop(b);
        println!(
            "files \"bdgt\", {threads} worker(s): {a_small} allocations at 100k entries, {a_large} at 1M (allowed growth {allowed})"
        );
        assert!(
            a_large.saturating_sub(a_small) <= allowed,
            "{threads} worker(s): {a_small} at 100k, {a_large} at 1M; allowed growth {allowed}"
        );
    }
}

#[test]
fn heavy_a_short_root_query_costs_the_same_with_a_large_index() {
    let _serial = SERIAL.lock().unwrap();
    let empty = rust_core("alloc-files-root-empty", 0, 4);
    let a_empty = allocs_of_rust_search(&empty, "bd", flash_core::abi::Scope::Root, 1);
    drop(empty);
    let full = rust_core("alloc-files-root-full", 1_000_000, 4);
    let a_full = allocs_of_rust_search(&full, "bd", flash_core::abi::Scope::Root, 1);
    drop(full);
    assert_eq!(
        a_empty, a_full,
        "a 2-char root query must not touch the index"
    );
}

#[test]
fn files_changed_allocates_the_same_whatever_the_path_lengths() {
    let _serial = SERIAL.lock().unwrap();
    let c = rust_core("alloc-files-changed", 1_000, 4);
    // The stored roots equal the configured ones, so the changes fall under a root on every OS;
    // and no scan runs, whose walk would allocate beside the calls.
    let status = c.core.index_status().unwrap();
    assert_eq!(
        (status.state, status.scanned),
        (flash_core::IndexState::Ready, 0)
    );
    let measure = |len: usize| {
        let name = "x".repeat(len);
        let paths: Vec<String> = (0..3)
            .map(|i| format!("{ABSOLUTE_HOME}{i}{name}"))
            .collect();
        let changes: Vec<flash_core::FileChange<'_>> = paths
            .iter()
            .map(|p| flash_core::FileChange {
                kind: flash_core::FileChangeKind::Removed,
                is_dir: false,
                path: p,
                old_path: "",
            })
            .collect();
        let flush = || c.core.flush(INDEX_FLUSH_WAIT).unwrap();
        for _ in 0..WARM_UP_RUNS {
            c.core.files_changed(&changes, 0).unwrap();
        }
        flush();
        // The call hands its batch to flash-index, which may apply it before or after the call
        // returns, so only the calling thread's own allocations are timing-free.
        let roles = by_role();
        watched(|| c.core.files_changed(&changes, 0).unwrap());
        let call = since(roles);
        flush();
        // The flush returns once flash-index has applied the batch, so this window holds all of it.
        let roles = by_role();
        c.core.files_changed(&changes, 0).unwrap();
        flush();
        let applied = since(roles);
        (call, applied)
    };
    let (short, short_applied) = measure(4);
    let (long, long_applied) = measure(4000);
    assert_path_length_free("files_changed", short, long, short_applied, long_applied);
}

/// The stored roots equal the configured ones, so the changes fall under a root on every OS; and
/// no scan runs, whose walk would allocate beside the calls.
fn assert_no_scan_runs(core: *mut flash_ffi::FlashCore) {
    let mut status = FlashIndexStatus::default();
    // SAFETY: `core` is live and `status` is writable for its whole size.
    let got = unsafe {
        flash_ffi::flash_index_status(
            core,
            &raw mut status,
            flash_ffi::FLASH_INDEX_STATUS_V1_SIZE,
            std::ptr::null_mut(),
        )
    };
    assert_eq!(got, FlashStatus::Ok);
    assert_eq!(
        (status.state, status.scanned),
        (FlashIndexState::Ready as u32, 0)
    );
}

#[test]
fn flash_files_changed_allocates_the_same_whatever_the_path_lengths() {
    let _serial = SERIAL.lock().unwrap();
    let data = common::temp_dir("alloc-ffi-files-changed");
    write_index(&data, 1_000);
    std::fs::write(data.join("config.toml"), home_root_config()).unwrap();
    let dir = data.to_str().unwrap().to_owned();
    let core = common::new_core(&dir, None, std::ptr::null_mut());
    let flush = || {
        // SAFETY: `core` is live until the free below.
        let status = unsafe { flash_core_flush(core, FFI_INDEX_FLUSH_MS, std::ptr::null_mut()) };
        assert_eq!(status, FlashStatus::Ok);
    };
    flush();
    assert_no_scan_runs(core);
    let measure = |len: usize| {
        let name = "x".repeat(len);
        let mut text = Vec::new();
        let mut records = Vec::new();
        for i in 0..3 {
            let path = format!("{ABSOLUTE_HOME}{i}{name}");
            let offset = u32::try_from(text.len()).unwrap();
            text.extend_from_slice(path.as_bytes());
            records.push(FlashFileChange {
                kind: FlashFileChangeKind::Removed as u8,
                is_dir: 0,
                reserved: 0,
                path: FlashTextRef {
                    offset,
                    len: u32::try_from(path.len()).unwrap(),
                },
                old_path: FlashTextRef { offset: 0, len: 0 },
            });
        }
        let batch = FlashFileBatch {
            struct_size: flash_ffi::FLASH_FILE_BATCH_V1_SIZE,
            record_size: u32::try_from(size_of::<FlashFileChange>()).unwrap(),
            records: records.as_ptr(),
            count: records.len(),
            text: text.as_ptr(),
            text_len: text.len(),
            cursor: 0,
        };
        let call = || {
            let mut skipped = 0_u32;
            // SAFETY: `core` is live, and `batch` describes `records` and `text`, which outlive
            // the call.
            let status = unsafe {
                flash_ffi::flash_files_changed(
                    core,
                    &raw const batch,
                    &raw mut skipped,
                    std::ptr::null_mut(),
                )
            };
            assert_eq!((status, skipped), (FlashStatus::Ok, 0));
        };
        for _ in 0..WARM_UP_RUNS {
            call();
        }
        flush();
        // As in the Rust test: the caller's own allocations are timing-free, and the indexer's
        // are all inside a window that ends with a flush.
        let roles = by_role();
        watched(call);
        let used = since(roles);
        flush();
        let roles = by_role();
        call();
        flush();
        (used, since(roles))
    };
    let (short, short_applied) = measure(4);
    let (long, long_applied) = measure(4000);
    assert_path_length_free(
        "flash_files_changed",
        short,
        long,
        short_applied,
        long_applied,
    );
    // SAFETY: `core` is live and freed once.
    unsafe { flash_core_free(core) };
}
