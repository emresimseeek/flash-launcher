//! C ABI tests for `flash_locale_set`.
use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use flash_ffi::{
    FLASH_HOUR_CYCLE_12, FLASH_HOUR_CYCLE_24, FLASH_HOUR_CYCLE_UNKNOWN, FLASH_LOCALE_V1_SIZE,
    FlashError, FlashEventKind, FlashLocale, FlashResultHeader, FlashStatus, FlashStr,
    flash_core_free, flash_core_new, flash_error_free, flash_locale_set, flash_results_free,
    flash_test_fire_event,
};

fn sentinel_err() -> *mut FlashError {
    ptr::without_provenance_mut(0xAAAA_AAAA)
}

fn str_of(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn make_locale(hour_cycle: u32, tz: &str) -> FlashLocale {
    FlashLocale {
        struct_size: FLASH_LOCALE_V1_SIZE,
        hour_cycle,
        time_zone: str_of(tz),
        currency: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    }
}

fn assert_set_status(
    core: *const flash_ffi::FlashCore,
    locale: *const FlashLocale,
    expected: FlashStatus,
) {
    let mut err = sentinel_err();
    // SAFETY: caller passes pointers matching the tested contract.
    let status = unsafe { flash_locale_set(core, locale, &raw mut err) };
    assert_eq!(status, expected);
    if expected == FlashStatus::Ok {
        assert!(err.is_null());
    } else {
        assert!(!err.is_null());
        // SAFETY: error came from library.
        unsafe { flash_error_free(err) };
    }
}

unsafe extern "C" fn collect_events(ctx: *mut c_void, kind: u32, _payload: *const c_void) {
    // SAFETY: `ctx` is an owned `mpsc::Sender<u32>` alive until after `flash_core_free`.
    let tx = unsafe { &*ctx.cast::<mpsc::Sender<u32>>() };
    let _ = tx.send(kind);
}

#[test]
fn locale_set_validates_args_and_resets_out_err() {
    let dir = flash_testkit::Scratch::new("ffi-locale", "args");
    let dir_str = dir.path().to_str().expect("utf8 scratch path");
    let cfg = common::config(dir_str, None, ptr::null_mut());
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    let valid = make_locale(FLASH_HOUR_CYCLE_24, "Europe/Istanbul");
    assert_set_status(ptr::null(), &raw const valid, FlashStatus::InvalidArgument);
    assert_set_status(core, ptr::null(), FlashStatus::InvalidArgument);

    let mut too_small = valid;
    too_small.struct_size = FLASH_LOCALE_V1_SIZE - 4;
    assert_set_status(core, &raw const too_small, FlashStatus::InvalidArgument);

    let bad_cycle = make_locale(13, "Europe/Istanbul");
    assert_set_status(core, &raw const bad_cycle, FlashStatus::InvalidArgument);

    let long_tz = "a".repeat(65);
    let over_limit = make_locale(FLASH_HOUR_CYCLE_24, &long_tz);
    assert_set_status(core, &raw const over_limit, FlashStatus::InvalidArgument);

    let bad_bytes = [0xFF_u8, 0xFE];
    let bad_utf8 = FlashLocale {
        struct_size: FLASH_LOCALE_V1_SIZE,
        hour_cycle: FLASH_HOUR_CYCLE_24,
        time_zone: FlashStr {
            ptr: bad_bytes.as_ptr(),
            len: bad_bytes.len(),
        },
        currency: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    assert_set_status(core, &raw const bad_utf8, FlashStatus::InvalidArgument);

    let unknown_tz = make_locale(FLASH_HOUR_CYCLE_12, "Mars/Olympus_Mons");
    assert_set_status(core, &raw const unknown_tz, FlashStatus::Ok);

    let empty_tz = make_locale(FLASH_HOUR_CYCLE_UNKNOWN, "");
    assert_set_status(core, &raw const empty_tz, FlashStatus::Ok);

    // SAFETY: live core freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn locale_set_marks_results_stale_only_on_change() {
    let dir = flash_testkit::Scratch::new("ffi-locale", "stale");
    let dir_str = dir.path().to_str().expect("utf8 scratch path");
    let (tx, rx) = mpsc::channel::<u32>();
    let ctx = Box::into_raw(Box::new(tx)).cast::<c_void>();
    let cfg = common::config(dir_str, Some(collect_events), ctx);
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // First change triggers ResultsStale.
    let loc = make_locale(FLASH_HOUR_CYCLE_24, "Europe/Istanbul");
    assert_set_status(core, &raw const loc, FlashStatus::Ok);
    let mut saw_stale = false;
    while let Ok(kind) = rx.recv_timeout(Duration::from_millis(500)) {
        if kind == FlashEventKind::ResultsStale as u32 {
            saw_stale = true;
            break;
        }
    }
    assert!(saw_stale, "expected ResultsStale after locale change");

    // Repeat with the same values produces no ResultsStale.
    assert_set_status(core, &raw const loc, FlashStatus::Ok);
    let mut stale_on_repeat = false;
    while let Ok(kind) = rx.recv_timeout(Duration::from_millis(100)) {
        if kind == FlashEventKind::ResultsStale as u32 {
            stale_on_repeat = true;
            break;
        }
    }
    assert!(!stale_on_repeat, "repeat locale_set must not mark stale");

    // SAFETY: live core freed once before dropping callback ctx.
    unsafe { flash_core_free(core) };
    // SAFETY: core is stopped; reclaim ctx box.
    drop(unsafe { Box::from_raw(ctx.cast::<mpsc::Sender<u32>>()) });
}

fn call_locale_raw(core: *const flash_ffi::FlashCore) -> FlashStatus {
    let loc = make_locale(FLASH_HOUR_CYCLE_24, "Asia/Tokyo");
    let mut err = sentinel_err();
    // SAFETY: valid core and locale pointers for the tested contract.
    let status = unsafe { flash_locale_set(core, &raw const loc, &raw mut err) };
    if status == FlashStatus::Ok {
        assert!(err.is_null());
    } else {
        assert!(!err.is_null());
        // SAFETY: error came from library.
        unsafe { flash_error_free(err) };
    }
    status
}

unsafe extern "C" fn locale_in_callback(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until after `flash_core_free`.
    let probe = unsafe { &*ctx.cast::<common::CallbackProbe>() };
    if kind != FlashEventKind::Results as u32 {
        return;
    }
    let mut statuses = probe
        .statuses
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if statuses.is_empty() {
        statuses.push(call_locale_raw(
            probe.core.load(Ordering::SeqCst).cast_const(),
        ));
    }
    if !payload.is_null() {
        // SAFETY: a RESULTS payload is owned by the callback and freed once.
        unsafe { flash_results_free(payload.cast::<FlashResultHeader>().cast_mut()) };
    }
}

#[test]
fn locale_set_inside_event_callback_works() {
    let dir = flash_testkit::Scratch::new("ffi-locale", "callback");
    let dir_str = dir.path().to_str().expect("utf8 scratch path");
    let probe = common::CallbackProbe::new();
    let cfg = common::config(
        dir_str,
        Some(locale_in_callback),
        (&raw const *probe).cast_mut().cast(),
    );
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    let deadline = Instant::now() + common::WAIT;
    while probe.statuses.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: freed once after the callback ran.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.statuses.lock().unwrap(), [FlashStatus::Ok]);
}

unsafe extern "C" fn locale_while_freed(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until after `flash_core_free`.
    let probe = unsafe { &*ctx.cast::<common::FreeProbe<Vec<FlashStatus>>>() };
    if kind != FlashEventKind::Results as u32 {
        return;
    }
    if !payload.is_null() {
        // SAFETY: a RESULTS payload is owned by the callback and freed once.
        unsafe { flash_results_free(payload.cast::<FlashResultHeader>().cast_mut()) };
    }
    if !probe
        .observed
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
    {
        return;
    }
    probe.wait_until_freeing();
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let status = common::wait_until_cancelled(|| call_locale_raw(core));
    probe
        .observed
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(status);
}

#[test]
fn locale_set_after_free_started_is_cancelled() {
    let dir = flash_testkit::Scratch::new("ffi-locale", "cancelled");
    let dir_str = dir.path().to_str().expect("utf8 scratch path");
    let probe = common::FreeProbe::new(Vec::<FlashStatus>::new());
    let cfg = common::config(
        dir_str,
        Some(locale_while_freed),
        (&raw const *probe).cast_mut().cast(),
    );
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback calls `flash_locale_set` while this waits for it.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.observed.lock().unwrap(), [FlashStatus::Cancelled]);
}
