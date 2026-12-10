//! Navigation FFI exports: Switch Windows and Search Menu Items feeds.

use flash_core::Error;
use flash_core::plugins::menu_items::{MAX_MENU_ITEMS, MenuItemRecord};
use flash_core::plugins::open_windows::{MAX_OPEN_WINDOWS, OpenWindowRecord};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::types::{
    FlashCore, FlashError, FlashMenuItemRecord, FlashOpenWindowRecord, FlashStatus,
};

const OPEN_WINDOW_RECORD_SIZE: usize = std::mem::size_of::<FlashOpenWindowRecord>();
const MENU_ITEM_RECORD_SIZE: usize = std::mem::size_of::<FlashMenuItemRecord>();

unsafe fn read_open_window_records(
    records: *const FlashOpenWindowRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<OpenWindowRecord>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if record_size < OPEN_WINDOW_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count > MAX_OPEN_WINDOWS {
        return Err(Error::InvalidArgument {
            what: "too many open window records",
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
                .cast::<FlashOpenWindowRecord>()
                .read_unaligned()
        };
        // SAFETY: caller guarantees each FlashStr is readable for its length during this call.
        let token = unsafe { str_arg(raw.token.ptr, raw.token.len, "token") }?.to_owned();
        // SAFETY: caller guarantees `title` is readable for its length during this call.
        let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "title") }?.to_owned();
        // SAFETY: caller guarantees `app_name` is readable for its length during this call.
        let app_name =
            unsafe { str_arg(raw.app_name.ptr, raw.app_name.len, "app_name") }?.to_owned();
        // SAFETY: caller guarantees `icon_key` is readable for its length during this call.
        let icon_key =
            unsafe { str_arg(raw.icon_key.ptr, raw.icon_key.len, "icon_key") }?.to_owned();
        out.push(OpenWindowRecord {
            token,
            title,
            app_name,
            icon_key,
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only open windows snapshot used by `FLASH_SCOPE_OPEN_WINDOWS`.
///
/// Passing `count == 0` empties the list (`records` may then be NULL). `record_size` must be at
/// least `sizeof(FlashOpenWindowRecord)` (72) when `count > 0`; a larger stride from a newer app
/// is accepted and only the known prefix is read. Every string is read during the call only.
/// Posts `FLASH_EVENT_KIND_RESULTS_STALE` whenever the list changes (including emptying a
/// non-empty list); an empty feed over an empty list posts nothing. On any validation error the
/// existing list is left unchanged. Works whether or not `FLASH_CONFIG_FLAG_OPEN_WINDOWS` is set.
/// Thread-safe.
///
/// # Safety
/// `core` must be a live handle from `flash_core_new` (or NULL), `records` must point to at least
/// `count * record_size` readable bytes when `count > 0`, every string pointer in each record
/// must be readable for its length, and `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_open_windows_set(
    core: *const FlashCore,
    records: *const FlashOpenWindowRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let parsed = read_open_window_records(records, count, record_size)?;
            core.set_open_windows(parsed)
        })
    }
}

unsafe fn read_menu_item_records(
    records: *const FlashMenuItemRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<MenuItemRecord>, Error> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if records.is_null() {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if record_size < MENU_ITEM_RECORD_SIZE {
        return Err(Error::InvalidArgument {
            what: "record_size",
        });
    }
    if count > MAX_MENU_ITEMS {
        return Err(Error::InvalidArgument {
            what: "too many menu item records",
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
                .cast::<FlashMenuItemRecord>()
                .read_unaligned()
        };
        // SAFETY: caller guarantees each FlashStr is readable for its length during this call.
        let token = unsafe { str_arg(raw.token.ptr, raw.token.len, "token") }?.to_owned();
        // SAFETY: caller guarantees `title` is readable for its length during this call.
        let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "title") }?.to_owned();
        // SAFETY: caller guarantees `shortcut` is readable for its length during this call.
        let shortcut =
            unsafe { str_arg(raw.shortcut.ptr, raw.shortcut.len, "shortcut") }?.to_owned();
        out.push(MenuItemRecord {
            token,
            title,
            shortcut,
            parent: raw.parent,
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only menu bar items snapshot used by `FLASH_SCOPE_MENU_ITEMS`.
///
/// `icon_key` is the owning app's icon key (bundle id on macOS), UTF-8, at most 4096 bytes;
/// `icon_key` may be NULL only when `icon_key_len == 0`. Passing `count == 0` empties the list
/// (`records` may then be NULL). `record_size` must be at least `sizeof(FlashMenuItemRecord)` (56)
/// when `count > 0`; a larger stride from a newer app is accepted and only the known prefix is
/// read. Every string is read during the call only. Posts `FLASH_EVENT_KIND_RESULTS_STALE`
/// whenever the list changes (including emptying a non-empty list); an empty feed over an empty
/// list posts nothing. On any validation error the existing list is left unchanged. Works whether
/// or not `FLASH_CONFIG_FLAG_MENU_ITEMS` is set. Thread-safe.
///
/// # Safety
/// `core` must be a live handle from `flash_core_new` (or NULL), `icon_key` must be readable for
/// `icon_key_len` bytes when `icon_key_len > 0`, `records` must point to at least
/// `count * record_size` readable bytes when `count > 0`, every string pointer in each record
/// must be readable for its length, and `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_menu_items_set(
    core: *const FlashCore,
    icon_key: *const u8,
    icon_key_len: usize,
    records: *const FlashMenuItemRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_err` and `icon_key` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let icon = str_arg(icon_key, icon_key_len, "icon_key")?.to_owned();
            let parsed = read_menu_item_records(records, count, record_size)?;
            core.set_menu_items(icon, parsed)
        })
    }
}
