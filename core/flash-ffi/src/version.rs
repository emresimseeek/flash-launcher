//! Library versions: the ABI version apps check, and the build version for logs.

use std::path::Path;

use flash_core::{Error, prepare_store_downgrade, store_schema_info};

use crate::boundary::{boundary_with_reset, str_arg};
use crate::string::{EMPTY_STR, borrowed_str};
use crate::types::{FLASH_ABI_VERSION, FlashError, FlashStatus, FlashStr};

static BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Writes the bridge ABI version (`FLASH_ABI_VERSION` of the library, 1 for bridge v1) to
/// `*out_abi`.
///
/// An app compiled against header ABI n may use the library only if the value is n or, once v2
/// exists, a later version that keeps v1. `*out_abi` is 0 on failure. A NULL `out_abi` is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `out_abi` must be NULL or valid for writing a `uint32_t`; `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_version(
    out_abi: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_abi.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_abi.write(0) };
        }
    };
    let body = || {
        if out_abi.is_null() {
            return Err(Error::InvalidArgument { what: "out_abi" });
        }
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_abi.write(FLASH_ABI_VERSION) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes the library's build version, a static UTF-8 string such as "0.1.0" (the crate version),
/// to `*out`.
///
/// For logs and the about box only; compatibility is `flash_version`'s job. The string lives in
/// static memory: never free it. `*out` is `{NULL, 0}` on failure; a NULL `out` is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `out` must be NULL or valid for writing one `FlashStr`; `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_build_version(
    out: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out.write(EMPTY_STR) };
        }
    };
    let body = || {
        if out.is_null() {
            return Err(Error::InvalidArgument { what: "out" });
        }
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out.write(borrowed_str(BUILD_VERSION)) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes this build's known database schema version to `*out_known` and its minimum compatible
/// schema version to `*out_min_compat`.
///
/// Both out pointers are reset to 0 on failure. A NULL out pointer returns
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `out_known` and `out_min_compat` must be NULL or valid for writing a `uint32_t`; `out_err`
/// must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_store_schema_version(
    out_known: *mut u32,
    out_min_compat: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_known.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_known.write(0) };
        }
        if !out_min_compat.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_min_compat.write(0) };
        }
    };
    let body = || {
        if out_known.is_null() {
            return Err(Error::InvalidArgument { what: "out_known" });
        }
        if out_min_compat.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_min_compat",
            });
        }
        let info = store_schema_info();
        // SAFETY: both pointers are non-NULL and valid for writes per contract.
        unsafe {
            out_known.write(info.known_version);
            out_min_compat.write(info.min_compatible_version);
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Backs up and prepares `flash.db` inside `data_dir/db` for an older build targeting
/// `target_version`.
///
/// Writes `1` to `*out_backup_created` when a backup was created and the database was downgraded
/// or restored from a verified backup, or `0` when no downgrade was needed. Resets
/// `*out_backup_created` to `0` on failure. Call only after closing every `FlashCore` handle on
/// `data_dir`.
///
/// # Safety
/// `data_dir.ptr` must be valid for reading `data_dir.len` bytes for the duration of this call;
/// `out_backup_created` must be NULL or valid for writing a `uint8_t`; `out_err` must be NULL or
/// valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_store_prepare_downgrade(
    data_dir: FlashStr,
    target_version: u32,
    out_backup_created: *mut u8,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_backup_created.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_backup_created.write(0) };
        }
    };
    let body = || {
        if out_backup_created.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_backup_created",
            });
        }
        // SAFETY: forwarded from caller contract.
        let dir = unsafe { str_arg(data_dir.ptr, data_dir.len, "data_dir") }?;
        if dir.is_empty() {
            return Err(Error::InvalidArgument { what: "data_dir" });
        }
        let changed = prepare_store_downgrade(Path::new(dir), target_version)?;
        // SAFETY: non-NULL and valid for writes per contract.
        unsafe { out_backup_created.write(u8::from(changed)) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
