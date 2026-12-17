//! C ABI contract tests for Flash Agents exports (`flash_agents_state_json`,
//! `flash_agents_command_json`, `FLASH_CONFIG_FLAG2_AGENTS`, and `FLASH_EVENT_KIND_AGENTS_CHANGED`).

use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG2_AGENTS, FlashConfig, FlashCore, FlashError, FlashEventKind, FlashStatus,
    FlashStr, flash_agents_command_json, flash_agents_state_json, flash_core_free, flash_core_new,
    flash_error_free, flash_string_free,
};

use crate::common::{flash_str, temp_dir};

fn str_of(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

/// SAFETY: `out` must have been allocated by a `flash-ffi` export returning an owned `FlashStr`.
unsafe fn take_owned_str(out: FlashStr) -> String {
    let s = flash_str(out);
    // SAFETY: caller guarantees `out` must be freed with `flash_string_free`.
    unsafe { flash_string_free(out) };
    s
}

#[test]
fn agents_state_and_command_roundtrip_over_c_abi() {
    let dir = temp_dir("ffi-agents");
    let data = dir.join("data");
    let data_s = data.to_string_lossy().into_owned();
    let cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap(),
        data_dir: str_of(&data_s),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: 0,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: FLASH_CONFIG_FLAG2_AGENTS,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();

    // SAFETY: valid config and output pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!core.is_null());

    // Verify NULL argument rejection resets out_json cleanly.
    let mut out = FlashStr {
        ptr: ptr::dangling(),
        len: 99,
    };
    // SAFETY: intentional NULL handle to check boundary validation.
    let bad = unsafe { flash_agents_state_json(ptr::null(), &raw mut out, &raw mut err) };
    assert_eq!(bad, FlashStatus::InvalidArgument);
    assert_eq!(out.len, 0);
    // SAFETY: err was allocated by flash-ffi.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // Read initial redacted state snapshot.
    // SAFETY: live core and valid output pointers.
    let ok_state = unsafe { flash_agents_state_json(core, &raw mut out, &raw mut err) };
    assert_eq!(ok_state, FlashStatus::Ok);
    // SAFETY: out was allocated by flash_agents_state_json.
    let state_json = unsafe { take_owned_str(out) };
    assert!(state_json.contains("\"presence\""));
    assert!(state_json.contains("\"scheduler_running\":false"));

    // Run driver_status command over C ABI.
    let cmd_str = r#"{"op":"driver_status"}"#;
    // SAFETY: live core, valid UTF-8 command slice, and valid output pointers.
    let ok_cmd =
        unsafe { flash_agents_command_json(core, str_of(cmd_str), &raw mut out, &raw mut err) };
    assert_eq!(ok_cmd, FlashStatus::Ok);
    // SAFETY: out was allocated by flash_agents_command_json.
    let cmd_reply = unsafe { take_owned_str(out) };
    assert!(cmd_reply.contains("\"native\""));
    assert_eq!(FlashEventKind::AgentsChanged as u32, 32);

    // SAFETY: live core freed once.
    unsafe { flash_core_free(core) };
}
