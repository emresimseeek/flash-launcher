//! Nothing typed or stored as a snippet reaches the log: names, keywords,
//! texts, typed keys and ids stay out even at TRACE. Its own binary, because the log subscriber is
//! one per process.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use std::ptr;

use common::{
    Events, block_no, collect_events, fs, key_typed, log_init, log_line, new_core, snippet_add,
    take_error, temp_dir, type_text, wait_for_logs, wait_results,
};
use flash_ffi::{
    FlashAction, FlashKeyKind, FlashSearchRequest, FlashStatus, FlashStr, flash_activate,
    flash_core_flush, flash_core_free, flash_search, flash_setting_set, flash_snippet_add,
    flash_snippet_remove, flash_snippet_update, flash_string_free,
};

const TRACE: u32 = flash_ffi::FlashLogLevel::Trace as u32;
const WARN: u32 = flash_ffi::FlashLogLevel::Warn as u32;
const CORE: u32 = flash_ffi::FlashLogSource::Core as u32;

fn set(core: *const flash_ffi::FlashCore, key: &str, value: &str) {
    // SAFETY: live core; both strings outlive the call.
    let s = unsafe {
        flash_setting_set(
            core,
            key.as_ptr(),
            key.len(),
            value.as_ptr(),
            value.len(),
            ptr::null_mut(),
        )
    };
    assert_eq!(s, FlashStatus::Ok);
}

/// Finds a marked snippet in root search and pastes it.
fn search_and_paste(core: *const flash_ffi::FlashCore, rx: &std::sync::mpsc::Receiver<common::Ev>) {
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: fs("markername kilo"),
        scope: 0,
        limit: 0,
        offset: 0,
        plugin: flash_ffi::FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut n = 0;
    let mut err = ptr::null_mut();
    // SAFETY: live core; the request outlives the call.
    let s = unsafe { flash_search(core, &raw const req, &raw mut n, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    let shown = wait_results(rx, n);
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: live core and a writable action.
    let s = unsafe {
        flash_activate(
            core,
            n,
            block_no(&shown),
            0,
            0,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    // SAFETY: the library allocated the arg for us.
    unsafe { flash_string_free(action.arg) };
}

/// Renames the marked snippet, then tries a conflicting add.
fn update_and_refuse(core: *const flash_ffi::FlashCore, id: i64) {
    let mut err = ptr::null_mut();
    let (name, kw, text) = ("Markername Kilo2", ";mkq7", "Markertext Mike");
    // SAFETY: live core; the strings outlive the call.
    let s = unsafe {
        flash_snippet_update(
            core,
            id,
            name.as_ptr(),
            name.len(),
            kw.as_ptr(),
            kw.len(),
            text.as_ptr(),
            text.len(),
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    // A refused add (conflicting keyword) logs nothing of it either.
    let bad = ";mkq7x";
    let mut out = 0;
    // SAFETY: live core; the strings outlive the call.
    let s = unsafe {
        flash_snippet_add(
            core,
            name.as_ptr(),
            name.len(),
            bad.as_ptr(),
            bad.len(),
            text.as_ptr(),
            text.len(),
            &raw mut out,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::InvalidArgument);
    let _ = take_error(err);
}

#[test]
fn snippet_contents_never_reach_the_log() {
    let logs = temp_dir("snippet-log-logs");
    assert_eq!(log_init(logs.to_str().unwrap(), TRACE), FlashStatus::Ok);
    let data = temp_dir("snippet-log-data");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(Events {
        tx: std::sync::Mutex::new(tx),
    });
    let core = new_core(
        data.to_str().unwrap(),
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    set(core, "core.developer_mode", "true");
    let id = snippet_add(
        core,
        "Markername Kilo",
        ";mkq7",
        "Markertext Lima\nsecond line",
    );
    snippet_add(core, "Markername Two", ";mkt9", "Markertext typed");
    assert_eq!(type_text(core, "mkzw ;mkq7").len(), 1);
    key_typed(core, FlashKeyKind::Other as u32, 0);
    assert_eq!(type_text(core, ";mkt9").len(), 1);
    search_and_paste(core, &rx);
    update_and_refuse(core, id);
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_snippet_remove(core, id, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: live core.
    let s = unsafe { flash_core_flush(core, 10_000, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    log_line(WARN, CORE, "end of the snippet log probe");
    let text = wait_for_logs(&logs, |t| t.contains("end of the snippet log probe"));
    assert!(text.contains("end of the snippet log probe"), "{text}");
    let lower = text.to_lowercase();
    for marker in [
        "markername",
        "markertext",
        "kilo",
        "lima",
        "mike",
        "mkq7",
        "mkt9",
        "mkzw",
    ] {
        assert!(
            !lower.contains(marker),
            "{marker:?} reached the log:\n{text}"
        );
    }
    // SAFETY: freed once; the events box outlives it.
    unsafe { flash_core_free(core) };
    drop(events);
}
