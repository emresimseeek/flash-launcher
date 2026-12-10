//! Searching and picking a result.

use flash_core::abi::{MAX_MULTILINE_QUERY_BYTES, Pick, Scope};
use flash_core::{Error, SearchRequest};

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::string::{NO_ACTION, owned_action};
use crate::types::{
    FLASH_SEARCH_REQUEST_V1_SIZE, FLASH_SEARCH_REQUEST_V2_SIZE, FLASH_SEARCH_REQUEST_V3_SIZE,
    FLASH_SEARCH_REQUEST_V4_SIZE, FLASH_SEARCH_REQUEST_V5_SIZE, FlashAction, FlashCore, FlashError,
    FlashSearchRequest, FlashSearchRequestV1, FlashStatus,
};

/// Queues a search and writes its query number to `*out_query_no`; returns before any search work.
///
/// The result block arrives later through the event callback with `FLASH_EVENT_KIND_RESULTS`, from
/// the core thread "flash-search", never inline. A newer search makes an older one stop early, and
/// a stopped search delivers nothing. Query numbers start at 1 and only grow.
///
/// `request` is read during the call only. `struct_size` below 40 (the first request) is
/// `FLASH_STATUS_INVALID_ARGUMENT`; a size from 40 to 55 is accepted and only its first 40 bytes
/// are read; `plugin` is read only when `struct_size` is at least 56, and a larger size is accepted
/// with only the known prefix read. `FLASH_SCOPE_PLUGIN` with a `struct_size` below 56 or an empty
/// `plugin` is `FLASH_STATUS_INVALID_ARGUMENT`; `plugin` is ignored in every other scope. Text longer than 1024 bytes is cut, not refused: only its first
/// 1024 bytes are read, a char that the limit splits is dropped, and the rest is searched. The
/// limit is 16384 bytes instead, with plugin views and visuals on and the plugin installed and on,
/// in `FLASH_SCOPE_PLUGIN` when the newest reply the core holds for that plugin answered the same
/// command (`plugin` with its `#command`, or none) and asked for multiline input
/// (`FLASH_LAYOUT_FLAG_MULTILINE_INPUT`), and in `FLASH_SCOPE_PLUGIN_PAGE` when the plugin's top
/// page is a dynamic list whose newest reply asked for it. Until the core holds such a reply, as
/// for the first search into a scope, another command of the plugin, or a plugin removed or turned
/// off since, the limit stays 1024.
/// Text that is not UTF-8 within the bytes read, an unknown scope, `limit > 50` or
/// `offset + limit > 500` are `FLASH_STATUS_INVALID_ARGUMENT`; `limit` 0 means 50. A NULL `core`,
/// `request` or `out_query_no` is `FLASH_STATUS_INVALID_ARGUMENT`; `*out_query_no` is 0 on any
/// failure. Once `flash_core_free` has started the call is refused with `FLASH_STATUS_CANCELLED`.
/// Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `request` must be NULL or point to at least
/// `request->struct_size` readable bytes whose `text` is readable for `len` bytes;
/// `out_query_no` must be NULL or valid for writing a `uint64_t`; `out_err` must be NULL or valid
/// for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_search(
    core: *const FlashCore,
    request: *const FlashSearchRequest,
    out_query_no: *mut u64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_query_no.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing a `uint64_t`.
            unsafe { out_query_no.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if request.is_null() {
            return Err(Error::InvalidArgument { what: "request" });
        }
        if out_query_no.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_query_no",
            });
        }
        // SAFETY: non-NULL; the leading u32 is readable for every request version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*request).struct_size).read_unaligned() } as usize;
        if struct_size < FLASH_SEARCH_REQUEST_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "request.struct_size",
            });
        }
        // SAFETY: struct_size covers the 40-byte first request, which the caller guarantees is
        // readable; nothing past it is read here.
        let req = unsafe { request.cast::<FlashSearchRequestV1>().read_unaligned() };
        let scope = Scope::from_u32(req.scope).ok_or(Error::InvalidArgument {
            what: "request.scope",
        })?;
        let plugin = if matches!(scope, Scope::Plugin | Scope::PluginPage) {
            if struct_size < FLASH_SEARCH_REQUEST_V2_SIZE {
                return Err(Error::InvalidArgument {
                    what: "request.struct_size",
                });
            }
            // SAFETY: struct_size covers `plugin`, which the caller guarantees is readable.
            let plugin = unsafe { std::ptr::addr_of!((*request).plugin).read_unaligned() };
            // SAFETY: the caller guarantees `plugin` is readable for `len` bytes during this call.
            unsafe { str_arg(plugin.ptr, plugin.len, "request.plugin") }?
        } else {
            ""
        };
        // The core decides the window from its own state for the scope; the app only reads it.
        let window = core.query_text_cap(scope, plugin);
        // SAFETY: the caller guarantees `text` is readable for `len` bytes during this call.
        let text = unsafe { query_text(req.text.ptr, req.text.len, window) }?;
        let clip_kinds = if struct_size >= FLASH_SEARCH_REQUEST_V3_SIZE {
            // SAFETY: struct_size covers `clip_kinds` and `reserved`, which the caller guarantees
            // are readable.
            let (clip_kinds, reserved) = unsafe {
                (
                    std::ptr::addr_of!((*request).clip_kinds).read_unaligned(),
                    std::ptr::addr_of!((*request).reserved).read_unaligned(),
                )
            };
            if reserved != 0 {
                return Err(Error::InvalidArgument {
                    what: "request.reserved",
                });
            }
            clip_kinds
        } else {
            0
        };
        let tag = if struct_size >= FLASH_SEARCH_REQUEST_V4_SIZE {
            // SAFETY: struct_size covers `tag`, which the caller guarantees is readable.
            let raw_tag = unsafe { std::ptr::addr_of!((*request).tag).read_unaligned() };
            // SAFETY: the caller guarantees `tag` is readable for `len` bytes during this call.
            unsafe { str_arg(raw_tag.ptr, raw_tag.len, "request.tag") }?
        } else {
            ""
        };
        let (filter, cursor) = if struct_size >= FLASH_SEARCH_REQUEST_V5_SIZE {
            // SAFETY: struct_size covers `filter` and `cursor`, which the caller guarantees are readable.
            let raw_filter = unsafe { std::ptr::addr_of!((*request).filter).read_unaligned() };
            // SAFETY: struct_size covers `cursor`.
            let raw_cursor = unsafe { std::ptr::addr_of!((*request).cursor).read_unaligned() };
            // SAFETY: the caller guarantees `filter` and `cursor` are readable for their lengths.
            (
                unsafe { str_arg(raw_filter.ptr, raw_filter.len, "request.filter") }?,
                unsafe { str_arg(raw_cursor.ptr, raw_cursor.len, "request.cursor") }?,
            )
        } else {
            ("", "")
        };
        let query_no = core.search_with_plugin_options(
            &SearchRequest {
                text,
                scope,
                limit: req.limit,
                offset: req.offset,
                plugin,
                clip_kinds,
                tag,
            },
            filter,
            cursor,
        )?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_query_no.write(query_no) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// The query text of a search request, read from at most its first `window` bytes (the core's
/// cap for the scope, never more than [`MAX_MULTILINE_QUERY_BYTES`]): whatever the app hands over,
/// the bytes past the window are never touched. A char the window cuts in two is dropped; bytes
/// that are not UTF-8 inside the window are still refused.
///
/// # Safety
/// `ptr` must be NULL or readable for `len` bytes.
unsafe fn query_text<'a>(ptr: *const u8, len: usize, window: usize) -> Result<&'a str, Error> {
    let window = window.min(MAX_MULTILINE_QUERY_BYTES);
    if len <= window || ptr.is_null() {
        // SAFETY: forwarded from the caller.
        return unsafe { str_arg(ptr, len, "request.text") };
    }
    // SAFETY: non-NULL, and the caller guarantees `len > window` readable bytes.
    let window = unsafe { std::slice::from_raw_parts(ptr, window) };
    match std::str::from_utf8(window) {
        Ok(text) => Ok(text),
        Err(e) if e.error_len().is_none() => window
            .get(..e.valid_up_to())
            .and_then(|valid| std::str::from_utf8(valid).ok())
            .ok_or(Error::InvalidArgument {
                what: "request.text",
            }),
        Err(_) => Err(Error::InvalidArgument {
            what: "request.text",
        }),
    }
}

/// Writes the action for row `row` of block `block_no` of query `query_no` to `*out_action`.
///
/// `block_no` is the `block_no` of the result header the row was read from: a query of a
/// scope with a slow phase delivers two blocks with one query number, and each resolves to the
/// rows it showed, also after the second arrived. `*out_action` is first set to
/// `{FLASH_ACTION_KIND_NONE, {NULL, 0}}` and stays so on any error. The action's `arg` is owned by
/// the app, which frees it with `flash_string_free`. A `query_no` other than the last delivered
/// one is `FLASH_STATUS_NOT_FOUND` (the user saw a newer list), as are a `block_no` that query did
/// not deliver (0 never resolves) and an item that left the data meanwhile; a `row` beyond that
/// block is `FLASH_STATUS_INVALID_ARGUMENT`. A calculator result answers `FLASH_PICK_PRIMARY` with
/// `FLASH_ACTION_KIND_COPY_TEXT` and `FLASH_PICK_ALTERNATE` with
/// `FLASH_ACTION_KIND_PASTE_CALC_RESULT`. A file or folder answers Primary with
/// `FLASH_ACTION_KIND_OPEN_FILE` and Alternate with `FLASH_ACTION_KIND_REVEAL_FILE`. A clip answers
/// Primary with `FLASH_ACTION_KIND_PASTE_CLIP` and Alternate with `FLASH_ACTION_KIND_COPY_CLIP`. An
/// app answers Primary with `FLASH_ACTION_KIND_OPEN_APP`, and Alternate with
/// `FLASH_ACTION_KIND_REVEAL_FILE` and its `reveal_path` when it has one, otherwise with
/// `FLASH_ACTION_KIND_OPEN_APP` as Primary does; either pick counts as a use. An installed
/// plugin's entry row (`FLASH_RECORD_KIND_PLUGIN`) answers `FLASH_ACTION_KIND_OPEN_PLUGIN`. A
/// plugin row (`FLASH_RECORD_KIND_PLUGIN_ITEM`) answers the action at the pick's index (Primary the
/// first, Alternate the second, `FLASH_PICK_ACTION_3` to `_8` the third to eighth) from the reply the
/// block was built from: `OPEN_URL`, `OPEN_FILE`, `REVEAL_FILE`, `COPY_TEXT`, `PASTE_TEXT`,
/// `SET_QUERY`, or `PENDING` for an action the plugin performs itself, which never gets a block of
/// its own; a pick past its actions, or a reply the core no longer holds, is
/// `FLASH_STATUS_NOT_FOUND`, and nothing is learned from plugin rows. Every other row refuses picks
/// 2 to 7 with `FLASH_STATUS_INVALID_ARGUMENT`. `pick` is a `FlashPick` value; unknown values, a
/// NULL `core` or a NULL `out_action` are `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe, and allowed
/// from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_action` must be NULL or valid for writing one
/// `FlashAction`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_activate(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    pick: u32,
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
        let pick = Pick::from_u32(pick).ok_or(Error::InvalidArgument { what: "pick" })?;
        let action = owned_action(core.activate(query_no, block_no, row, pick)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Tells the core that the panel left `scope` (Esc, Backspace on an empty query, or a hide while
/// in it), so any plugin holding an on-demand list for that scope releases it and cancels any
/// running load.
///
/// A NULL `core` or an unknown `scope` is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free`
/// has started it is `FLASH_STATUS_CANCELLED`. Any known scope is OK, and a scope with nothing
/// loaded is a fast O(1) no-op. Posts no events, reads no disk, records nothing; thread-safe and
/// allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_scope_left(
    core: *const FlashCore,
    scope: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let scope = Scope::from_u32(scope).ok_or(Error::InvalidArgument { what: "scope" })?;
        core.scope_left(scope)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

#[cfg(test)]
mod tests {
    use flash_core::Error;
    use flash_core::abi::{MAX_MULTILINE_QUERY_BYTES, MAX_QUERY_BYTES};

    use super::query_text;

    // Bytes that are not UTF-8 right after the window: any read past it would refuse the text.
    fn with_bad_tail(head: &[u8], tail: usize) -> Vec<u8> {
        let mut bytes = head.to_vec();
        bytes.extend(std::iter::repeat_n(0xFF, tail));
        bytes
    }

    #[test]
    fn text_over_sixteen_kib_is_read_only_up_to_the_window() {
        let head = "line\n".repeat(MAX_MULTILINE_QUERY_BYTES / 5 + 1);
        let head = &head.as_bytes()[..MAX_MULTILINE_QUERY_BYTES];
        let bytes = with_bad_tail(head, 4096);
        // SAFETY: `bytes` is readable for its whole length.
        let text = unsafe { query_text(bytes.as_ptr(), bytes.len(), MAX_MULTILINE_QUERY_BYTES) };
        assert_eq!(text.unwrap().as_bytes(), head);
        // SAFETY: as above.
        let text = unsafe { query_text(bytes.as_ptr(), bytes.len(), usize::MAX) };
        assert_eq!(
            text.unwrap().as_bytes(),
            head,
            "a wider window is still held to sixteen KiB"
        );
    }

    #[test]
    fn the_default_window_reads_only_1024_bytes() {
        let head = "a".repeat(MAX_QUERY_BYTES);
        let bytes = with_bad_tail(head.as_bytes(), MAX_MULTILINE_QUERY_BYTES);
        // SAFETY: `bytes` is readable for its whole length.
        let text = unsafe { query_text(bytes.as_ptr(), bytes.len(), MAX_QUERY_BYTES) };
        assert_eq!(text.unwrap(), head);
    }

    #[test]
    fn bytes_that_are_not_utf8_inside_the_multiline_window_are_refused() {
        let mut bytes = "a".repeat(MAX_MULTILINE_QUERY_BYTES + 100).into_bytes();
        bytes[MAX_MULTILINE_QUERY_BYTES - 10] = 0xFF;
        // SAFETY: `bytes` is readable for its whole length.
        let text = unsafe { query_text(bytes.as_ptr(), bytes.len(), MAX_MULTILINE_QUERY_BYTES) };
        assert!(matches!(
            text,
            Err(Error::InvalidArgument {
                what: "request.text"
            })
        ));
    }
}
