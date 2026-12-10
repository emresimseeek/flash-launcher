//! Web panel URL check, panel actions, and web history across the bridge.

use flash_core::Error;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FlashCore, FlashError, FlashListHeader, FlashStatus, FlashWebCheck, FlashWebVisit,
};

#[expect(
    clippy::cast_possible_truncation,
    reason = "FlashWebCheck is 24 bytes, always fits in u32"
)]
const WEB_CHECK_SIZE: u32 = std::mem::size_of::<FlashWebCheck>() as u32;
const WEB_VISIT_SIZE: usize = std::mem::size_of::<FlashWebVisit>();

/// Classifies `url` for Flash's web panel and writes the answer to `*out`.
///
/// `*out` is zeroed for `out_size` bytes first and on failure. A NULL `core` or `out`, a NULL
/// `url` with non-zero `url_len`, or `out_size` below 24 is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started the call is `FLASH_STATUS_CANCELLED`. Invalid UTF-8 or any
/// disallowed address is answered as `FLASH_WEB_TARGET_REFUSED` (never an error). RAM only,
/// lock-free, thread-safe, allowed inside the event callback, records nothing, logs nothing.
///
/// # Safety
/// `core` must be NULL or a live handle; `url` must be NULL or readable for `url_len` bytes;
/// `out` must be NULL or valid for writing `out_size` bytes; `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_web_check(
    core: *const FlashCore,
    url: *const u8,
    url_len: usize,
    out: *mut FlashWebCheck,
    out_size: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out.is_null() && out_size > 0 {
            // SAFETY: non-NULL, and the caller guarantees `out_size` writable bytes.
            unsafe { std::ptr::write_bytes(out.cast::<u8>(), 0, out_size as usize) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out.is_null() || out_size < WEB_CHECK_SIZE {
            return Err(Error::InvalidArgument { what: "out" });
        }
        if url_len > 0 && url.is_null() {
            return Err(Error::InvalidArgument { what: "url" });
        }
        let bytes = if url_len == 0 {
            &[]
        } else {
            // SAFETY: non-NULL and caller guarantees `url_len` readable bytes during this call.
            unsafe { std::slice::from_raw_parts(url, url_len) }
        };
        let result = if let Ok(text) = std::str::from_utf8(bytes) {
            let checked = core.web_check(text)?;
            FlashWebCheck {
                struct_size: WEB_CHECK_SIZE,
                target: checked.target as u32,
                flags: checked.flags,
                host_offset: checked.host_offset,
                host_len: checked.host_len,
                keep_ms: checked.keep_ms,
            }
        } else {
            // Still check closing state so CANCELLED wins over REFUSED during shutdown.
            let _ = core.web_check("")?;
            FlashWebCheck {
                struct_size: WEB_CHECK_SIZE,
                target: 0,
                flags: 0,
                host_offset: 0,
                host_len: 0,
                keep_ms: 0,
            }
        };
        // SAFETY: `out_size >= WEB_CHECK_SIZE` and `out` is non-NULL; write unaligned in case
        // caller passed a packed buffer.
        unsafe { out.write_unaligned(result) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes the web panel's ⌘K / Ctrl+K actions for `state` as a `FLASH_LIST_KIND_ROW_ACTIONS` V2
/// list block into `*out_list`, freed with `flash_list_free`.
///
/// `*out_list` is NULL first and on failure. A NULL `core` or `out_list`, or an unknown `state`
/// bit, is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Thread-safe, lock-free, allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_web_actions(
    core: *const FlashCore,
    state: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: `out_list` and `out_err` satisfy `list_export`'s contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let actions = c.web_actions(state)?;
            flash_core::lists::row_actions_block(&actions)
        })
    }
}

/// Records a web panel visit (or title-only update when `FLASH_WEB_VISIT_FLAG_TITLE_ONLY` is set)
/// asynchronously through the writer thread.
///
/// A NULL `core` or `visit`, `struct_size` below 40, unknown `flags` bits, or invalid UTF-8 is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Addresses not classified as `PANEL`, or visits while `[web] history`
/// is false, are accepted as no-ops; titles over 1 KiB are cut on a UTF-8 char boundary.
/// Thread-safe; must not be called from inside the event callback. Never logs addresses or titles.
///
/// # Safety
/// `core` must be NULL or a live handle; `visit` must be NULL or readable for `visit->struct_size`
/// bytes; `visit->url` and `visit->title` must be valid for their lengths; `out_err` must be NULL
/// or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_web_visit(
    core: *const FlashCore,
    visit: *const FlashWebVisit,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if visit.is_null() {
            return Err(Error::InvalidArgument { what: "visit" });
        }
        // SAFETY: non-NULL; reading the leading u32 alone is valid for any input version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*visit).struct_size).read_unaligned() } as usize;
        if struct_size < WEB_VISIT_SIZE {
            return Err(Error::InvalidArgument {
                what: "visit.struct_size",
            });
        }
        // SAFETY: `struct_size` covers the full `FlashWebVisit`.
        let raw = unsafe { visit.read_unaligned() };
        // SAFETY: caller guarantees `url` is readable for `raw.url.len` bytes.
        let url = unsafe { str_arg(raw.url.ptr, raw.url.len, "url") }?;
        // SAFETY: caller guarantees `title` is readable for `raw.title.len` bytes.
        let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "title") }?;
        core.web_visit(url, title, raw.flags)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes one web history entry by `id`, waiting for the writer commit and posting
/// `FLASH_EVENT_KIND_RESULTS_STALE` on success.
///
/// A non-positive `id` or NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; an unknown `id` is
/// `FLASH_STATUS_NOT_FOUND`; once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Thread-safe; waits for the writer thread and must not be called from
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_web_history_delete(
    core: *const FlashCore,
    id: i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.web_history_delete(id)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes every web history entry, writes how many rows went to `*out_removed`, waits for the
/// writer commit, and posts `FLASH_EVENT_KIND_RESULTS_STALE` on success.
///
/// `*out_removed` is reset to 0 first and on failure. A NULL `core` or `out_removed` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Thread-safe; waits for the writer thread and must not be called from
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_removed` must be NULL or valid for writing a
/// `uint64_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_web_history_clear(
    core: *const FlashCore,
    out_removed: *mut u64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_removed.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_removed.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_removed.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_removed",
            });
        }
        let removed = core.web_history_clear()?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_removed.write(removed) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
