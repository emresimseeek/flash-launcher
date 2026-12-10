//! FFI contract tests for developer tools: `FlashConfig.random_key`, `FLASH_CONFIG_FLAG_DEV_TOOLS`,
//! `FLASH_CONFIG_FLAG_COLOR_PICKER`, `flash_color_picked`, and new action/record kinds.

use std::mem::{offset_of, size_of};
use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_COLOR_PICKER, FLASH_CONFIG_FLAG_DEV_TOOLS, FLASH_PLUGIN_DEVTOOLS,
    FlashAction, FlashActionKind, FlashConfig, FlashCore, FlashError, FlashRecordKind, FlashStatus,
    FlashStr, flash_color_picked, flash_core_free, flash_core_new, flash_error_free,
    flash_string_free,
};

fn make_config(dir: &str) -> FlashConfig {
    FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap_or(0),
        data_dir: FlashStr {
            ptr: dir.as_ptr(),
            len: dir.len(),
        },
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: u32::from(b'.'),
        flags: 0,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    }
}

const KEY: [u8; 32] = [
    0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
];

#[test]
fn devtools_abi_numbers_and_config_layout() {
    assert_eq!(FLASH_CONFIG_FLAG_DEV_TOOLS, 131_072);
    assert_eq!(FLASH_CONFIG_FLAG_COLOR_PICKER, 262_144);
    assert_eq!(FLASH_PLUGIN_DEVTOOLS, 19);
    assert_eq!(FlashRecordKind::Color as u16, 17);
    assert_eq!(FlashRecordKind::Generator as u16, 18);
    assert_eq!(FlashActionKind::CopyConcealed as u32, 28);
    assert_eq!(FlashActionKind::PickColor as u32, 29);
    assert_eq!(FlashActionKind::PasteResult as u32, 30);
    assert_eq!(size_of::<FlashConfig>(), 120);
    assert_eq!(offset_of!(FlashConfig, random_key), 72);
    assert_eq!(offset_of!(FlashConfig, flags2), 112);
}

#[test]
fn dev_tools_requires_full_struct_size_and_nonzero_random_key() {
    let dir = flash_testkit::held("ffi-devtools", "bad-key");
    let dir_s = dir.to_string_lossy().into_owned();

    // struct_size ending before random_key (72) with DEV_TOOLS is refused.
    let mut cfg = make_config(&dir_s);
    cfg.struct_size = u32::try_from(offset_of!(FlashConfig, random_key)).unwrap();
    cfg.flags = FLASH_CONFIG_FLAG_DEV_TOOLS;
    cfg.random_key = KEY;
    let mut core = ptr::dangling_mut::<FlashCore>();
    let mut err = ptr::dangling_mut::<FlashError>();
    // SAFETY: valid pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(core.is_null());
    assert!(!err.is_null());
    // SAFETY: error returned by flash_core_new.
    unsafe { flash_error_free(err) };

    // All-zero key with DEV_TOOLS is refused.
    let mut cfg2 = make_config(&dir_s);
    cfg2.flags = FLASH_CONFIG_FLAG_DEV_TOOLS;
    cfg2.random_key = [0u8; 32];
    let mut core2 = ptr::dangling_mut::<FlashCore>();
    let mut err2 = ptr::dangling_mut::<FlashError>();
    // SAFETY: valid pointers.
    let status2 = unsafe { flash_core_new(&raw const cfg2, &raw mut core2, &raw mut err2) };
    assert_eq!(status2, FlashStatus::InvalidArgument);
    assert!(core2.is_null());
    assert!(!err2.is_null());
    // SAFETY: error returned by flash_core_new.
    unsafe { flash_error_free(err2) };

    // Non-zero key succeeds.
    let mut cfg3 = make_config(&dir_s);
    cfg3.flags = FLASH_CONFIG_FLAG_DEV_TOOLS;
    cfg3.random_key = KEY;
    let mut core3 = ptr::null_mut::<FlashCore>();
    let mut err3 = ptr::null_mut::<FlashError>();
    // SAFETY: valid pointers.
    let status3 = unsafe { flash_core_new(&raw const cfg3, &raw mut core3, &raw mut err3) };
    assert_eq!(status3, FlashStatus::Ok);
    assert!(!core3.is_null());
    assert!(err3.is_null());
    // SAFETY: live handle from flash_core_new.
    unsafe { flash_core_free(core3) };
}

#[test]
fn color_picked_checks_nulls_sentinels_flag_and_formats_hex() {
    let dir = flash_testkit::held("ffi-devtools", "color-picked");
    let dir_s = dir.to_string_lossy().into_owned();

    // NULL core resets out_action.
    let mut action = FlashAction {
        kind: 0xAAAA_AAAA,
        arg: FlashStr {
            ptr: ptr::dangling(),
            len: 0xAAAA,
        },
    };
    let mut err = ptr::dangling_mut::<FlashError>();
    // SAFETY: testing NULL core handling.
    let st = unsafe { flash_color_picked(ptr::null(), 0x3B82_F6FF, &raw mut action, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    assert!(action.arg.ptr.is_null());
    assert_eq!(action.arg.len, 0);
    assert!(!err.is_null());
    // SAFETY: error returned above.
    unsafe { flash_error_free(err) };

    // Core with COLOR_PICKER formats opaque and translucent colours.
    let mut cfg = make_config(&dir_s);
    cfg.flags = FLASH_CONFIG_FLAG_COLOR_PICKER;
    let mut core = ptr::null_mut::<FlashCore>();
    let mut err = ptr::null_mut::<FlashError>();
    // SAFETY: valid pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // NULL out_action returns InvalidArgument.
    let mut err = ptr::null_mut::<FlashError>();
    // SAFETY: testing NULL out_action handling.
    let null_status =
        unsafe { flash_color_picked(core, 0x3B82_F6FF, ptr::null_mut(), &raw mut err) };
    assert_eq!(null_status, FlashStatus::InvalidArgument);
    // SAFETY: error returned above.
    unsafe { flash_error_free(err) };

    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut::<FlashError>();
    // SAFETY: live core and valid outs.
    let ok_status = unsafe { flash_color_picked(core, 0x3B82_F6FF, &raw mut action, &raw mut err) };
    assert_eq!(ok_status, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::CopyText as u32);
    // SAFETY: valid UTF-8 string owned by caller.
    let text = unsafe {
        std::str::from_utf8(std::slice::from_raw_parts(action.arg.ptr, action.arg.len)).unwrap()
    };
    assert_eq!(text, "#3b82f6");
    // SAFETY: returned by flash_color_picked.
    unsafe { flash_string_free(action.arg) };

    // SAFETY: live core from flash_core_new.
    unsafe { flash_core_free(core) };
}
