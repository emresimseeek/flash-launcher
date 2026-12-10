//! Personal OS data feeds across the C bridge (`Scope::Contacts`, `Scope::Reminders`,
//! `Scope::ReminderAdd`, `Scope::AppNotes`, and `Scope::AppNoteCreate`).

use flash_core::{
    AppNoteFeedInput, AppNoteInput, ContactInput, ContactValueKind, Error, MAX_APP_NOTE_LIST_BYTES,
    MAX_APP_NOTE_TEXT_BYTES, MAX_APP_NOTE_TOKEN_BYTES, MAX_APP_NOTES, MAX_CONTACT_TEXT_BYTES,
    MAX_CONTACT_TOKEN_BYTES, MAX_CONTACT_VALUES, MAX_REMINDER_LIST_BYTES, MAX_REMINDER_TITLE_BYTES,
    MAX_REMINDER_TOKEN_BYTES, MAX_REMINDERS, ReminderFeedInput, ReminderInput,
};

use crate::boundary::{boundary, check_len, str_arg};
use crate::core::core_ref;
use crate::types::{
    FlashAppNoteFeed, FlashAppNoteRecord, FlashContactRecord, FlashCore, FlashError,
    FlashReminderFeed, FlashReminderRecord, FlashStatus,
};

const CONTACT_RECORD_SIZE: usize = std::mem::size_of::<FlashContactRecord>();
const REMINDER_RECORD_SIZE: usize = std::mem::size_of::<FlashReminderRecord>();
const REMINDER_FEED_SIZE: usize = std::mem::size_of::<FlashReminderFeed>();
const APP_NOTE_RECORD_SIZE: usize = std::mem::size_of::<FlashAppNoteRecord>();
const APP_NOTE_FEED_SIZE: usize = std::mem::size_of::<FlashAppNoteFeed>();

/// Reads `count` contact value records laid out `record_size` bytes apart.
///
/// # Safety
/// `records` must be NULL or point to `count * record_size` readable bytes whose `FlashStr` fields
/// are readable for their lengths during this call.
unsafe fn read_contacts<'a>(
    records: *const FlashContactRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<ContactInput<'a>>, Error> {
    if record_size < CONTACT_RECORD_SIZE {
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
    if count > MAX_CONTACT_VALUES {
        return Err(Error::InvalidArgument { what: "records" });
    }
    if count.checked_mul(record_size).is_none() {
        return Err(Error::InvalidArgument { what: "count" });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        // SAFETY: `i * record_size` stays within `count * record_size` readable bytes.
        let raw = unsafe {
            base.add(i * record_size)
                .cast::<FlashContactRecord>()
                .read_unaligned()
        };
        check_len(raw.token.len, MAX_CONTACT_TOKEN_BYTES, "record.token")?;
        check_len(raw.name.len, MAX_CONTACT_TEXT_BYTES, "record.name")?;
        check_len(
            raw.organization.len,
            MAX_CONTACT_TEXT_BYTES,
            "record.organization",
        )?;
        check_len(raw.nickname.len, MAX_CONTACT_TEXT_BYTES, "record.nickname")?;
        check_len(raw.value.len, MAX_CONTACT_TEXT_BYTES, "record.value")?;
        check_len(raw.label.len, MAX_CONTACT_TEXT_BYTES, "record.label")?;
        // SAFETY: caller guarantees every non-NULL `FlashStr` is readable for `len` bytes.
        let token = unsafe { str_arg(raw.token.ptr, raw.token.len, "record.token") }?;
        // SAFETY: as above.
        let name = unsafe { str_arg(raw.name.ptr, raw.name.len, "record.name") }?;
        // SAFETY: as above.
        let organization = unsafe {
            str_arg(
                raw.organization.ptr,
                raw.organization.len,
                "record.organization",
            )
        }?;
        // SAFETY: as above.
        let nickname = unsafe { str_arg(raw.nickname.ptr, raw.nickname.len, "record.nickname") }?;
        // SAFETY: as above.
        let value = unsafe { str_arg(raw.value.ptr, raw.value.len, "record.value") }?;
        // SAFETY: as above.
        let label = unsafe { str_arg(raw.label.ptr, raw.label.len, "record.label") }?;
        let kind = ContactValueKind::from_u32(raw.value_kind).ok_or(Error::InvalidArgument {
            what: "record.value_kind",
        })?;
        out.push(ContactInput {
            token,
            name,
            organization,
            nickname,
            value,
            label,
            kind,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only list searched by `FLASH_SCOPE_CONTACTS` (`count == 0` empties it and posts
/// `FLASH_EVENT_KIND_RESULTS_STALE` when previously non-empty; non-empty feeds post
/// `FLASH_EVENT_KIND_RESULTS_STALE`).
///
/// `record_size` must be at least `sizeof(FlashContactRecord)` (`104`); a larger stride is accepted
/// and only the known prefix is read. Every `token` must be `1..=32` ASCII bytes of `[a-z0-9.]` and
/// unique in the feed; `name` and `value` must be `1..=512` UTF-8 bytes; `organization`,
/// `nickname`, and `label` may be empty and at most `512` UTF-8 bytes; `value_kind` must be
/// `FLASH_CONTACT_VALUE_EMAIL` (`1`) or `FLASH_CONTACT_VALUE_PHONE` (`2`); `count` at most `50000`.
/// On any validation failure (`FLASH_STATUS_INVALID_ARGUMENT`) the previous list is kept. Once
/// `flash_core_free` has started the call returns `FLASH_STATUS_CANCELLED`. Thread-safe and allowed
/// inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes whose `FlashStr` fields are readable for their lengths during the call; `out_err`
/// must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_contacts_set(
    core: *const FlashCore,
    records: *const FlashContactRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees the record array per this function's contract.
        let parsed = unsafe { read_contacts(records, count, record_size) }?;
        core.set_contacts(&parsed)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Reads `count` reminder records laid out `record_size` bytes apart.
///
/// # Safety
/// `records` must be NULL or point to `count * record_size` readable bytes whose `FlashStr` fields
/// are readable for their lengths during this call.
unsafe fn read_reminders<'a>(
    records: *const FlashReminderRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<ReminderInput<'a>>, Error> {
    if record_size < REMINDER_RECORD_SIZE {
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
    if count > MAX_REMINDERS {
        return Err(Error::InvalidArgument { what: "count" });
    }
    if count.checked_mul(record_size).is_none() {
        return Err(Error::InvalidArgument { what: "count" });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        // SAFETY: `i * record_size` stays within `count * record_size` readable bytes.
        let raw = unsafe {
            base.add(i * record_size)
                .cast::<FlashReminderRecord>()
                .read_unaligned()
        };
        check_len(raw.token.len, MAX_REMINDER_TOKEN_BYTES, "record.token")?;
        check_len(raw.title.len, MAX_REMINDER_TITLE_BYTES, "record.title")?;
        check_len(
            raw.list_name.len,
            MAX_REMINDER_LIST_BYTES,
            "record.list_name",
        )?;
        // SAFETY: caller guarantees every non-NULL `FlashStr` is readable for `len` bytes.
        let token = unsafe { str_arg(raw.token.ptr, raw.token.len, "record.token") }?;
        // SAFETY: as above.
        let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "record.title") }?;
        // SAFETY: as above.
        let list_name =
            unsafe { str_arg(raw.list_name.ptr, raw.list_name.len, "record.list_name") }?;
        out.push(ReminderInput {
            token,
            title,
            list_name,
            due_local_day: raw.due_local_day,
            due_local_minute: raw.due_local_minute,
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only list searched by `FLASH_SCOPE_REMINDERS` and the active default list
/// name read by `FLASH_SCOPE_REMINDER_ADD`.
///
/// `feed->struct_size` must be at least `sizeof(FlashReminderFeed)` (`56`); larger structs are read
/// for their known prefix. `feed->record_size` must be at least `sizeof(FlashReminderRecord)` (`56`),
/// checked even when `feed->count == 0`. Validation matches core feed bounds and keeps the previous
/// list intact on any failure (`FLASH_STATUS_INVALID_ARGUMENT`). Emits
/// `FLASH_EVENT_KIND_RESULTS_STALE` whenever the stored feed changes. Thread-safe and allowed inside
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `feed` must be NULL or point to `feed->struct_size`
/// readable bytes whose `default_list` and `records` span valid buffers for the duration of this
/// call; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_reminders_set(
    core: *const FlashCore,
    feed: *const FlashReminderFeed,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if feed.is_null() {
            return Err(Error::InvalidArgument { what: "feed" });
        }
        // SAFETY: caller guarantees `feed` is readable for at least `sizeof(uint32_t)`.
        let struct_size = unsafe { std::ptr::addr_of!((*feed).struct_size).read_unaligned() };
        if usize::try_from(struct_size).unwrap_or(0) < REMINDER_FEED_SIZE {
            return Err(Error::InvalidArgument {
                what: "feed.struct_size",
            });
        }
        // SAFETY: `struct_size >= REMINDER_FEED_SIZE` covers all fields of `FlashReminderFeed`.
        let raw = unsafe { feed.read_unaligned() };
        let now_local_minute =
            u16::try_from(raw.now_local_minute).map_err(|_| Error::InvalidArgument {
                what: "now_local_minute",
            })?;
        check_len(
            raw.default_list.len,
            MAX_REMINDER_LIST_BYTES,
            "default_list",
        )?;
        // SAFETY: caller guarantees `default_list` is readable for `len` bytes during the call.
        let default_list =
            unsafe { str_arg(raw.default_list.ptr, raw.default_list.len, "default_list") }?;
        // SAFETY: caller guarantees the record array per this function's contract.
        let records = unsafe { read_reminders(raw.records, raw.count, raw.record_size) }?;
        core.set_reminders(&ReminderFeedInput {
            today_local_day: raw.today_local_day,
            now_local_minute,
            default_list,
            records: &records,
        })
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Reads `count` note records laid out `record_size` bytes apart.
///
/// # Safety
/// `records` must be NULL or point to `count * record_size` readable bytes whose `FlashStr` fields
/// are readable for their lengths during this call.
unsafe fn read_app_notes<'a>(
    records: *const FlashAppNoteRecord,
    count: usize,
    record_size: usize,
) -> Result<Vec<AppNoteInput<'a>>, Error> {
    if record_size < APP_NOTE_RECORD_SIZE {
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
    if count > MAX_APP_NOTES {
        return Err(Error::InvalidArgument { what: "count" });
    }
    if count.checked_mul(record_size).is_none() {
        return Err(Error::InvalidArgument { what: "count" });
    }
    let base = records.cast::<u8>();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        // SAFETY: `i * record_size` stays within `count * record_size` readable bytes.
        let raw = unsafe {
            base.add(i * record_size)
                .cast::<FlashAppNoteRecord>()
                .read_unaligned()
        };
        check_len(raw.token.len, MAX_APP_NOTE_TOKEN_BYTES, "record.token")?;
        check_len(raw.title.len, MAX_APP_NOTE_TEXT_BYTES, "record.title")?;
        check_len(raw.folder.len, MAX_APP_NOTE_LIST_BYTES, "record.folder")?;
        // SAFETY: caller guarantees every non-NULL `FlashStr` is readable for `len` bytes.
        let token = unsafe { str_arg(raw.token.ptr, raw.token.len, "record.token") }?;
        // SAFETY: as above.
        let title = unsafe { str_arg(raw.title.ptr, raw.title.len, "record.title") }?;
        // SAFETY: as above.
        let folder = unsafe { str_arg(raw.folder.ptr, raw.folder.len, "record.folder") }?;
        out.push(AppNoteInput {
            token,
            title,
            folder,
            modified_local_day: raw.modified_local_day,
            modified_local_minute: raw.modified_local_minute,
            flags: raw.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only list searched by `FLASH_SCOPE_APP_NOTES` and the active default folder
/// name read by `FLASH_SCOPE_APP_NOTE_CREATE`.
///
/// `feed->struct_size` must be at least `sizeof(FlashAppNoteFeed)` (`56`); larger structs are read
/// for their known prefix. `feed->record_size` must be at least `sizeof(FlashAppNoteRecord)` (`56`),
/// checked even when `feed->count == 0`. Validation matches core feed bounds and keeps the previous
/// list intact on any failure (`FLASH_STATUS_INVALID_ARGUMENT`). Emits
/// `FLASH_EVENT_KIND_RESULTS_STALE` whenever the stored feed changes. Thread-safe and allowed inside
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `feed` must be NULL or point to `feed->struct_size`
/// readable bytes whose `default_folder` and `records` span valid buffers for the duration of this
/// call; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_app_notes_set(
    core: *const FlashCore,
    feed: *const FlashAppNoteFeed,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if feed.is_null() {
            return Err(Error::InvalidArgument { what: "feed" });
        }
        // SAFETY: caller guarantees `feed` is readable for at least `sizeof(uint32_t)`.
        let struct_size = unsafe { std::ptr::addr_of!((*feed).struct_size).read_unaligned() };
        if usize::try_from(struct_size).unwrap_or(0) < APP_NOTE_FEED_SIZE {
            return Err(Error::InvalidArgument {
                what: "feed.struct_size",
            });
        }
        // SAFETY: `struct_size >= APP_NOTE_FEED_SIZE` covers all fields of `FlashAppNoteFeed`.
        let raw = unsafe { feed.read_unaligned() };
        let now_local_minute =
            u16::try_from(raw.now_local_minute).map_err(|_| Error::InvalidArgument {
                what: "now_local_minute",
            })?;
        check_len(
            raw.default_folder.len,
            MAX_APP_NOTE_LIST_BYTES,
            "default_folder",
        )?;
        // SAFETY: caller guarantees `default_folder` is readable for `len` bytes during the call.
        let default_folder = unsafe {
            str_arg(
                raw.default_folder.ptr,
                raw.default_folder.len,
                "default_folder",
            )
        }?;
        // SAFETY: caller guarantees the record array per this function's contract.
        let records = unsafe { read_app_notes(raw.records, raw.count, raw.record_size) }?;
        core.set_app_notes(&AppNoteFeedInput {
            today_local_day: raw.today_local_day,
            now_local_minute,
            default_folder,
            records: &records,
        })
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
