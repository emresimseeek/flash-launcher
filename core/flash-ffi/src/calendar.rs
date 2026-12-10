//! C exports for native calendar accounts, calendars, cached events, refresh, and panel-shown
//! notifications.

use flash_core::Error;
use flash_core::calendar::{CALDAV_PASSWORD_BYTES, CALENDAR_EMAIL_MAX_BYTES, CalendarProvider};
use flash_core::plugins::files::MAX_CHANGE_PATH_BYTES;

use crate::boundary::{boundary, check_len, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus};

unsafe fn opt_str_arg<'a>(
    ptr: *const u8,
    len: usize,
    max_bytes: usize,
    what: &'static str,
) -> Result<Option<&'a str>, Error> {
    if ptr.is_null() {
        if len == 0 {
            return Ok(None);
        }
        return Err(Error::InvalidArgument { what });
    }
    if len == 0 {
        return Ok(None);
    }
    check_len(len, max_bytes, what)?;
    // SAFETY: `check_len` bounds `len <= max_bytes`, and caller guarantees `ptr` is readable for `len` bytes.
    unsafe { str_arg(ptr, len, what).map(Some) }
}

/// Tells the core that the launcher panel finished drawing its first frame.
///
/// Call after the first frame, off the main/UI thread. Never blocks on disk or network I/O:
/// performs an atomic check and queues a calendar sync on the lazy worker when due. Succeeds as a
/// no-op when `FLASH_CONFIG_FLAG_CALENDAR` is unset.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_panel_shown(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: `out_err` is NULL or valid for writing one pointer per the contract.
    unsafe {
        boundary(out_err, || {
            // SAFETY: `core` is NULL or a live handle.
            let core = core_ref(core)?;
            core.panel_shown()
        })
    }
}

/// Returns all connected calendar accounts as a `FLASH_LIST_KIND_CALENDAR_ACCOUNTS` list block
/// (free with `flash_list_free`). Reads RAM only; allowed on the UI thread and inside callbacks.
///
/// Returns `FLASH_STATUS_NOT_FOUND` when `FLASH_CONFIG_FLAG_CALENDAR` was not set.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_accounts(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::calendar_accounts) }
}

/// Returns calendars for `account_id` (`0` = all accounts) as a `FLASH_LIST_KIND_CALENDARS` list
/// block (free with `flash_list_free`). Reads RAM only; allowed on the UI thread and inside
/// callbacks.
///
/// Returns `FLASH_STATUS_NOT_FOUND` when `FLASH_CONFIG_FLAG_CALENDAR` was not set.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_list(
    core: *const FlashCore,
    account_id: u64,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe { list_export(core, out_list, out_err, |c| c.calendar_list(account_id)) }
}

/// Returns all cached events of shown calendars as a `FLASH_LIST_KIND_CALENDAR_EVENTS` list block
/// (free with `flash_list_free`). Reads RAM only; allowed on the UI thread and inside callbacks.
///
/// Returns `FLASH_STATUS_NOT_FOUND` when `FLASH_CONFIG_FLAG_CALENDAR` was not set.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_events(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::calendar_events) }
}

/// Queues connecting a calendar account (`provider`: `FlashCalendarProvider`).
///
/// For Google and Microsoft, `user`/`user_len` and `password`/`password_len` must be NULL/0. For
/// iCloud, `user` is the Apple Account email and `password` is an app-specific password (never
/// logged, copied once for the worker and written only to the OS keychain on 207 success).
///
/// # Safety
/// `core` must be NULL or a live handle; `user` (when non-NULL) must point to `user_len` readable
/// bytes; `password` (when non-NULL) must point to `password_len` readable bytes; `out_err` must
/// be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_account_add(
    core: *const FlashCore,
    provider: u32,
    user: *const u8,
    user_len: usize,
    password: *const u8,
    password_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let provider = CalendarProvider::from_u32(provider)
                .ok_or(Error::InvalidArgument { what: "provider" })?;
            let user_str = opt_str_arg(user, user_len, CALENDAR_EMAIL_MAX_BYTES, "user")?;
            let pass_str = opt_str_arg(password, password_len, CALDAV_PASSWORD_BYTES, "password")?;
            core.calendar_account_add(provider, user_str, pass_str)
        })
    }
}

/// Queues crash-safe removal of `account_id` (deletes cached sources/events first, then removes
/// keychain/OAuth tokens, then deletes the account row). Works while Calendar is on or off.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_account_remove(
    core: *const FlashCore,
    account_id: u64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core` and `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            core.calendar_account_remove(account_id)
        })
    }
}

/// Updates visibility flags (`FLASH_CALENDAR_FLAG_SHOWN`) for `calendar_id` on `account_id`.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_set(
    core: *const FlashCore,
    account_id: u64,
    calendar_id: u64,
    flags: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core` and `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            core.calendar_set(account_id, calendar_id, flags)
        })
    }
}

/// Queues a calendar sync when Calendar is on, or loads account rows only (no secrets, no network)
/// when Calendar is off so Settings > Calendar can list connected accounts.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_refresh(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core` and `out_err` per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            core.calendar_refresh()
        })
    }
}

/// Runs a calendar write action (`op`: `"create"`, `"edit"`, `"edit-all"`, `"delete"`,
/// `"delete-all"`, `"delete-confirmed"`, `"delete-all-confirmed"`, `"accept"`, `"tentative"`,
/// `"decline"`) on the cached event identified by `item_key` (empty for `"create"`).
///
/// Form-based actions (`"create"`, `"edit"`, `"edit-all"`, and unconfirmed `"delete"`/`"delete-all"`
/// on a meeting you organize with attendees) push a native form onto `"native.calendar"` and post
/// `SHOW_PAGE`; direct writes queue on the `flash.calendar` worker thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` (when non-NULL) must point to `item_key_len`
/// readable UTF-8 bytes; `op` must point to `op_len` readable UTF-8 bytes; `out_err` must be NULL
/// or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_calendar_event_action(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    op: *const u8,
    op_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let key_str = opt_str_arg(item_key, item_key_len, 256, "item_key")?.unwrap_or("");
            let op_str =
                opt_str_arg(op, op_len, 64, "op")?.ok_or(Error::InvalidArgument { what: "op" })?;
            core.calendar_event_action(key_str, op_str)
        })
    }
}

/// Test hook (unstable, outside bridge v1 freeze): redirects all calendar providers to an offline
/// fixture folder (`NULL` or `0` restores live transports).
///
/// # Safety
/// `core` must be NULL or a live handle; `folder` (when non-NULL) must point to `folder_len`
/// readable UTF-8 bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_calendar_source(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let folder_str =
                opt_str_arg(folder, folder_len, MAX_CHANGE_PATH_BYTES, "folder")?.unwrap_or("");
            core.test_set_calendar_source(folder_str)
        })
    }
}
