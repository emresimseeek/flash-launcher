//! C exports for password-manager secret fetches and Bitwarden vault lock/unlock.

use flash_core::Error;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::types::{FlashCore, FlashError, FlashStatus, FlashStr};

/// Starts fetching the secret for the request id in `arg` (from `FLASH_ACTION_KIND_COPY_SECRET`)
/// and writes its run id to `*out_run_id`.
///
/// `*out_run_id` is reset to 0 first and on any failure. NULL arguments or a core started without
/// `FLASH_CONFIG_FLAG_ONEPASSWORD` / `FLASH_CONFIG_FLAG_BITWARDEN` are
/// `FLASH_STATUS_INVALID_ARGUMENT`; unknown, already-fetched, or expired requests are
/// `FLASH_STATUS_NOT_FOUND`; `FLASH_STATUS_CANCELLED` once `flash_core_free` has started. On
/// `FLASH_STATUS_OK`, exactly one `FLASH_EVENT_KIND_SECRET_READY` with that run id follows unless
/// shutdown starts first. Thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `arg.ptr` must be readable for `arg.len` bytes when
/// `arg.len > 0`; `out_run_id` and `out_err` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_secret_fetch(
    core: *const FlashCore,
    arg: FlashStr,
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
        // SAFETY: the caller guarantees `arg.ptr` is readable for `arg.len` bytes.
        let text = unsafe { str_arg(arg.ptr, arg.len, "arg") }?;
        let run_id = core.fetch_secret(text)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_run_id.write(run_id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Starts unlocking Bitwarden with `master_password` and writes its run id to `*out_run_id`.
///
/// `*out_run_id` is reset to 0 first and on any failure. The core copies `master_password` before
/// returning so the caller can wipe its own buffer immediately. NULL arguments, a core without
/// `FLASH_CONFIG_FLAG_BITWARDEN`, an empty or over-long password (>1024 bytes), or an unlock
/// already in flight are `FLASH_STATUS_INVALID_ARGUMENT`; `FLASH_STATUS_CANCELLED` once
/// `flash_core_free` has started. One `FLASH_EVENT_KIND_VAULT_STATE` with that run id follows
/// unless shutdown starts first. Thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `master_password.ptr` must be readable for
/// `master_password.len` bytes when `master_password.len > 0`; `out_run_id` and `out_err` must
/// be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_passwords_unlock(
    core: *const FlashCore,
    master_password: FlashStr,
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
        if master_password.len == 0 || master_password.ptr.is_null() {
            return Err(Error::InvalidArgument {
                what: "master_password",
            });
        }
        // SAFETY: non-NULL and caller guarantees `master_password.len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(master_password.ptr, master_password.len) };
        let run_id = core.unlock_passwords(bytes)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_run_id.write(run_id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Locks Bitwarden immediately in memory, drops its cached list and pending requests, queues
/// `bw lock`, and posts `FLASH_EVENT_KIND_VAULT_STATE` (`LOCKED`). Idempotent when already locked.
///
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` when `core` is NULL or started without
/// `FLASH_CONFIG_FLAG_BITWARDEN`, and `FLASH_STATUS_CANCELLED` once `flash_core_free` has
/// started. Thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_passwords_lock(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.lock_passwords()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Checks Bitwarden's idle lock deadline: locks if expired, or posts
/// `FLASH_EVENT_KIND_VAULT_STATE` (`UNLOCKED`) with the remaining milliseconds so the app can
/// re-arm its lock timer.
///
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` when `core` is NULL or started without
/// `FLASH_CONFIG_FLAG_BITWARDEN`, and `FLASH_STATUS_CANCELLED` once `flash_core_free` has
/// started. Thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_passwords_expire(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.expire_passwords()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
