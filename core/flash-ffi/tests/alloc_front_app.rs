//! Zero-allocation test for `flash_front_app_set` across the C bridge.
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use std::ptr;

use alloc_support::{ROLE_CALLER, SERIAL, by_role, since, watched};
use common::Plain;
use flash_ffi::{FlashStatus, flash_front_app_set};

#[test]
fn setting_front_app_allocates_nothing() {
    let _serial = SERIAL.lock().unwrap();
    let plain = Plain::new("alloc-front-app");
    let core = plain.0;
    let known = b"com.apple.finder";
    let unknown = b"com.example.other";

    // Warm up panic hook installation once.
    let mut err = ptr::null_mut();
    // SAFETY: valid core handle and byte slice.
    let status = unsafe { flash_front_app_set(core, known.as_ptr(), known.len(), &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Only this thread counts: the core's own threads may still be starting.
    let before = by_role();
    watched(|| {
        for _ in 0..100 {
            // SAFETY: valid core handle and byte slices.
            unsafe {
                assert_eq!(
                    flash_front_app_set(core, known.as_ptr(), known.len(), &raw mut err),
                    FlashStatus::Ok
                );
                assert_eq!(
                    flash_front_app_set(core, unknown.as_ptr(), unknown.len(), &raw mut err),
                    FlashStatus::Ok
                );
                assert_eq!(
                    flash_front_app_set(core, ptr::null(), 0, &raw mut err),
                    FlashStatus::Ok
                );
            }
        }
    });
    assert_eq!(since(before)[usize::from(ROLE_CALLER)], 0);
}
