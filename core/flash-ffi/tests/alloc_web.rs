//! Allocation tests for warm `flash_web_check` (zero allocations) and `flash_web_actions`
//! (bounded, small allocations) across the C ABI.
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use std::ptr;

use alloc_support::{SERIAL, allocs_of, watched};
use flash_ffi::{
    FLASH_CONFIG_FLAG_WEB_PANEL, FLASH_WEB_STATE_CAN_GO_BACK, FLASH_WEB_STATE_CAN_GO_FORWARD,
    FLASH_WEB_STATE_LOADING, FlashListHeader, FlashStatus, FlashWebCheck, FlashWebTarget,
    flash_core_free, flash_core_new, flash_list_free, flash_web_actions, flash_web_check,
};

fn zeroed_check() -> FlashWebCheck {
    FlashWebCheck {
        struct_size: 0,
        target: 0,
        flags: 0,
        host_offset: 0,
        host_len: 0,
        keep_ms: 0,
    }
}

#[test]
fn web_check_allocates_nothing_and_actions_stay_bounded() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-web");
    let dir_str = dir.to_str().unwrap();
    let mut cfg = common::config(dir_str, None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_WEB_PANEL;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    let https_url = "https://docs.example.com/guide?q=rust";
    let local_url = "http://localhost:8080/app";
    let refused_url = "javascript:alert(1)";
    let out_size = u32::try_from(size_of::<FlashWebCheck>()).unwrap();
    let mut out = zeroed_check();

    let https_allocs = allocs_of(|| {
        watched(|| {
            // SAFETY: live core, valid UTF-8 URL slice, and stack `FlashWebCheck`.
            let s = unsafe {
                flash_web_check(
                    core,
                    https_url.as_ptr(),
                    https_url.len(),
                    &raw mut out,
                    out_size,
                    &raw mut err,
                )
            };
            assert_eq!(s, FlashStatus::Ok);
            assert_eq!(out.target, FlashWebTarget::Panel as u32);
        });
    });
    assert_eq!(https_allocs, 0, "warm flash_web_check must not allocate");

    let local_allocs = allocs_of(|| {
        watched(|| {
            // SAFETY: live core, valid UTF-8 URL slice, and stack `FlashWebCheck`.
            let s = unsafe {
                flash_web_check(
                    core,
                    local_url.as_ptr(),
                    local_url.len(),
                    &raw mut out,
                    out_size,
                    &raw mut err,
                )
            };
            assert_eq!(s, FlashStatus::Ok);
            assert_eq!(out.target, FlashWebTarget::Panel as u32);
        });
    });
    assert_eq!(
        local_allocs, 0,
        "warm flash_web_check for localhost must not allocate"
    );

    let refused_allocs = allocs_of(|| {
        watched(|| {
            // SAFETY: live core, valid UTF-8 URL slice, and stack `FlashWebCheck`.
            let s = unsafe {
                flash_web_check(
                    core,
                    refused_url.as_ptr(),
                    refused_url.len(),
                    &raw mut out,
                    out_size,
                    &raw mut err,
                )
            };
            assert_eq!(s, FlashStatus::Ok);
            assert_eq!(out.target, FlashWebTarget::Refused as u32);
        });
    });
    assert_eq!(
        refused_allocs, 0,
        "warm flash_web_check for refused scheme must not allocate"
    );

    let measure_actions = |state: u32| {
        allocs_of(|| {
            watched(|| {
                let mut list: *mut FlashListHeader = ptr::null_mut();
                let mut call_err = ptr::null_mut();
                // SAFETY: live core and valid out pointers.
                let s = unsafe { flash_web_actions(core, state, &raw mut list, &raw mut call_err) };
                assert_eq!(s, FlashStatus::Ok);
                assert!(!list.is_null());
                // SAFETY: list returned by `flash_web_actions`.
                unsafe { flash_list_free(list) };
            });
        })
    };

    let idle_allocs = measure_actions(0);
    let active_allocs = measure_actions(
        FLASH_WEB_STATE_CAN_GO_BACK | FLASH_WEB_STATE_CAN_GO_FORWARD | FLASH_WEB_STATE_LOADING,
    );
    assert!(
        idle_allocs <= 16,
        "warm flash_web_actions(0) exceeded bounded allocation budget: {idle_allocs}"
    );
    assert!(
        active_allocs <= 16,
        "warm flash_web_actions(all) exceeded bounded allocation budget: {active_allocs}"
    );
    assert!(
        idle_allocs.abs_diff(active_allocs) <= 4,
        "flash_web_actions allocations drifted unexpectedly across states: idle={idle_allocs} active={active_allocs}"
    );

    // SAFETY: live core freed once.
    unsafe { flash_core_free(core) };
}
