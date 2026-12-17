//! C exports for Flash Agents (projects, threads, isolated git worktrees, autonomous runs,
//! approvals, scheduled automations, and live ambient presence).

use flash_core::Error;

use crate::boundary::{boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{FlashCore, FlashError, FlashStatus, FlashStr};

const MAX_AGENTS_COMMAND_BYTES: usize = 8 * 1024 * 1024;

/// Writes the current redacted Flash Agents state snapshot (projects, inbox, ambient presence,
/// active run ids, pending approvals, and automations) as UTF-8 JSON to `*out_json` (free with
/// `flash_string_free`). Never contains API keys, raw session tokens, or private event bodies.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_json` and `out_err` must be NULL or valid for
/// writing their target types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_agents_state_json(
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
        let json = core.agents_state_json()?;
        // SAFETY: non-NULL `out_json` checked above.
        unsafe { out_json.write(into_owned_str(json)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Executes one JSON-encoded Flash Agents command (`cmd_json`) and writes the UTF-8 JSON response
/// to `*out_json` (free with `flash_string_free`).
///
/// # Safety
/// `core` must be NULL or a live handle; `cmd_json` must be valid UTF-8 for `cmd_json.len` bytes;
/// `out_json` and `out_err` must be NULL or valid for writing their target types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_agents_command_json(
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
        check_len(cmd_json.len, MAX_AGENTS_COMMAND_BYTES, "agents command")?;
        // SAFETY: `check_len` bounds `cmd_json.len`, caller guarantees readability.
        let cmd = unsafe { str_arg(cmd_json.ptr, cmd_json.len, "agents command") }?;
        let json = core.agents_command_json(cmd)?;
        // SAFETY: non-NULL `out_json` checked above.
        unsafe { out_json.write(into_owned_str(json)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
