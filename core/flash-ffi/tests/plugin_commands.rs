//! C ABI integration tests for M5 (`FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS`,
//! `flash_plugin_command_run`).
use crate::common;

use std::ptr;

use common::config;
use flash_ffi::{
    FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS, FlashAction, FlashActionKind, FlashCore, FlashError,
    FlashStatus, FlashStr, flash_core_free, flash_core_new, flash_error_free,
    flash_plugin_command_run, flash_plugin_install, flash_string_free,
};

const DEMO_MANIFEST: &str = r#"{
  "id": "acme/demo",
  "name": "Demo",
  "version": "1.0.0",
  "description": "Demo plugin",
  "author": "Acme",
  "api": "1.0",
  "runtime": "node",
  "main": "main.mjs",
  "commands": [
    {
      "id": "search",
      "title": "Search Demo",
      "mode": "view",
      "arguments": [
        { "name": "q", "placeholder": "Query", "required": true }
      ]
    }
  ]
}"#;

#[test]
fn plugin_command_run_validates_inputs_and_opens_declared_view_command() {
    assert_eq!(FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS, 256);

    let dir = flash_testkit::Scratch::new("ffi", "m5_plugin_commands");
    let data_dir = dir.path().join("data");
    let plugin_dir = dir.path().join("demo-plugin");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();
    std::fs::write(plugin_dir.join("plugin.json"), DEMO_MANIFEST).unwrap();

    let data_str = data_dir.to_string_lossy().into_owned();
    let plugin_str = plugin_dir.to_string_lossy().into_owned();
    let mut cfg = config(&data_str, None, ptr::null_mut());
    cfg.flags2 = FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS;
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!core.is_null());

    // SAFETY: valid live core and UTF-8 folder path.
    let install_status =
        unsafe { flash_plugin_install(core, plugin_str.as_ptr(), plugin_str.len(), &raw mut err) };
    assert_eq!(install_status, FlashStatus::Ok);

    // Too many args (> 3) -> InvalidArgument.
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let pid = "acme/demo";
    let cmd = "search";
    // SAFETY: valid core and UTF-8 slices; count > 3 rejected before reading args pointer.
    let too_many = unsafe {
        flash_plugin_command_run(
            core,
            pid.as_ptr(),
            pid.len(),
            cmd.as_ptr(),
            cmd.len(),
            ptr::null(),
            4,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(too_many, FlashStatus::InvalidArgument);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    if !err.is_null() {
        // SAFETY: err allocated by FFI.
        unsafe { flash_error_free(err) };
        err = ptr::null_mut();
    }

    // Valid call with required argument succeeds with OpenPlugin("acme/demo#search\n").
    let arg_val = "hello";
    let raw_args = [FlashStr {
        ptr: arg_val.as_ptr(),
        len: arg_val.len(),
    }];
    // SAFETY: valid core, slices, and 1-element FlashStr array.
    let ok = unsafe {
        flash_plugin_command_run(
            core,
            pid.as_ptr(),
            pid.len(),
            cmd.as_ptr(),
            cmd.len(),
            raw_args.as_ptr(),
            raw_args.len(),
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(ok, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::OpenPlugin as u32);
    // SAFETY: action.arg returned by flash_plugin_command_run is valid UTF-8.
    let bytes = unsafe { std::slice::from_raw_parts(action.arg.ptr, action.arg.len) };
    assert_eq!(std::str::from_utf8(bytes).unwrap(), "acme/demo#search\n");
    // SAFETY: caller owns action.arg and frees with flash_string_free.
    unsafe { flash_string_free(action.arg) };

    // SAFETY: valid core pointer.
    unsafe { flash_core_free(core) };
}
