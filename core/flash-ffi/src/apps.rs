//! Installed apps from the app.

use flash_core::abi::{MAX_ALT_NAMES, MAX_APP_STRING_BYTES};
use flash_core::{AppRecord, Error};

use crate::boundary::{boundary, check_len, str_arg};
use crate::core::core_ref;
use crate::types::{
    FLASH_APP_RECORD_V1_SIZE, FLASH_APP_RECORD_V2_SIZE, FlashAppRecord, FlashAppRecordV2,
    FlashCore, FlashError, FlashStatus, FlashStr,
};

// An app-supplied count must not size a huge preallocation before records are validated.
const PREALLOC_RECORDS: usize = 4096;

/// Copies `count` records laid out `record_size` bytes apart.
///
/// # Safety
/// `records` must be NULL or point to `count * record_size` readable bytes whose strings and
/// alt-name arrays are readable as described by their lengths.
unsafe fn read_records(
    records: *const FlashAppRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<AppRecord>, Error> {
    if record_size < FLASH_APP_RECORD_V1_SIZE {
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
    if count.checked_mul(record_size).is_none() {
        return Err(Error::InvalidArgument { what: "count" });
    }
    let mut out = Vec::with_capacity(count.min(PREALLOC_RECORDS));
    for i in 0..count {
        // SAFETY: `i * record_size` stays inside the array the caller described (checked above).
        let at = unsafe { records.cast::<u8>().add(i * record_size) };
        // SAFETY: each record has at least the v1 prefix; the stride may leave it unaligned.
        let raw = unsafe { at.cast::<FlashAppRecord>().read_unaligned() };
        if raw.alt_count > MAX_ALT_NAMES {
            return Err(Error::InvalidArgument {
                what: "app.alt_count",
            });
        }
        if raw.alt_count > 0 && raw.alt_names.is_null() {
            return Err(Error::InvalidArgument {
                what: "app.alt_names",
            });
        }
        let mut alt_names = Vec::with_capacity(raw.alt_count);
        for j in 0..raw.alt_count {
            // SAFETY: `alt_names` holds `alt_count` entries per the caller's contract.
            let alt = unsafe { raw.alt_names.add(j).read_unaligned() };
            check_len(alt.len, MAX_APP_STRING_BYTES, "app.alt_names")?;
            // SAFETY: the caller guarantees every string is readable for its length.
            alt_names.push(unsafe { str_arg(alt.ptr, alt.len, "app.alt_names") }?.to_owned());
        }
        check_len(raw.stable_id.len, MAX_APP_STRING_BYTES, "app.stable_id")?;
        // SAFETY: the caller guarantees every string is readable for its length.
        let stable_id =
            unsafe { str_arg(raw.stable_id.ptr, raw.stable_id.len, "app.stable_id") }?.to_owned();
        check_len(raw.name.len, MAX_APP_STRING_BYTES, "app.name")?;
        // SAFETY: as above.
        let name = unsafe { str_arg(raw.name.ptr, raw.name.len, "app.name") }?.to_owned();
        check_len(raw.launch.len, MAX_APP_STRING_BYTES, "app.launch")?;
        // SAFETY: as above.
        let launch = unsafe { str_arg(raw.launch.ptr, raw.launch.len, "app.launch") }?.to_owned();
        check_len(raw.icon_key.len, MAX_APP_STRING_BYTES, "app.icon_key")?;
        // SAFETY: as above.
        let icon_key =
            unsafe { str_arg(raw.icon_key.ptr, raw.icon_key.len, "app.icon_key") }?.to_owned();
        // A stride short of the whole V2 record comes from an app that sends no reveal path.
        let reveal_path = if record_size >= FLASH_APP_RECORD_V2_SIZE {
            // SAFETY: the stride covers a whole `FlashAppRecordV2`, maybe unaligned.
            let v2 = unsafe { at.cast::<FlashAppRecordV2>().read_unaligned() };
            check_len(v2.reveal_path.len, MAX_APP_STRING_BYTES, "app.reveal_path")?;
            // SAFETY: the caller guarantees every string is readable for its length.
            unsafe { str_arg(v2.reveal_path.ptr, v2.reveal_path.len, "app.reveal_path") }?
                .to_owned()
        } else {
            String::new()
        };
        out.push(AppRecord {
            stable_id,
            name,
            alt_names,
            launch,
            icon_key,
            modified_ms: raw.modified_ms,
            reveal_path,
        });
    }
    Ok(out)
}

/// Replaces the installed apps with `count` records read `record_size` bytes apart.
///
/// `record_size` is `sizeof(FlashAppRecordV2)` (104) or `sizeof(FlashAppRecord)` (88) as the app
/// sees it; a smaller value is `FLASH_STATUS_INVALID_ARGUMENT`. From 104 on each record's
/// `reveal_path` is read, and a larger stride (a newer app) reads that known prefix; from 88 to 103
/// only the `FlashAppRecord` prefix is read and the app has no reveal path. A `reveal_path` over
/// 4096 bytes or with bad UTF-8 is `FLASH_STATUS_INVALID_ARGUMENT`; nothing else is checked, since
/// what it names is the app's business, as for `launch`. `count` 0 clears the set (`records` may then be NULL). Empty or
/// over-long strings, more than 32 alt names, NULL `alt_names` with `alt_count > 0` or bad UTF-8
/// are `FLASH_STATUS_INVALID_ARGUMENT`, and the set stays as it was. A repeated stable id keeps its
/// first record and skips the later ones: send the preferred copy first. Everything is
/// copied during the call. When the set changed, the event callback later gets
/// `FLASH_EVENT_KIND_RESULTS_STALE` from the core thread. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes, with every string and alt-name array readable for its length during the call;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_apps_sync(
    core: *const FlashCore,
    records: *const FlashAppRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees the record array per this function's contract.
        let apps = unsafe { read_records(records, count, record_size) }?;
        core.apps_sync(&apps)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Adds or updates `added` (matched by stable id) and removes the `removed` stable ids, atomically.
///
/// `added` follows the rules of `flash_apps_sync`, `record_size` and `reveal_path` included (a
/// repeated stable id keeps its first record; send the preferred copy first); unknown removed ids are ignored; an id in both lists is
/// `FLASH_STATUS_INVALID_ARGUMENT`. On any error nothing changes. When the set changed,
/// the event callback later gets `FLASH_EVENT_KIND_RESULTS_STALE` from the core thread.
/// Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `added` as `records` in `flash_apps_sync`; `removed` must
/// be NULL or point to `removed_count` readable `FlashStr` entries, each readable for its length;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_apps_changed(
    core: *const FlashCore,
    added: *const FlashAppRecord,
    added_count: usize,
    record_size: usize,
    removed: *const FlashStr,
    removed_count: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees the record array per this function's contract.
        let added = unsafe { read_records(added, added_count, record_size) }?;
        if removed_count > 0 && removed.is_null() {
            return Err(Error::InvalidArgument { what: "removed" });
        }
        let mut gone = Vec::with_capacity(removed_count.min(PREALLOC_RECORDS));
        for i in 0..removed_count {
            // SAFETY: `removed` holds `removed_count` entries per the caller's contract.
            let id = unsafe { removed.add(i).read_unaligned() };
            check_len(id.len, MAX_APP_STRING_BYTES, "removed")?;
            // SAFETY: the caller guarantees each entry is readable for its length.
            gone.push(unsafe { str_arg(id.ptr, id.len, "removed") }?);
        }
        core.apps_changed(&added, &gone)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
