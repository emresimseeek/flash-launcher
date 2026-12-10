//! `flash://` deeplinks across the C bridge: parse, item confirmation block, and link formatting.

use flash_core::Error;
use flash_core::lists::link_block;

use crate::boundary::{boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::lists::into_raw_list;
use crate::results::into_raw_block;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{
    FlashCore, FlashError, FlashListHeader, FlashResultHeader, FlashStatus, FlashStr,
};

/// Parses and validates a `flash://` link and writes one `FlashLinkRecord` in a
/// `FLASH_LIST_KIND_LINK` list block to `*out_list`; the app frees it with `flash_list_free`.
///
/// The scheme compares without ASCII case and the host must be `item` or `search`. Links over
/// 8192 bytes, decoded text over 4096 bytes, invalid UTF-8, duplicated known parameters,
/// `scope=clipboard`, files, session-ending commands, and non-linkable plugins are
/// `FLASH_STATUS_INVALID_ARGUMENT`. Unknown query parameters are ignored. This call reads RAM
/// only, records nothing, and does not check whether the item exists now (`flash_link_item_block`
/// does). A NULL `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free`
/// has started it is `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL first and stays NULL on
/// any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `url` must be valid for reading `url_len` bytes when
/// `url_len > 0`; `out_list` and `out_err` must each be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_link_parse(
    core: *const FlashCore,
    url: *const u8,
    url_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_list.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing one pointer.
            unsafe { out_list.write(std::ptr::null_mut()) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_list.is_null() {
            return Err(Error::InvalidArgument { what: "out_list" });
        }
        // SAFETY: the caller guarantees `url` is readable for `url_len` bytes during this call.
        let url = unsafe { str_arg(url, url_len, "url") }?;
        let parsed = core.link_parse(url)?;
        let raw = into_raw_list(link_block(&parsed)?)?;
        // SAFETY: checked non-NULL above.
        unsafe { out_list.write(raw) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Builds a single-row confirmation result block for `item_key` with optional `text` argument and
/// writes it to `*out_block`; the app frees it with `flash_results_free`.
///
/// The block takes a new query and block number and replaces the resolvable block for
/// `flash_activate`, `flash_row_item_key`, `flash_row_actions`, and `flash_block_sections` until a
/// newer search is delivered. `text` (at most 4096 bytes) becomes the row's argument when the item
/// takes one (a `{query}` quicklink) and is ignored otherwise. Disabled items and items of off root
/// sources are still shown. An invalid or non-linkable `item_key` or oversized `text` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; a linkable item that does not exist now is
/// `FLASH_STATUS_NOT_FOUND`. Once `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`.
/// A NULL `core` or `out_block` is `FLASH_STATUS_INVALID_ARGUMENT`. `*out_block` is set to NULL
/// first and stays NULL on any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` and `text` must each be valid for reading
/// their byte lengths when non-zero; `out_block` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_link_item_block(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    text: *const u8,
    text_len: usize,
    out_block: *mut *mut FlashResultHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_block.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing one pointer.
            unsafe { out_block.write(std::ptr::null_mut()) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_block.is_null() {
            return Err(Error::InvalidArgument { what: "out_block" });
        }
        // SAFETY: caller guarantees `item_key` is readable for `item_key_len` bytes.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        // SAFETY: caller guarantees `text` is readable for `text_len` bytes.
        let text = unsafe { str_arg(text, text_len, "text") }?;
        let block = core.link_item_block(item_key, text)?;
        let raw = into_raw_block(block)?;
        // SAFETY: checked non-NULL above.
        unsafe { out_block.write(raw) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Formats an ASCII `flash://item/<percent-encoded item_key>` link and writes it to `*out_link`;
/// the app frees it with `flash_string_free`.
///
/// Any key that `flash_link_parse` would refuse is `FLASH_STATUS_INVALID_ARGUMENT`. Reads RAM
/// only and records nothing. A NULL `core` or `out_link` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. `*out_link` is reset to
/// `{NULL, 0}` first and on any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be valid for reading `item_key_len` bytes
/// when `item_key_len > 0`; `out_link` must be NULL or valid for writing one `FlashStr`; `out_err`
/// must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_link_for(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_link: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_link.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing one `FlashStr`.
            unsafe { out_link.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_link.is_null() {
            return Err(Error::InvalidArgument { what: "out_link" });
        }
        // SAFETY: caller guarantees `item_key` is readable for `item_key_len` bytes.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        let link = core.link_for(item_key)?;
        let owned = into_owned_str(link);
        // SAFETY: checked non-NULL above.
        unsafe { out_link.write(owned) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
