//! The storage barrier.

use std::time::Duration;

use flash_core::Error;

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus};

// Upper bound on a caller's flush wait, so a bad timeout cannot hang the calling thread.
const MAX_FLUSH_TIMEOUT_MS: u32 = 60_000;

/// Deletes every learned ranking row (picks and frecency) and the list of recent searches;
/// clipboard history, quicklinks and settings stay, pins and hidden suggestions included, and
/// results return to the first-run order.
///
/// Returns once the delete is on disk; on failure nothing changed (a locked or damaged database
/// is `FLASH_STATUS_DATABASE_BUSY` / `FLASH_STATUS_DATABASE_CORRUPT`). It works whatever
/// `core.learning` says. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free`
/// has started it is `FLASH_STATUS_CANCELLED`. Thread-safe; the call waits for the writer thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_ranking_clear(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.clear_learned()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Drops the learned frecency stamp and every query pick of `item_key` in RAM immediately and
/// queues the disk deletes on the writer thread; call `flash_core_flush` to wait for disk.
///
/// Works whatever `core.learning` says. OK with nothing written when nothing is learned for
/// `item_key`. A malformed key, bad UTF-8 or a NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`;
/// once `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_ranking_forget(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.forget_ranking(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Returns once everything queued before this call is done, waiting at most `timeout_ms`: first
/// the file batches and scans queued with `flash_files_changed` / `flash_index_scan` (a rename's
/// ranking moves among them), then every write (picks, frecency) committed to flash.db.
///
/// `timeout_ms` must be 1-60000, else `FLASH_STATUS_INVALID_ARGUMENT`. Expiry is
/// `FLASH_STATUS_TIMEOUT`; a queued or running folder scan counts toward the wait, so a flush
/// during a long scan can time out while the database is idle. Once `flash_core_free` has started
/// it is `FLASH_STATUS_CANCELLED`. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe,
/// and allowed from inside the event callback (callbacks never run on the writer or indexer
/// thread). Apps rarely need it: writes reach the disk within about 100 ms and `flash_core_free`
/// flushes for up to 2 s; tests use it instead of sleeping.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_core_flush(
    core: *const FlashCore,
    timeout_ms: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if !(1..=MAX_FLUSH_TIMEOUT_MS).contains(&timeout_ms) {
            return Err(Error::InvalidArgument { what: "timeout_ms" });
        }
        core.flush(Duration::from_millis(u64::from(timeout_ms)))
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes the list of recent root search queries that ended in an activation, newest first (at
/// most 20), as a `FLASH_LIST_KIND_QUERY_HISTORY` block of `FlashQueryRecord`s (`record_size` 8)
/// to `*out_list`; the app frees it with `flash_list_free`. An empty history is the 24-byte header
/// alone.
///
/// RAM only; records nothing. A NULL `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`;
/// once `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL
/// first and stays NULL on any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_query_history(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: `core`, `out_list` and `out_err` follow this function's contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let texts = c.query_history()?;
            flash_core::lists::query_history_block(&texts)
        })
    }
}
