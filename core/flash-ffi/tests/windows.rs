//! C ABI tests for window management exports: placement, built-in and custom command lists,
//! custom command CRUD and window layout CRUD.

use crate::common;

use std::ptr;

use common::{Plain, fs};
use flash_ffi::{
    FLASH_WINDOW_COMMAND_FLAG_CUSTOM, FLASH_WINDOW_LAYOUT_OTHERS_LEAVE,
    FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED, FlashError, FlashListHeader, FlashListKind, FlashStatus,
    FlashWindowAnchor, FlashWindowCommandRecordV2, FlashWindowCommandSpec, FlashWindowLayoutDraft,
    FlashWindowLayoutDraftWindow, FlashWindowLayoutEntryRecord, FlashWindowLayoutRecord,
    FlashWindowLength, FlashWindowPlacement, FlashWindowRect, FlashWindowRequest,
    FlashWindowScreen, FlashWindowUnit, flash_error_free, flash_list_free,
    flash_window_command_add, flash_window_command_list, flash_window_command_remove,
    flash_window_command_update, flash_window_layout_list, flash_window_layout_remove,
    flash_window_layout_rename, flash_window_layout_save, flash_window_place,
};

fn rect(x: f64, y: f64, width: f64, height: f64) -> FlashWindowRect {
    FlashWindowRect {
        x,
        y,
        width,
        height,
    }
}

fn screen_1440() -> FlashWindowScreen {
    FlashWindowScreen {
        frame: rect(0.0, 0.0, 1440.0, 900.0),
        visible: rect(0.0, 25.0, 1440.0, 875.0),
        scale: 1.0,
    }
}

fn pct(value: f64) -> FlashWindowLength {
    FlashWindowLength {
        value,
        unit: FlashWindowUnit::Percent as u32,
        reserved: 0,
    }
}

fn free_err(err: *mut FlashError) {
    if !err.is_null() {
        // SAFETY: error came from an FFI export.
        unsafe { flash_error_free(err) };
    }
}

#[test]
fn window_place_validates_args_and_resets_out() {
    let plain = Plain::new("ffi-win-place");
    let core = plain.0;
    let screen = screen_1440();
    let req = FlashWindowRequest {
        struct_size: u32::try_from(size_of::<FlashWindowRequest>()).unwrap(),
        screen_count: 1,
        screens: &raw const screen,
        window: rect(100.0, 100.0, 400.0, 300.0),
        window_token: 1,
        command: fs("left_half"),
        layout_id: 0,
        entry: 0,
        reserved: 0,
    };
    let mut out = FlashWindowPlacement {
        struct_size: 0xAA,
        screen: 0xAA,
        frame: rect(1.0, 2.0, 3.0, 4.0),
        flags: 0xAA,
        reserved: 0xAA,
    };
    let mut err = ptr::null_mut();
    let out_size = u32::try_from(size_of::<FlashWindowPlacement>()).unwrap();
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status =
        unsafe { flash_window_place(core, &raw const req, &raw mut out, out_size, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    assert_eq!(out.struct_size, 48);
    assert_eq!(out.screen, 0);
    assert_eq!(out.frame, rect(0.0, 25.0, 720.0, 875.0));
    assert_eq!(out.flags, 0);

    // Unknown id resets out and returns NotFound.
    let mut bad_req = req;
    bad_req.command = fs("missing_cmd");
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe {
        flash_window_place(
            core,
            &raw const bad_req,
            &raw mut out,
            out_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::NotFound);
    assert_eq!(out.struct_size, 0);
    assert_eq!(out.frame, rect(0.0, 0.0, 0.0, 0.0));
    free_err(err);

    // Undersized struct_size is InvalidArgument.
    let mut small_req = req;
    small_req.struct_size = 16;
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe {
        flash_window_place(
            core,
            &raw const small_req,
            &raw mut out,
            out_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    free_err(err);

    // Calling again with already-placed frame sets UNCHANGED.
    let mut same_req = req;
    same_req.window = rect(0.0, 25.0, 720.0, 875.0);
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe {
        flash_window_place(
            core,
            &raw const same_req,
            &raw mut out,
            out_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(out.flags, FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED);

    // Overlong command (> MAX_ITEM_KEY_BYTES) is rejected as InvalidArgument.
    let overlong = "a".repeat(flash_core::MAX_ITEM_KEY_BYTES + 1);
    let mut long_req = req;
    long_req.command = fs(&overlong);
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe {
        flash_window_place(
            core,
            &raw const long_req,
            &raw mut out,
            out_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(out.struct_size, 0);
    free_err(err);
}

#[test]
fn window_command_crud_and_v2_list() {
    let plain = Plain::new("ffi-win-cmd-crud");
    let core = plain.0;
    let spec = FlashWindowCommandSpec {
        struct_size: u32::try_from(size_of::<FlashWindowCommandSpec>()).unwrap(),
        anchor: FlashWindowAnchor::Left as u32,
        name: fs("Left 60"),
        width: pct(60.0),
        height: pct(100.0),
        offset_x: pct(0.0),
        offset_y: pct(0.0),
    };
    let mut id: i64 = -1;
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status =
        unsafe { flash_window_command_add(core, &raw const spec, &raw mut id, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(id >= 1);

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core` is live and out-pointers reference stack locals.
    let status = unsafe { flash_window_command_list(core, &raw mut list, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!list.is_null());
    // SAFETY: `flash_window_command_list` returned `Ok` with a valid list block.
    let header = unsafe { *list };
    assert_eq!(header.list_kind, FlashListKind::WindowCommands as u32);
    assert_eq!(header.item_count, 19);
    assert_eq!(
        header.record_size as usize,
        size_of::<FlashWindowCommandRecordV2>()
    );
    // SAFETY: `header.item_count == 19` and `record_size == size_of::<FlashWindowCommandRecordV2>()`.
    let last_rec = unsafe {
        let base = list
            .cast::<u8>()
            .add(size_of::<FlashListHeader>() + 18 * header.record_size as usize);
        ptr::read_unaligned(base.cast::<FlashWindowCommandRecordV2>())
    };
    assert_eq!(last_rec.v1.flags, FLASH_WINDOW_COMMAND_FLAG_CUSTOM);
    assert_eq!(last_rec.anchor, FlashWindowAnchor::Left as u32);
    assert_eq!(last_rec.width.value, 60.0);
    // SAFETY: `list` came from `flash_window_command_list`.
    unsafe { flash_list_free(list) };

    let mut updated = spec;
    updated.name = fs("Left 70");
    updated.width = pct(70.0);
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe { flash_window_command_update(core, id, &raw const updated, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // SAFETY: `core` is live and `err` references a stack local.
    let status = unsafe { flash_window_command_remove(core, id, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // SAFETY: `core` is live and `err` references a stack local.
    let status = unsafe { flash_window_command_remove(core, id, &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    free_err(err);
}

#[test]
fn window_layout_crud_and_list_records() {
    let plain = Plain::new("ffi-win-layout-crud");
    let core = plain.0;
    let screen = screen_1440();
    let win = FlashWindowLayoutDraftWindow {
        app: fs("com.apple.Terminal"),
        frame: rect(0.0, 25.0, 720.0, 875.0),
    };
    let draft = FlashWindowLayoutDraft {
        struct_size: u32::try_from(size_of::<FlashWindowLayoutDraft>()).unwrap(),
        others: FLASH_WINDOW_LAYOUT_OTHERS_LEAVE,
        layout_id: 0,
        name: fs("Coding"),
        screen_count: 1,
        window_count: 1,
        screens: &raw const screen,
        windows: &raw const win,
    };
    let mut id: i64 = -1;
    let mut dropped: u32 = 99;
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe {
        flash_window_layout_save(
            core,
            &raw const draft,
            &raw mut id,
            &raw mut dropped,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(id >= 1);
    assert_eq!(dropped, 0);

    let new_name = "Dev";
    // SAFETY: `core` is live and `new_name` is a valid UTF-8 byte slice.
    let status = unsafe {
        flash_window_layout_rename(core, id, new_name.as_ptr(), new_name.len(), &raw mut err)
    };
    assert_eq!(status, FlashStatus::Ok);

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core` is live and out-pointers reference stack locals.
    let status = unsafe { flash_window_layout_list(core, &raw mut list, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: `flash_window_layout_list` returned `Ok` with a valid list block.
    let header = unsafe { *list };
    assert_eq!(header.list_kind, FlashListKind::WindowLayouts as u32);
    assert_eq!(header.item_count, 1);
    assert_eq!(
        header.record_size as usize,
        size_of::<FlashWindowLayoutRecord>()
    );
    // SAFETY: `header.item_count == 1` and `record_size == size_of::<FlashWindowLayoutRecord>()`.
    let rec = unsafe {
        let base = list.cast::<u8>().add(size_of::<FlashListHeader>());
        ptr::read_unaligned(base.cast::<FlashWindowLayoutRecord>())
    };
    assert_eq!(rec.id, id);
    assert_eq!(rec.first_entry, 0);
    assert_eq!(rec.entry_count, 1);
    // SAFETY: entry array starts immediately after the layout record array.
    let entry_rec = unsafe {
        let base = list
            .cast::<u8>()
            .add(size_of::<FlashListHeader>() + header.record_size as usize);
        ptr::read_unaligned(base.cast::<FlashWindowLayoutEntryRecord>())
    };
    assert_eq!(entry_rec.display, 0);
    // SAFETY: `list` came from `flash_window_layout_list`.
    unsafe { flash_list_free(list) };

    // Place the saved layout entry via flash_window_place.
    let req = FlashWindowRequest {
        struct_size: u32::try_from(size_of::<FlashWindowRequest>()).unwrap(),
        screen_count: 1,
        screens: &raw const screen,
        window: rect(100.0, 100.0, 400.0, 300.0),
        window_token: 42,
        command: fs(""),
        layout_id: id,
        entry: 0,
        reserved: 0,
    };
    let mut placement = FlashWindowPlacement {
        struct_size: 0,
        screen: 0,
        frame: rect(0.0, 0.0, 0.0, 0.0),
        flags: 0,
        reserved: 0,
    };
    // SAFETY: `core` is live and all pointers reference stack locals.
    let status = unsafe {
        flash_window_place(
            core,
            &raw const req,
            &raw mut placement,
            u32::try_from(size_of::<FlashWindowPlacement>()).unwrap(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(placement.frame, rect(0.0, 25.0, 720.0, 875.0));

    // SAFETY: `core` is live and `err` references a stack local.
    let status = unsafe { flash_window_layout_remove(core, id, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
}
