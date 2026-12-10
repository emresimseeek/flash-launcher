//! Screenshots scope feed and latest-screenshot resolution across the C bridge.

use flash_core::{
    Error, ImageTextStatus, MAX_SCREENSHOT_PATH_BYTES, MAX_SCREENSHOTS, ScreenshotInput,
};

use crate::boundary::{boundary, boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::string::{NO_ACTION, owned_action};
use crate::types::{FlashAction, FlashCore, FlashError, FlashScreenshotRecord, FlashStatus};

const SCREENSHOT_RECORD_SIZE: usize = std::mem::size_of::<FlashScreenshotRecord>();

/// Reads `count` screenshot records laid out `record_size` bytes apart.
///
/// # Safety
/// `records` must be NULL or point to `count * record_size` readable bytes whose `path` fields are
/// readable for their lengths during this call.
unsafe fn read_screenshots<'a>(
    records: *const FlashScreenshotRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<ScreenshotInput<'a>>, Error> {
    if record_size < SCREENSHOT_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if count > MAX_SCREENSHOTS {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if count.checked_mul(record_size).is_none() {
        return Err(Error::InvalidArgument { what: "count" });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        // SAFETY: `i * record_size` stays within the caller-guaranteed `count * record_size` buffer.
        let raw = unsafe {
            base.add(i * record_size)
                .cast::<FlashScreenshotRecord>()
                .read_unaligned()
        };
        check_len(raw.path.len, MAX_SCREENSHOT_PATH_BYTES, "record.path")?;
        // SAFETY: caller guarantees `raw.path` is readable for `len` bytes during this call.
        let path = unsafe { str_arg(raw.path.ptr, raw.path.len, "record.path") }?;
        out.push(ScreenshotInput {
            created_ms: raw.created_ms,
            size_bytes: raw.size_bytes,
            path,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only list searched by `FLASH_SCOPE_SCREENSHOTS` (`count == 0` clears it
/// without posting an event; non-empty feeds post `FLASH_EVENT_KIND_RESULTS_STALE`).
///
/// `record_size` must be at least `sizeof(FlashScreenshotRecord)` (`32`); a larger stride is
/// accepted and only the known prefix is read. Every path must be 1..=4096 UTF-8 bytes, absolute
/// on this OS, unique, and free of NUL or LF; `created_ms` must be non-negative; `count` at most
/// `5000`. On any validation failure (`FLASH_STATUS_INVALID_ARGUMENT`) the previous list is kept.
/// Once `flash_core_free` has started the call returns `FLASH_STATUS_CANCELLED`. Thread-safe and
/// allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes whose path strings are readable for their lengths during the call; `out_err` must
/// be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_screenshots_set(
    core: *const FlashCore,
    records: *const FlashScreenshotRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees the record array per this function's contract.
        let parsed = unsafe { read_screenshots(records, count, record_size) }?;
        core.set_screenshots(&parsed)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Picks the newest valid image in `records` (inspecting at most 8 candidates) and writes
/// `FLASH_ACTION_KIND_PASTE_IMAGE` (`arg == "paste"`) or `FLASH_ACTION_KIND_COPY_IMAGE`
/// (`arg == "copy"`) into `*out_action`.
///
/// Does not store `records` or disturb `FLASH_SCOPE_SCREENSHOTS`. `*out_action` is reset to
/// `{FLASH_ACTION_KIND_NONE, {NULL, 0}}` first and on failure; when non-empty, `out_action->arg`
/// is owned by the caller and freed with `flash_string_free`. Zero valid candidates returns
/// `FLASH_STATUS_NOT_FOUND`; invalid records, unknown `arg`, NULL `core` or `out_action`, or
/// `record_size < 32` returns `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started
/// returns `FLASH_STATUS_CANCELLED`. Thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes; `arg` must be NULL or readable for `arg_len` bytes; `out_action` must be NULL
/// or valid for writing one `FlashAction`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_screenshots_latest(
    core: *const FlashCore,
    records: *const FlashScreenshotRecord,
    count: usize,
    record_size: usize,
    arg: *const u8,
    arg_len: usize,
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
        // SAFETY: caller guarantees `arg` is readable for `arg_len` bytes during this call.
        let arg = unsafe { str_arg(arg, arg_len, "arg") }?;
        // SAFETY: caller guarantees the record array per this function's contract.
        let parsed = unsafe { read_screenshots(records, count, record_size) }?;
        let action = owned_action(core.screenshots_latest(&parsed, arg)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Reports the app's OCR recognition outcome for `request_id` (`FLASH_EVENT_KIND_IMAGE_TEXT_WANTED`),
/// deletes the temporary capture file before returning, and writes the follow-up action (`COPY_TEXT`,
/// `SHOW_MESSAGE`, or `NONE`) to `*out_action`.
///
/// `*out_action` is reset to `FLASH_ACTION_KIND_NONE` before the call and on any failure. NULL
/// `core` or `out_action`, invalid `status`, non-UTF-8 `text`, or `text` over 1 MiB before
/// normalization returns `FLASH_STATUS_INVALID_ARGUMENT`. Unknown or already answered `request_id`
/// returns `FLASH_STATUS_NOT_FOUND`. `FLASH_STATUS_CANCELLED` once `flash_core_free` starts. Safe
/// from any thread, including the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `text` must be NULL (only when `text_len == 0`) or
/// readable for `text_len` bytes during this call; `out_action` and `out_err` must be NULL or
/// valid for writing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_image_text_recognized(
    core: *const FlashCore,
    request_id: u64,
    status: u32,
    text: *const u8,
    text_len: usize,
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
        let parsed_status =
            ImageTextStatus::from_u32(status).ok_or(Error::InvalidArgument { what: "status" })?;
        check_len(
            text_len,
            flash_core::image_text::MAX_IMAGE_TEXT_INPUT_BYTES,
            "text",
        )?;
        // SAFETY: `check_len` bounds `text_len` to at most 1 MiB, and caller guarantees `text` is
        // readable for `text_len` bytes during this call.
        let text = unsafe { str_arg(text, text_len, "text") }?;
        let action = owned_action(core.image_text_recognized(request_id, parsed_status, text)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
