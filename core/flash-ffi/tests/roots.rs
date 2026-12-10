//! `flash_index_roots` through the C ABI: the root list block, its states, the NULL and sentinel
//! rules, a call inside the event callback, before the index has loaded and after
//! `flash_core_free` started. Every root is a temp folder; no test scans a real one.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ffi::c_void;
use std::path::Path;
use std::ptr;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use common::{new_core, take_error, temp_dir};
use flash_ffi::{
    FLASH_PATH_LIST_V1_SIZE, FlashCore, FlashIndexRootState, FlashListHeader, FlashListKind,
    FlashPathList, FlashStatus, FlashTextRef, flash_core_flush, flash_core_free,
    flash_files_set_blocked, flash_index_roots, flash_index_scan, flash_list_free,
    flash_test_fire_event,
};

const SENTINEL: usize = 0xAAAA_AAAA_AAAA_AAAA;

fn roots_raw(core: *const FlashCore) -> (FlashStatus, *mut FlashListHeader) {
    let mut list = SENTINEL as *mut FlashListHeader;
    let mut err = ptr::null_mut();
    // SAFETY: valid locals; the core is NULL or live.
    let status = unsafe { flash_index_roots(core, &raw mut list, &raw mut err) };
    let _ = take_error(err);
    (status, list)
}

/// Checks the block's header and every text ref, returns `(path, state, reserved)` per record,
/// and frees the block.
fn read(list: *mut FlashListHeader) -> Vec<(String, u32, u32)> {
    assert!(!list.is_null());
    // SAFETY: a live list block from the library, read in place and freed once below.
    let out = unsafe {
        let h = *list;
        assert_eq!(h.layout_version, 1);
        assert_eq!(h.list_kind, FlashListKind::Roots as u32);
        assert_eq!(h.record_size, 16);
        assert_eq!(h.text_offset, 24 + 16 * h.item_count);
        let base = list.cast::<u8>().cast_const();
        (0..h.item_count as usize)
            .map(|i| {
                let at = base.add(24 + 16 * i);
                let path = at.cast::<FlashTextRef>().read_unaligned();
                let state = at.add(8).cast::<u32>().read_unaligned();
                let reserved = at.add(12).cast::<u32>().read_unaligned();
                assert!(path.offset + path.len <= h.total_len - h.text_offset);
                let text = std::slice::from_raw_parts(
                    base.add((h.text_offset + path.offset) as usize),
                    path.len as usize,
                );
                (String::from_utf8(text.to_vec()).unwrap(), state, reserved)
            })
            .collect()
    };
    // SAFETY: freed once.
    unsafe { flash_list_free(list) };
    out
}

/// A core over `data` whose `[files] roots` are written as given.
fn core_with_roots(
    data: &Path,
    roots: &[String],
    callback: flash_ffi::FlashEventCallback,
    ctx: *mut c_void,
) -> *mut FlashCore {
    std::fs::create_dir_all(data).unwrap();
    let list: Vec<String> = roots.iter().map(|r| format!("{r:?}")).collect();
    std::fs::write(
        data.join("config.toml"),
        format!("[files]\nroots = [{}]\n", list.join(", ")),
    )
    .unwrap();
    new_core(data.to_str().unwrap(), callback, ctx)
}

fn flush(core: *const FlashCore) {
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let status = unsafe { flash_core_flush(core, 60_000, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{}", take_error(err).1);
}

fn block(core: *const FlashCore, path: &str) {
    let refs = [FlashTextRef {
        offset: 0,
        len: u32::try_from(path.len()).unwrap(),
    }];
    let list = FlashPathList {
        struct_size: FLASH_PATH_LIST_V1_SIZE,
        reserved: 0,
        paths: refs.as_ptr(),
        count: 1,
        text: path.as_ptr(),
        text_len: path.len(),
    };
    let mut err = ptr::null_mut();
    // SAFETY: the list and its text live across the call.
    let status = unsafe { flash_files_set_blocked(core, &raw const list, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{}", take_error(err).1);
}

fn s(p: &Path) -> String {
    p.to_str().unwrap().to_owned()
}

#[test]
fn null_arguments_are_refused_and_reset_the_out() {
    let (status, list) = roots_raw(ptr::null());
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(list.is_null(), "out_list reset from the sentinel");
    let core = new_core(
        temp_dir("roots-null").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    let mut err = ptr::null_mut();
    // SAFETY: live core; a NULL out is the case under test.
    let status = unsafe { flash_index_roots(core, ptr::null_mut(), &raw mut err) };
    let _ = take_error(err);
    assert_eq!(status, FlashStatus::InvalidArgument);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn every_root_is_listed_with_its_state() {
    let base = temp_dir("roots-states");
    let (docs, missing, secret) = (base.join("docs"), base.join("missing"), base.join("secret"));
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("a.txt"), b"").unwrap();
    std::fs::create_dir_all(&secret).unwrap();
    let roots = [s(&docs), s(&missing), s(&secret)];
    let core = core_with_roots(&base.join("data"), &roots, None, ptr::null_mut());
    // Before the index has loaded, or right after: nothing has looked at a root yet.
    let (status, list) = roots_raw(core);
    assert_eq!(status, FlashStatus::Ok);
    let unread = FlashIndexRootState::Unread as u32;
    assert_eq!(
        read(list),
        [
            (s(&docs), unread, 0),
            (s(&missing), unread, 0),
            (s(&secret), unread, 0)
        ]
    );
    block(core, &s(&secret));
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let scanned = unsafe { flash_index_scan(core, &raw mut err) };
    assert_eq!(scanned, FlashStatus::Ok);
    flush(core);
    let (status, list) = roots_raw(core);
    assert_eq!(status, FlashStatus::Ok);
    let got_states: Vec<u32> = read(list).into_iter().map(|(_, state, _)| state).collect();
    assert_eq!(
        got_states,
        [
            FlashIndexRootState::Read as u32,
            FlashIndexRootState::Missing as u32,
            FlashIndexRootState::Blocked as u32
        ]
    );
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn a_root_typed_with_slashes_reads_back_in_this_os_spelling() {
    let base = temp_dir("roots-spelling");
    let typed = format!("{}/docs/", s(&base).replace('\\', "/"));
    let core = core_with_roots(&base.join("data"), &[typed], None, ptr::null_mut());
    let (status, list) = roots_raw(core);
    assert_eq!(status, FlashStatus::Ok);
    let got = read(list);
    let want = if cfg!(windows) {
        format!("{}\\docs", s(&base).replace('/', "\\"))
    } else {
        format!("{}/docs", s(&base))
    };
    assert_eq!(got[0].0, want);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

unsafe extern "C" fn roots_in_callback(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<common::CallbackProbe>() };
    // Only the test event: a load progress may fire before the test has stored the handle.
    if kind != flash_ffi::FlashEventKind::Results as u32 {
        return;
    }
    let mut statuses = probe.statuses.lock().unwrap();
    if statuses.is_empty() {
        let (status, list) = roots_raw(probe.core.load(Ordering::SeqCst).cast_const());
        statuses.push(status);
        // SAFETY: freed once; NULL on failure is a no-op.
        unsafe { flash_list_free(list) };
    }
    if !payload.is_null() {
        // SAFETY: a RESULTS payload is owned by the callback and freed once.
        unsafe {
            flash_ffi::flash_results_free(
                payload.cast::<flash_ffi::FlashResultHeader>().cast_mut(),
            );
        };
    }
}

#[test]
fn a_call_inside_the_event_callback_works() {
    let probe = common::CallbackProbe::new();
    let core = new_core(
        temp_dir("roots-callback").to_str().unwrap(),
        Some(roots_in_callback),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    let deadline = Instant::now() + common::WAIT;
    while probe.statuses.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: freed once, after the callback ran.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.statuses.lock().unwrap(), [FlashStatus::Ok]);
}

unsafe extern "C" fn roots_while_freed(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<common::FreeProbe<Vec<FlashStatus>>>() };
    if kind != flash_ffi::FlashEventKind::Results as u32 {
        return;
    }
    if !payload.is_null() {
        // SAFETY: a RESULTS payload is owned by the callback and freed once.
        unsafe {
            flash_ffi::flash_results_free(
                payload.cast::<flash_ffi::FlashResultHeader>().cast_mut(),
            );
        };
    }
    if !probe.observed.lock().unwrap().is_empty() {
        return;
    }
    probe.wait_until_freeing();
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let status = common::wait_until_cancelled(|| {
        let (s, list) = roots_raw(core);
        if s == FlashStatus::Cancelled {
            assert!(list.is_null(), "out_list not reset");
        } else {
            // SAFETY: freed once when the call succeeded before shutdown took effect.
            unsafe { flash_list_free(list) };
        }
        s
    });
    probe.observed.lock().unwrap().push(status);
}

#[test]
fn a_call_after_free_started_is_cancelled() {
    let probe = common::FreeProbe::new(Vec::<FlashStatus>::new());
    let core = new_core(
        temp_dir("roots-cancelled").to_str().unwrap(),
        Some(roots_while_freed),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback calls the export while this waits for it.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.observed.lock().unwrap(), [FlashStatus::Cancelled]);
}
