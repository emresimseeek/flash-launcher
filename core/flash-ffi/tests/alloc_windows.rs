//! Zero-allocation test for warm `flash_window_place` calls across the C bridge.
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use std::ptr;
use std::sync::atomic::Ordering;

use alloc_support::{ALLOCS, SERIAL};
use common::{Plain, fs};
use flash_ffi::{
    FlashStatus, FlashWindowPlacement, FlashWindowRect, FlashWindowRequest, FlashWindowScreen,
    flash_window_place,
};

#[test]
fn placing_allocates_nothing() {
    let _serial = SERIAL.lock().unwrap();
    let plain = Plain::new("alloc-win-place");
    let core = plain.0;
    let screen = FlashWindowScreen {
        frame: FlashWindowRect {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        },
        visible: FlashWindowRect {
            x: 0.0,
            y: 25.0,
            width: 1440.0,
            height: 875.0,
        },
        scale: 1.0,
    };
    let req = FlashWindowRequest {
        struct_size: u32::try_from(size_of::<FlashWindowRequest>()).unwrap(),
        screen_count: 1,
        screens: &raw const screen,
        window: FlashWindowRect {
            x: 100.0,
            y: 100.0,
            width: 500.0,
            height: 400.0,
        },
        window_token: 1,
        command: fs("left_half"),
        layout_id: 0,
        entry: 0,
        reserved: 0,
    };
    let mut out = FlashWindowPlacement {
        struct_size: 0,
        screen: 0,
        frame: FlashWindowRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        flags: 0,
        reserved: 0,
    };
    let out_size = u32::try_from(size_of::<FlashWindowPlacement>()).unwrap();
    // Warm up once before measuring.
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and all pointers reference stack locals.
    let warm =
        unsafe { flash_window_place(core, &raw const req, &raw mut out, out_size, &raw mut err) };
    assert_eq!(warm, FlashStatus::Ok);

    let before = ALLOCS.load(Ordering::Relaxed);
    for token in 1..=80_u64 {
        let mut r = req;
        r.window_token = token;
        // SAFETY: `core` is live and all pointers reference stack locals.
        let status =
            unsafe { flash_window_place(core, &raw const r, &raw mut out, out_size, &raw mut err) };
        assert_eq!(status, FlashStatus::Ok);
    }
    let after = ALLOCS.load(Ordering::Relaxed);
    assert_eq!(
        after - before,
        0,
        "warm flash_window_place must allocate nothing"
    );
}
