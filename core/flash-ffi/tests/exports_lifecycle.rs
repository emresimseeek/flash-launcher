//! Lifecycle, version, callback, panic and free-race tests for the exported functions.

use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use common::{
    BAD_UTF8, WAIT, config, empty_str, flash_str, new_core, take_error, temp_dir, view,
    wait_until_cancelled,
};
use flash_ffi::{
    FlashConfig, FlashCore, FlashEventKind, FlashResultHeader, FlashStatus, FlashStr,
    flash_build_version, flash_core_free, flash_core_new, flash_error_free, flash_results_free,
    flash_test_dummy_results, flash_test_fire_event, flash_test_force_error,
    flash_test_force_panic, flash_version,
};

/// Window after `flash_core_free` returns during which any late callback fails immediately.
const POST_FREE_QUIET_WINDOW: Duration = Duration::from_millis(300);

fn version() -> (FlashStatus, u32) {
    let mut out = 0xAAAA_AAAA_u32;
    let mut err = ptr::null_mut();
    // SAFETY: both out-pointers are valid locals.
    let status = unsafe { flash_version(&raw mut out, &raw mut err) };
    assert!(err.is_null());
    (status, out)
}

fn build_version() -> (FlashStatus, String) {
    let mut out = empty_str();
    let mut err = ptr::null_mut();
    // SAFETY: both out-pointers are valid locals.
    let status = unsafe { flash_build_version(&raw mut out, &raw mut err) };
    assert!(err.is_null());
    (status, flash_str(out))
}

fn assert_quiet_after_free(counter: &AtomicUsize, right_after: usize) {
    let deadline = Instant::now() + POST_FREE_QUIET_WINDOW;
    while Instant::now() < deadline {
        assert_eq!(
            counter.load(Ordering::SeqCst),
            right_after,
            "a callback ran after flash_core_free returned"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

// The ABI version, not the crate version; that moved to flash_build_version.
#[test]
fn version_is_the_abi_version() {
    assert_eq!(version(), (FlashStatus::Ok, 1));
    assert_eq!(version().1, flash_ffi::FLASH_ABI_VERSION);
}

#[test]
fn build_version_is_the_crate_version() {
    assert_eq!(
        build_version(),
        (FlashStatus::Ok, env!("CARGO_PKG_VERSION").to_owned())
    );
}

#[test]
fn version_with_null_out_is_invalid() {
    let mut err = ptr::null_mut();
    // SAFETY: NULL out_abi is part of the contract; out_err is a valid local.
    let status = unsafe { flash_version(ptr::null_mut(), &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(take_error(err).0, 1);
    let mut err = ptr::null_mut();
    // SAFETY: as above, for the build version.
    let status = unsafe { flash_build_version(ptr::null_mut(), &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(take_error(err).0, 1);
}

fn core_new_status(
    cfg: *const FlashConfig,
    with_out: bool,
) -> (FlashStatus, (u32, String, String)) {
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err = ptr::null_mut();
    let out = if with_out {
        &raw mut core
    } else {
        ptr::null_mut()
    };
    // SAFETY: cfg is NULL or a valid local config; the out-pointers are NULL or valid locals.
    let status = unsafe { flash_core_new(cfg, out, &raw mut err) };
    // SAFETY: NULL or the core just created; freed once.
    unsafe { flash_core_free(core) };
    (status, take_error(err))
}

#[test]
fn core_new_rejects_bad_arguments() {
    let dir = temp_dir("bad-args");
    let dir = dir.to_str().unwrap();
    assert_eq!(
        core_new_status(ptr::null(), true).0,
        FlashStatus::InvalidArgument
    );
    let cfg = config(dir, None, ptr::null_mut());
    assert_eq!(
        core_new_status(&raw const cfg, false).0,
        FlashStatus::InvalidArgument
    );

    let mut zero = config(dir, None, ptr::null_mut());
    zero.struct_size = 0;
    assert_eq!(
        core_new_status(&raw const zero, true).0,
        FlashStatus::InvalidArgument
    );

    let mut cfg = config(dir, None, ptr::null_mut());
    cfg.data_dir = FlashStr {
        ptr: BAD_UTF8.as_ptr(),
        len: BAD_UTF8.len(),
    };
    let (status, (kind, message, _)) = core_new_status(&raw const cfg, true);
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(kind, 1);
    assert_ne!(message, "");

    let mut cfg = config(dir, None, ptr::null_mut());
    cfg.data_dir = FlashStr {
        ptr: ptr::null(),
        len: 3,
    };
    assert_eq!(
        core_new_status(&raw const cfg, true).0,
        FlashStatus::InvalidArgument
    );

    let mut cfg = config(dir, None, ptr::null_mut());
    cfg.data_dir = empty_str();
    assert_eq!(
        core_new_status(&raw const cfg, true).0,
        FlashStatus::InvalidArgument
    );
}

#[test]
fn core_new_accepts_a_bigger_struct_from_a_newer_app() {
    #[repr(C)]
    struct NewerConfig {
        v1: FlashConfig,
        appended: u64,
    }
    let dir = temp_dir("bigger");
    let mut newer = NewerConfig {
        v1: config(dir.to_str().unwrap(), None, ptr::null_mut()),
        appended: 7,
    };
    newer.v1.struct_size = u32::try_from(size_of::<NewerConfig>()).unwrap();
    let (status, _) = core_new_status((&raw const newer).cast::<FlashConfig>(), true);
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(newer.appended, 7);
    assert!(dir.is_dir());
}

#[test]
fn core_round_trip_without_callback_and_null_out_err() {
    let dir = temp_dir("round-trip");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    // Firing with no callback drops the event.
    // SAFETY: live core; NULL out_err is allowed.
    let status = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };

    // A failure with NULL out_err must not crash; the error object is freed internally.
    // SAFETY: NULL config and NULL out-pointers are all part of the contract.
    let status = unsafe { flash_core_new(ptr::null(), ptr::null_mut(), ptr::null_mut()) };
    assert_eq!(status, FlashStatus::InvalidArgument);
}

#[test]
fn out_err_is_null_after_success() {
    let mut out = 0_u32;
    let mut err = ptr::dangling_mut::<flash_ffi::FlashError>();
    // SAFETY: valid locals; a garbage *out_err must be overwritten, not read.
    let status = unsafe { flash_version(&raw mut out, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
}

#[test]
fn free_functions_accept_null() {
    // SAFETY: NULL is a documented no-op for all three.
    unsafe {
        flash_core_free(ptr::null_mut());
        flash_error_free(ptr::null_mut());
        flash_results_free(ptr::null_mut());
    }
}

#[test]
fn force_error_gives_every_kind() {
    for kind in 1..=11_u32 {
        let mut err = ptr::null_mut();
        // SAFETY: valid out_err local.
        let status = unsafe { flash_test_force_error(kind, &raw mut err) };
        assert_eq!(status as u32, kind);
        let (err_kind, message, _) = take_error(err);
        assert_eq!(err_kind, kind);
        assert_eq!(message, "forced error");
    }
    for bad in [0, 12] {
        let mut err = ptr::null_mut();
        // SAFETY: valid out_err local.
        let status = unsafe { flash_test_force_error(bad, &raw mut err) };
        assert_eq!(status, FlashStatus::InvalidArgument);
        assert_eq!(take_error(err).0, 1);
    }
}

#[test]
fn force_panic_is_internal_and_survivable() {
    let mut err = ptr::null_mut();
    // SAFETY: valid out_err local.
    let status = unsafe { flash_test_force_panic(&raw mut err) };
    assert_eq!(status, FlashStatus::Internal);
    let (kind, message, details) = take_error(err);
    assert_eq!(kind, FlashStatus::Internal as u32);
    assert_eq!(message, "internal error");
    assert!(details.contains("forced panic"), "{details}");
    assert!(
        details.contains("test_hooks.rs"),
        "location missing: {details}"
    );
    assert_eq!(version().0, FlashStatus::Ok);
}

#[test]
fn dummy_block_reads_in_place_and_is_aligned() {
    let dir = temp_dir("dummy");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut block: *mut FlashResultHeader = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: live core and valid out locals.
    let status = unsafe { flash_test_dummy_results(core, &raw mut block, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(block as usize % 8, 0);
    // SAFETY: a live block from the library.
    unsafe { view(block) }.assert_dummy();
    // SAFETY: each freed once.
    unsafe {
        flash_results_free(block);
        flash_core_free(core);
    }
}

#[test]
fn dummy_results_rejects_null_arguments() {
    let mut block: *mut FlashResultHeader = ptr::null_mut();
    // SAFETY: NULL core is part of the contract.
    let status = unsafe { flash_test_dummy_results(ptr::null(), &raw mut block, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    let dir = temp_dir("dummy-null");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    // SAFETY: live core, NULL out_block is part of the contract.
    let status = unsafe { flash_test_dummy_results(core, ptr::null_mut(), ptr::null_mut()) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

struct Probe {
    tx: Mutex<Sender<(ThreadId, u32, bool)>>,
}

unsafe extern "C" fn record_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // Only RESULTS payloads are owned blocks; the others are borrowed or NULL.
    if kind != FlashEventKind::Results as u32 {
        return;
    }
    // SAFETY: ctx is the Probe the test keeps alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<Probe>() };
    let block = payload.cast_mut().cast::<FlashResultHeader>();
    // A panic must not unwind into the C caller, so the check result travels back as a value.
    let block_ok = std::panic::catch_unwind(|| {
        // SAFETY: the payload is a live block whose ownership moved to us.
        unsafe { view(block) }.assert_dummy();
    })
    .is_ok();
    let aligned = (block as usize).is_multiple_of(8);
    // SAFETY: we own the block and free it once.
    unsafe { flash_results_free(block) };
    if let Ok(tx) = probe.tx.lock() {
        let _ = tx.send((thread::current().id(), kind, aligned && block_ok));
    }
}

#[test]
fn callback_runs_on_a_core_thread_and_owns_the_block() {
    let (tx, rx) = channel();
    let probe = Probe { tx: Mutex::new(tx) };
    let dir = temp_dir("callback");
    let core = new_core(
        dir.to_str().unwrap(),
        Some(record_event),
        (&raw const probe).cast_mut().cast(),
    );
    // SAFETY: live core.
    let status = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    let (thread_id, kind, block_ok) = rx.recv_timeout(WAIT).unwrap();
    assert_ne!(thread_id, thread::current().id());
    assert_eq!(kind, FlashEventKind::Results as u32);
    assert!(block_ok, "block misaligned or not the dummy block");
    // SAFETY: freed once, before `probe` goes out of scope.
    unsafe { flash_core_free(core) };
}

struct ReentryProbe {
    core: *mut FlashCore,
    done: Mutex<Sender<bool>>,
}

unsafe extern "C" fn reenter(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    if kind != FlashEventKind::Results as u32 {
        return;
    }
    // SAFETY: ctx is the ReentryProbe the test keeps alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<ReentryProbe>() };
    // SAFETY: we own the event block.
    unsafe { flash_results_free(payload.cast_mut().cast()) };
    let mut out = 0_u32;
    // SAFETY: valid locals.
    let version_ok = unsafe { flash_version(&raw mut out, ptr::null_mut()) } == FlashStatus::Ok;
    let mut block = ptr::null_mut();
    // SAFETY: the core is alive while its callback runs.
    let dummy_ok = unsafe { flash_test_dummy_results(probe.core, &raw mut block, ptr::null_mut()) }
        == FlashStatus::Ok;
    // SAFETY: freed once.
    unsafe { flash_results_free(block) };
    if let Ok(tx) = probe.done.lock() {
        let _ = tx.send(version_ok && dummy_ok);
    }
}

#[test]
fn callback_may_reenter_the_core() {
    let (tx, rx) = channel();
    let mut probe = ReentryProbe {
        core: ptr::null_mut(),
        done: Mutex::new(tx),
    };
    let dir = temp_dir("reentry");
    let core = new_core(
        dir.to_str().unwrap(),
        Some(reenter),
        (&raw mut probe).cast(),
    );
    probe.core = core;
    // SAFETY: live core.
    let status = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(rx.recv_timeout(WAIT).unwrap());
    // SAFETY: freed once, from the test thread.
    unsafe { flash_core_free(core) };
}

// Counts callbacks of every kind: a SETTINGS_CHANGED or ERROR after free breaks the no-callback-after-free
// rule as much as a result block does.
unsafe extern "C" fn count_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // Slow on purpose so that free has to wait for an in-flight callback.
    thread::sleep(Duration::from_millis(30));
    // SAFETY: ctx is the counter the test keeps alive.
    let counter = unsafe { &*ctx.cast::<AtomicUsize>() };
    // Only RESULTS payloads are owned blocks; the others are borrowed or NULL.
    if kind == FlashEventKind::Results as u32 {
        // SAFETY: we own the block.
        unsafe { flash_results_free(payload.cast_mut().cast()) };
    }
    counter.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn no_callback_after_free_returns() {
    let counter = Arc::new(AtomicUsize::new(0));
    let dir = temp_dir("after-free");
    let core = new_core(
        dir.to_str().unwrap(),
        Some(count_event),
        Arc::as_ptr(&counter).cast_mut().cast(),
    );
    // The index's start-up INDEX_PROGRESS comes first; waiting for
    // it keeps the count exact.
    let deadline = Instant::now() + WAIT;
    while counter.load(Ordering::SeqCst) < 1 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(counter.load(Ordering::SeqCst), 1);
    for _ in 0..3 {
        // SAFETY: live core.
        let status = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
        assert_eq!(status, FlashStatus::Ok);
    }
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
    let right_after = counter.load(Ordering::SeqCst);
    assert_eq!(right_after, 4);
    assert_quiet_after_free(&counter, right_after);
}

#[test]
fn fire_event_with_null_core_is_invalid() {
    let mut err = ptr::null_mut();
    // SAFETY: NULL core is part of the contract.
    let status = unsafe { flash_test_fire_event(ptr::null(), &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(take_error(err).0, 1);
}

struct FreeRaceProbe {
    core: AtomicPtr<FlashCore>,
    freeing: AtomicBool,
    started: AtomicUsize,
    calls: AtomicUsize,
    reentry_status: Mutex<Option<FlashStatus>>,
}

unsafe extern "C" fn reenter_while_freed(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: ctx is the FreeRaceProbe the test keeps alive past free and the settle wait.
    let probe = unsafe { &*ctx.cast::<FreeRaceProbe>() };
    // Every kind is counted, so a late SETTINGS_CHANGED or ERROR fails the test too; only RESULTS
    // payloads are owned and drive the re-entry below.
    if kind != FlashEventKind::Results as u32 {
        probe.calls.fetch_add(1, Ordering::SeqCst);
        return;
    }
    // SAFETY: we own the event block.
    unsafe { flash_results_free(payload.cast_mut().cast()) };
    let first = probe.started.fetch_add(1, Ordering::SeqCst) == 0;
    if first {
        let deadline = Instant::now() + WAIT;
        while !probe.freeing.load(Ordering::SeqCst) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        let core = probe.core.load(Ordering::SeqCst);
        // SAFETY: free is still joining this thread, so the handle is alive (re-entry from a callback is allowed).
        let status =
            wait_until_cancelled(|| unsafe { flash_test_fire_event(core, ptr::null_mut()) });
        if let Ok(mut slot) = probe.reentry_status.lock() {
            *slot = Some(status);
        }
    } else {
        // A late callback must still be running when free returns, or the check below sees nothing.
        thread::sleep(Duration::from_millis(50));
    }
    probe.calls.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn reentry_during_free_gets_no_callback_after_free() {
    let probe = FreeRaceProbe {
        core: AtomicPtr::new(ptr::null_mut()),
        freeing: AtomicBool::new(false),
        started: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
        reentry_status: Mutex::new(None),
    };
    let dir = temp_dir("reentry-free");
    let core = new_core(
        dir.to_str().unwrap(),
        Some(reenter_while_freed),
        (&raw const probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let status = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback re-enters while this call waits for it.
    unsafe { flash_core_free(core) };
    let right_after = probe.calls.load(Ordering::SeqCst);
    assert_quiet_after_free(&probe.calls, right_after);
    assert_eq!(
        *probe.reentry_status.lock().unwrap(),
        Some(FlashStatus::Cancelled),
        "work started while the core is being freed is refused"
    );
}
