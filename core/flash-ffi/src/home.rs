//! The empty window across the bridge: its block, the item key behind any shown row, pins and
//! hidden suggestions. Pins and hidden items live in config.toml `[home]`; every change edits the
//! file in place and is followed by `FLASH_EVENT_KIND_SETTINGS_CHANGED` for `home`.

use flash_core::lists::{disabled_block, pins_block, root_sources_block};
use flash_core::{Error, HomeRequest};

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::results::into_raw_block;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{
    FLASH_BLOCK_SECTIONS_V1_SIZE, FLASH_HOME_FLAG_RECENT, FLASH_HOME_FLAG_WHATS_NEW,
    FLASH_HOME_REQUEST_FILL_END, FLASH_HOME_REQUEST_V1_SIZE, FLASH_HOME_SECTIONS_V1_SIZE,
    FlashBlockSections, FlashCore, FlashError, FlashHomeRequest, FlashHomeSections,
    FlashListHeader, FlashResultHeader, FlashStatus, FlashStr,
};

/// Builds the empty window's block now and writes it to `*out_block`, with the size of each part
/// in `*out_sections`.
///
/// The block is a result block (layout version 2, the same header and records as a search block);
/// its rows are, in order, `flash_rows` of flash's own rows (the release-notes row when
/// `FLASH_HOME_FLAG_WHATS_NEW` is set; the settings row when nothing is pinned or suggested), the
/// `pinned` rows in pin order (items that do not exist now are left out), then the `suggested`
/// apps and commands by how often and how recently they were opened, leaving out pinned and
/// hidden items and the commands that should only ever run on purpose (restart, shut down, log
/// out, empty trash, eject all, quit), then, with `fill_rows`, the `commands` rows: flash's own
/// commands (Search Files, Clipboard History, Settings, Lock Screen, Screen Saver, Sleep
/// Displays, Sleep, Reload Apps, in that order, skipping one already shown) until the block holds
/// `fill_rows` rows. The call takes a new query number and a new block number,
/// stops any running or queued search (which then delivers nothing), and its block is the one
/// `flash_activate` and `flash_row_item_key` resolve until a newer search is delivered. No event
/// fires for it: the caller owns `*out_block` and frees it with `flash_results_free`. It reads
/// RAM only, never the disk.
///
/// `request->struct_size` below 12, a `suggestion_limit` above 12 (0 means the
/// `ui.suggestion_count` setting) or an unknown flag bit is `FLASH_STATUS_INVALID_ARGUMENT`; a
/// larger `struct_size` is accepted and only the known prefix is read; `fill_rows` (at most 64) is
/// read only when `struct_size >= 16`. `sections_size` must be at least 16
/// (`FLASH_HOME_SECTIONS_V1_SIZE`): the core then writes `min(sections_size, 20)` bytes with
/// `struct_size` set to that count, and the same count of zeros on any failure; a smaller
/// `sections_size` is `FLASH_STATUS_INVALID_ARGUMENT` and writes nothing. A NULL `core`,
/// `request`, `out_block` or `out_sections` is `FLASH_STATUS_INVALID_ARGUMENT`. Once
/// `flash_core_free` has started the call is `FLASH_STATUS_CANCELLED`. `*out_block` is NULL on
/// any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `request` must be NULL or point to at least
/// `request->struct_size` readable bytes; `out_block` must be NULL or valid for writing one
/// pointer; `out_sections` must be NULL or valid for writing `sections_size` bytes; `out_err` must
/// be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_home(
    core: *const FlashCore,
    request: *const FlashHomeRequest,
    out_block: *mut *mut FlashResultHeader,
    out_sections: *mut FlashHomeSections,
    sections_size: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let is_writable = !out_sections.is_null() && sections_size >= FLASH_HOME_SECTIONS_V1_SIZE;
    let reset = || {
        if !out_block.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing one pointer.
            unsafe { out_block.write(std::ptr::null_mut()) };
        }
        if is_writable {
            let n = (sections_size as usize).min(std::mem::size_of::<FlashHomeSections>());
            // SAFETY: non-NULL with `sections_size >= n` bytes writable, per the contract; a failed
            // call leaves zeros only, `struct_size` included.
            unsafe { std::ptr::write_bytes(out_sections.cast::<u8>(), 0, n) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if request.is_null() {
            return Err(Error::InvalidArgument { what: "request" });
        }
        if out_block.is_null() {
            return Err(Error::InvalidArgument { what: "out_block" });
        }
        if out_sections.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_sections",
            });
        }
        if sections_size < FLASH_HOME_SECTIONS_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "sections_size",
            });
        }
        // SAFETY: non-NULL; the leading u32 is readable for every request version.
        let struct_size = unsafe { std::ptr::addr_of!((*request).struct_size).read_unaligned() };
        if struct_size < FLASH_HOME_REQUEST_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "request.struct_size",
            });
        }
        // Field by field: an older app's request is 12 bytes, and reading the whole current struct
        // would run past it.
        // SAFETY: struct_size covers the v1 fields, which the caller guarantees are readable.
        let (suggestion_limit, flags) = unsafe {
            (
                std::ptr::addr_of!((*request).suggestion_limit).read_unaligned(),
                std::ptr::addr_of!((*request).flags).read_unaligned(),
            )
        };
        let fill_rows = if struct_size >= FLASH_HOME_REQUEST_FILL_END {
            // SAFETY: struct_size covers the field, which the caller guarantees is readable.
            unsafe { std::ptr::addr_of!((*request).fill_rows).read_unaligned() }
        } else {
            0
        };
        if flags & !(FLASH_HOME_FLAG_WHATS_NEW | FLASH_HOME_FLAG_RECENT) != 0 {
            return Err(Error::InvalidArgument {
                what: "request.flags",
            });
        }
        let (bytes, sections) = core.home(&HomeRequest {
            suggestion_limit,
            whats_new: flags & FLASH_HOME_FLAG_WHATS_NEW != 0,
            fill_rows,
            include_recent: flags & FLASH_HOME_FLAG_RECENT != 0,
        })?;
        let block = into_raw_block(bytes)?;
        // SAFETY: both checked above; the caller guarantees they are valid for writes.
        unsafe {
            write_sections(
                out_sections,
                sections_size,
                FlashHomeSections::from(sections),
            );
            out_block.write(block);
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes how the rows of block `block_no` of query `query_no` split into their parts to `*out`:
/// in row order, `results` rows, then `files` rows (a root block's file rows), then `fallbacks`
/// rows (the `Use "x" with…` section that ends a root block of a core created with
/// `FLASH_CONFIG_FLAG_FALLBACKS`). A block outside the root scope reports every row as
/// `results`. The app calls it once per delivered root block, from any thread, also inside the
/// event callback.
///
/// The block is resolved as `flash_activate` resolves it: a query other than the last delivered
/// one, or a block it did not deliver, is `FLASH_STATUS_NOT_FOUND`. An empty-window block is
/// `FLASH_STATUS_INVALID_ARGUMENT`: `flash_home` gives its parts. `out_size` below 16, or a NULL
/// `core` or `out`, is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. `*out` is zeroed for `out_size` bytes first and again on any failure;
/// on success the core writes 16 bytes with `struct_size` 16. It takes one short lock, allocates
/// nothing and records nothing.
///
/// # Safety
/// `core` must be NULL or a live handle; `out` must be NULL or valid for writing `out_size` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_block_sections(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    out: *mut FlashBlockSections,
    out_size: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out.is_null() {
            // SAFETY: non-NULL, and the caller guarantees `out_size` writable bytes.
            unsafe { std::ptr::write_bytes(out.cast::<u8>(), 0, out_size as usize) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out.is_null() {
            return Err(Error::InvalidArgument { what: "out" });
        }
        if out_size < FLASH_BLOCK_SECTIONS_V1_SIZE {
            return Err(Error::InvalidArgument { what: "out_size" });
        }
        let parts = core.block_sections(query_no, block_no)?;
        let full = std::mem::size_of::<FlashBlockSections>();
        let write_len = (out_size as usize).min(full);
        let sections = FlashBlockSections {
            struct_size: u32::try_from(write_len).unwrap_or(0),
            results: parts.results,
            files: parts.files,
            fallbacks: parts.fallbacks,
            pinned: parts.pinned,
        };
        // SAFETY: `out` is non-NULL and valid for `out_size >= write_len` bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(
                std::ptr::from_ref(&sections).cast::<u8>(),
                out.cast::<u8>(),
                write_len,
            );
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes the first `min(size, sizeof(FlashHomeSections))` bytes of `sections` to `out`, with
/// `struct_size` set to the bytes written, so a 16-byte caller from before `commands` is never
/// overrun.
///
/// # Safety
/// `out` must be valid for writing `size` bytes, and `size` at least 16.
unsafe fn write_sections(out: *mut FlashHomeSections, size: u32, mut sections: FlashHomeSections) {
    let full = std::mem::size_of::<FlashHomeSections>();
    let n = (size as usize).min(full);
    sections.struct_size = u32::try_from(n).unwrap_or(FLASH_HOME_SECTIONS_V1_SIZE);
    // SAFETY: `sections` is a live local of `full >= n` bytes; the caller guarantees `out` is
    // writable for `size >= n` bytes; the two never overlap.
    unsafe {
        std::ptr::copy_nonoverlapping(
            std::ptr::addr_of!(sections).cast::<u8>(),
            out.cast::<u8>(),
            n,
        );
    }
}

/// Writes the item key (`plugin:stable-id`, UTF-8) of row `row` of block `block_no` of query
/// `query_no` to `*out_key`; the app frees it with `flash_string_free`. It resolves exactly as
/// `flash_activate` does, for search blocks and home blocks alike: a query other than the last
/// delivered one, or a block it did not deliver, is `FLASH_STATUS_NOT_FOUND`; a row past the block
/// is `FLASH_STATUS_INVALID_ARGUMENT`; after `flash_core_free` started it is
/// `FLASH_STATUS_CANCELLED`. It records nothing. The key may hold a file path: never log it. A
/// NULL `core` or `out_key` is `FLASH_STATUS_INVALID_ARGUMENT`; `*out_key` is `{NULL, 0}` on any
/// failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_key` must be NULL or valid for writing one
/// `FlashStr`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_row_item_key(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    out_key: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_key.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_key.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_key.is_null() {
            return Err(Error::InvalidArgument { what: "out_key" });
        }
        let key = core.row_item_key(query_no, block_no, row)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_key.write(into_owned_str(key)) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Pins `item_key` (`plugin:stable-id` of an app, a command or a quicklink) at `position`, or
/// moves it there when it is already pinned. `position` is the 0-based index the key gets in the
/// pin list without itself, so moving up one is its current index minus one and moving down one
/// its current index plus one; `UINT32_MAX` or any value at or past that list's length appends.
/// The item need not exist now. A key of another plugin, a malformed key, bad UTF-8, a 21st pin
/// or a NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`. Writes `[home] pins` in config.toml,
/// keeping comments and order; a config.toml that does not parse is `FLASH_STATUS_CONFIG_INVALID`
/// and stays untouched, a file error is `FLASH_STATUS_IO`. A change is followed by
/// `FLASH_EVENT_KIND_SETTINGS_CHANGED` for `home`; setting the same position again writes and
/// sends nothing. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_pin_set(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    position: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.pin_set(item_key, position)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unpins `item_key`; a key that is not pinned is `FLASH_STATUS_NOT_FOUND`, a malformed key, bad
/// UTF-8 or a NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`. Otherwise as `flash_pin_set`.
/// Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_pin_remove(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.pin_remove(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes the pins, in pin order and as config.toml lists them (items that do not exist now
/// included, so a settings screen can show them as missing), as a `FLASH_LIST_KIND_PINS` list
/// block of `FlashPinRecord`s to `*out_list`; freed with `flash_list_free`. No pins is the 24-byte
/// header alone. `*out_list` is NULL on any failure. Thread-safe and lock-free.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_pin_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe { list_export(core, out_list, out_err, |core| pins_block(&core.pins()?)) }
}

/// Never suggests `item_key` (`plugin:stable-id` of an app or a command) in the empty window
/// again; typing still finds it and it may still be pinned. Adds it to `[home] hidden`, at most
/// 500 items: at the cap the hidden items that do not exist now are dropped first, in the same
/// write, and only a list still full is `FLASH_STATUS_INVALID_ARGUMENT`. An already hidden key is
/// OK and writes nothing. A key of another plugin, a malformed key, bad UTF-8 or a NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; file errors as `flash_pin_set`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_suggestion_hide(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.suggestion_hide(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Empties `[home] hidden`, so every hidden item may be suggested again; OK and nothing written
/// when it is already empty. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; file errors as
/// `flash_pin_set`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_suggestion_unhide_all(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.suggestion_unhide_all()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Adds `item_key` to `[root] disabled` so root search and the empty window omit it; an alias,
/// hotkey or link still reaches it.
///
/// At most 500 items: at the cap the disabled items that do not exist now are dropped first in the
/// same write, and only a list still full is `FLASH_STATUS_INVALID_ARGUMENT`. Already disabled is
/// OK and writes nothing. A key that cannot be disabled (files, clipboard, calculator, fallbacks or
/// any non-learning plugin), a malformed key, bad UTF-8 or a NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`; file errors as `flash_pin_set`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_item_disable(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.item_disable(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes `item_key` from `[root] disabled`. An unlisted key is `FLASH_STATUS_NOT_FOUND`; a
/// malformed key, bad UTF-8 or a NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`; file errors as `flash_pin_set`.
/// Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_item_enable(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.item_enable(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every entry of `[root] disabled` in config order as a `FLASH_LIST_KIND_DISABLED` block
/// of `FlashDisabledRecord`s to `*out_list`; the app frees it with `flash_list_free`.
///
/// An empty list is the 24-byte header alone. RAM only, records nothing. A NULL `core` or
/// `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. Thread-safe, and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` must be NULL or valid for writing one pointer;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_disabled_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: the caller guarantees `core`, `out_list` and `out_err` per this function's contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let items = c.disabled_items()?;
            disabled_block(&items)
        })
    }
}

/// Writes every toggleable root source in registry order as a `FLASH_LIST_KIND_ROOT_SOURCES` block
/// of `FlashRootSourceRecord`s to `*out_list`; the app frees it with `flash_list_free`.
///
/// RAM only, records nothing. A NULL `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. Thread-safe, and allowed inside
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` must be NULL or valid for writing one pointer;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_root_sources(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: the caller guarantees `core`, `out_list` and `out_err` per this function's contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let sources = c.root_sources()?;
            root_sources_block(&sources)
        })
    }
}
