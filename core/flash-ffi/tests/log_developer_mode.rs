//! `core.developer_mode` switches the process-wide log level live. Its own binary,
//! because the log subscriber is one per process.
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use std::ptr;

use common::{log_init, log_line, new_core, temp_dir, wait_for_logs};
use flash_ffi::{FlashStatus, flash_core_free, flash_setting_set};

const WARN: u32 = flash_ffi::FlashLogLevel::Warn as u32;
const DEBUG: u32 = flash_ffi::FlashLogLevel::Debug as u32;
const CORE: u32 = flash_ffi::FlashLogSource::Core as u32;

fn set_mode(core: *const flash_ffi::FlashCore, on: bool) {
    let key = "core.developer_mode";
    let value = if on { "true" } else { "false" };
    // SAFETY: live core; both strings outlive the call; NULL out_err is allowed.
    let status = unsafe {
        flash_setting_set(
            core,
            key.as_ptr(),
            key.len(),
            value.as_ptr(),
            value.len(),
            ptr::null_mut(),
        )
    };
    assert_eq!(status, FlashStatus::Ok);
}

#[test]
fn developer_mode_turns_debug_lines_on_and_off() {
    let logs = temp_dir("devmode-logs");
    assert_eq!(log_init(logs.to_str().unwrap(), WARN), FlashStatus::Ok);
    let data = temp_dir("devmode-data");
    let core = new_core(data.to_str().unwrap(), None, ptr::null_mut());

    log_line(DEBUG, CORE, "probe hidden before");
    set_mode(core, true);
    log_line(DEBUG, CORE, "probe shown while on");
    log_line(WARN, CORE, "marker one");
    let text = wait_for_logs(&logs, |t| t.contains("marker one"));
    assert!(text.contains("probe shown while on"), "{text}");
    assert!(!text.contains("probe hidden before"), "{text}");

    set_mode(core, false);
    log_line(DEBUG, CORE, "probe hidden after");
    log_line(WARN, CORE, "marker two");
    let text = wait_for_logs(&logs, |t| t.contains("marker two"));
    assert!(!text.contains("probe hidden after"), "{text}");
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}
