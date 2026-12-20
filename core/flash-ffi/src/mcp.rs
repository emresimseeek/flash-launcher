//! C exports for the retired Flash MCP Hub entry points (Bridge v1 no-op stubs).

use flash_core::Error;

use crate::boundary::{boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::string::EMPTY_STR;
use crate::types::{FlashCore, FlashError, FlashStatus, FlashStr};

/// Largest accepted MCP command payload in bytes.
const MAX_MCP_COMMAND_BYTES: usize = 1024 * 1024;

/// Reports that Flash MCP Hub is no longer available, clearing `*out_json`.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_json` and `out_err` must be NULL or valid for
/// writing their target types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_mcp_state_json(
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
        let _core = unsafe { core_ref(core) }?;
        if out_json.is_null() {
            return Err(Error::InvalidArgument { what: "out_json" });
        }
        Err(Error::NotFound {
            what: "Flash MCP Hub",
        })
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Reports that Flash MCP Hub is no longer available, clearing `*out_json`.
///
/// # Safety
/// `core` must be NULL or a live handle; `cmd_json` must be valid UTF-8 for `cmd_json.len` bytes;
/// `out_json` and `out_err` must be NULL or valid for writing their target types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_mcp_command_json(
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
        let _core = unsafe { core_ref(core) }?;
        if out_json.is_null() {
            return Err(Error::InvalidArgument { what: "out_json" });
        }
        check_len(cmd_json.len, MAX_MCP_COMMAND_BYTES, "mcp command")?;
        // SAFETY: `check_len` bounds `cmd_json.len`, caller guarantees readability.
        let _cmd = unsafe { str_arg(cmd_json.ptr, cmd_json.len, "mcp command") }?;
        Err(Error::NotFound {
            what: "Flash MCP Hub",
        })
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
