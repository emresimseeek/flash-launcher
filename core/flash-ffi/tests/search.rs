//! `flash_search`, `flash_activate` and `flash_string_free` through the C ABI.
use crate::common;

use std::ptr;

use common::{
    Ev, block_no, events_core, flash_str, fs, owned_app, request, search, search_req, sync,
    take_error, titles, wait_results, wait_stale,
};
use flash_ffi::{
    FlashAction, FlashActionKind, FlashStatus, FlashStr, flash_activate, flash_core_free,
    flash_search, flash_string_free,
};

const NONE: u32 = FlashActionKind::None as u32;

fn activate(
    core: *const flash_ffi::FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    pick: u32,
) -> (FlashStatus, u32, FlashAction) {
    let mut action = FlashAction {
        kind: 99,
        arg: FlashStr {
            ptr: ptr::dangling(),
            len: 3,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core, valid out pointers.
    let status = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            row,
            pick,
            &raw mut action,
            &raw mut err,
        )
    };
    (status, take_error(err).0, action)
}

#[test]
fn null_arguments_are_invalid() {
    let (core, events, _rx) = events_core("search-null");
    let req = request("a");
    let mut no = 0_u64;
    // SAFETY: each call passes exactly one NULL where the contract allows it.
    unsafe {
        assert_eq!(
            flash_search(ptr::null(), &raw const req, &raw mut no, ptr::null_mut()),
            FlashStatus::InvalidArgument
        );
        assert_eq!(
            flash_search(core, ptr::null(), &raw mut no, ptr::null_mut()),
            FlashStatus::InvalidArgument
        );
        assert_eq!(
            flash_search(core, &raw const req, ptr::null_mut(), ptr::null_mut()),
            FlashStatus::InvalidArgument
        );
        assert_eq!(
            flash_activate(core, 1, 1, 0, 0, ptr::null_mut(), ptr::null_mut()),
            FlashStatus::InvalidArgument
        );
    }
    let mut action = FlashAction {
        kind: 5,
        arg: fs("x"),
    };
    // SAFETY: NULL core with a valid out pointer.
    let status =
        unsafe { flash_activate(ptr::null(), 1, 1, 0, 0, &raw mut action, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(
        (action.kind, action.arg.ptr.is_null(), action.arg.len),
        (NONE, true, 0)
    );
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

/// A request as a newer app with one more field would send it.
#[repr(C)]
struct Bigger {
    v1: flash_ffi::FlashSearchRequest,
    extra: u64,
}

#[test]
fn request_validation() {
    let (core, events, _rx) = events_core("search-validate");
    let mut req = request("a");
    req.struct_size = 0;
    assert_eq!(search_req(core, &req), Err(FlashStatus::InvalidArgument));
    // A newer app's larger struct is accepted; only the known prefix is read.
    let mut big = Bigger {
        v1: request("a"),
        extra: 9,
    };
    big.v1.struct_size = u32::try_from(size_of::<Bigger>()).unwrap();
    assert!(search_req(core, &big.v1).is_ok());
    assert_eq!(big.extra, 9);

    let bad = [0xff_u8];
    let mut req = request("");
    req.text = FlashStr {
        ptr: bad.as_ptr(),
        len: 1,
    };
    assert_eq!(search_req(core, &req), Err(FlashStatus::InvalidArgument));
    // A long text is cut at 1024 bytes and searched.
    let long = "x".repeat(1025);
    assert!(search(core, &long).is_ok());
    assert!(search(core, &long[..1024]).is_ok());
    // Invalid UTF-8 inside the 1024 bytes read is still refused...
    let mut bytes = vec![b'a'; 2000];
    bytes[10] = 0xff;
    let mut req = request("");
    req.text = FlashStr {
        ptr: bytes.as_ptr(),
        len: bytes.len(),
    };
    assert_eq!(search_req(core, &req), Err(FlashStatus::InvalidArgument));
    // ...but bytes after the limit are never read.
    let mut bytes = vec![b'a'; 2000];
    bytes[1500] = 0xff;
    req.text = FlashStr {
        ptr: bytes.as_ptr(),
        len: bytes.len(),
    };
    assert!(search_req(core, &req).is_ok());
    // A two-byte char across the limit is dropped, not refused.
    let across = format!("{}ş", "a".repeat(1023));
    assert!(search(core, &across).is_ok());
    // Scope 1 is the clipboard and 2 the files; the first unknown
    // number is 3.
    let mut req = request("a");
    req.scope = 1;
    assert!(search_req(core, &req).is_ok());
    req.scope = 2;
    assert!(search_req(core, &req).is_ok());
    req.scope = 3;
    assert_eq!(search_req(core, &req), Err(FlashStatus::InvalidArgument));
    let mut req = request("a");
    req.limit = 51;
    assert_eq!(search_req(core, &req), Err(FlashStatus::InvalidArgument));
    let mut req = request("a");
    req.offset = 450;
    req.limit = 51;
    assert_eq!(search_req(core, &req), Err(FlashStatus::InvalidArgument));
    req.limit = 50;
    assert!(search_req(core, &req).is_ok());
    // NULL text with length 0 is the empty query.
    let mut req = request("");
    req.text = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    assert!(search_req(core, &req).is_ok());
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn search_returns_before_the_callback_which_runs_on_the_search_thread() {
    let (core, events, rx) = events_core("search-thread");
    assert_eq!(
        sync(core, &[owned_app("com.apple.Safari", "Safari")]).0,
        FlashStatus::Ok
    );
    wait_stale(&rx);
    let n = search(core, "saf").unwrap();
    let ev = wait_results(&rx, n);
    let Ev::Results {
        thread,
        matches,
        kinds,
        plugins,
        icons,
        ..
    } = &ev
    else {
        unreachable!()
    };
    assert_eq!(thread, "flash-search");
    assert_ne!(std::thread::current().name(), Some("flash-search"));
    assert_eq!(titles(&ev), ["Safari"]);
    assert_eq!(matches[0], [(0, 3)]);
    assert_eq!(kinds[0], flash_ffi::FlashRecordKind::App as u16);
    assert_eq!(plugins[0], flash_ffi::FLASH_PLUGIN_APPS);
    assert_eq!(icons[0], "icon:com.apple.Safari");
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn activate_happy_path_and_errors() {
    let (core, events, rx) = events_core("search-activate");
    sync(
        core,
        &[
            owned_app("com.apple.Safari", "Safari"),
            owned_app("s", "Slack"),
        ],
    );
    let n = search(core, "saf").unwrap();
    let b = block_no(&wait_results(&rx, n));
    assert_ne!(b, 0);

    let (status, _, action) = activate(core, n, b, 0, 0);
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::OpenApp as u32);
    assert_eq!(flash_str(action.arg), "/Applications/Safari.app");
    // SAFETY: the arg is app-owned and freed once.
    unsafe { flash_string_free(action.arg) };

    let (status, _, action) = activate(core, n, b, 0, 1);
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: as above.
    unsafe { flash_string_free(action.arg) };

    for (no, block, row, pick, want) in [
        (n + 1000, b, 0, 0, FlashStatus::NotFound),
        (0, b, 0, 0, FlashStatus::NotFound),
        (n, 0, 0, 0, FlashStatus::NotFound),
        (n, b + 1, 0, 0, FlashStatus::NotFound),
        (n, b, 1, 0, FlashStatus::InvalidArgument),
        (n, b, 0, 2, FlashStatus::InvalidArgument),
    ] {
        let (status, kind, action) = activate(core, no, block, row, pick);
        assert_eq!(status, want, "{no} {block} {row} {pick}");
        assert_eq!(kind, want as u32);
        assert_eq!(
            (action.kind, action.arg.ptr.is_null(), action.arg.len),
            (NONE, true, 0)
        );
    }
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn string_free_accepts_empty_strings() {
    // SAFETY: both forms are documented no-ops.
    unsafe {
        flash_string_free(FlashStr {
            ptr: ptr::null(),
            len: 0,
        });
        flash_string_free(FlashStr {
            ptr: ptr::null(),
            len: 5,
        });
    }
}

#[test]
fn stale_arrives_with_a_null_payload() {
    let (core, events, rx) = events_core("search-stale");
    sync(core, &[owned_app("a", "Safari")]);
    // The setup sync raises its own stale event; drain it before the one under test.
    wait_stale(&rx);
    let (recs, _alts) = common::records(&[]);
    let removed = [fs("a")];
    let mut err = ptr::null_mut();
    // SAFETY: live core; the arrays outlive the call.
    let status = unsafe {
        flash_ffi::flash_apps_changed(
            core,
            recs.as_ptr(),
            0,
            size_of::<flash_ffi::FlashAppRecord>(),
            removed.as_ptr(),
            1,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    take_error(err);
    let Ev::Stale {
        payload_null,
        thread,
    } = wait_stale(&rx)
    else {
        unreachable!()
    };
    assert!(payload_null);
    assert_eq!(thread, "flash-search");
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}
