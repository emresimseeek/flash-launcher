//! C ABI integration tests for `FLASH_CONFIG_FLAG_CAPTURE`, `FLASH_EVENT_KIND_IMAGE_TEXT_WANTED`,
//! `flash_image_text_recognized`, and `flash_test_set_capture_fake`.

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
use std::path::Path;
use std::ptr;
use std::sync::atomic::Ordering;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, AtomicPtr};
#[cfg(target_os = "macos")]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(target_os = "macos")]
use std::time::Instant;

use common::{FreeProbe, config, temp_dir, wait_until_cancelled};
#[cfg(target_os = "macos")]
use common::{WAIT, flash_str};
use flash_ffi::{
    FLASH_CONFIG_FLAG_CAPTURE, FLASH_CONFIG_FLAG_SCREENSHOTS, FLASH_PLUGIN_CAPTURE, FlashAction,
    FlashCore, FlashError, FlashEventCallback, FlashEventKind, FlashImageTextPurpose,
    FlashImageTextRequest, FlashImageTextStatus, FlashStatus, FlashStr, flash_core_free,
    flash_core_new, flash_error_free, flash_image_text_recognized, flash_test_fire_event,
    flash_test_set_capture_fake,
};
#[cfg(target_os = "macos")]
use flash_ffi::{
    FlashActionKind, FlashProgramDone, FlashProgramOutcome, flash_program_run, flash_string_free,
};

#[cfg(target_os = "macos")]
const PNG_PREFIX: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00";

fn sentinel_action() -> FlashAction {
    FlashAction {
        kind: 99,
        arg: FlashStr {
            ptr: ptr::dangling(),
            len: 5,
        },
    }
}

fn sentinel_err() -> *mut FlashError {
    ptr::dangling_mut()
}

#[cfg(target_os = "macos")]
fn take_action_string(action: FlashAction) -> String {
    let s = flash_str(action.arg);
    // SAFETY: freeing string returned by bridge action export.
    unsafe { flash_string_free(action.arg) };
    s
}

fn new_capture_core(
    dir: &Path,
    callback: FlashEventCallback,
    ctx: *mut c_void,
    flags: u64,
) -> *mut FlashCore {
    let mut cfg = config(dir.to_str().unwrap(), callback, ctx);
    cfg.flags = flags;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg`, `core`, `err` are valid pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(!core.is_null());
    assert!(err.is_null());
    core
}

#[cfg(target_os = "macos")]
struct ImageTextProbe {
    core: AtomicPtr<FlashCore>,
    answer_in_callback: AtomicBool,
    done: Mutex<Vec<(u32, u64, u32, i32)>>,
    wanted: Mutex<Vec<(u32, u32, u64, String)>>,
    callback_action: Mutex<Option<(FlashStatus, u32, String)>>,
    cv: Condvar,
}

#[cfg(target_os = "macos")]
impl ImageTextProbe {
    fn new(answer_in_callback: bool) -> Arc<Self> {
        Arc::new(Self {
            core: AtomicPtr::new(ptr::null_mut()),
            answer_in_callback: AtomicBool::new(answer_in_callback),
            done: Mutex::new(Vec::new()),
            wanted: Mutex::new(Vec::new()),
            callback_action: Mutex::new(None),
            cv: Condvar::new(),
        })
    }

    fn wait_done(&self, run_id: u64) -> (u32, i32) {
        let mut guard = self.done.lock().unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(hit) = guard.iter().find(|entry| entry.1 == run_id) {
                return (hit.2, hit.3);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for ProgramDone");
            let (g, _) = self.cv.wait_timeout(guard, left).unwrap();
            guard = g;
        }
    }

    fn wait_wanted(&self, count: usize) -> (u32, u32, u64, String) {
        let mut guard = self.wanted.lock().unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            if guard.len() >= count {
                return guard[count - 1].clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for ImageTextWanted");
            let (g, _) = self.cv.wait_timeout(guard, left).unwrap();
            guard = g;
        }
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn on_image_text_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: test keeps Arc alive across core lifetime.
    let probe = unsafe { &*ctx.cast::<ImageTextProbe>() };
    if kind == FlashEventKind::ProgramDone as u32 && !payload.is_null() {
        // SAFETY: borrowed payload valid for callback.
        let done = unsafe { *payload.cast::<FlashProgramDone>() };
        probe
            .done
            .lock()
            .unwrap()
            .push((done.plugin, done.run_id, done.outcome, done.exit_code));
        probe.cv.notify_all();
    } else if kind == FlashEventKind::ImageTextWanted as u32 && !payload.is_null() {
        // SAFETY: borrowed payload valid for callback.
        let req = unsafe { *payload.cast::<FlashImageTextRequest>() };
        let path = flash_str(req.path);
        probe
            .wanted
            .lock()
            .unwrap()
            .push((req.struct_size, req.purpose, req.request_id, path));
        if probe.answer_in_callback.load(Ordering::SeqCst) {
            let core = probe.core.load(Ordering::SeqCst).cast_const();
            let mut action = sentinel_action();
            let mut err = ptr::null_mut();
            // SAFETY: calling back into core inside event callback per contract.
            let st = unsafe {
                flash_image_text_recognized(
                    core,
                    req.request_id,
                    FlashImageTextStatus::NotRead as u32,
                    ptr::null(),
                    0,
                    &raw mut action,
                    &raw mut err,
                )
            };
            assert!(err.is_null());
            let arg = take_action_string(action);
            *probe.callback_action.lock().unwrap() = Some((st, action.kind, arg));
        }
        probe.cv.notify_all();
    }
}

unsafe extern "C" fn capture_cancel_cb(ctx: *mut c_void, _kind: u32, _payload: *const c_void) {
    // SAFETY: caller keeps probe alive across flash_core_free.
    let probe = unsafe { &*ctx.cast::<FreeProbe<Vec<FlashStatus>>>() };
    if !probe.observed.lock().unwrap().is_empty() {
        return;
    }
    probe.wait_until_freeing();
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let mut act = sentinel_action();
    let s1 = wait_until_cancelled(|| {
        // SAFETY: testing cancellation during free.
        unsafe {
            flash_image_text_recognized(
                core,
                1,
                FlashImageTextStatus::Read as u32,
                b"a".as_ptr(),
                1,
                &raw mut act,
                ptr::null_mut(),
            )
        }
    });
    let s2 = wait_until_cancelled(|| {
        // SAFETY: testing cancellation during free.
        unsafe { flash_test_set_capture_fake(core, ptr::null(), 0, ptr::null_mut()) }
    });
    *probe.observed.lock().unwrap() = vec![s1, s2];
}

#[test]
fn image_text_abi_constants_and_flag_os_behavior() {
    assert_eq!(FLASH_CONFIG_FLAG_CAPTURE, 1_u64 << 59);
    assert_eq!(FLASH_PLUGIN_CAPTURE, 51);
    assert_eq!(FlashEventKind::ImageTextWanted as u32, 21);
    assert_eq!(FlashImageTextPurpose::ScreenArea as u32, 1);
    assert_eq!(FlashImageTextStatus::Read as u32, 1);
    assert_eq!(FlashImageTextStatus::NotRead as u32, 2);
    assert_eq!(std::mem::size_of::<FlashImageTextRequest>(), 40);
    assert_eq!(std::mem::align_of::<FlashImageTextRequest>(), 8);

    let dir = temp_dir("capture_flag_os");
    let mut cfg = config(dir.to_str().unwrap(), None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_CAPTURE;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        assert_eq!(st, FlashStatus::Ok);
        assert!(!core.is_null());
        assert!(err.is_null());
        // SAFETY: live core created above.
        unsafe { flash_core_free(core) };
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        assert_eq!(st, FlashStatus::InvalidArgument);
        assert!(core.is_null());
        assert!(!err.is_null());
        // SAFETY: error allocated above.
        unsafe { flash_error_free(err) };
    }
}

#[test]
fn image_text_recognized_validates_nulls_sentinels_and_args() {
    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: NULL core checks sentinel reset on out_action and out_err.
    let st = unsafe {
        flash_image_text_recognized(
            ptr::null(),
            1,
            FlashImageTextStatus::Read as u32,
            b"hi".as_ptr(),
            2,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert_eq!(
        (action.kind, action.arg.ptr.is_null(), action.arg.len),
        (0, true, 0)
    );
    assert!(!err.is_null());
    // SAFETY: freeing error.
    unsafe { flash_error_free(err) };

    // SAFETY: NULL core for test hook.
    let st = unsafe { flash_test_set_capture_fake(ptr::null(), b"x".as_ptr(), 1, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: freeing error.
    unsafe { flash_error_free(err) };

    let dir = temp_dir("image_text_guards");
    let core = new_capture_core(
        dir.as_path(),
        None,
        ptr::null_mut(),
        FLASH_CONFIG_FLAG_SCREENSHOTS,
    );
    // SAFETY: NULL png pointer with nonzero len -> InvalidArgument.
    let st = unsafe { flash_test_set_capture_fake(core, ptr::null(), 4, ptr::null_mut()) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: valid NULL + 0 len.
    let st = unsafe { flash_test_set_capture_fake(core, ptr::null(), 0, ptr::null_mut()) };
    assert_eq!(st, FlashStatus::Ok);

    let invalid_utf8 = [0xFF_u8, 0xFE];
    let huge = vec![b'a'; 1_048_577];
    let cases = [
        (99, b"ok".as_slice(), FlashStatus::InvalidArgument),
        (
            FlashImageTextStatus::Read as u32,
            &invalid_utf8,
            FlashStatus::InvalidArgument,
        ),
        (
            FlashImageTextStatus::Read as u32,
            &huge,
            FlashStatus::InvalidArgument,
        ),
        (
            FlashImageTextStatus::Read as u32,
            b"ok".as_slice(),
            FlashStatus::NotFound,
        ),
    ];
    for (status, text, want) in cases {
        let mut act = sentinel_action();
        // SAFETY: testing invalid inputs and unknown id against live core.
        let got = unsafe {
            flash_image_text_recognized(
                core,
                1,
                status,
                text.as_ptr(),
                text.len(),
                &raw mut act,
                ptr::null_mut(),
            )
        };
        assert_eq!(got, want);
        assert_eq!(act.kind, 0);
    }
    // SAFETY: freeing core.
    unsafe { flash_core_free(core) };
}

#[test]
fn image_text_recognized_rejects_null_out_action_and_oversized_len_before_reading() {
    let dir = temp_dir("image_text_len_guard");
    let core = new_capture_core(
        dir.as_path(),
        None,
        ptr::null_mut(),
        FLASH_CONFIG_FLAG_SCREENSHOTS,
    );

    // NULL out_action on a live core must return InvalidArgument.
    let mut err = sentinel_err();
    // SAFETY: live core, valid text, NULL out_action.
    let got_null_out = unsafe {
        flash_image_text_recognized(
            core,
            1,
            FlashImageTextStatus::Read as u32,
            b"ok".as_ptr(),
            2,
            ptr::null_mut(),
            &raw mut err,
        )
    };
    assert_eq!(got_null_out, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: freeing error.
    unsafe { flash_error_free(err) };

    // Oversized text_len (including usize::MAX) must be rejected before forming a slice.
    for bad_len in [1_048_577_usize, usize::MAX] {
        let mut act = sentinel_action();
        let mut err = sentinel_err();
        // SAFETY: check_len must reject `bad_len` before `str_arg` reads `text`.
        let got_len = unsafe {
            flash_image_text_recognized(
                core,
                1,
                FlashImageTextStatus::Read as u32,
                ptr::dangling(),
                bad_len,
                &raw mut act,
                &raw mut err,
            )
        };
        assert_eq!(got_len, FlashStatus::InvalidArgument);
        assert_eq!((act.kind, act.arg.ptr.is_null(), act.arg.len), (0, true, 0));
        assert!(!err.is_null());
        // SAFETY: freeing error.
        unsafe { flash_error_free(err) };
    }

    // SAFETY: freeing core.
    unsafe { flash_core_free(core) };
}

#[test]
fn image_text_and_capture_fake_cancel_once_free_starts() {
    let dir = temp_dir("image_text_cancel");
    let probe = FreeProbe::new(Vec::<FlashStatus>::new());
    let core = new_capture_core(
        dir.as_path(),
        Some(capture_cancel_cb),
        (&raw const *probe).cast_mut().cast(),
        FLASH_CONFIG_FLAG_SCREENSHOTS,
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let st = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(st, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freeing core.
    unsafe { flash_core_free(core) };
    assert_eq!(
        *probe.observed.lock().unwrap(),
        [FlashStatus::Cancelled, FlashStatus::Cancelled]
    );
}

#[cfg(target_os = "macos")]
fn run_capture_text(core: *mut FlashCore) -> u64 {
    let mut run_id = 0_u64;
    // SAFETY: valid core and item key.
    let st = unsafe {
        flash_program_run(
            core,
            b"capture:text".as_ptr(),
            12,
            &raw mut run_id,
            ptr::null_mut(),
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    run_id
}

#[cfg(target_os = "macos")]
#[test]
fn capture_fake_and_image_text_end_to_end_and_in_callback() {
    let dir = temp_dir("capture_e2e");
    let probe = ImageTextProbe::new(false);
    let probe_ptr = Arc::into_raw(Arc::clone(&probe))
        .cast_mut()
        .cast::<c_void>();
    let core = new_capture_core(
        dir.as_path(),
        Some(on_image_text_event),
        probe_ptr,
        FLASH_CONFIG_FLAG_CAPTURE,
    );
    probe.core.store(core, Ordering::SeqCst);

    // 0 bytes -> capture:text ends EXITED 1 and emits no ImageTextWanted.
    // SAFETY: valid core.
    let st = unsafe { flash_test_set_capture_fake(core, ptr::null(), 0, ptr::null_mut()) };
    assert_eq!(st, FlashStatus::Ok);
    let run0 = run_capture_text(core);
    assert_eq!(
        probe.wait_done(run0),
        (FlashProgramOutcome::Exited as u32, 1)
    );
    assert!(probe.wanted.lock().unwrap().is_empty());

    // Non-empty bytes -> EXITED 0 + ImageTextWanted -> flash_image_text_recognized -> CopyText.
    // SAFETY: valid core and PNG slice.
    let st = unsafe {
        flash_test_set_capture_fake(core, PNG_PREFIX.as_ptr(), PNG_PREFIX.len(), ptr::null_mut())
    };
    assert_eq!(st, FlashStatus::Ok);
    let run1 = run_capture_text(core);
    assert_eq!(
        probe.wait_done(run1),
        (FlashProgramOutcome::Exited as u32, 0)
    );
    let (sz, purpose, req1, path1) = probe.wait_wanted(1);
    assert_eq!(
        (sz, purpose),
        (40, FlashImageTextPurpose::ScreenArea as u32)
    );
    assert!(Path::new(&path1).is_file());

    let mut action = sentinel_action();
    let raw_text = b"  line one \r\n\r line two  ";
    // SAFETY: valid core and text bytes.
    let st = unsafe {
        flash_image_text_recognized(
            core,
            req1,
            FlashImageTextStatus::Read as u32,
            raw_text.as_ptr(),
            raw_text.len(),
            &raw mut action,
            ptr::null_mut(),
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::CopyText as u32);
    assert_eq!(take_action_string(action), "line one\nline two");
    assert!(!Path::new(&path1).exists());

    // Answering from inside the event callback itself succeeds cleanly.
    probe.answer_in_callback.store(true, Ordering::SeqCst);
    let run2 = run_capture_text(core);
    assert_eq!(
        probe.wait_done(run2),
        (FlashProgramOutcome::Exited as u32, 0)
    );
    let (_, _, req2, path2) = probe.wait_wanted(2);
    assert!(req2 > req1 && !Path::new(&path2).exists());
    let cb = probe.callback_action.lock().unwrap().take().unwrap();
    assert_eq!(
        (cb.0, cb.1, cb.2.as_str()),
        (
            FlashStatus::Ok,
            FlashActionKind::ShowMessage as u32,
            "No text found in that area."
        )
    );

    // SAFETY: freeing core before dropping Arc probe.
    unsafe { flash_core_free(core) };
    // SAFETY: balances `Arc::into_raw` passed as `ctx`.
    drop(unsafe { Arc::from_raw(probe_ptr.cast::<ImageTextProbe>()) });
}
