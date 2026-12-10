//! Nothing a user copied reaches the log: clip text, previews, rich formats, image
//! bytes, source apps, hex ids, FTS queries and paths stay out even at TRACE. Its own binary,
//! because the log subscriber is one per process.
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
    Events, block_no, collect_events, flash_str, fs, log_init, log_line, new_core, take_error,
    temp_dir, wait_for_logs, wait_results,
};
use flash_ffi::{
    FlashAction, FlashBytes, FlashClipItem, FlashClipKind, FlashListHeader, FlashLogLevel,
    FlashLogSource, FlashSearchRequest, FlashStatus, FlashStr, flash_activate, flash_clip_delete,
    flash_clip_get, flash_clipboard_changed, flash_core_flush, flash_core_free, flash_list_free,
    flash_search, flash_setting_set, flash_string_free,
};

const TRACE: u32 = FlashLogLevel::Trace as u32;
const WARN: u32 = FlashLogLevel::Warn as u32;
const CORE: u32 = FlashLogSource::Core as u32;
const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, b'Q', b'Z', b'X', b'J',
];

fn copy(core: *const flash_ffi::FlashCore, item: &FlashClipItem) {
    let mut err = ptr::null_mut();
    // SAFETY: live core; the item and its bytes outlive the call.
    let s = unsafe { flash_clipboard_changed(core, item, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

/// Sets `[clipboard] ignored_apps` to one marked app.
fn ignore_marked_app(core: *const flash_ffi::FlashCore) {
    let key = "clipboard.ignored_apps";
    let value = "[\"com.markerignored.app\"]";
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

/// Copies marked items (one kept with HTML, one image, one from an ignored app, one blank),
/// searches and pastes the kept text; returns its id.
fn copy_search_paste(
    core: *const flash_ffi::FlashCore,
    rx: &std::sync::mpsc::Receiver<common::Ev>,
) -> String {
    let html = b"<b>MarkerHtml</b>";
    let mut text_clip = common::clip_item(FlashClipKind::Text, "Markertext Zulu preview line");
    text_clip.html = FlashBytes {
        ptr: html.as_ptr(),
        len: html.len(),
    };
    text_clip.source_app = fs("com.markerapp.source");
    copy(core, &text_clip);
    let mut image_clip = common::clip_item(FlashClipKind::Image, "");
    image_clip.png = FlashBytes {
        ptr: PNG.as_ptr(),
        len: PNG.len(),
    };
    copy(core, &image_clip);
    let mut ignored_clip = common::clip_item(FlashClipKind::Text, "markerskipped body");
    ignored_clip.source_app = fs("com.markerignored.app");
    copy(core, &ignored_clip);
    let blank_clip = common::clip_item(FlashClipKind::Text, "   ");
    copy(core, &blank_clip);
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: fs("markertext zulu"),
        scope: 1,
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
    let _first = wait_results(rx, n);
    let second = wait_results(rx, n);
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
            block_no(&second),
            0,
            0,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    let id = flash_str(action.arg);
    // SAFETY: the library allocated the arg for us.
    unsafe { flash_string_free(action.arg) };
    id
}

/// Flushes, reads the clip in place and deletes it.
fn get_and_delete(core: *const flash_ffi::FlashCore, id: &str) {
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_core_flush(core, 10_000, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: live core; the id outlives the call; the block is freed once.
    let s = unsafe { flash_clip_get(core, id.as_ptr(), id.len(), &raw mut list, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: a live block from the call above, freed once.
    unsafe { flash_list_free(list) };
    // SAFETY: live core; the id outlives the call.
    let s = unsafe { flash_clip_delete(core, id.as_ptr(), id.len(), &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
}

#[test]
fn clip_contents_never_reach_the_log() {
    let logs = temp_dir("clip-log-logs");
    assert_eq!(log_init(logs.to_str().unwrap(), TRACE), FlashStatus::Ok);
    let data = temp_dir("clip-log-data");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(Events {
        tx: std::sync::Mutex::new(tx),
    });
    let core = new_core(
        data.to_str().unwrap(),
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    ignore_marked_app(core);
    let id = copy_search_paste(core, &rx);
    get_and_delete(core, &id);
    log_line(WARN, CORE, "end of the clipboard log probe");
    let text = wait_for_logs(&logs, |t| t.contains("end of the clipboard log probe"));
    assert!(text.contains("end of the clipboard log probe"), "{text}");
    assert!(
        text.contains("a copy was not kept"),
        "skips are logged by kind and size: {text}"
    );
    let lower = text.to_lowercase();
    for marker in [
        "markertext",
        "zulu",
        "markerhtml",
        "markerapp",
        "markerignored",
        "markerskipped",
        "qzxj",
        id.as_str(),
        "images/",
        "rich/",
        data.to_str().unwrap(),
    ] {
        assert!(
            !lower.contains(&marker.to_lowercase()),
            "{marker:?} reached the log:\n{text}"
        );
    }
    // SAFETY: freed once; the events box outlives it.
    unsafe { flash_core_free(core) };
    drop(events);
}
