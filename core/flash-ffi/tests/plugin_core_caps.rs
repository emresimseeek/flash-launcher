//! C ABI integration tests for M3 (`FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS`,
//! `flash_plugin_env_set`, `flash_plugin_host_reply`, `FlashEventKind::PluginHostCall`, and
//! `permissions.system` review lines).
use crate::common;

use std::path::Path;
use std::ptr;

use common::{config, take_error, temp_dir};
use flash_ffi::{
    FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS, FlashCore, FlashPluginEnv, FlashPluginHostReplyStatus,
    FlashStatus, FlashStr, flash_core_free, flash_core_new, flash_list_free, flash_plugin_env_set,
    flash_plugin_host_reply, flash_plugin_review,
};

fn str_of(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn new_caps_core(dir: &Path) -> *mut FlashCore {
    let path = dir.to_string_lossy().into_owned();
    let mut cfg = config(&path, None, ptr::null_mut());
    cfg.flags2 = FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg` and local out pointers are valid for the duration of the call.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{:?}", take_error(err));
    core
}

#[test]
fn plugin_env_set_and_host_reply_roundtrip_over_c_abi() {
    let dir = temp_dir("plugin-core-caps-abi");
    let core = new_caps_core(&dir);

    let env = FlashPluginEnv {
        struct_size: u32::try_from(size_of::<FlashPluginEnv>()).unwrap(),
        reserved: 0,
        theme: str_of("light"),
        locale: str_of("tr-TR"),
        timezone: str_of("Europe/Istanbul"),
        hour_cycle: str_of("24h"),
    };
    let mut err = ptr::null_mut();
    // SAFETY: `core` and `&env` are valid for the call.
    let status = unsafe { flash_plugin_env_set(core, &raw const env, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{:?}", take_error(err));

    // Replying to an unknown/stale req_id is a safe idempotent no-op (never crashes or errors).
    let payload = b"{}";
    // SAFETY: `core` and `payload` are valid for the call.
    let status = unsafe {
        flash_plugin_host_reply(
            core,
            999_999,
            FlashPluginHostReplyStatus::Ok as u32,
            payload.as_ptr(),
            payload.len(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok, "{:?}", take_error(err));

    // Invalid status code is rejected cleanly.
    // SAFETY: `core` and `payload` are valid for the call.
    let status = unsafe {
        flash_plugin_host_reply(core, 1, 99, payload.as_ptr(), payload.len(), &raw mut err)
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    let _ = take_error(err);

    // SAFETY: `core` was created by `flash_core_new`.
    unsafe { flash_core_free(core) };
}

#[test]
fn system_permissions_surface_in_plugin_review_lines() {
    let dir = temp_dir("plugin-system-review");
    let src_dir = temp_dir("plugin-system-review-src");
    let plugin_dir = src_dir.join("sys-demo");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("plugin.json"),
        r#"{
  "id": "demo/sys",
  "name": "Sys Demo",
  "version": "1.0.0",
  "author": "Tester",
  "api": "1.0",
  "keyword": "sy",
  "runtime": "node",
  "main": "main.mjs",
  "permissions": {
    "system": ["apps", "clipboard", "trash"]
  }
}"#,
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();

    let core = new_caps_core(&dir);
    let mut err = ptr::null_mut();
    let folder_str = plugin_dir.to_string_lossy().into_owned();
    let mut review_block = ptr::null_mut();
    // SAFETY: `core`, `folder_str`, and local out pointers are valid for the call.
    let status = unsafe {
        flash_plugin_review(
            core,
            folder_str.as_ptr(),
            folder_str.len(),
            &raw mut review_block,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok, "{:?}", take_error(err));
    assert!(!review_block.is_null());
    // SAFETY: `review_block` was returned by `flash_plugin_review`.
    let header = unsafe { *review_block };
    assert!(
        header.item_count >= 4,
        "expected review lines for system permissions, got {}",
        header.item_count
    );
    // SAFETY: `review_block` and `core` were allocated by the bridge.
    unsafe {
        flash_list_free(review_block);
        flash_core_free(core);
    }
}
