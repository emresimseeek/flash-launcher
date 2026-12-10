//! C ABI tests for plugin OAuth exports (`flash_plugin_oauth_*`, `flash_test_set_oauth_source`).

use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_PLUGIN_OAUTH, FlashConfig, FlashCore, FlashError, FlashListHeader,
    FlashStatus, FlashStr, flash_core_free, flash_core_new, flash_error_free,
    flash_plugin_oauth_get, flash_plugin_oauth_sign_in, flash_plugin_oauth_sign_out,
    flash_test_set_oauth_source,
};
use flash_testkit::Scratch;

#[test]
fn plugin_oauth_exports_return_not_found_when_disabled_or_missing() {
    let scratch = Scratch::new("ffi_oauth", "not_found");
    let path = scratch.path().to_string_lossy().into_owned();
    let cfg = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).expect("size"),
        data_dir: FlashStr {
            ptr: path.as_ptr(),
            len: path.len(),
        },
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_PLUGIN_OAUTH,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `cfg`, `core`, and `err` are valid stack pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!core.is_null());

    let plugin = b"acme/missing";
    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core`, `plugin`, `list`, and `err` are valid pointers.
    let get_st = unsafe {
        flash_plugin_oauth_get(
            core,
            plugin.as_ptr(),
            plugin.len(),
            &raw mut list,
            &raw mut err,
        )
    };
    assert_eq!(get_st, FlashStatus::NotFound);
    assert!(list.is_null());
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by `flash_plugin_oauth_get`.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: `core`, `plugin`, and `err` are valid pointers.
    let in_st =
        unsafe { flash_plugin_oauth_sign_in(core, plugin.as_ptr(), plugin.len(), &raw mut err) };
    assert_eq!(in_st, FlashStatus::NotFound);
    if !err.is_null() {
        // SAFETY: `err` was allocated by `flash_plugin_oauth_sign_in`.
        unsafe { flash_error_free(err) };
        err = ptr::null_mut();
    }

    // SAFETY: `core`, `plugin`, and `err` are valid pointers.
    let out_st =
        unsafe { flash_plugin_oauth_sign_out(core, plugin.as_ptr(), plugin.len(), &raw mut err) };
    assert_eq!(out_st, FlashStatus::NotFound);
    if !err.is_null() {
        // SAFETY: `err` was allocated by `flash_plugin_oauth_sign_out`.
        unsafe { flash_error_free(err) };
        err = ptr::null_mut();
    }

    let base = b"http://127.0.0.1:9999";
    // SAFETY: `core`, `base`, and `err` are valid pointers.
    let hook_st =
        unsafe { flash_test_set_oauth_source(core, base.as_ptr(), base.len(), &raw mut err) };
    assert_eq!(hook_st, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: `core` was allocated by `flash_core_new`.
    unsafe { flash_core_free(core) };
}
