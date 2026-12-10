//! C exports for first-party local Markdown Notes and Flash Tasks/Todo.

use flash_core::Error;
use flash_core::notes::{
    MAX_DUE_DATE_BYTES, MAX_NOTE_BODY_BYTES, MAX_NOTE_TITLE_BYTES, MAX_RECORD_ID_BYTES,
    MAX_TASK_NOTES_BYTES, MAX_TASK_TITLE_BYTES, NOTE_FLAG_PINNED, NOTE_FLAGS_MASK, NoteSaveInput,
    TASK_FLAG_COMPLETED, TASK_FLAGS_MASK, TASKS_LIST_FLAG_INCLUDE_COMPLETED, TASKS_LIST_FLAGS_MASK,
    TaskPriority, TaskSaveInput,
};

use crate::boundary::{boundary, boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{
    FLASH_NOTE_INPUT_V1_SIZE, FLASH_TASK_INPUT_V1_SIZE, FlashCore, FlashError, FlashListHeader,
    FlashNoteInput, FlashStatus, FlashStr, FlashTaskInput,
};

unsafe fn read_str_field<'a>(
    raw: FlashStr,
    max_bytes: usize,
    what: &'static str,
) -> Result<&'a str, Error> {
    if raw.len == 0 {
        return Ok("");
    }
    check_len(raw.len, max_bytes, what)?;
    // SAFETY: `check_len` bounds `raw.len <= max_bytes`, and caller guarantees `raw.ptr` readable.
    unsafe { str_arg(raw.ptr, raw.len, what) }
}

/// Lists all live local Markdown notes (pinned first, then newest updated) as a
/// `FLASH_LIST_KIND_FLASH_NOTES` block (free with `flash_list_free`).
///
/// Returns `FLASH_STATUS_NOT_FOUND` when `FLASH_CONFIG_FLAG2_NOTES` was not set.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_notes_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::notes_list_block) }
}

/// Creates a new note (when `input->id` is empty) or updates an existing live note, writing the
/// saved note's id to `*out_id` (free with `flash_string_free`) once committed to SQLite.
///
/// # Safety
/// `core` must be NULL or a live handle; `input` must be NULL or readable for `input->struct_size`
/// bytes with its `FlashStr` fields readable; `out_id` must be NULL or valid for writing a
/// `FlashStr`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_notes_save(
    core: *const FlashCore,
    input: *const FlashNoteInput,
    out_id: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, and caller guarantees valid for writing a `FlashStr`.
            unsafe { out_id.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if input.is_null() {
            return Err(Error::InvalidArgument { what: "input" });
        }
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        // SAFETY: non-NULL; reading the leading `struct_size` is valid for any version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*input).struct_size).read_unaligned() } as usize;
        if struct_size < FLASH_NOTE_INPUT_V1_SIZE as usize {
            return Err(Error::InvalidArgument {
                what: "input.struct_size",
            });
        }
        // SAFETY: `struct_size` covers the v1 prefix (56 bytes).
        let (flags, raw_id, raw_title, raw_body) = unsafe {
            (
                std::ptr::addr_of!((*input).flags).read_unaligned(),
                std::ptr::addr_of!((*input).id).read_unaligned(),
                std::ptr::addr_of!((*input).title).read_unaligned(),
                std::ptr::addr_of!((*input).body).read_unaligned(),
            )
        };
        if flags & !NOTE_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "input.flags",
            });
        }
        // SAFETY: caller guarantees each `FlashStr` readable for its length during the call.
        let id = unsafe { read_str_field(raw_id, MAX_RECORD_ID_BYTES, "note id") }?;
        // SAFETY: as above.
        let title = unsafe { read_str_field(raw_title, MAX_NOTE_TITLE_BYTES, "note title") }?;
        // SAFETY: as above.
        let body_text = unsafe { read_str_field(raw_body, MAX_NOTE_BODY_BYTES, "note body") }?;

        let saved = core.notes_save(NoteSaveInput {
            id,
            title,
            body: body_text,
            pinned: flags & NOTE_FLAG_PINNED != 0,
        })?;
        // SAFETY: non-NULL `out_id` checked above.
        unsafe { out_id.write(into_owned_str(saved.id)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Soft-deletes the live note with `id` (keeping its tombstone for encrypted account sync).
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_notes_delete(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            check_len(id_len, MAX_RECORD_ID_BYTES, "note id")?;
            let id = str_arg(id, id_len, "note id")?;
            core.notes_delete(id)
        })
    }
}

/// Formats one live note as YAML frontmatter + Markdown text, writing the owned UTF-8 string to
/// `*out_md` (free with `flash_string_free`).
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_md` must be NULL or valid for writing a `FlashStr`; `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_notes_export_md(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    out_md: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_md.is_null() {
            // SAFETY: non-NULL, and caller guarantees valid for writing a `FlashStr`.
            unsafe { out_md.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_md.is_null() {
            return Err(Error::InvalidArgument { what: "out_md" });
        }
        check_len(id_len, MAX_RECORD_ID_BYTES, "note id")?;
        // SAFETY: `check_len` bounds `id_len`, and caller guarantees `id` readable.
        let id = unsafe { str_arg(id, id_len, "note id") }?;
        let markdown = core.notes_export_md(id)?;
        // SAFETY: non-NULL `out_md` checked above.
        unsafe { out_md.write(into_owned_str(markdown)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Lists live local Flash tasks as a `FLASH_LIST_KIND_FLASH_TASKS` block (free with
/// `flash_list_free`).
///
/// `flags` is a bitmask of `FLASH_TASKS_LIST_FLAG_*` (`0` = active tasks only;
/// `FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED` = active and completed tasks).
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_tasks_list(
    core: *const FlashCore,
    flags: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            if flags & !TASKS_LIST_FLAGS_MASK != 0 {
                return Err(Error::InvalidArgument { what: "flags" });
            }
            let include_completed = flags & TASKS_LIST_FLAG_INCLUDE_COMPLETED != 0;
            c.tasks_list_block(include_completed)
        })
    }
}

/// Creates a new task (when `input->id` is empty) or updates an existing live task, writing the
/// saved task's id to `*out_id` (free with `flash_string_free`) once committed to SQLite.
///
/// # Safety
/// `core` must be NULL or a live handle; `input` must be NULL or readable for `input->struct_size`
/// bytes with its `FlashStr` fields readable; `out_id` must be NULL or valid for writing a
/// `FlashStr`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_tasks_save(
    core: *const FlashCore,
    input: *const FlashTaskInput,
    out_id: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, and caller guarantees valid for writing a `FlashStr`.
            unsafe { out_id.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if input.is_null() {
            return Err(Error::InvalidArgument { what: "input" });
        }
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        // SAFETY: non-NULL; reading the leading `struct_size` is valid for any version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*input).struct_size).read_unaligned() } as usize;
        if struct_size < FLASH_TASK_INPUT_V1_SIZE as usize {
            return Err(Error::InvalidArgument {
                what: "input.struct_size",
            });
        }
        // SAFETY: `struct_size` covers the v1 prefix (80 bytes).
        let (priority_raw, flags, reserved, raw_id, raw_title, raw_notes, raw_due) = unsafe {
            (
                std::ptr::addr_of!((*input).priority).read_unaligned(),
                std::ptr::addr_of!((*input).flags).read_unaligned(),
                std::ptr::addr_of!((*input).reserved).read_unaligned(),
                std::ptr::addr_of!((*input).id).read_unaligned(),
                std::ptr::addr_of!((*input).title).read_unaligned(),
                std::ptr::addr_of!((*input).notes).read_unaligned(),
                std::ptr::addr_of!((*input).due_date).read_unaligned(),
            )
        };
        if reserved != 0 {
            return Err(Error::InvalidArgument {
                what: "input.reserved",
            });
        }
        if flags & !TASK_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "input.flags",
            });
        }
        let priority = TaskPriority::from_u32(priority_raw).ok_or(Error::InvalidArgument {
            what: "input.priority",
        })?;
        // SAFETY: caller guarantees each `FlashStr` readable for its length during the call.
        let id = unsafe { read_str_field(raw_id, MAX_RECORD_ID_BYTES, "task id") }?;
        // SAFETY: as above.
        let title = unsafe { read_str_field(raw_title, MAX_TASK_TITLE_BYTES, "task title") }?;
        // SAFETY: as above.
        let notes = unsafe { read_str_field(raw_notes, MAX_TASK_NOTES_BYTES, "task notes") }?;
        // SAFETY: as above.
        let due_date = unsafe { read_str_field(raw_due, MAX_DUE_DATE_BYTES, "due date") }?;

        let saved = core.tasks_save(TaskSaveInput {
            id,
            title,
            notes,
            priority,
            due_date,
            completed: flags & TASK_FLAG_COMPLETED != 0,
        })?;
        // SAFETY: non-NULL `out_id` checked above.
        unsafe { out_id.write(into_owned_str(saved.id)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Toggles the completion state of the live task with `id`, writing `1` (completed) or `0`
/// (incomplete) to `*out_completed`.
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_completed` must be NULL or valid for writing a `uint32_t`; `out_err` must be NULL or
/// valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_tasks_toggle(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    out_completed: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_completed.is_null() {
            // SAFETY: non-NULL, and caller guarantees valid for writing a `u32`.
            unsafe { out_completed.write(0) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_completed.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_completed",
            });
        }
        check_len(id_len, MAX_RECORD_ID_BYTES, "task id")?;
        // SAFETY: `check_len` bounds `id_len`, and caller guarantees `id` readable.
        let id = unsafe { str_arg(id, id_len, "task id") }?;
        let completed = core.tasks_toggle(id)?;
        // SAFETY: non-NULL `out_completed` checked above.
        unsafe { out_completed.write(u32::from(completed)) };
        Ok(())
    };
    // SAFETY: `out_err` is NULL or valid for writing one pointer per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Soft-deletes the live task with `id` (keeping its tombstone for encrypted account sync).
///
/// # Safety
/// `core` must be NULL or a live handle; `id` must be NULL or readable for `id_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_tasks_delete(
    core: *const FlashCore,
    id: *const u8,
    id_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity per contract.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            check_len(id_len, MAX_RECORD_ID_BYTES, "task id")?;
            let id = str_arg(id, id_len, "task id")?;
            core.tasks_delete(id)
        })
    }
}
