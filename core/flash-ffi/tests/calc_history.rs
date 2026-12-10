//! Bridge tests for `flash_calc_history_delete`, `flash_calc_history_clear`, and ABI constants.
#![expect(
    clippy::unwrap_used,
    reason = "test binary fails loudly on bad FFI output"
)]

use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_CALC_HISTORY, FLASH_PLUGIN_CALC_HISTORY, FlashConfig, FlashCore, FlashError,
    FlashRowActionKind, FlashScope, FlashStatus, FlashStr, flash_calc_history_clear,
    flash_calc_history_delete, flash_core_free, flash_core_new, flash_error_free,
};

fn str_of(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn new_core(dir: &std::path::Path, flags: u64) -> *mut FlashCore {
    let dir_str = dir.to_str().unwrap();
    let cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap(),
        data_dir: str_of(dir_str),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

#[test]
fn calc_history_numbers_match_core() {
    assert_eq!(
        FLASH_PLUGIN_CALC_HISTORY,
        flash_core::abi::PluginId::CALC_HISTORY
    );
    assert_eq!(
        FlashScope::Calculator as u32,
        flash_core::abi::Scope::Calculator as u32
    );
    assert_eq!(
        FlashRowActionKind::DeleteCalcEntry as u32,
        flash_core::row_actions::RowActionKind::DeleteCalcEntry as u32
    );
    assert_eq!(
        FlashRowActionKind::ShowCalcHistory as u32,
        flash_core::row_actions::RowActionKind::ShowCalcHistory as u32
    );
}

#[test]
fn calc_history_delete_and_clear_validate_args_and_reset_outs() {
    let dir = flash_testkit::held("flash-ffi", "calc_history_validation");
    let core = new_core(&dir, FLASH_CONFIG_FLAG_CALC_HISTORY);

    // NULL core -> INVALID_ARGUMENT and *out_removed reset to 0.
    let mut removed = 0xAA55_AA55_u64;
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: testing NULL core with valid out pointers.
    let status = unsafe { flash_calc_history_clear(ptr::null(), &raw mut removed, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(removed, 0);
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by the failed call.
    unsafe { flash_error_free(err) };

    // NULL out_removed -> INVALID_ARGUMENT.
    err = ptr::null_mut();
    // SAFETY: testing NULL out_removed.
    let status = unsafe { flash_calc_history_clear(core, ptr::null_mut(), &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by the failed call.
    unsafe { flash_error_free(err) };

    // Empty clear succeeds with 0.
    removed = 99;
    err = ptr::null_mut();
    // SAFETY: valid core and out pointers.
    let status = unsafe { flash_calc_history_clear(core, &raw mut removed, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(removed, 0);
    assert!(err.is_null());

    // Delete with NULL core -> INVALID_ARGUMENT.
    let key =
        b"calc_history:history:0000000000000000000000000000000000000000000000000000000000000000";
    err = ptr::null_mut();
    // SAFETY: testing NULL core.
    let status =
        unsafe { flash_calc_history_delete(ptr::null(), key.as_ptr(), key.len(), &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by the failed call.
    unsafe { flash_error_free(err) };

    // Delete with malformed key -> INVALID_ARGUMENT.
    let bad = b"apps:com.apple.Safari";
    err = ptr::null_mut();
    // SAFETY: valid core and key bytes.
    let status = unsafe { flash_calc_history_delete(core, bad.as_ptr(), bad.len(), &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by the failed call.
    unsafe { flash_error_free(err) };

    // Delete with unknown well-formed key -> NOT_FOUND.
    err = ptr::null_mut();
    // SAFETY: valid core and key bytes.
    let status = unsafe { flash_calc_history_delete(core, key.as_ptr(), key.len(), &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by the failed call.
    unsafe { flash_error_free(err) };

    // SAFETY: `core` was created by `flash_core_new`.
    unsafe { flash_core_free(core) };
}
