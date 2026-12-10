//! Allocation tests for `flash_text_input_set`, `flash_text_input_clear` and text-scope search.
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use std::ptr;

use alloc_support::{SERIAL, allocs_of};
use flash_ffi::{
    FLASH_CONFIG_FLAG_SELECTED_TEXT, FlashStatus, FlashTextSource, flash_core_free, flash_core_new,
    flash_text_input_clear, flash_text_input_set,
};

#[test]
fn set_allocates_one_buffer_and_clear_allocates_nothing() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-text-input");
    let dir_str = dir.to_str().unwrap();
    let mut cfg = common::config(dir_str, None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_SELECTED_TEXT;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    let payload = "a".repeat(4096);
    // Warm the lock once so lazy OS mutex init (if any) is outside the measured window.
    // SAFETY: live core and valid buffer.
    let s = unsafe {
        flash_text_input_set(
            core,
            payload.as_ptr(),
            payload.len(),
            FlashTextSource::Selection as u32,
            0,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);

    let set_allocs = allocs_of(|| {
        // SAFETY: live core and valid buffer.
        let s = unsafe {
            flash_text_input_set(
                core,
                payload.as_ptr(),
                payload.len(),
                FlashTextSource::Selection as u32,
                0,
                &raw mut err,
            )
        };
        assert_eq!(s, FlashStatus::Ok);
    });
    assert_eq!(set_allocs, 1, "set must allocate exactly one buffer");

    let clear_allocs = allocs_of(|| {
        // SAFETY: live core.
        let s = unsafe { flash_text_input_clear(core, &raw mut err) };
        assert_eq!(s, FlashStatus::Ok);
    });
    assert_eq!(clear_allocs, 0, "clear must allocate nothing");

    // SAFETY: live core freed once.
    unsafe { flash_core_free(core) };
}
