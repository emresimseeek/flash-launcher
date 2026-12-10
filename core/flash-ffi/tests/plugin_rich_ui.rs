//! C ABI integration tests for M6a (`FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI`,
//! `flash_plugin_row_detail`, `flash_activate_plugin_action`, `FlashSearchRequest` V5
//! `filter`/`cursor`, `FlashRowActionRecordV3`, and `FlashEventKind::PluginToast`).
use crate::common;

use std::ptr;

use common::config;
use flash_ffi::{
    FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI, FlashAction, FlashCore, FlashError, FlashListHeader,
    FlashPluginToastEvent, FlashRowActionRecordV3, FlashScope, FlashSearchRequest, FlashStatus,
    FlashStr, flash_activate_plugin_action, flash_core_free, flash_core_new, flash_error_free,
    flash_plugin_row_detail, flash_search,
};

#[test]
fn plugin_rich_ui_config_flag_and_exports_validate_inputs() {
    assert_eq!(FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI, 512);
    assert_eq!(size_of::<FlashRowActionRecordV3>(), 96);
    assert_eq!(size_of::<FlashPluginToastEvent>(), 96);
    assert_eq!(size_of::<FlashSearchRequest>(), 112);

    let dir = flash_testkit::Scratch::new("ffi", "m6a_plugin_rich_ui");
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let data_str = data_dir.to_string_lossy().into_owned();
    let mut cfg = config(&data_str, None, ptr::null_mut());
    cfg.flags2 = FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI;
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and output pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!core.is_null());

    // Missing query/block for row detail -> NotFound, *out_list stays NULL.
    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid live core and output pointers.
    let detail_st =
        unsafe { flash_plugin_row_detail(core, 99, 99, 0, &raw mut list, &raw mut err) };
    assert_eq!(detail_st, FlashStatus::NotFound);
    assert!(list.is_null());
    // SAFETY: error pointer returned by call.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // Missing query/block for activate_plugin_action -> NotFound, *out_action stays NONE.
    let mut action = FlashAction {
        kind: 99,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: valid live core and output pointers.
    let act_st =
        unsafe { flash_activate_plugin_action(core, 99, 99, 0, 9, &raw mut action, &raw mut err) };
    assert_eq!(act_st, FlashStatus::NotFound);
    assert_eq!(action.kind, 0);
    // SAFETY: error pointer returned by call.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // V5 search request with PluginPage scope + filter + cursor is accepted (missing plugin yields empty block).
    let pid = b"acme/missing";
    let flt = b"open";
    let cur = b"page2";
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        scope: FlashScope::PluginPage as u32,
        limit: 20,
        offset: 0,
        plugin: FlashStr {
            ptr: pid.as_ptr(),
            len: pid.len(),
        },
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: flt.as_ptr(),
            len: flt.len(),
        },
        cursor: FlashStr {
            ptr: cur.as_ptr(),
            len: cur.len(),
        },
    };
    let mut query_no = 0_u64;
    // SAFETY: valid live core and V5 request.
    let search_st = unsafe { flash_search(core, &raw const req, &raw mut query_no, &raw mut err) };
    assert_eq!(search_st, FlashStatus::Ok);
    assert!(query_no >= 1);

    // SAFETY: valid live core freed once.
    unsafe { flash_core_free(core) };
}
