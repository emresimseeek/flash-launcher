//! Developer-tools FFI entry points: colour picker result formatting.

use flash_core::Error;

use crate::boundary::boundary_with_reset;
use crate::core::core_ref;
use crate::string::{NO_ACTION, owned_action};
use crate::types::{FlashAction, FlashCore, FlashError, FlashStatus};

/// Formats a picked sRGB colour (`0xRRGGBBAA`) into a `FLASH_ACTION_KIND_COPY_TEXT` action with
/// lower-case `#rrggbb` (or `#rrggbbaa` when alpha is not `0xff`).
///
/// `*out_action` is first set to `{FLASH_ACTION_KIND_NONE, {NULL, 0}}` and stays so on any error.
/// On success, the app owns `out_action->arg` and frees it with `flash_string_free`.
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` if `core` or `out_action` is NULL, or if the core was
/// created without `FLASH_CONFIG_FLAG_COLOR_PICKER`. Returns `FLASH_STATUS_CANCELLED` once
/// `flash_core_free` has started. Thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_action` must be NULL or valid for writing one
/// `FlashAction`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_color_picked(
    core: *const FlashCore,
    rgba: u32,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_action.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_action.write(NO_ACTION) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_action.is_null() {
            return Err(Error::InvalidArgument { what: "out_action" });
        }
        let action = owned_action(core.color_picked(rgba)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
