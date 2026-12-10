//! Calculator history across the bridge.

use flash_core::Error;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::types::{FlashCore, FlashError, FlashStatus};

/// Removes the calculator history entry named by `item_key` (`calc_history:history:<64-char
/// lowercase hex>`).
///
/// Commits synchronously before updating RAM and posts `FLASH_EVENT_KIND_RESULTS_STALE` on
/// success. A malformed key, another plugin's key, non-UTF-8 bytes, or a NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; a well-formed key with no matching entry is
/// `FLASH_STATUS_NOT_FOUND`; once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Thread-safe; waits for the writer thread and must not be called from
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes during this call; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calc_history_delete(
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
        core.calc_history_delete(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes every calculator history entry and writes how many rows went to `*out_removed`.
///
/// Commits synchronously before updating RAM and posts `FLASH_EVENT_KIND_RESULTS_STALE` on
/// success. A NULL `core` or `out_removed` is `FLASH_STATUS_INVALID_ARGUMENT`; `*out_removed` is
/// reset to 0 first and on any failure; once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Thread-safe; waits for the writer thread and must not be called from
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_removed` must be NULL or valid for writing a
/// `uint64_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calc_history_clear(
    core: *const FlashCore,
    out_removed: *mut u64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_removed.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_removed.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_removed.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_removed",
            });
        }
        let removed = core.calc_history_clear()?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_removed.write(removed) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
