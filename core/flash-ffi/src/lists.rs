//! List blocks the typed list functions return, freed with `flash_list_free`.

use flash_core::{AlignedBytes, Core, Error};

use crate::boundary::{boundary_void, boundary_with_reset};
use crate::core::core_ref;
use crate::results::{free_aligned, into_aligned};
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus};

/// Transfers a list block built by flash-core into an owned pointer `flash_list_free` releases.
pub(crate) fn into_raw_list(block: AlignedBytes) -> Result<*mut FlashListHeader, Error> {
    let ptr = into_aligned(block)?;
    #[expect(
        clippy::cast_ptr_alignment,
        reason = "allocated 8-byte aligned, which a const assert in results.rs checks"
    )]
    let list = ptr.cast::<FlashListHeader>();
    Ok(list)
}

/// Frees a list block from `flash_quicklink_list`, `flash_alias_list`, `flash_hotkey_list`,
/// `flash_clip_get`, `flash_snippet_list`, `flash_pin_list`, `flash_command_list`,
/// `flash_row_actions`, `flash_row_action_shortcuts`, `flash_index_roots`, `flash_fallback_list`
/// or `flash_plugin_list`.
/// NULL is a no-op.
///
/// Each block must be freed exactly once, and result blocks never go through this function
/// (they have `flash_results_free`). Thread-safe.
///
/// # Safety
/// `list` must be NULL or a list block from this library that has not been freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_list_free(list: *mut FlashListHeader) {
    if list.is_null() {
        return;
    }
    boundary_void("flash_list_free", || {
        // SAFETY: per the contract a live list block from `into_raw_list`, freed once.
        unsafe { free_aligned(list.cast::<u8>(), "list block") };
    });
}

/// Writes a list block to a non-NULL `out_list`.
///
/// # Safety
/// `out_list` must be valid for writing one pointer.
pub(crate) unsafe fn write_list(
    out_list: *mut *mut FlashListHeader,
    block: AlignedBytes,
) -> Result<(), Error> {
    let list = into_raw_list(block)?;
    // SAFETY: the caller guarantees `out_list` is valid for writes.
    unsafe { out_list.write(list) };
    Ok(())
}

/// Runs a list-returning export: resets `*out_list` to NULL first and again on failure, checks
/// `core` and `out_list`, builds the list bytes and writes the block.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
pub(crate) unsafe fn list_export(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
    make: impl FnOnce(&Core) -> Result<AlignedBytes, Error>,
) -> FlashStatus {
    let reset = || {
        if !out_list.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_list.write(std::ptr::null_mut()) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_list.is_null() {
            return Err(Error::InvalidArgument { what: "out_list" });
        }
        let block = make(core)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { write_list(out_list, block) }
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
