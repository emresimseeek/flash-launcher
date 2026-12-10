//! C ABI integration tests for first-party Markdown Notes and Flash Tasks/Todo exports.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{INVALID, config, empty_str, fs, new_core, status, temp_dir};
use flash_ffi::{
    FLASH_CONFIG_FLAG2_NOTES, FLASH_NOTE_FLAG_PINNED, FLASH_NOTE_INPUT_V1_SIZE,
    FLASH_TASK_FLAG_COMPLETED, FLASH_TASK_INPUT_V1_SIZE, FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED,
    FlashCore, FlashEventKind, FlashListHeader, FlashListKind, FlashNoteInput, FlashNoteRecord,
    FlashStatus, FlashStr, FlashTaskInput, FlashTaskPriority, FlashTaskRecord, flash_core_free,
    flash_core_new, flash_list_free, flash_notes_delete, flash_notes_export_md, flash_notes_list,
    flash_notes_save, flash_string_free, flash_tasks_delete, flash_tasks_list, flash_tasks_save,
    flash_tasks_toggle,
};

unsafe extern "C" fn count_notes_changed(ctx: *mut c_void, kind: u32, _payload: *const c_void) {
    if kind == FlashEventKind::NotesChanged as u32 && !ctx.is_null() {
        // SAFETY: `ctx` points to a test-owned `AtomicUsize`.
        unsafe { (*(ctx.cast::<AtomicUsize>())).fetch_add(1, Ordering::Relaxed) };
    }
}

fn new_notes_core(name: &str, changed_counter: Option<&AtomicUsize>) -> *mut FlashCore {
    let dir = temp_dir(name);
    let path = dir.to_string_lossy().into_owned();
    let mut cfg = config(
        &path,
        changed_counter.map(|_| count_notes_changed as _),
        changed_counter.map_or(ptr::null_mut(), |c| ptr::from_ref(c).cast_mut().cast()),
    );
    cfg.flags2 = FLASH_CONFIG_FLAG2_NOTES;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg` is live for this call, and `core`/`err` are valid locals.
    let s = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    assert!(!core.is_null());
    core
}

unsafe fn flash_str_to_string(s: FlashStr) -> String {
    if s.ptr.is_null() || s.len == 0 {
        return String::new();
    }
    // SAFETY: owned UTF-8 bytes returned by the bridge.
    let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
    std::str::from_utf8(bytes).unwrap().to_owned()
}

unsafe fn read_list_text(
    header: *const FlashListHeader,
    text_ref: flash_ffi::FlashTextRef,
) -> String {
    // SAFETY: valid list header from the bridge.
    let hdr = unsafe { *header };
    let base = header.cast::<u8>();
    let start = hdr.text_offset as usize + text_ref.offset as usize;
    let len = text_ref.len as usize;
    assert!(start + len <= hdr.total_len as usize);
    // SAFETY: bounds checked against `total_len`.
    let slice = unsafe { std::slice::from_raw_parts(base.add(start), len) };
    std::str::from_utf8(slice).unwrap().to_owned()
}

#[test]
fn notes_and_tasks_require_opt_in_flag() {
    let dir = temp_dir("notes-opt-in");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut list: *mut FlashListHeader = ptr::dangling_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid core and locals.
    unsafe {
        let s = flash_notes_list(core, &raw mut list, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        assert!(list.is_null());
        list = ptr::dangling_mut();
        let s = flash_tasks_list(core, 0, &raw mut list, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        assert!(list.is_null());
        flash_core_free(core);
    }
}

#[test]
fn notes_crud_export_and_bad_args_round_trip() {
    let changed = AtomicUsize::new(0);
    let core = new_notes_core("ffi-notes-crud", Some(&changed));
    let mut err = ptr::null_mut();

    // Bad input resets out_id.
    let mut out_id = FlashStr {
        ptr: ptr::dangling(),
        len: 99,
    };
    // SAFETY: NULL input on purpose to verify out reset.
    unsafe {
        let s = flash_notes_save(core, ptr::null(), &raw mut out_id, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        assert!(out_id.ptr.is_null() && out_id.len == 0);
    }

    // Create a pinned note.
    let title = "Launch Checklist";
    let body = "# Ship\n- Notes\n- Tasks";
    let input = FlashNoteInput {
        struct_size: FLASH_NOTE_INPUT_V1_SIZE,
        flags: FLASH_NOTE_FLAG_PINNED,
        id: empty_str(),
        title: fs(title),
        body: fs(body),
    };
    // SAFETY: `core` and `input` are valid for this call; `out_id` is freed once.
    let id = unsafe {
        let s = flash_notes_save(core, &raw const input, &raw mut out_id, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        let id = flash_str_to_string(out_id);
        flash_string_free(out_id);
        id
    };
    assert_eq!(id.len(), 32);

    // List and inspect record.
    let mut list = ptr::null_mut();
    // SAFETY: `core` is live and `list` is freed once after inspecting its record.
    unsafe {
        let s = flash_notes_list(core, &raw mut list, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        let hdr = *list;
        assert_eq!(hdr.list_kind, FlashListKind::FlashNotes as u32);
        assert_eq!(hdr.item_count, 1);
        assert_eq!(hdr.record_size as usize, size_of::<FlashNoteRecord>());
        let rec = ptr::read_unaligned(list.cast::<u8>().add(24).cast::<FlashNoteRecord>());
        assert_eq!(rec.flags, FLASH_NOTE_FLAG_PINNED);
        assert_eq!(read_list_text(list, rec.id), id);
        assert_eq!(read_list_text(list, rec.title), title);
        assert_eq!(read_list_text(list, rec.body), body);
        flash_list_free(list);
    }

    // Export Markdown.
    let mut exported_md = empty_str();
    // SAFETY: `core` is live, `id` is valid UTF-8, and `exported_md` is freed once.
    let md = unsafe {
        let s = flash_notes_export_md(
            core,
            id.as_ptr(),
            id.len(),
            &raw mut exported_md,
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        let md = flash_str_to_string(exported_md);
        flash_string_free(exported_md);
        md
    };
    assert!(md.contains("title: \"Launch Checklist\""));
    assert!(md.contains("pinned: true"));
    assert!(md.contains("# Ship\n- Notes\n- Tasks"));

    // Delete note and confirm empty list.
    // SAFETY: `core` is live until `flash_core_free`; `list` is freed once.
    unsafe {
        let s = flash_notes_delete(core, id.as_ptr(), id.len(), &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        let s = flash_notes_list(core, &raw mut list, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!((*list).item_count, 0);
        flash_list_free(list);
        flash_core_free(core);
    }
    assert!(changed.load(Ordering::Relaxed) >= 2);
}

#[test]
fn tasks_crud_toggle_and_list_flags_round_trip() {
    let core = new_notes_core("ffi-tasks-crud", None);
    let mut err = ptr::null_mut();
    let mut out_id = empty_str();
    let title = "Verify release";
    let notes = "Check macOS and C#";
    let due = "2026-12-08";

    let input = FlashTaskInput {
        struct_size: FLASH_TASK_INPUT_V1_SIZE,
        priority: FlashTaskPriority::High as u32,
        flags: 0,
        reserved: 0,
        id: empty_str(),
        title: fs(title),
        notes: fs(notes),
        due_date: fs(due),
    };
    // SAFETY: `core` and `input` are valid for this call; `out_id` is freed once.
    let id = unsafe {
        let s = flash_tasks_save(core, &raw const input, &raw mut out_id, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        let id = flash_str_to_string(out_id);
        flash_string_free(out_id);
        id
    };

    // Toggle complete -> returns 1.
    let mut completed = 99_u32;
    // SAFETY: `core` is live and `completed` is a valid local.
    unsafe {
        let s = flash_tasks_toggle(
            core,
            id.as_ptr(),
            id.len(),
            &raw mut completed,
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(completed, 1);
    }

    // Active-only list is empty; include_completed=1 returns the completed task.
    let mut list = ptr::null_mut();
    // SAFETY: `core` is live until `flash_core_free`; each returned list is freed once.
    unsafe {
        let s = flash_tasks_list(core, 0, &raw mut list, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!((*list).item_count, 0);
        flash_list_free(list);

        let s = flash_tasks_list(
            core,
            FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED,
            &raw mut list,
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        let hdr = *list;
        assert_eq!(hdr.list_kind, FlashListKind::FlashTasks as u32);
        assert_eq!(hdr.item_count, 1);
        assert_eq!(hdr.record_size as usize, size_of::<FlashTaskRecord>());
        let rec = ptr::read_unaligned(list.cast::<u8>().add(24).cast::<FlashTaskRecord>());
        assert_eq!(rec.priority, FlashTaskPriority::High as u32);
        assert_eq!(rec.flags, FLASH_TASK_FLAG_COMPLETED);
        assert_eq!(read_list_text(list, rec.id), id);
        assert_eq!(read_list_text(list, rec.title), title);
        assert_eq!(read_list_text(list, rec.notes), notes);
        assert_eq!(read_list_text(list, rec.due_date), due);
        flash_list_free(list);

        // Unknown flags rejected.
        let s = flash_tasks_list(core, 2, &raw mut list, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        assert!(list.is_null());

        let s = flash_tasks_delete(core, id.as_ptr(), id.len(), &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        flash_core_free(core);
    }
}
