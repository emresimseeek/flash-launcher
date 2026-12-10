//! The file index across the bridge: scan, change batches, status.

use flash_core::lists::roots_block;
use flash_core::plugins::files::{
    MAX_BLOCKED, MAX_CHANGE_PATH_BYTES, MAX_CHANGE_TEXT_BYTES, MAX_CHANGES, check_change_shape,
};
use flash_core::{Error, FileChange, FileChangeKind, IndexPriority};

use crate::boundary::{boundary, boundary_with_reset, bytes_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FLASH_FILE_BATCH_V1_SIZE, FLASH_FILE_CHANGE_V1_SIZE, FLASH_INDEX_STATUS_V1_SIZE,
    FLASH_PATH_LIST_V1_SIZE, FlashCore, FlashError, FlashFileBatch, FlashFileChange,
    FlashIndexPriority, FlashIndexStatus, FlashListHeader, FlashPathList, FlashStatus,
    FlashTextRef,
};

/// Starts a walk of the folders in `[files] roots` on the core's indexer thread and returns at
/// once. Progress arrives as `FLASH_EVENT_KIND_INDEX_PROGRESS` events (at most every 250 ms,
/// counts only); the last one has state READY. A scan requested while one runs replaces it (the
/// newest wins). Until the new index is ready, searches use the previous one. Cancelled once free
/// started. The core never scans on its own: call this when the index is EMPTY or STALE, or after
/// the user changes `[files]`. Scan threads run at the priority set by
/// `flash_index_set_priority` (NORMAL by default) and never enter a path blocked by
/// `flash_files_set_blocked`. Each root that is not blocked is looked at first: a root whose
/// volume is absent is not read and keeps the entries the index held for it, hidden from search
/// and from `entries`, for up to 30 consecutive days (`FLASH_INDEX_FLAG_UNREACHABLE`); a root
/// whose folder is gone from a mounted volume lists nothing. A NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_index_scan(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.index_scan()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

// The bytes of `r` inside `text`, or an error when the ref runs past the text area.
fn slice<'t>(text: &'t [u8], r: FlashTextRef, what: &'static str) -> Result<&'t [u8], Error> {
    let start = r.offset as usize;
    let end = start
        .checked_add(r.len as usize)
        .ok_or(Error::InvalidArgument { what })?;
    if r.len as usize > MAX_CHANGE_PATH_BYTES {
        return Err(Error::InvalidArgument { what });
    }
    text.get(start..end).ok_or(Error::InvalidArgument { what })
}

/// Hands the core one batch of file changes from the OS (`FSEvents`, `ReadDirectoryChangesW`) and
/// returns at once; the indexer thread applies them in order. `batch->records` holds
/// `batch->count` `FlashFileChange` records `batch->record_size` bytes apart; their paths are
/// (offset, len) refs into `batch->text`. Paths are absolute. A path that is not UTF-8 is skipped
/// and counted in `*out_skipped` (the rest of the batch is applied); any other bad record makes the
/// whole call `FLASH_STATUS_INVALID_ARGUMENT` and nothing is applied: `struct_size` below 48,
/// `record_size` below 20, more than 65 536 records, more than 64 MiB of text, a NULL `records`
/// or `text` with a count or length, a kind outside 1-5, `is_dir` other than 0 or 1, `reserved`
/// other than 0, a ref past `text_len`, an `old_path` given for anything but RENAMED or missing
/// for it, an empty path (`RESCAN_ALL` must have both empty), a path over 4096 bytes, or a path that
/// is not absolute or has an empty, `.` or `..` component. `batch->cursor` (0 = none) is the OS
/// position after this batch; `flash_index_status` returns the latest one so the app can resume
/// its stream there. A NULL `core`, `batch` or `out_skipped` is `FLASH_STATUS_INVALID_ARGUMENT`.
/// `*out_skipped` is 0 on any failure. A record at or below a blocked path
/// (`flash_files_set_blocked`) is skipped and counted, and nothing on disk is read for it; so is
/// a record below a root that cannot be reached, or below a skip name, a hidden folder or a
/// package, or outside the roots. A `RESCAN_DIR` that names a root looks at the root again, so
/// send one when a root's volume comes or goes, whether or not the root is there.
/// Paths are never logged. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `batch` must be NULL or point to at least
/// `batch->struct_size` readable bytes, whose `records` hold `count * record_size` readable bytes
/// and whose `text` holds `text_len` readable bytes during the call; `out_skipped` must be NULL or
/// valid for writing a `u32`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_files_changed(
    core: *const FlashCore,
    batch: *const FlashFileBatch,
    out_skipped: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_skipped.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing a u32.
            unsafe { out_skipped.write_unaligned(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if batch.is_null() {
            return Err(Error::InvalidArgument { what: "batch" });
        }
        if out_skipped.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_skipped",
            });
        }
        // SAFETY: non-NULL; the leading u32 alone is readable for any batch version.
        let struct_size = unsafe { std::ptr::addr_of!((*batch).struct_size).read_unaligned() };
        if struct_size < FLASH_FILE_BATCH_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "batch.struct_size",
            });
        }
        // SAFETY: struct_size covers the whole v1 struct, which the caller guarantees is readable.
        let b = unsafe { batch.read_unaligned() };
        let record_size = b.record_size as usize;
        if record_size < FLASH_FILE_CHANGE_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "batch.record_size",
            });
        }
        if b.count > MAX_CHANGES || b.count.checked_mul(record_size).is_none() {
            return Err(Error::InvalidArgument {
                what: "batch.count",
            });
        }
        if b.text_len > MAX_CHANGE_TEXT_BYTES {
            return Err(Error::InvalidArgument {
                what: "batch.text_len",
            });
        }
        if b.count > 0 && b.records.is_null() {
            return Err(Error::InvalidArgument {
                what: "batch.records",
            });
        }
        // SAFETY: the caller guarantees `text` is readable for `text_len` bytes during this call.
        let text = unsafe { bytes_arg(b.text, b.text_len, "batch.text") }?;
        let mut changes: Vec<FileChange<'_>> = Vec::with_capacity(b.count);
        let mut skipped = 0_u32;
        for i in 0..b.count {
            // SAFETY: `i * record_size` stays inside the `count * record_size` bytes the caller
            // described (the product was checked above).
            let at = unsafe { b.records.cast::<u8>().add(i * record_size) };
            // SAFETY: each record holds at least the v1 prefix; the stride may leave it unaligned.
            let r = unsafe { at.cast::<FlashFileChange>().read_unaligned() };
            let kind =
                FileChangeKind::from_u32(u32::from(r.kind)).ok_or(Error::InvalidArgument {
                    what: "change.kind",
                })?;
            if r.is_dir > 1 {
                return Err(Error::InvalidArgument {
                    what: "change.is_dir",
                });
            }
            if r.reserved != 0 {
                return Err(Error::InvalidArgument {
                    what: "change.reserved",
                });
            }
            let path = slice(text, r.path, "change.path")?;
            let old = slice(text, r.old_path, "change.old_path")?;
            check_change_shape(kind, path.len(), old.len())?;
            let (change, is_path_lost) = change_of(kind, r.is_dir == 1, path, old);
            // Such a path cannot be a name in the index; counted, never an error.
            skipped += u32::from(is_path_lost);
            changes.extend(change);
        }
        core.files_changed(&changes, b.cursor)?;
        if skipped > 0 {
            core.count_skipped_changes(u64::from(skipped))?;
        }
        // SAFETY: non-NULL (checked above), and the caller guarantees it is valid for a u32.
        unsafe { out_skipped.write_unaligned(skipped) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// The change a record stands for once its paths are text, and whether a path that is not UTF-8
/// was left out (counted as skipped).
fn change_of<'a>(
    kind: FileChangeKind,
    is_dir: bool,
    path: &'a [u8],
    old: &'a [u8],
) -> (Option<FileChange<'a>>, bool) {
    let is_rename = kind == FileChangeKind::Renamed;
    match (std::str::from_utf8(path), std::str::from_utf8(old)) {
        (Ok(path), Ok(old_path)) => (
            Some(FileChange {
                kind,
                is_dir,
                path,
                old_path,
            }),
            false,
        ),
        // The old entry still goes; only its unindexable new name is skipped, as a rename to
        // outside the roots would be.
        (Err(_), Ok(old_path)) if is_rename => (
            Some(FileChange {
                kind: FileChangeKind::Removed,
                is_dir,
                path: old_path,
                old_path: "",
            }),
            true,
        ),
        _ => (None, true),
    }
}

/// Writes the index's current state into `*out_status`; `out_size` must be at least
/// `sizeof(FlashIndexStatus)` as of this version (48), and the core writes that many bytes,
/// `struct_size` included. A NULL `core` or `out_status`, or a smaller `out_size`, is
/// `FLASH_STATUS_INVALID_ARGUMENT`. On any failure with an `out_size` of at least 48,
/// `*out_status` is all zeros; a smaller `out_size` writes nothing. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_status` must be NULL or valid for writing
/// `out_size` bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_index_status(
    core: *const FlashCore,
    out_status: *mut FlashIndexStatus,
    out_size: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let is_writable = !out_status.is_null() && out_size >= FLASH_INDEX_STATUS_V1_SIZE;
    let reset = || {
        if is_writable {
            // SAFETY: non-NULL with at least this struct's size writable, per the contract.
            unsafe { out_status.write_unaligned(FlashIndexStatus::default()) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_status.is_null() {
            return Err(Error::InvalidArgument { what: "out_status" });
        }
        if out_size < FLASH_INDEX_STATUS_V1_SIZE {
            return Err(Error::InvalidArgument { what: "out_size" });
        }
        let status = FlashIndexStatus::from(core.index_status()?);
        // SAFETY: non-NULL with at least this struct's size writable, per the contract; unaligned,
        // since the app may pass any buffer of that size.
        unsafe { out_status.write_unaligned(status) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes every root `[files] roots` expands to, in config order and in the core's spelling (`~`
/// expanded, `.` and `..` resolved on the text, backslashes on Windows, end separators trimmed,
/// duplicates and nested roots dropped), each with its `FlashIndexRootState`, as one
/// `FLASH_LIST_KIND_ROOTS` block of `FlashIndexRootRecord`s to `*out_list`; the app frees it with
/// `flash_list_free`. These are exactly the prefixes change paths must start with. BLOCKED, read
/// from the current blocked list, wins over the state the index holds; before the index has
/// loaded every root reads UNREAD or BLOCKED. A `~` root with no home folder is left out. After a
/// `[files]` change the list follows at once, so a call made on `SETTINGS_CHANGED("files")` reads
/// the new roots. Reads memory only, never the disk; thread-safe, lock-free, allowed inside the
/// event callback, and records nothing. A NULL `core` or `out_list` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL first and stays NULL on any failure.
/// Paths are never logged.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_index_roots(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            roots_block(&core.index_roots()?)
        })
    }
}

/// Decodes a `FlashPathList` pointer into validated UTF-8 path slices.
///
/// # Safety
/// `paths` must be NULL or point to at least `paths->struct_size` readable bytes whose `paths`
/// hold `count` readable refs and whose `text` holds `text_len` readable bytes during the call.
unsafe fn decode_path_list<'a>(paths: *const FlashPathList) -> Result<Vec<&'a str>, Error> {
    if paths.is_null() {
        return Err(Error::InvalidArgument { what: "paths" });
    }
    // SAFETY: non-NULL; the leading u32 alone is readable for any list version.
    let struct_size = unsafe { std::ptr::addr_of!((*paths).struct_size).read_unaligned() };
    if struct_size < FLASH_PATH_LIST_V1_SIZE {
        return Err(Error::InvalidArgument {
            what: "paths.struct_size",
        });
    }
    // SAFETY: struct_size covers the whole v1 struct, which the caller guarantees is readable.
    let list = unsafe { paths.read_unaligned() };
    if list.reserved != 0 {
        return Err(Error::InvalidArgument {
            what: "paths.reserved",
        });
    }
    if list.count > MAX_BLOCKED {
        return Err(Error::InvalidArgument {
            what: "paths.count",
        });
    }
    if list.text_len > MAX_BLOCKED * MAX_CHANGE_PATH_BYTES {
        return Err(Error::InvalidArgument {
            what: "paths.text_len",
        });
    }
    if list.count > 0 && list.paths.is_null() {
        return Err(Error::InvalidArgument {
            what: "paths.paths",
        });
    }
    // SAFETY: the caller guarantees `text` is readable for `text_len` bytes during this call.
    let text = unsafe { bytes_arg(list.text, list.text_len, "paths.text") }?;
    let mut out: Vec<&'a str> = Vec::with_capacity(list.count);
    for i in 0..list.count {
        // SAFETY: `i < count`, and the caller guarantees `count` readable refs; read unaligned,
        // since the app may pass any buffer.
        let r = unsafe { list.paths.add(i).read_unaligned() };
        let bytes = slice(text, r, "paths.path")?;
        let path = std::str::from_utf8(bytes)
            .map_err(|_| Error::InvalidArgument { what: "paths.path" })?;
        if path.is_empty() {
            return Err(Error::InvalidArgument { what: "paths.path" });
        }
        out.push(path);
    }
    Ok(out)
}

/// Sets the folders the app cannot read without a system prompt (the protected folders without
/// Full Disk Access, volumes that need it, network volumes). A scan lists such a folder but never
/// opens, stats or lists it or anything below it; a change at or below one is skipped and
/// counted before anything on disk is read; indexed entries below a newly blocked path are
/// removed after the index has loaded; a root at or below a blocked path is listed and never
/// read. The list replaces the previous one, is not persisted (set it after every
/// `flash_core_new`, before the first scan or batch) and joins the settings fingerprint, so a
/// change makes the index STALE (a `FLASH_EVENT_KIND_INDEX_PROGRESS` notice says so) and an empty list compares
/// like no list at all. `paths->paths` holds `paths->count` (offset, len) refs into
/// `paths->text`. The whole call is `FLASH_STATUS_INVALID_ARGUMENT` and nothing changes for:
/// `struct_size` below 40, `reserved` other than 0, more than 64 paths, a NULL `paths` or `text`
/// with a count or length, more than 64 * 4096 bytes of text, a ref past `text_len`, or a path
/// that is empty, over 4096 bytes, not UTF-8, not absolute, or has an empty, `.` or `..`
/// component. A NULL `core` or `paths` is `FLASH_STATUS_INVALID_ARGUMENT`. Paths are never
/// logged. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `paths` must be NULL or point to at least
/// `paths->struct_size` readable bytes, whose `paths` hold `count` readable refs and whose `text`
/// holds `text_len` readable bytes during the call; `out_err` must be NULL or valid for writing
/// one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_files_set_blocked(
    core: *const FlashCore,
    paths: *const FlashPathList,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: forwarded under this function's own contract.
        let out = unsafe { decode_path_list(paths) }?;
        core.files_set_blocked(&out)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Supplies app-read project paths for `source` (`FLASH_PROJECT_SOURCE_XCODE`, ordered most
/// recent first).
///
/// `paths` follows the `FlashPathList` rules (at most 64 clean absolute UTF-8 paths of at most
/// 4096 bytes each). A NULL `core` or `paths`, an unknown `source`, or a bad path is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. When `FLASH_SCOPE_PROJECTS` is open, the paths merge into the
/// running or completed load (posting `FLASH_EVENT_KIND_RESULTS_STALE` if already loaded); when
/// closed, disabled, or without `FLASH_CONFIG_FLAG_INTEGRATIONS`, the supply is accepted and
/// dropped. Never persisted and never kept for a later visit. Paths are never logged.
/// Thread-safe; must not be called inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `paths` must be NULL or point to at least
/// `paths->struct_size` readable bytes whose `paths` hold `count` readable refs and whose `text`
/// holds `text_len` readable bytes during the call; `out_err` must be NULL or valid for writing
/// one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_projects_supply(
    core: *const FlashCore,
    source: u32,
    paths: *const FlashPathList,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let source = flash_core::ProjectSource::from_u32(source)
            .ok_or(Error::InvalidArgument { what: "source" })?;
        // SAFETY: forwarded under this function's own contract.
        let out = unsafe { decode_path_list(paths) }?;
        core.projects_supply(source, &out)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Sets how hard the file index works: `FLASH_INDEX_PRIORITY_NORMAL` (the default at
/// `flash_core_new`) runs the indexer thread and every scan thread at utility priority with the
/// usual walk threads; `FLASH_INDEX_PRIORITY_LOW` runs them at background priority, which also
/// lowers their disk throughput, with one walking thread. A running scan takes a change at the
/// next folder each thread reads; search threads are never touched. On Windows only the thread
/// count follows the priority. An unknown value or a NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_index_set_priority(
    core: *const FlashCore,
    priority: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let priority = match FlashIndexPriority::from_u32(priority)
            .ok_or(Error::InvalidArgument { what: "priority" })?
        {
            FlashIndexPriority::Normal => IndexPriority::Normal,
            FlashIndexPriority::Low => IndexPriority::Low,
        };
        core.set_index_priority(priority)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
