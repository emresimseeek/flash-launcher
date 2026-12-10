//! Clipboard history across the bridge.

use flash_core::lists::{clip_block, clip_windows_block};
use flash_core::plugins::clipboard::{MAX_ID_BYTES, MAX_PATHS};
use flash_core::{ClipClear, ClipItem, ClipKind, Error};

use crate::boundary::{boundary, boundary_with_reset, bytes_arg, check_len, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FLASH_CLIP_ITEM_V1_SIZE, FlashClipClear, FlashClipItem, FlashCore, FlashError, FlashListHeader,
    FlashStatus, FlashStr,
};

/// Reads the paths array of a files clip: the count is checked before anything is read.
///
/// # Safety
/// `paths` must be NULL or point to `count` readable `FlashStr`s whose bytes are readable.
unsafe fn read_paths<'a>(paths: *const FlashStr, count: usize) -> Result<Vec<&'a str>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if paths.is_null() || count > MAX_PATHS {
        return Err(Error::InvalidArgument { what: "item.paths" });
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        // SAFETY: `paths` holds `count` entries per the caller's contract; they may be unaligned.
        let path = unsafe { paths.add(i).read_unaligned() };
        check_len(path.len, MAX_ID_BYTES, "item.paths")?;
        // SAFETY: the caller guarantees each path is readable for its length.
        out.push(unsafe { str_arg(path.ptr, path.len, "item.paths") }?);
    }
    Ok(out)
}

/// Hands one copy the app saw to the core; returns once it is in RAM, never
/// waiting for the disk.
///
/// The core hashes, folds and copies the item before returning, so call it off the UI thread.
/// Every byte is read during the call only. An item the core does not keep (empty or
/// whitespace-only text, text over 10 MiB, a PNG over 50 MiB, a `source_app` listed in
/// `[clipboard] ignored_apps`) is still `FLASH_STATUS_OK`; an HTML or RTF over 10 MiB is dropped
/// alone. Secret-marked copies must never be passed in: the app drops them. A NULL `core` or
/// `item`, `struct_size` below 104, an unknown kind, a payload of the wrong kind, text, paths or
/// `source_app` that are not UTF-8, a PNG without its signature, 0 or more than 4096 paths, an
/// empty path, a path over 4096 bytes or with `\n` or NUL, or a `source_app` over 4096 bytes are
/// `FLASH_STATUS_INVALID_ARGUMENT`. Once `flash_core_free` has started the call is
/// `FLASH_STATUS_CANCELLED`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item` must be NULL or point to at least
/// `item->struct_size` readable bytes whose pointers are readable for their lengths; `out_err`
/// must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clipboard_changed(
    core: *const FlashCore,
    item: *const FlashClipItem,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if item.is_null() {
            return Err(Error::InvalidArgument { what: "item" });
        }
        // SAFETY: non-NULL; the leading u32 is readable for every item version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*item).struct_size).read_unaligned() } as usize;
        if struct_size < FLASH_CLIP_ITEM_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "item.struct_size",
            });
        }
        // SAFETY: struct_size covers the whole v1 struct, which the caller guarantees is
        // readable; it may be unaligned.
        let raw = unsafe { item.read_unaligned() };
        let kind =
            ClipKind::from_u32(raw.kind).ok_or(Error::InvalidArgument { what: "item.kind" })?;
        // SAFETY: the caller guarantees `text` is readable for `len` bytes during this call.
        let text = unsafe { str_arg(raw.text.ptr, raw.text.len, "item.text") }?;
        // SAFETY: as above, for each byte payload.
        let html = unsafe { bytes_arg(raw.html.ptr, raw.html.len, "item.html") }?;
        // SAFETY: as above.
        let rtf = unsafe { bytes_arg(raw.rtf.ptr, raw.rtf.len, "item.rtf") }?;
        // SAFETY: as above.
        let png = unsafe { bytes_arg(raw.png.ptr, raw.png.len, "item.png") }?;
        check_len(raw.source_app.len, MAX_ID_BYTES, "item.source_app")?;
        // SAFETY: as above.
        let source_app =
            unsafe { str_arg(raw.source_app.ptr, raw.source_app.len, "item.source_app") }?;
        // SAFETY: the caller guarantees `paths` holds `path_count` readable entries.
        let paths = unsafe { read_paths(raw.paths, raw.path_count) }?;
        core.clipboard_changed(&ClipItem {
            kind,
            text,
            html,
            rtf,
            png,
            paths: &paths,
            source_app,
        })
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes clip `id` (its 64-char lowercase hex id from a `PASTE_CLIP` or `COPY_CLIP` action or a
/// result row) as
/// a `FLASH_LIST_KIND_CLIP` list block of one `FlashClipRecord` to `*out_list`; the app frees it
/// with `flash_list_free`.
///
/// File paths in the record are absolute and present only when the file exists. A clip still
/// queued for the disk is written first (at most 5 s, then `FLASH_STATUS_TIMEOUT`). An unknown id
/// is `FLASH_STATUS_NOT_FOUND`; a malformed id, a NULL `core` or `out_list` are
/// `FLASH_STATUS_INVALID_ARGUMENT`. `*out_list` is NULL on any failure. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_list` and `out_err` must each be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_get(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let make = |core: &flash_core::Core| {
        // SAFETY: the caller guarantees `id_len` readable bytes during this call.
        let id = unsafe { str_arg(id, id_len, "id") }?;
        clip_block(&core.clip_get(id)?)
    };
    // SAFETY: forwarded under this function's own contract.
    unsafe { list_export(core, out_list, out_err, make) }
}

/// Removes clip `id`: its row and search index entry are committed first, its image
/// and rich-format files deleted after. Returns once the change is on disk. An unknown id is
/// `FLASH_STATUS_NOT_FOUND`; a malformed id or a NULL `core` are `FLASH_STATUS_INVALID_ARGUMENT`;
/// a locked or damaged database is `FLASH_STATUS_DATABASE_BUSY` / `FLASH_STATUS_DATABASE_CORRUPT`,
/// and then nothing changed. Thread-safe; the call waits for the writer thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_delete(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `id_len` readable bytes during this call.
        let id = unsafe { str_arg(id, id_len, "id") }?;
        core.clip_delete(id)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Pins (`pinned = 1`) or unpins (`pinned = 0`) the clip with 64-char lowercase hex `id`.
///
/// Returns once the change is on disk and posts `FLASH_EVENT_KIND_RESULTS_STALE` when the state
/// changed; repeating the current state succeeds and changes nothing. A malformed id, a `pinned`
/// value other than 0 or 1, exceeding the 50-pin cap or a NULL `core` are
/// `FLASH_STATUS_INVALID_ARGUMENT`; an unknown id is `FLASH_STATUS_NOT_FOUND`; a locked or
/// damaged database is `FLASH_STATUS_DATABASE_BUSY` / `FLASH_STATUS_DATABASE_CORRUPT`. Thread-safe;
/// waits for the writer thread and must not be called from the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_set_pinned(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    pinned: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `id_len` readable bytes during this call.
        let id = unsafe { str_arg(id, id_len, "id") }?;
        let pinned = match pinned {
            0 => false,
            1 => true,
            _ => return Err(Error::InvalidArgument { what: "pinned" }),
        };
        core.clip_set_pinned(id, pinned)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes clips and writes how many rows went to `*out_removed`. `mode` is a
/// `FlashClipClear`: `ALL` removes every clip (`before_ms` is ignored), `LAST_USED_BEFORE` those
/// last copied or pasted before `before_ms` (Unix ms, above 0). Returns once the change is on
/// disk. An unknown mode, `before_ms <= 0` for `LAST_USED_BEFORE`, a NULL `core` or
/// `out_removed` are `FLASH_STATUS_INVALID_ARGUMENT`; `*out_removed` is 0 on any failure.
/// Thread-safe; the call waits for the writer thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_removed` must be NULL or valid for writing a
/// `uint64_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_clear(
    core: *const FlashCore,
    mode: u32,
    before_ms: i64,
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
        let mode = match FlashClipClear::from_u32(mode)
            .ok_or(Error::InvalidArgument { what: "mode" })?
        {
            FlashClipClear::All => ClipClear::All,
            FlashClipClear::LastUsedBefore => ClipClear::LastUsedBefore(before_ms),
            FlashClipClear::Unpinned => ClipClear::Unpinned,
            FlashClipClear::UnpinnedLastUsedBefore => ClipClear::UnpinnedLastUsedBefore(before_ms),
        };
        let removed = core.clip_clear(mode)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_removed.write(removed) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Sets or clears (`title_len == 0`) the custom title of clipboard entry `id`. Returns once the
/// change is on disk and posts `FLASH_EVENT_KIND_RESULTS_STALE`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `id` and `title` must each be NULL or readable for their
/// length; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_set_title(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    title: *const u8,
    title_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees `id` and `title` readable for their lengths.
        let id = unsafe { str_arg(id, id_len, "id") }?;
        // SAFETY: caller guarantees `title` is valid for `title_len` bytes when non-null.
        let title = unsafe { str_arg(title, title_len, "title") }?;
        core.clip_set_title(id, title)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes the fixed recent-delete windows as a `FLASH_LIST_KIND_CLIP_WINDOWS` block of
/// `FlashClipWindowRecord`s to `*out_list`; freed with `flash_list_free`. RAM only; thread-safe
/// and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_recent_windows(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            clip_windows_block(core.clip_recent_windows()?)
        })
    }
}

/// Deletes every unpinned clipboard entry last used within the last `within_ms` milliseconds on
/// the core clock (`1..=604_800_000`) and writes the count to `*out_removed`. `*out_removed` is 0
/// on any failure. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_removed` must be NULL or valid for writing a
/// `uint64_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_clip_delete_recent(
    core: *const FlashCore,
    within_ms: i64,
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
        let removed = core.clip_delete_recent(within_ms)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_removed.write(removed) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
