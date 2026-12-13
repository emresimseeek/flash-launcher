//! C exports for Milestone M7 Studio (Theme Studio, Opt-In Root Search Widgets, Scheduled
//! Encrypted Backups, BYO-Folder Sync, and Cloud Sync Client-Side E2EE).

use flash_core::Error;

use crate::boundary::{boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{FlashCore, FlashError, FlashStatus, FlashStr};

const MAX_STUDIO_COMMAND_BYTES: usize = 16 * 1024 * 1024;

/// Writes the current redacted M7 Studio state snapshot (`themes`, `widgets`, `backup`,
/// `byo_sync`, `cloud_e2ee`) as a UTF-8 JSON string to `*out_json` (free with `flash_string_free`).
/// Never contains passphrases, recovery keys, or private note/chat bodies.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_json` and `out_err` must be NULL or valid for
/// writing their target types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_studio_state_json(
    core: *const FlashCore,
    out_json: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_json.is_null() {
            // SAFETY: non-NULL, and caller guarantees valid for writing a `FlashStr`.
            unsafe { out_json.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_json.is_null() {
            return Err(Error::InvalidArgument { what: "out_json" });
        }
        let json = core.studio_state_json()?;
        // SAFETY: non-NULL `out_json` checked above.
        unsafe { out_json.write(into_owned_str(json)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Executes one JSON-encoded M7 Studio command (`cmd_json`) and writes the UTF-8 JSON response to
/// `*out_json` (free with `flash_string_free`).
///
/// # Safety
/// `core` must be NULL or a live handle; `cmd_json` must be valid UTF-8 for `cmd_json.len` bytes;
/// `out_json` and `out_err` must be NULL or valid for writing their target types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_studio_command_json(
    core: *const FlashCore,
    cmd_json: FlashStr,
    out_json: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_json.is_null() {
            // SAFETY: non-NULL, and caller guarantees valid for writing a `FlashStr`.
            unsafe { out_json.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_json.is_null() {
            return Err(Error::InvalidArgument { what: "out_json" });
        }
        check_len(cmd_json.len, MAX_STUDIO_COMMAND_BYTES, "studio command")?;
        // SAFETY: `check_len` bounds `cmd_json.len`, caller guarantees readability.
        let cmd = unsafe { str_arg(cmd_json.ptr, cmd_json.len, "studio command") }?;
        let json = core.studio_command_json(cmd)?;
        // SAFETY: non-NULL `out_json` checked above.
        unsafe { out_json.write(into_owned_str(json)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
