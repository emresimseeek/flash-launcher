//! Front-app and file-selection FFI exports.

use flash_core::Error;
use flash_core::abi::{
    FILE_SELECTION_MAX_ITEMS, MAX_APP_STRING_BYTES, NOW_PLAYING_MAX_TRACKS,
    NOW_PLAYING_TOKEN_MAX_BYTES, TAB_URL_MAX_BYTES,
};
use flash_core::plugins::file_selection::FileSelectionRecord;
use flash_core::plugins::front_tab::FrontTabRecord;
use flash_core::plugins::now_playing::NowPlayingRecord;

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::types::{
    FlashCore, FlashError, FlashFileSelectionRecord, FlashStatus, FlashTabRecord, FlashTrackRecord,
};

const FILE_SELECTION_RECORD_SIZE: usize = std::mem::size_of::<FlashFileSelectionRecord>();
const TAB_RECORD_SIZE: usize = std::mem::size_of::<FlashTabRecord>();
const TRACK_RECORD_SIZE: usize = std::mem::size_of::<FlashTrackRecord>();

/// Reports the frontmost application's OS identifier to the core (RAM only, never logged).
///
/// On macOS pass the frontmost app's bundle identifier; on Windows pass its AUMID or executable
/// file name. Passing `app_id_len == 0` clears the held kind (`app_id` may then be NULL).
/// The core looks the identifier up once in its OS registry and stores only the mapped kind;
/// the identifier's bytes are never kept, logged, written to disk, copied into an error, or sent
/// in an event. Allocates nothing, takes no lock, posts no event, and works on every core
/// whether or not `FLASH_CONFIG_FLAG_FILE_SELECTION` is set. Thread-safe and allowed inside the
/// event callback.
///
/// # Safety
/// `core` must be a live handle from `flash_core_new` (or NULL), `app_id` must be readable for
/// `app_id_len` bytes when `app_id_len > 0`, and `out_err` must be NULL or valid for writing one
/// pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_front_app_set(
    core: *const FlashCore,
    app_id: *const u8,
    app_id_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            // SAFETY: caller guarantees `app_id` is readable for `app_id_len` bytes when non-zero.
            let id = str_arg(app_id, app_id_len, "app_id")?;
            core.set_front_app(id)
        })
    }
}

unsafe fn read_file_selection_records(
    records: *const FlashFileSelectionRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<FileSelectionRecord>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if record_size < FILE_SELECTION_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count > FILE_SELECTION_MAX_ITEMS {
        return Err(Error::InvalidArgument {
            what: "file_selection_count",
        });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
            what: "record_size",
        })?;
        // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
        let raw = unsafe {
            base.add(offset)
                .cast::<FlashFileSelectionRecord>()
                .read_unaligned()
        };
        if raw.path.len > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "file_selection_path",
            });
        }
        // SAFETY: caller guarantees `path` is readable for its length during this call.
        let path = unsafe { str_arg(raw.path.ptr, raw.path.len, "path") }?.to_owned();
        out.push(FileSelectionRecord {
            path,
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only file-selection snapshot used by `FLASH_SCOPE_FILE_SELECTION`.
///
/// Passing `count == 0` empties the selection (`records` may then be NULL). `record_size` must be
/// at least `sizeof(FlashFileSelectionRecord)` (24) when `count > 0`; a larger stride from a newer
/// app is accepted and only the known prefix is read. Every path is copied during the call only
/// and never logged or written to disk. Posts `FLASH_EVENT_KIND_RESULTS_STALE` whenever the
/// selection changes (including emptying a non-empty selection); an empty feed over an empty
/// selection posts nothing. On any validation error the existing selection is left unchanged.
/// Works whether or not `FLASH_CONFIG_FLAG_FILE_SELECTION` is set. Thread-safe.
///
/// # Safety
/// `core` must be a live handle from `flash_core_new` (or NULL), `records` must point to at least
/// `count * record_size` readable bytes when `count > 0`, every path pointer in each record must
/// be readable for its length, and `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_file_selection_set(
    core: *const FlashCore,
    records: *const FlashFileSelectionRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let parsed = read_file_selection_records(records, count, record_size)?;
            core.set_file_selection(parsed)
        })
    }
}

unsafe fn read_tab_record(
    tab: *const FlashTabRecord,
    record_size: usize,
) -> Result<Option<FrontTabRecord>, Error> {
    if tab.is_null() {
        return Ok(None);
    }
    if record_size < TAB_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    // SAFETY: caller guarantees at least `record_size` readable bytes at `tab`.
    let raw = unsafe { tab.read_unaligned() };
    if raw.title.len > MAX_APP_STRING_BYTES {
        return Err(Error::InvalidArgument {
            what: "front_tab_title",
        });
    }
    if raw.url.len == 0 || raw.url.len > TAB_URL_MAX_BYTES {
        return Err(Error::InvalidArgument {
            what: "front_tab_url",
        });
    }
    if raw.icon_key.len > MAX_APP_STRING_BYTES {
        return Err(Error::InvalidArgument {
            what: "front_tab_icon_key",
        });
    }
    // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
    let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "title") }?.to_owned();
    // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
    let url = unsafe { str_arg(raw.url.ptr, raw.url.len, "url") }?.to_owned();
    // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
    let icon_key = unsafe { str_arg(raw.icon_key.ptr, raw.icon_key.len, "icon_key") }?.to_owned();
    Ok(Some(FrontTabRecord {
        title,
        url,
        icon_key,
        flags: raw.flags,
    }))
}

/// Replaces the RAM-only active browser tab snapshot used by `FLASH_SCOPE_FRONT_TAB`.
///
/// Passing `tab == NULL` clears the held tab (`record_size` is then ignored). When `tab` is
/// non-NULL, `record_size` must be at least `sizeof(FlashTabRecord)` (56); a larger stride from a
/// newer app is accepted and only the known prefix is read. Every string is copied during the call
/// only and never logged or written to disk. Posts `FLASH_EVENT_KIND_RESULTS_STALE` whenever the
/// snapshot changes (including clearing a held tab); clearing an empty snapshot posts nothing. On
/// any validation error the existing tab is left unchanged. Works whether or not
/// `FLASH_CONFIG_FLAG_FRONT_TAB` is set. Thread-safe.
///
/// # Safety
/// `core` must be a live handle from `flash_core_new` (or NULL), `tab` must be NULL or point to at
/// least `record_size` readable bytes with each `FlashStr` readable for its length, and `out_err`
/// must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_front_tab_set(
    core: *const FlashCore,
    tab: *const FlashTabRecord,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let parsed = read_tab_record(tab, record_size)?;
            core.set_front_tab(parsed)
        })
    }
}

unsafe fn read_track_records(
    records: *const FlashTrackRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<NowPlayingRecord>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if record_size < TRACK_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count > NOW_PLAYING_MAX_TRACKS {
        return Err(Error::InvalidArgument {
            what: "now_playing_count",
        });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
            what: "record_size",
        })?;
        // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
        let raw = unsafe { base.add(offset).cast::<FlashTrackRecord>().read_unaligned() };
        if raw.token.len == 0 || raw.token.len > NOW_PLAYING_TOKEN_MAX_BYTES {
            return Err(Error::InvalidArgument {
                what: "now_playing_token",
            });
        }
        if raw.title.len > MAX_APP_STRING_BYTES
            || raw.artist.len > MAX_APP_STRING_BYTES
            || raw.album.len > MAX_APP_STRING_BYTES
            || raw.app_name.len > MAX_APP_STRING_BYTES
            || raw.icon_key.len > MAX_APP_STRING_BYTES
        {
            return Err(Error::InvalidArgument {
                what: "now_playing_string",
            });
        }
        // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
        let token = unsafe { str_arg(raw.token.ptr, raw.token.len, "token") }?.to_owned();
        // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
        let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "title") }?.to_owned();
        // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
        let artist = unsafe { str_arg(raw.artist.ptr, raw.artist.len, "artist") }?.to_owned();
        // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
        let album = unsafe { str_arg(raw.album.ptr, raw.album.len, "album") }?.to_owned();
        // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
        let app_name =
            unsafe { str_arg(raw.app_name.ptr, raw.app_name.len, "app_name") }?.to_owned();
        // SAFETY: caller guarantees each FlashStr pointer is readable for its length during this call.
        let icon_key =
            unsafe { str_arg(raw.icon_key.ptr, raw.icon_key.len, "icon_key") }?.to_owned();
        out.push(NowPlayingRecord {
            token,
            title,
            artist,
            album,
            app_name,
            icon_key,
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only now-playing tracks snapshot used by `FLASH_SCOPE_NOW_PLAYING`.
///
/// Passing `count == 0` empties the list (`records` may then be NULL). `record_size` must be at
/// least `sizeof(FlashTrackRecord)` (104) when `count > 0`; a larger stride from a newer app is
/// accepted and only the known prefix is read. Every string is copied during the call only and
/// never logged or written to disk. Posts `FLASH_EVENT_KIND_RESULTS_STALE` whenever the list
/// changes (including emptying a non-empty list); an empty feed over an empty list posts nothing.
/// On any validation error the existing list is left unchanged. Works whether or not
/// `FLASH_CONFIG_FLAG_NOW_PLAYING` is set. Thread-safe.
///
/// # Safety
/// `core` must be a live handle from `flash_core_new` (or NULL), `records` must point to at least
/// `count * record_size` readable bytes when `count > 0`, every `FlashStr` pointer in each record
/// must be readable for its length, and `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_now_playing_set(
    core: *const FlashCore,
    records: *const FlashTrackRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let parsed = read_track_records(records, count, record_size)?;
            core.set_now_playing(parsed)
        })
    }
}
