//! Quicklinks across the bridge: typed add, update, remove and list.

use flash_core::Error;
use flash_core::lists::{quicklink_render_block, quicklinks_block};
use flash_core::plugins::quicklinks::QuicklinkInput;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::snippets::read_render_request;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{
    FLASH_QUICKLINK_INPUT_FLAG_PREFER_EXISTING_TAB, FlashCore, FlashError, FlashListHeader,
    FlashQuicklinkInput, FlashSnippetRenderRequest, FlashStatus, FlashStr,
};

const QUICKLINK_INPUT_V1_SIZE: usize = 80;

/// Adds a quicklink and writes its id (1 or more) to `*out_id`; returns once the row is on disk.
///
/// `name` is trimmed and must then be 1-256 bytes without control characters; `url_template` is
/// 1-4096 bytes, without whitespace or control characters, and starts with a URL scheme such as
/// `https:`. `{query}` in it is filled with the text typed after the quicklink's name. Ids are
/// never reused. Invalid input, more than 10 000 quicklinks, a NULL `core` or `out_id` and bad
/// UTF-8 are `FLASH_STATUS_INVALID_ARGUMENT`; a locked or damaged database is
/// `FLASH_STATUS_DATABASE_BUSY` / `FLASH_STATUS_DATABASE_CORRUPT`, and then nothing was written.
/// `*out_id` is 0 on any failure. Thread-safe; the call waits for the writer thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `name` and `url_template` must each be NULL or readable
/// for their length; `out_id` must be NULL or valid for writing an `int64_t`; `out_err` must be
/// NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_quicklink_add(
    core: *const FlashCore,
    name: *const u8,
    name_len: usize,
    url_template: *const u8,
    url_template_len: usize,
    out_id: *mut i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_id.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        // SAFETY: the caller guarantees `name_len` readable bytes during this call.
        let name = unsafe { str_arg(name, name_len, "name") }?;
        // SAFETY: the caller guarantees `url_template_len` readable bytes during this call.
        let url = unsafe { str_arg(url_template, url_template_len, "url_template") }?;
        let id = core.quicklink_add(name, url)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_id.write(id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Renames or retargets quicklink `id` with the rules of `flash_quicklink_add`; returns once the
/// change is on disk. An unknown id is `FLASH_STATUS_NOT_FOUND`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `name` and `url_template` must each be NULL or readable
/// for their length; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_quicklink_update(
    core: *const FlashCore,
    id: i64,
    name: *const u8,
    name_len: usize,
    url_template: *const u8,
    url_template_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `name_len` readable bytes during this call.
        let name = unsafe { str_arg(name, name_len, "name") }?;
        // SAFETY: the caller guarantees `url_template_len` readable bytes during this call.
        let url = unsafe { str_arg(url_template, url_template_len, "url_template") }?;
        core.quicklink_update(id, name, url)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes quicklink `id`; returns once the change is on disk. An unknown id is
/// `FLASH_STATUS_NOT_FOUND`. Its id is never handed out again. Its aliases and hotkey are then
/// removed from config.toml in the same call (one `SETTINGS_CHANGED("commands")`); if that step
/// fails (a broken config.toml, an I/O error) the quicklink stays removed, the call still returns
/// `FLASH_STATUS_OK` and the config error arrives as a `FLASH_EVENT_KIND_ERROR` event; the
/// leftovers are counted by `flash_shortcuts_dangling`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_quicklink_remove(
    core: *const FlashCore,
    id: i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.quicklink_remove(id)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every quicklink, in id order, as a `FLASH_LIST_KIND_QUICKLINKS` list block of
/// `FlashQuicklinkRecord`s to `*out_list`; the app frees it with `flash_list_free`. An empty list
/// is a 24-byte block, never NULL. `*out_list` is NULL on any failure; a NULL `core` or
/// `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe and lock-free.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` must be NULL or valid for writing one pointer;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_quicklink_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            quicklinks_block(&core.quicklinks()?)
        })
    }
}

/// Adds (`input->id == 0`) or updates (`input->id > 0`) a quicklink with URL or path link,
/// optional Open With app id, and tags, writing its id to `*out_id` once committed. `*out_id` is
/// 0 on any failure. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `input` must be NULL or readable for `input->struct_size`
/// bytes with all `FlashStr` buffers readable for their lengths; `out_id` must be NULL or valid
/// for writing an `int64_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_quicklink_put(
    core: *const FlashCore,
    input: *const FlashQuicklinkInput,
    out_id: *mut i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_id.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if input.is_null() {
            return Err(Error::InvalidArgument { what: "input" });
        }
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        // SAFETY: non-NULL; reading the leading u32 alone is valid for any input version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*input).struct_size).read_unaligned() } as usize;
        if struct_size < QUICKLINK_INPUT_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "input.struct_size",
            });
        }
        // SAFETY: `struct_size >= 80` covers every V1 field through `tags`.
        let reserved = unsafe { std::ptr::addr_of!((*input).reserved).read_unaligned() };
        if reserved != 0 {
            return Err(Error::InvalidArgument {
                what: "input.reserved",
            });
        }
        // SAFETY: `struct_size >= 80` covers `id`, `name`, `link`, `open_with`, `tags`.
        let raw_id = unsafe { std::ptr::addr_of!((*input).id).read_unaligned() };
        // SAFETY: `struct_size >= 80` covers `name`.
        let raw_name = unsafe { std::ptr::addr_of!((*input).name).read_unaligned() };
        // SAFETY: `struct_size >= 80` covers `link`.
        let raw_link = unsafe { std::ptr::addr_of!((*input).link).read_unaligned() };
        // SAFETY: `struct_size >= 80` covers `open_with`.
        let raw_open_with = unsafe { std::ptr::addr_of!((*input).open_with).read_unaligned() };
        // SAFETY: `struct_size >= 80` covers `tags`.
        let raw_tags = unsafe { std::ptr::addr_of!((*input).tags).read_unaligned() };
        let opens_in = if struct_size >= 88 {
            // SAFETY: `struct_size >= 88` covers `opens_in` and `reserved2`.
            let reserved2 = unsafe { std::ptr::addr_of!((*input).reserved2).read_unaligned() };
            if reserved2 != 0 {
                return Err(Error::InvalidArgument {
                    what: "input.reserved2",
                });
            }
            // SAFETY: `struct_size >= 88` covers `opens_in`.
            unsafe { std::ptr::addr_of!((*input).opens_in).read_unaligned() }
        } else {
            0
        };
        let input_flags = if struct_size >= std::mem::size_of::<FlashQuicklinkInput>() {
            // SAFETY: `struct_size >= 96` covers `flags` and `reserved3`.
            let reserved3 = unsafe { std::ptr::addr_of!((*input).reserved3).read_unaligned() };
            if reserved3 != 0 {
                return Err(Error::InvalidArgument {
                    what: "input.reserved3",
                });
            }
            // SAFETY: `struct_size >= 96` covers `flags`.
            let raw_flags = unsafe { std::ptr::addr_of!((*input).flags).read_unaligned() };
            if raw_flags & !FLASH_QUICKLINK_INPUT_FLAG_PREFER_EXISTING_TAB != 0 {
                return Err(Error::InvalidArgument {
                    what: "input.flags",
                });
            }
            raw_flags
        } else {
            0
        };
        // SAFETY: caller guarantees each string readable for its length.
        let name = unsafe { str_arg(raw_name.ptr, raw_name.len, "name") }?;
        // SAFETY: caller guarantees `link` is valid for its length.
        let link = unsafe { str_arg(raw_link.ptr, raw_link.len, "link") }?;
        // SAFETY: caller guarantees `open_with` is valid for its length when non-null.
        let open_with = unsafe { str_arg(raw_open_with.ptr, raw_open_with.len, "open_with") }?;
        // SAFETY: caller guarantees `tags` is valid for its length when non-null.
        let tags = unsafe { str_arg(raw_tags.ptr, raw_tags.len, "tags") }?;
        let id = core.quicklink_put(&QuicklinkInput {
            id: raw_id,
            name,
            link,
            open_with,
            tags,
            opens_in,
            prefer_existing_tab: input_flags & FLASH_QUICKLINK_INPUT_FLAG_PREFER_EXISTING_TAB != 0,
        })?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_id.write(id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Classifies `link` (`FLASH_LINK_KIND_URL` or `FLASH_LINK_KIND_PATH`) into `*out_kind` and writes
/// its Open With probe target (`"https:"` or `~`-expanded path prefix) into `*out_target`, freed
/// with `flash_string_free`. RAM only; thread-safe and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `link` must be NULL or readable for `link_len` bytes;
/// `out_kind` must be NULL or valid for writing a `uint32_t`; `out_target` must be NULL or valid
/// for writing a `FlashStr`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_link_target(
    core: *const FlashCore,
    link: *const u8,
    link_len: usize,
    out_kind: *mut u32,
    out_target: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_kind.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_kind.write(0) };
        }
        if !out_target.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_target.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_kind.is_null() {
            return Err(Error::InvalidArgument { what: "out_kind" });
        }
        if out_target.is_null() {
            return Err(Error::InvalidArgument { what: "out_target" });
        }
        // SAFETY: caller guarantees `link` readable for `link_len` bytes.
        let link = unsafe { str_arg(link, link_len, "link") }?;
        let res = core.link_target(link)?;
        let owned = into_owned_str(res.target);
        // SAFETY: non-NULL, and the caller guarantees both are valid for writes.
        unsafe {
            out_kind.write(res.kind);
            out_target.write(owned);
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Renders quicklink `id` with `request` and writes a one-record
/// `FLASH_LIST_KIND_QUICKLINK_RENDER` block of `FlashQuicklinkRenderRecord` to `*out_list`; freed
/// with `flash_list_free`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `request` must be NULL or readable for
/// `request->struct_size` bytes; `out_list` and `out_err` must each be NULL or valid for writing
/// one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_quicklink_render(
    core: *const FlashCore,
    id: i64,
    request: *const FlashSnippetRenderRequest,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            let mut arg_buf = Vec::new();
            let req = read_render_request(request, &mut arg_buf)?;
            let rendered = core.quicklink_render(id, &req)?;
            quicklink_render_block(&rendered)
        })
    }
}
