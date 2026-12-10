//! C exports for Apple Shortcuts refresh and core-managed program runs.

use flash_core::Error;
use flash_core::abi::Scope;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::string::{NO_ACTION, owned_action};
use crate::types::{FlashAction, FlashCore, FlashError, FlashStatus, FlashStr};

/// Starts or coalesces a refresh of the macOS Apple Shortcuts catalog and returns immediately.
///
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` when the core was started without
/// `FLASH_CONFIG_FLAG_APPLE_SHORTCUTS` or when `core` is NULL, and `FLASH_STATUS_CANCELLED` once
/// `flash_core_free` has started. Safe from any thread, including the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_apple_shortcuts_refresh(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.refresh_apple_shortcuts()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Starts the core-managed program for `item_key` on a worker thread and writes its run id to
/// `*out_run_id`.
///
/// `*out_run_id` is reset to 0 first and on any failure. NULL arguments, empty keys or keys over
/// `FLASH_APP_MAX_STRING_BYTES` are `FLASH_STATUS_INVALID_ARGUMENT`; keys not belonging to a
/// built-in program catalog are `FLASH_STATUS_NOT_FOUND`; `FLASH_STATUS_CANCELLED` once
/// `flash_core_free` has started. On `FLASH_STATUS_OK`, exactly one
/// `FLASH_EVENT_KIND_PROGRAM_DONE` with that run id follows unless shutdown starts first.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be readable for `item_key_len` bytes when
/// `item_key_len > 0`; `out_run_id` and `out_err` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_program_run(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_run_id: *mut u64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_run_id.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing one u64.
            unsafe { out_run_id.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_run_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_run_id" });
        }
        // SAFETY: the caller guarantees `item_key` is readable for `item_key_len` bytes.
        let key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        let run_id = core.run_program(key)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_run_id.write(run_id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Stops a live core-managed program run for `item_key`, if one is running.
///
/// Returns `FLASH_STATUS_OK` when no run is currently alive for a valid program key,
/// `FLASH_STATUS_INVALID_ARGUMENT` for NULL or oversized keys, `FLASH_STATUS_NOT_FOUND` for keys
/// not belonging to a program catalog, and `FLASH_STATUS_CANCELLED` once `flash_core_free` has
/// started.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be readable for `item_key_len` bytes when
/// `item_key_len > 0`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_program_cancel(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key` is readable for `item_key_len` bytes.
        let key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.cancel_program(key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Reports which `FlashScope` the panel now shows: call on every scope entry, with
/// `FLASH_SCOPE_ROOT` on every way out and on every hide from another scope, or with the already
/// shown scope to refresh it.
///
/// Leaving `FLASH_SCOPE_OUTPUT` stops any live shell run and frees its output buffer; entering
/// `FLASH_SCOPE_PACKAGES` starts or refreshes the Homebrew catalog load and leaving frees it.
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` for a NULL `core`, unknown scope, or scope whose opt-in
/// bit is off, and `FLASH_STATUS_CANCELLED` once `flash_core_free` has started. Thread-safe and
/// allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_scope_shown(
    core: *const FlashCore,
    scope: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let scope = Scope::from_u32(scope).ok_or(Error::InvalidArgument { what: "scope" })?;
        core.scope_shown(scope)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Deletes every stored shell command history row while leaving `[shell] history` unchanged.
///
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` for a NULL `core`, and `FLASH_STATUS_CANCELLED` once
/// `flash_core_free` has started. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_shell_history_clear(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.clear_shell_history()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes the `FLASH_ACTION_KIND_OPEN_TERMINAL` action that opens absolute `folder` in a new
/// window of the preferred installed terminal into `*out_action`.
///
/// `*out_action` is reset to `{0, {NULL, 0}}` first and on any failure; its `arg` is owned by the
/// caller and freed with `flash_string_free`. Returns `FLASH_STATUS_INVALID_ARGUMENT` for NULL
/// arguments, a relative or empty folder, or a core without `FLASH_CONFIG_FLAG_TERMINALS`;
/// `FLASH_STATUS_NOT_FOUND` when no terminal is installed; `FLASH_STATUS_CANCELLED` once
/// `flash_core_free` has started. RAM only and thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `folder` must be readable for `folder.len` bytes;
/// `out_action` and `out_err` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_terminal_open_action(
    core: *const FlashCore,
    folder: FlashStr,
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
        // SAFETY: the caller guarantees `folder` is readable for `folder.len` bytes.
        let folder_str = unsafe { str_arg(folder.ptr, folder.len, "folder") }?;
        let action = owned_action(core.terminal_open_action(folder_str)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
