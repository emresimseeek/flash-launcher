//! Clipboard history through the C ABI: capture, browse, paste, read the clip in
//! place, delete and clear, and the argument rules of the five new functions.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ptr;

use common::{Ev, block_no, events_core, fs, take_error, titles, wait_results};
use flash_ffi::{
    FlashAction, FlashActionKind, FlashBytes, FlashClipClear, FlashClipItem, FlashClipKind,
    FlashClipRecord, FlashCore, FlashListHeader, FlashListKind, FlashSearchRequest, FlashStatus,
    FlashStr, FlashTextRef, flash_activate, flash_clip_clear, flash_clip_delete, flash_clip_get,
    flash_clipboard_changed, flash_core_flush, flash_core_free, flash_list_free, flash_search,
    flash_string_free, flash_test_set_clip_mirror_cap, flash_test_set_clock,
};

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

fn bytes(b: &[u8]) -> FlashBytes {
    FlashBytes {
        ptr: b.as_ptr(),
        len: b.len(),
    }
}

const NO_BYTES: FlashBytes = FlashBytes {
    ptr: ptr::null(),
    len: 0,
};

fn item(kind: u32, text: &str) -> FlashClipItem {
    FlashClipItem {
        struct_size: u32::try_from(size_of::<FlashClipItem>()).unwrap(),
        kind,
        text: fs(text),
        html: NO_BYTES,
        rtf: NO_BYTES,
        png: NO_BYTES,
        paths: ptr::null(),
        path_count: 0,
        source_app: fs(""),
    }
}

/// Sets the fake clock, so copies made in one millisecond still have their own last use.
fn at(core: *const FlashCore, ms: i64) {
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_test_set_clock(core, ms, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

fn changed(core: *const FlashCore, item: &FlashClipItem) -> (FlashStatus, u32) {
    let mut err = ptr::null_mut();
    // SAFETY: live core; the item and everything it points to outlive the call.
    let s = unsafe { flash_clipboard_changed(core, item, &raw mut err) };
    (s, take_error(err).0)
}

fn flush(core: *const FlashCore) {
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_core_flush(core, 10_000, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

fn clip_search(core: *const FlashCore, text: &str) -> u64 {
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: fs(text),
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
    let mut no = 0;
    let mut err = ptr::null_mut();
    // SAFETY: live core; the request outlives the call.
    let s = unsafe { flash_search(core, &raw const req, &raw mut no, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    no
}

fn activate(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) -> (u32, String) {
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core and a writable action.
    let s = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            row,
            0,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    let arg = common::flash_str(action.arg);
    // SAFETY: the arg was allocated by the library for us.
    unsafe { flash_string_free(action.arg) };
    (action.kind, arg)
}

struct Record {
    copied: i64,
    last: i64,
    kind: u32,
    formats: u32,
    id: String,
    text: String,
    image: String,
}

/// Reads the CLIP block in place, then frees it.
fn get(core: *const FlashCore, id: &str) -> Result<Record, FlashStatus> {
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: live core; the id outlives the call.
    let s = unsafe { flash_clip_get(core, id.as_ptr(), id.len(), &raw mut list, &raw mut err) };
    take_error(err);
    if s != FlashStatus::Ok {
        assert!(list.is_null());
        return Err(s);
    }
    // SAFETY: a live list block from the library, read before it is freed below.
    let record = unsafe {
        let h = &*list;
        assert_eq!(h.layout_version, 1);
        assert_eq!(h.item_count, 1);
        assert_eq!(h.list_kind, FlashListKind::Clip as u32);
        assert!(h.record_size as usize >= size_of::<FlashClipRecord>());
        let base = list.cast::<u8>();
        let r = base.add(24).cast::<FlashClipRecord>().read_unaligned();
        let text = |t: FlashTextRef| {
            assert!(h.text_offset + t.offset + t.len <= h.total_len);
            let s = std::slice::from_raw_parts(
                base.add((h.text_offset + t.offset) as usize),
                t.len as usize,
            );
            String::from_utf8(s.to_vec()).unwrap()
        };
        Record {
            copied: r.copied_at_ms,
            last: r.last_used_at_ms,
            kind: r.kind,
            formats: r.formats,
            id: text(r.id),
            text: text(r.text),
            image: text(r.image_path),
        }
    };
    // SAFETY: freed exactly once.
    unsafe { flash_list_free(list) };
    Ok(record)
}

#[test]
fn capture_browse_paste_and_read_in_place() {
    let (core, events, rx) = events_core("clip-roundtrip");
    let html = b"<b>alpha</b>";
    let mut rich = item(FlashClipKind::Text as u32, "alpha");
    rich.html = bytes(html);
    rich.source_app = fs("com.example.editor");
    at(core, 1_764_000_001_000);
    assert_eq!(changed(core, &rich), (FlashStatus::Ok, 0));
    at(core, 1_764_000_002_000);
    let mut png = item(FlashClipKind::Image as u32, "");
    png.png = bytes(PNG);
    assert_eq!(changed(core, &png), (FlashStatus::Ok, 0));
    let paths = [fs("/tmp/a.txt"), fs("/tmp/b.txt")];
    let mut files = item(FlashClipKind::Files as u32, "");
    files.paths = paths.as_ptr();
    files.path_count = paths.len();
    at(core, 1_764_000_003_000);
    assert_eq!(changed(core, &files), (FlashStatus::Ok, 0));

    let n = clip_search(core, "");
    let ev = wait_results(&rx, n);
    assert_eq!(titles(&ev), ["a.txt and 1 more", "Image", "alpha"]);
    let Ev::Results {
        kinds,
        plugins,
        icons,
        ..
    } = &ev
    else {
        unreachable!()
    };
    assert!(kinds.iter().all(|k| *k == 3) && plugins.iter().all(|p| *p == 3));
    assert!(icons[1].starts_with("images/"));
    assert_eq!(std::path::Path::new(&icons[1]).extension().unwrap(), "png");
    assert_eq!(icons[2], "com.example.editor");
    let (kind, id) = activate(core, n, block_no(&ev), 2);
    assert_eq!(kind, FlashActionKind::PasteClip as u32);
    assert_eq!(id.len(), 64);
    flush(core);
    let record = get(core, &id).unwrap();
    assert_eq!(record.id, id);
    assert_eq!(record.text, "alpha");
    assert_eq!(record.kind, FlashClipKind::Text as u32);
    assert_eq!(record.formats, flash_ffi::FLASH_CLIP_FORMAT_HTML);
    assert!(record.copied <= record.last);
    let image_id = {
        let (_, image_id) = activate(core, n, block_no(&ev), 1);
        image_id
    };
    let image = get(core, &image_id).unwrap();
    assert_eq!(std::fs::read(&image.image).unwrap(), PNG);

    let mut err = ptr::null_mut();
    // SAFETY: live core; the id outlives the call.
    let s = unsafe { flash_clip_delete(core, image_id.as_ptr(), image_id.len(), &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    assert_eq!(get(core, &image_id).err(), Some(FlashStatus::NotFound));
    assert!(!std::path::Path::new(&image.image).exists());

    let mut removed = 9_u64;
    // SAFETY: live core and a writable count.
    let s = unsafe {
        flash_clip_clear(
            core,
            FlashClipClear::All as u32,
            0,
            &raw mut removed,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    assert_eq!(removed, 2);
    let n = clip_search(core, "");
    assert_eq!(titles(&wait_results(&rx, n)).len(), 0);
    // SAFETY: freed once; the events box outlives it.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn a_two_phase_query_resolves_each_block_and_block_zero_never() {
    let (core, events, rx) = events_core("clip-two-blocks");
    for (i, text) in (1..).zip(["alpha old", "axlxpxhxa new"]) {
        at(core, 1_764_000_000_000 + i * 1000);
        assert_eq!(changed(core, &item(1, text)).0, FlashStatus::Ok);
    }
    flush(core);
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_test_set_clip_mirror_cap(core, 1, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    let n = clip_search(core, "alpha");
    let first = wait_results(&rx, n);
    let second = wait_results(&rx, n);
    assert_eq!(titles(&first), ["axlxpxhxa new"]);
    assert_eq!(titles(&second), ["alpha old", "axlxpxhxa new"]);
    assert_eq!(block_no(&second), block_no(&first) + 1);
    let (_, fast) = activate(core, n, block_no(&first), 0);
    let (_, slow) = activate(core, n, block_no(&second), 0);
    assert_ne!(fast, slow);
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: live core and a writable action.
    let s = unsafe { flash_activate(core, n, 0, 0, 0, &raw mut action, &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::NotFound, 2));
    // SAFETY: as above.
    let s = unsafe { flash_test_set_clip_mirror_cap(core, 2001, &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::InvalidArgument, 1));
    // SAFETY: freed once; the events box outlives it.
    unsafe { flash_core_free(core) };
    drop(events);
}

/// A newer app's item: the v1 prefix and a field this version does not know.
#[repr(C)]
struct Bigger {
    v1: FlashClipItem,
    extra: u64,
}

#[test]
fn the_new_functions_reject_bad_arguments() {
    let (core, events, _rx) = events_core("clip-args");
    let invalid = (FlashStatus::InvalidArgument, 1);
    let mut err = ptr::null_mut();
    let good = item(1, "x");
    // SAFETY: NULL pointers on purpose, otherwise valid locals and the live core.
    unsafe {
        assert_eq!(changed(ptr::null(), &good), invalid);
        let s = flash_clipboard_changed(core, ptr::null(), &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
    }
    let mut small = item(1, "x");
    small.struct_size = 103;
    assert_eq!(changed(core, &small), invalid);
    assert_eq!(changed(core, &item(0, "x")), invalid);
    assert_eq!(changed(core, &item(4, "x")), invalid);
    let bad = [0xff_u8];
    let mut bad_text = item(1, "");
    bad_text.text = FlashStr {
        ptr: bad.as_ptr(),
        len: 1,
    };
    assert_eq!(changed(core, &bad_text), invalid);
    let mut bad_source = item(1, "x");
    bad_source.source_app = FlashStr {
        ptr: bad.as_ptr(),
        len: 1,
    };
    assert_eq!(changed(core, &bad_source), invalid);
    let bad_paths = [FlashStr {
        ptr: bad.as_ptr(),
        len: 1,
    }];
    let mut bad_files = item(3, "");
    bad_files.paths = bad_paths.as_ptr();
    bad_files.path_count = 1;
    assert_eq!(changed(core, &bad_files), invalid);
    let mut null_paths = item(3, "");
    null_paths.path_count = 2;
    assert_eq!(changed(core, &null_paths), invalid);
    let mut null_bytes = item(1, "x");
    null_bytes.html = FlashBytes {
        ptr: ptr::null(),
        len: 3,
    };
    assert_eq!(changed(core, &null_bytes), invalid);
    let mut not_png = item(2, "");
    not_png.png = bytes(b"GIF89a");
    assert_eq!(changed(core, &not_png), invalid);
    // A larger struct from a newer app is accepted.
    let mut big = Bigger {
        v1: item(1, "bigger"),
        extra: 7,
    };
    big.v1.struct_size = u32::try_from(size_of::<Bigger>()).unwrap();
    assert_eq!(changed(core, &big.v1), (FlashStatus::Ok, 0));
    assert_eq!(big.extra, 7);
    // SAFETY: freed once; the events box outlives it.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn get_delete_clear_and_the_cap_hook_reject_bad_arguments() {
    let (core, events, _rx) = events_core("clip-args-2");
    let invalid = (FlashStatus::InvalidArgument, 1);
    let mut err = ptr::null_mut();
    let bad = [0xff_u8];
    let id = "0".repeat(64);
    let mut list: *mut FlashListHeader = 8 as *mut FlashListHeader;
    let mut removed = 5_u64;
    // SAFETY: NULL pointers on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = flash_clip_get(
            ptr::null(),
            id.as_ptr(),
            id.len(),
            &raw mut list,
            &raw mut err,
        );
        assert_eq!((s, take_error(err).0), invalid);
        assert!(list.is_null(), "reset on failure");
        let s = flash_clip_get(core, id.as_ptr(), id.len(), ptr::null_mut(), &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_get(core, b"zz".as_ptr(), 2, &raw mut list, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_get(core, bad.as_ptr(), 1, &raw mut list, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_get(core, id.as_ptr(), id.len(), &raw mut list, &raw mut err);
        assert_eq!((s, take_error(err).0), (FlashStatus::NotFound, 2));
        let s = flash_clip_delete(ptr::null(), id.as_ptr(), id.len(), &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_delete(core, bad.as_ptr(), 1, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_delete(core, id.as_ptr(), id.len(), &raw mut err);
        assert_eq!((s, take_error(err).0), (FlashStatus::NotFound, 2));
        let s = flash_clip_clear(ptr::null(), 0, 0, &raw mut removed, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        assert_eq!(removed, 0, "reset on failure");
        let s = flash_clip_clear(core, 0, 0, ptr::null_mut(), &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_clear(core, 4, 0, &raw mut removed, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_clear(core, 3, 0, &raw mut removed, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_clear(core, 1, 0, &raw mut removed, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        let s = flash_clip_clear(core, 1, 5, &raw mut removed, &raw mut err);
        assert_eq!((s, take_error(err).0), (FlashStatus::Ok, 0));
        let s = flash_test_set_clip_mirror_cap(ptr::null(), 1, &raw mut err);
        assert_eq!((s, take_error(err).0), invalid);
        flash_core_free(core);
    }
    drop(events);
}
