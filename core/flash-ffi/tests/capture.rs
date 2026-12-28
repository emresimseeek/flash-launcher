//! C ABI integration tests for `flash_screenshots_set` and `flash_screenshots_latest`.

#![expect(
    clippy::unwrap_used,
    reason = "integration tests assert concrete test fixture outcomes"
)]
#![expect(
    unsafe_code,
    reason = "integration tests call extern \"C\" exports directly"
)]

use crate::common;

use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use common::{
    CallbackProbe, FreeProbe, WAIT, config, flash_str, fs as fstr, request_in, temp_dir, view,
    wait_until_cancelled,
};
use flash_ffi::{
    FLASH_CONFIG_FLAG_SCREENSHOTS, FLASH_PLUGIN_SCREENSHOTS, FlashAction, FlashActionKind,
    FlashCore, FlashError, FlashEventKind, FlashListHeader, FlashPick, FlashRecordKind,
    FlashResultHeader, FlashScope, FlashScreenshotRecord, FlashStatus, FlashStr, flash_activate,
    flash_core_free, flash_core_new, flash_error_free, flash_list_free, flash_results_free,
    flash_row_actions, flash_scope_left, flash_screenshots_latest, flash_screenshots_set,
    flash_search, flash_string_free, flash_test_fire_event,
};

const PNG_PREFIX: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00";
const HEIC_PREFIX: &[u8] = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00";
const TIFF_PREFIX: &[u8] = b"II*\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";

type ObservedRows = Vec<(u64, u64, Vec<(u16, String)>)>;

struct CaptureEvents {
    results: Mutex<ObservedRows>,
    cv: Condvar,
}

impl CaptureEvents {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            results: Mutex::new(Vec::new()),
            cv: Condvar::new(),
        })
    }

    fn wait_query(&self, query_no: u64) -> (u64, Vec<(u16, String)>) {
        let mut guard = self.results.lock().unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(pos) = guard.iter().position(|(q, _, _)| *q == query_no) {
                let (_, block_no, rows) = guard.remove(pos);
                return (block_no, rows);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for query {query_no}"
            );
            guard = self.cv.wait_timeout(guard, remaining).unwrap().0;
        }
    }
}

unsafe extern "C" fn on_capture_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    if kind != FlashEventKind::Results as u32 || payload.is_null() {
        return;
    }
    // SAFETY: owned FlashResultHeader delivered on callback thread.
    let bv = unsafe { view(payload.cast::<FlashResultHeader>()) };
    let q = bv.header.query_no;
    let b = bv.header.block_no;
    let rows = bv
        .records
        .iter()
        .map(|r| (r.kind, bv.text(r.title).to_owned()))
        .collect();
    // SAFETY: freeing owned result block after reading.
    unsafe { flash_results_free(payload.cast_mut().cast()) };
    // SAFETY: `Arc<CaptureEvents>` stays alive across the core lifetime.
    let st = unsafe { &*ctx.cast::<CaptureEvents>() };
    st.results.lock().unwrap().push((q, b, rows));
    st.cv.notify_all();
}

fn sentinel_err() -> *mut FlashError {
    ptr::without_provenance_mut(usize::from_ne_bytes([0xAA; std::mem::size_of::<usize>()]))
}

fn sentinel_action() -> FlashAction {
    FlashAction {
        kind: 0xAA,
        arg: FlashStr {
            ptr: ptr::without_provenance(usize::from_ne_bytes(
                [0xAA; std::mem::size_of::<usize>()],
            )),
            len: 0xAA,
        },
    }
}

fn new_screenshots_core(
    dir: &Path,
    callback: flash_ffi::FlashEventCallback,
    ctx: *mut c_void,
) -> *mut FlashCore {
    let mut cfg = config(dir.to_str().unwrap(), callback, ctx);
    cfg.flags = FLASH_CONFIG_FLAG_SCREENSHOTS;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

fn write_fixture(dir: &Path, name: &str, bytes: &[u8]) -> (String, u64) {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    (path.to_str().unwrap().to_owned(), bytes.len() as u64)
}

fn search_screenshots(
    core: *const FlashCore,
    events: &CaptureEvents,
    query: &str,
) -> (u64, u64, Vec<(u16, String)>) {
    let req = request_in(query, FlashScope::Screenshots);
    let mut query_no = 0_u64;
    let mut err = ptr::null_mut();
    // SAFETY: valid core and request pointers.
    let st = unsafe { flash_search(core, &raw const req, &raw mut query_no, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    let (block_no, rows) = events.wait_query(query_no);
    (query_no, block_no, rows)
}

fn take_action_string(action: FlashAction) -> (u32, String) {
    let text = if action.arg.ptr.is_null() {
        String::new()
    } else {
        let copy = flash_str(action.arg);
        // SAFETY: freed once here after copying.
        unsafe { flash_string_free(action.arg) };
        copy
    };
    (action.kind, text)
}

fn activate_row(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    pick: FlashPick,
) -> (u32, String) {
    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: valid live block coordinates.
    let st = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            row,
            pick as u32,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    take_action_string(action)
}

#[test]
fn screenshots_abi_constants_are_pinned() {
    assert_eq!(FLASH_CONFIG_FLAG_SCREENSHOTS, 1_u64 << 58);
    assert_eq!(FLASH_PLUGIN_SCREENSHOTS, 50);
    assert_eq!(FlashRecordKind::Screenshot as u16, 42);
    assert_eq!(FlashScope::Screenshots as u32, 39);
    assert_eq!(FlashActionKind::PasteImage as u32, 61);
    assert_eq!(FlashActionKind::LatestScreenshot as u32, 62);
}

#[test]
fn screenshots_set_validates_arguments_and_resets_out_err() {
    let dir = temp_dir("capture_set_validation");
    let core = new_screenshots_core(dir.as_path(), None, ptr::null_mut());
    let (p_str, p_len) = write_fixture(dir.as_path(), "shot.png", PNG_PREFIX);
    let rec = FlashScreenshotRecord {
        created_ms: 1_000,
        size_bytes: p_len,
        path: fstr(&p_str),
    };
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();

    let check_invalid = |core_ptr, ptr_rec, count, stride| {
        let mut err = sentinel_err();
        // SAFETY: caller supplies intentional invalid arguments under test.
        let st = unsafe { flash_screenshots_set(core_ptr, ptr_rec, count, stride, &raw mut err) };
        assert_eq!(st, FlashStatus::InvalidArgument);
        assert!(!err.is_null());
        // SAFETY: error allocated by FFI call.
        unsafe { flash_error_free(err) };
    };

    check_invalid(ptr::null(), &raw const rec, 1, rec_size);
    check_invalid(core, &raw const rec, 1, rec_size - 1);
    check_invalid(core, ptr::null(), 1, rec_size);

    let single = b"x".as_ptr();
    for bad_len in [flash_core::MAX_SCREENSHOT_PATH_BYTES + 1, usize::MAX] {
        let bad = FlashScreenshotRecord {
            created_ms: 10,
            size_bytes: 16,
            path: FlashStr {
                ptr: single,
                len: bad_len,
            },
        };
        check_invalid(core, &raw const bad, 1, rec_size);
    }

    let rel = FlashScreenshotRecord {
        created_ms: 10,
        size_bytes: 16,
        path: fstr("relative.png"),
    };
    let neg = FlashScreenshotRecord {
        created_ms: -1,
        size_bytes: 16,
        path: fstr(&p_str),
    };
    for bad_set in [vec![rel], vec![neg], vec![rec, rec]] {
        check_invalid(core, bad_set.as_ptr(), bad_set.len(), rec_size);
    }

    // SAFETY: handle from flash_core_new.
    unsafe { flash_core_free(core) };
}

#[test]
fn screenshots_latest_validates_arguments_and_resets_outputs() {
    let dir = temp_dir("capture_latest_validation");
    let core = new_screenshots_core(dir.as_path(), None, ptr::null_mut());
    let (p_str, p_len) = write_fixture(dir.as_path(), "shot.png", PNG_PREFIX);
    let rec = FlashScreenshotRecord {
        created_ms: 1_000,
        size_bytes: p_len,
        path: fstr(&p_str),
    };
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();

    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: NULL core validation check with sentinel outputs.
    let st = unsafe {
        flash_screenshots_latest(
            ptr::null(),
            &raw const rec,
            1,
            rec_size,
            b"paste".as_ptr(),
            5,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    assert!(action.arg.ptr.is_null());
    assert_eq!(action.arg.len, 0);
    assert!(!err.is_null());
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };

    err = sentinel_err();
    // SAFETY: testing NULL out_action check.
    let st = unsafe {
        flash_screenshots_latest(
            core,
            &raw const rec,
            1,
            rec_size,
            b"paste".as_ptr(),
            5,
            ptr::null_mut(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };

    action = sentinel_action();
    err = sentinel_err();
    // SAFETY: unknown latest arg.
    let st = unsafe {
        flash_screenshots_latest(
            core,
            &raw const rec,
            1,
            rec_size,
            b"unknown".as_ptr(),
            7,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    assert!(!err.is_null());
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };

    // SAFETY: handle from flash_core_new.
    unsafe { flash_core_free(core) };
}

#[test]
fn screenshots_set_search_actions_and_scope_left_round_trip() {
    let dir = temp_dir("capture_scope_roundtrip");
    let events = CaptureEvents::new();
    let core = new_screenshots_core(
        dir.as_path(),
        Some(on_capture_event),
        Arc::as_ptr(&events).cast_mut().cast(),
    );
    let (png_path, png_len) = write_fixture(dir.as_path(), "older.png", PNG_PREFIX);
    let (heic_path, heic_len) = write_fixture(dir.as_path(), "newer.heic", HEIC_PREFIX);
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();
    let feed = [
        FlashScreenshotRecord {
            created_ms: 100,
            size_bytes: png_len,
            path: fstr(&png_path),
        },
        FlashScreenshotRecord {
            created_ms: 200,
            size_bytes: heic_len,
            path: fstr(&heic_path),
        },
    ];

    let mut err = sentinel_err();
    let st = {
        // SAFETY: valid records array.
        unsafe { flash_screenshots_set(core, feed.as_ptr(), feed.len(), rec_size, &raw mut err) }
    };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    let (query_no, block_no, rows) = search_screenshots(core, &events, "");
    assert_eq!(
        rows,
        [
            (FlashRecordKind::Screenshot as u16, "newer".to_owned()),
            (FlashRecordKind::Screenshot as u16, "older".to_owned()),
        ]
    );

    let mut list: *mut FlashListHeader = ptr::null_mut();
    err = sentinel_err();
    // SAFETY: valid live result block key.
    let st = unsafe { flash_row_actions(core, query_no, block_no, 0, &raw mut list, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    // Share is omitted on Linux because there is no standard cross-compositor share sheet.
    let expected_actions = if cfg!(target_os = "linux") { 6 } else { 7 };
    // SAFETY: `list` is a live list block returned above.
    assert_eq!(unsafe { &*list }.item_count, expected_actions);
    // SAFETY: list returned by `flash_row_actions`.
    unsafe { flash_list_free(list) };

    assert_eq!(
        activate_row(core, query_no, block_no, 0, FlashPick::Primary),
        (
            FlashActionKind::PasteImage as u32,
            format!("heic\n{heic_path}")
        )
    );
    assert_eq!(
        activate_row(core, query_no, block_no, 1, FlashPick::Alternate),
        (
            FlashActionKind::CopyImage as u32,
            format!("png\n{png_path}")
        )
    );

    err = sentinel_err();
    // SAFETY: valid handle.
    let st = unsafe { flash_scope_left(core, FlashScope::Screenshots as u32, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: live handle.
    unsafe { flash_core_free(core) };
}

#[test]
fn screenshots_latest_picks_newest_valid_without_disturbing_feed() {
    let dir = temp_dir("capture_latest_roundtrip");
    let events = CaptureEvents::new();
    let core = new_screenshots_core(
        dir.as_path(),
        Some(on_capture_event),
        Arc::as_ptr(&events).cast_mut().cast(),
    );
    let (png_path, png_len) = write_fixture(dir.as_path(), "kept.png", PNG_PREFIX);
    let (txt_path, txt_len) = write_fixture(dir.as_path(), "fake.png", b"not an image at all");
    let (tiff_path, tiff_len) = write_fixture(dir.as_path(), "snap.tiff", TIFF_PREFIX);
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();

    let feed = [FlashScreenshotRecord {
        created_ms: 100,
        size_bytes: png_len,
        path: fstr(&png_path),
    }];
    let st = {
        // SAFETY: valid scope feed.
        unsafe { flash_screenshots_set(core, feed.as_ptr(), 1, rec_size, ptr::null_mut()) }
    };
    assert_eq!(st, FlashStatus::Ok);

    let candidates = [
        FlashScreenshotRecord {
            created_ms: 500,
            size_bytes: txt_len,
            path: fstr(&txt_path),
        },
        FlashScreenshotRecord {
            created_ms: 400,
            size_bytes: tiff_len,
            path: fstr(&tiff_path),
        },
    ];
    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: valid call.
    let st = unsafe {
        flash_screenshots_latest(
            core,
            candidates.as_ptr(),
            candidates.len(),
            rec_size,
            b"copy".as_ptr(),
            4,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    assert_eq!(
        take_action_string(action),
        (
            FlashActionKind::CopyImage as u32,
            format!("tiff\n{tiff_path}")
        )
    );

    // No valid candidate -> NotFound and resets out_action.
    action = sentinel_action();
    err = sentinel_err();
    // SAFETY: valid call with one non-image file.
    let st = unsafe {
        flash_screenshots_latest(
            core,
            candidates.as_ptr(),
            1,
            rec_size,
            b"paste".as_ptr(),
            5,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::NotFound);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    assert!(!err.is_null());
    // SAFETY: error from latest call.
    unsafe { flash_error_free(err) };

    let (_, _, rows) = search_screenshots(core, &events, "");
    assert_eq!(rows.len(), 1);

    // SAFETY: live handle.
    unsafe { flash_core_free(core) };
}

unsafe extern "C" fn capture_in_callback(ctx: *mut c_void, kind: u32, _payload: *const c_void) {
    if kind != FlashEventKind::ResultsStale as u32 {
        return;
    }
    // SAFETY: caller keeps probe alive until after flash_core_free.
    let probe = unsafe { &*ctx.cast::<CallbackProbe>() };
    let mut statuses = probe.statuses.lock().unwrap();
    if !statuses.is_empty() {
        return;
    }
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();
    let mut action = sentinel_action();
    let mut err = ptr::null_mut();
    // SAFETY: reentrant empty latest call inside event callback.
    let s1 = unsafe {
        flash_screenshots_latest(
            core,
            ptr::null(),
            0,
            rec_size,
            b"paste".as_ptr(),
            5,
            &raw mut action,
            &raw mut err,
        )
    };
    if !err.is_null() {
        // SAFETY: freeing error.
        unsafe { flash_error_free(err) };
    }
    // SAFETY: reentrant empty set call clears feed without posting another ResultsStale.
    let s2 = unsafe { flash_screenshots_set(core, ptr::null(), 0, rec_size, ptr::null_mut()) };
    statuses.push(s1);
    statuses.push(s2);
}

#[test]
fn capture_calls_work_inside_event_callback() {
    let dir = temp_dir("capture_callback");
    let (png_path, png_len) = write_fixture(dir.as_path(), "shot.png", PNG_PREFIX);
    let probe = CallbackProbe::new();
    let core = new_screenshots_core(
        dir.as_path(),
        Some(capture_in_callback),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);

    let rec = FlashScreenshotRecord {
        created_ms: 100,
        size_bytes: png_len,
        path: fstr(&png_path),
    };
    // SAFETY: valid record triggers ResultsStale on callback thread.
    let st = unsafe {
        flash_screenshots_set(
            core,
            &raw const rec,
            1,
            std::mem::size_of::<FlashScreenshotRecord>(),
            ptr::null_mut(),
        )
    };
    assert_eq!(st, FlashStatus::Ok);

    let deadline = Instant::now() + WAIT;
    while probe.statuses.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: live handle.
    unsafe { flash_core_free(core) };
    assert_eq!(
        *probe.statuses.lock().unwrap(),
        [FlashStatus::NotFound, FlashStatus::Ok]
    );
}

unsafe extern "C" fn capture_while_freed(ctx: *mut c_void, _kind: u32, _payload: *const c_void) {
    // SAFETY: caller keeps probe alive until flash_core_free returns.
    let probe = unsafe { &*ctx.cast::<FreeProbe<Vec<FlashStatus>>>() };
    if !probe.observed.lock().unwrap().is_empty() {
        return;
    }
    probe.wait_until_freeing();
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();
    let s1 = wait_until_cancelled(|| {
        let mut err = sentinel_err();
        // SAFETY: testing cancellation once flash_core_free starts.
        let s = unsafe { flash_screenshots_set(core, ptr::null(), 0, rec_size, &raw mut err) };
        if !err.is_null() {
            // SAFETY: freeing error.
            unsafe { flash_error_free(err) };
        }
        s
    });
    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: testing cancellation once flash_core_free starts.
    let s2 = unsafe {
        flash_screenshots_latest(
            core,
            ptr::null(),
            0,
            rec_size,
            b"copy".as_ptr(),
            4,
            &raw mut action,
            &raw mut err,
        )
    };
    if !err.is_null() {
        // SAFETY: freeing error.
        unsafe { flash_error_free(err) };
    }
    assert_eq!(action.kind, FlashActionKind::None as u32);
    *probe.observed.lock().unwrap() = vec![s1, s2];
}

#[test]
fn capture_calls_after_free_started_are_cancelled() {
    let dir = temp_dir("capture_cancelled");
    let probe = FreeProbe::new(Vec::<FlashStatus>::new());
    let core = new_screenshots_core(
        dir.as_path(),
        Some(capture_while_freed),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live handle.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; callback waits on freeing and then hits Cancelled.
    unsafe { flash_core_free(core) };
    assert_eq!(
        *probe.observed.lock().unwrap(),
        [FlashStatus::Cancelled, FlashStatus::Cancelled]
    );
}

#[test]
fn capture_exports_work_without_screenshots_flag() {
    let dir = temp_dir("capture_no_flag");
    let (png_path, png_len) = write_fixture(dir.as_path(), "shot.png", PNG_PREFIX);
    let cfg = config(dir.to_str().unwrap(), None, ptr::null_mut());
    assert_eq!(cfg.flags, 0);
    let mut core = ptr::null_mut();
    // SAFETY: valid config and out handle pointer.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, ptr::null_mut()) };
    assert_eq!(st, FlashStatus::Ok);

    let rec = FlashScreenshotRecord {
        created_ms: 100,
        size_bytes: png_len,
        path: fstr(&png_path),
    };
    let rec_size = std::mem::size_of::<FlashScreenshotRecord>();
    // SAFETY: valid core and record.
    let s1 = unsafe { flash_screenshots_set(core, &raw const rec, 1, rec_size, ptr::null_mut()) };
    assert_eq!(s1, FlashStatus::Ok);

    let mut action = sentinel_action();
    // SAFETY: valid core, record, arg, and out_action.
    let s2 = unsafe {
        flash_screenshots_latest(
            core,
            &raw const rec,
            1,
            rec_size,
            b"paste".as_ptr(),
            5,
            &raw mut action,
            ptr::null_mut(),
        )
    };
    assert_eq!(s2, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::PasteImage as u32);
    // SAFETY: owned string returned by flash_screenshots_latest.
    unsafe { flash_string_free(action.arg) };

    // SAFETY: valid core handle.
    unsafe { flash_core_free(core) };
}
