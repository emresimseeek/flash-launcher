//! C ABI tests for `flash_text_input_set` and `flash_text_input_clear`.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_SELECTED_TEXT, FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE,
    FLASH_TEXT_INPUT_FLAG_TURKISH, FLASH_TEXT_INPUT_MAX_BYTES, FlashError, FlashScope, FlashStatus,
    FlashTextSource, flash_core_free, flash_core_new, flash_error_free, flash_text_input_clear,
    flash_text_input_set,
};

fn sentinel_err() -> *mut FlashError {
    ptr::without_provenance_mut(0xAAAA_AAAA)
}

fn core_with_flags(name: &str, flags: u64) -> (*mut flash_ffi::FlashCore, flash_testkit::Scratch) {
    let dir = flash_testkit::Scratch::new("ffi-text", name);
    let dir_str = dir.path().to_str().unwrap();
    let mut cfg = common::config(dir_str, None, ptr::null_mut());
    cfg.flags = flags;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    (core, dir)
}

fn assert_set_status(
    core: *const flash_ffi::FlashCore,
    text: *const u8,
    len: usize,
    source: u32,
    flags: u32,
    expected: FlashStatus,
) {
    let mut err = sentinel_err();
    // SAFETY: caller passes pointers matching the tested contract.
    let s = unsafe { flash_text_input_set(core, text, len, source, flags, &raw mut err) };
    assert_eq!(s, expected);
    if expected == FlashStatus::Ok {
        assert!(err.is_null());
    } else {
        assert!(!err.is_null());
        // SAFETY: error came from the library.
        unsafe { flash_error_free(err) };
    }
}

#[test]
fn set_and_clear_validate_core_and_config_flag() {
    assert_set_status(
        ptr::null(),
        b"hi".as_ptr(),
        2,
        FlashTextSource::Selection as u32,
        0,
        FlashStatus::InvalidArgument,
    );

    let mut err = sentinel_err();
    // SAFETY: NULL core is tested per contract.
    let s = unsafe { flash_text_input_clear(ptr::null(), &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error came from the library.
    unsafe { flash_error_free(err) };

    // Core without FLASH_CONFIG_FLAG_SELECTED_TEXT refuses set.
    let (core_off, _dir_off) = core_with_flags("off", 0);
    assert_set_status(
        core_off,
        b"hi".as_ptr(),
        2,
        FlashTextSource::Selection as u32,
        0,
        FlashStatus::InvalidArgument,
    );
    // SAFETY: live core freed once.
    unsafe { flash_core_free(core_off) };
}

#[test]
fn set_and_clear_validate_inputs_and_reset_out_err() {
    let (core, _dir) = core_with_flags("args", FLASH_CONFIG_FLAG_SELECTED_TEXT);
    let sel = FlashTextSource::Selection as u32;
    let clip = FlashTextSource::ClipboardHistory as u32;

    assert_set_status(core, ptr::null(), 3, sel, 0, FlashStatus::InvalidArgument);
    assert_set_status(core, b"hi".as_ptr(), 2, 99, 0, FlashStatus::InvalidArgument);
    assert_set_status(
        core,
        b"hi".as_ptr(),
        2,
        sel,
        4,
        FlashStatus::InvalidArgument,
    );

    let bad_utf8 = [0xFF_u8, 0xFE];
    assert_set_status(
        core,
        bad_utf8.as_ptr(),
        bad_utf8.len(),
        sel,
        0,
        FlashStatus::InvalidArgument,
    );
    assert_set_status(core, ptr::null(), 0, sel, 0, FlashStatus::InvalidArgument);
    assert_set_status(
        core,
        b"x".as_ptr(),
        1,
        clip,
        0,
        FlashStatus::InvalidArgument,
    );
    assert_set_status(core, ptr::null(), 0, clip, 0, FlashStatus::NotFound);

    let too_big = vec![b'a'; FLASH_TEXT_INPUT_MAX_BYTES + 1];
    assert_set_status(
        core,
        too_big.as_ptr(),
        too_big.len(),
        sel,
        0,
        FlashStatus::InvalidArgument,
    );

    assert_set_status(
        core,
        b"hello".as_ptr(),
        5,
        sel,
        FLASH_TEXT_INPUT_FLAG_TURKISH | FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE,
        FlashStatus::Ok,
    );

    let mut err = sentinel_err();
    // SAFETY: live core.
    let s = unsafe { flash_text_input_clear(core, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    assert!(err.is_null());

    assert_eq!(FlashScope::Text as u32, 8);

    // SAFETY: live core freed once.
    unsafe { flash_core_free(core) };
}
