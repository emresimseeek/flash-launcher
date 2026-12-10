//! Library versions: the ABI version apps check, and the build version for logs.

use flash_core::Error;

use crate::boundary::boundary_with_reset;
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
