//! FFI tests for Switch Windows (`flash_open_windows_set`, `FLASH_SCOPE_OPEN_WINDOWS`,
//! `FLASH_ACTION_KIND_FOCUS_WINDOW`, and open-window row actions and shortcuts).

use std::ffi::c_void;
use std::ptr;
use std::sync::mpsc;
use std::time::Duration;

use flash_ffi::{
    FLASH_CONFIG_FLAG_MENU_ITEMS, FLASH_CONFIG_FLAG_OPEN_WINDOWS, FLASH_MENU_ITEM_FLAG_CHECKED,
    FLASH_MENU_ITEM_FLAG_SUBMENU, FLASH_MENU_ITEM_NO_PARENT, FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE,
    FLASH_OPEN_WINDOW_FLAG_CAN_FULL_SCREEN, FLASH_OPEN_WINDOW_FLAG_CAN_HIDE_APP,
    FLASH_OPEN_WINDOW_FLAG_CAN_MAXIMIZE, FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE,
    FLASH_OPEN_WINDOW_FLAG_MINIMIZED, FlashAction, FlashActionKind, FlashConfig, FlashCore,
    FlashError, FlashEventKind, FlashListHeader, FlashMenuItemRecord, FlashOpenWindowRecord,
    FlashPick, FlashResultHeader, FlashRowActionKind, FlashRowActionRecordV2, FlashScope,
    FlashSearchRequest, FlashShortcutRecord, FlashStatus, FlashStr, flash_activate,
    flash_core_free, flash_core_new, flash_error_free, flash_list_free, flash_menu_items_set,
    flash_open_windows_set, flash_results_free, flash_row_action_shortcuts, flash_row_actions,
    flash_search, flash_string_free,
};
use flash_testkit::Scratch;

fn fstr(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

unsafe extern "C" fn collect_events(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `ctx` is the `mpsc::Sender` passed to `flash_core_new` and outlives the core.
    let tx = unsafe { &*(ctx.cast::<mpsc::Sender<(u32, usize)>>()) };
    if kind == FlashEventKind::Results as u32 && !payload.is_null() {
        // SAFETY: result block payload is owned by the callback.
        let header = unsafe { *(payload.cast::<FlashResultHeader>()) };
        let count = header.item_count as usize;
        // SAFETY: block came from `Results` event.
        unsafe { flash_results_free(payload.cast::<FlashResultHeader>().cast_mut()) };
        let _ = tx.send((kind, count));
    } else {
        let _ = tx.send((kind, 0));
    }
}

struct TestCore {
    raw: *mut FlashCore,
    rx: mpsc::Receiver<(u32, usize)>,
    _tx: Box<mpsc::Sender<(u32, usize)>>,
    _dir: Scratch,
}

impl TestCore {
    fn start(name: &str, flags: u64) -> Self {
        let dir = Scratch::new("ffi", name);
        let path = dir.path().to_string_lossy().into_owned();
        let (tx, rx) = mpsc::channel();
        let tx = Box::new(tx);
        let cfg = FlashConfig {
            struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap_or(0),
            data_dir: fstr(&path),
            callback: Some(collect_events),
            ctx: (&raw const *tx).cast::<c_void>().cast_mut(),
            decimal_separator: 0,
            flags,
            box_helper: FlashStr {
                ptr: ptr::null(),
                len: 0,
            },
            random_key: [0; 32],
            host_services: ptr::null(),
            flags2: 0,
        };
        let mut core = ptr::null_mut();
        let mut err = ptr::null_mut();
        // SAFETY: `cfg`, `core`, `err` are valid stack pointers for this call.
        let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
        assert_eq!(status, FlashStatus::Ok);
        assert!(err.is_null());
        Self {
            raw: core,
            rx,
            _tx: tx,
            _dir: dir,
        }
    }
}

impl Drop for TestCore {
    fn drop(&mut self) {
        // SAFETY: `self.raw` was created by `flash_core_new` and is freed once here.
        unsafe { flash_core_free(self.raw) };
    }
}

fn open_windows_request() -> FlashSearchRequest {
    FlashSearchRequest {
        struct_size: u32::try_from(std::mem::size_of::<FlashSearchRequest>()).unwrap_or(0),
        text: fstr(""),
        scope: FlashScope::OpenWindows as u32,
        limit: 50,
        offset: 0,
        reserved: 0,
        plugin: fstr(""),
        clip_kinds: 0,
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
    }
}

fn shortcut_count(core: *const FlashCore) -> u32 {
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `core`, `list`, and `err` are valid pointers for this call.
    let status = unsafe { flash_row_action_shortcuts(core, &raw mut list, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: `list` was returned by `flash_row_action_shortcuts`.
    let (count, stride) = unsafe { ((*list).item_count, (*list).record_size) };
    assert!(usize::try_from(stride).unwrap_or(0) >= std::mem::size_of::<FlashShortcutRecord>());
    // SAFETY: `list` was returned by `flash_row_action_shortcuts`.
    unsafe { flash_list_free(list) };
    count
}

#[test]
fn open_windows_validation_sentinels_and_gating() {
    let core_off = TestCore::start("ffi-open-win-off", 0);
    let rec = FlashOpenWindowRecord {
        token: fstr("w1"),
        title: fstr("Budget"),
        app_name: fstr("Numbers"),
        icon_key: fstr("com.apple.iWork.Numbers"),
        flags: FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE | FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE,
    };
    let mut err: *mut FlashError = ptr::without_provenance_mut(0xAA);
    // Feed works even without the config flag.
    // SAFETY: pointers are valid for this call.
    let status = unsafe {
        flash_open_windows_set(
            core_off.raw,
            &raw const rec,
            1,
            std::mem::size_of::<FlashOpenWindowRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Search in FLASH_SCOPE_OPEN_WINDOWS without the flag is INVALID_ARGUMENT.
    let req = open_windows_request();
    let mut qno = 0xAA_u64;
    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: pointers are valid for this call.
    let status = unsafe { flash_search(core_off.raw, &raw const req, &raw mut qno, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(qno, 0);
    assert!(!err.is_null());
    // SAFETY: error came from `flash_search`.
    unsafe { flash_error_free(err) };

    // Refused feeds reset out_err (0xAA sentinel).
    let bad_rec = FlashOpenWindowRecord {
        token: fstr("BAD"),
        title: fstr("Doc"),
        app_name: fstr("App"),
        icon_key: fstr(""),
        flags: 0,
    };
    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: pointers are valid for this call.
    let status = unsafe {
        flash_open_windows_set(
            core_off.raw,
            &raw const bad_rec,
            1,
            std::mem::size_of::<FlashOpenWindowRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error came from `flash_open_windows_set`.
    unsafe { flash_error_free(err) };

    // Smaller record_size is refused.
    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: pointers are valid for this call.
    let status =
        unsafe { flash_open_windows_set(core_off.raw, &raw const rec, 1, 16, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error came from `flash_open_windows_set`.
    unsafe { flash_error_free(err) };

    // Empty feed (count = 0, records = NULL) succeeds.
    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: count == 0 allows NULL records.
    let status = unsafe { flash_open_windows_set(core_off.raw, ptr::null(), 0, 0, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    let core_on = TestCore::start("ffi-open-win-shortcuts", FLASH_CONFIG_FLAG_OPEN_WINDOWS);
    assert!(shortcut_count(core_on.raw) > shortcut_count(core_off.raw));
}

#[test]
fn open_windows_search_row_actions_and_focus() {
    let core_on = TestCore::start("ffi-open-win-on", FLASH_CONFIG_FLAG_OPEN_WINDOWS);
    let rec_on = FlashOpenWindowRecord {
        token: fstr("w42"),
        title: fstr("Quarterly Report"),
        app_name: fstr("Numbers"),
        icon_key: fstr("com.apple.iWork.Numbers"),
        flags: FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE
            | FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE
            | FLASH_OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
            | FLASH_OPEN_WINDOW_FLAG_CAN_MAXIMIZE
            | FLASH_OPEN_WINDOW_FLAG_CAN_HIDE_APP
            | FLASH_OPEN_WINDOW_FLAG_MINIMIZED,
    };
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: pointers are valid.
    let status = unsafe {
        flash_open_windows_set(
            core_on.raw,
            &raw const rec_on,
            1,
            std::mem::size_of::<FlashOpenWindowRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);

    let req = open_windows_request();
    let mut qno = 0;
    // SAFETY: pointers are valid.
    let status = unsafe { flash_search(core_on.raw, &raw const req, &raw mut qno, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    let mut got_rows = 0;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        if let Ok((kind, count)) = core_on.rx.recv_timeout(Duration::from_millis(50))
            && kind == FlashEventKind::Results as u32
        {
            got_rows = count;
            break;
        }
    }
    assert_eq!(got_rows, 1);

    let mut actions: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: pointers are valid.
    let status =
        unsafe { flash_row_actions(core_on.raw, qno, 1, 0, &raw mut actions, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: `actions` was returned by `flash_row_actions`.
    let (action_count, rec_stride) = unsafe {
        (
            usize::try_from((*actions).item_count).unwrap_or(0),
            usize::try_from((*actions).record_size).unwrap_or(0),
        )
    };
    assert!(rec_stride >= std::mem::size_of::<FlashRowActionRecordV2>());
    // SAFETY: records start immediately after `FlashListHeader`.
    let base = unsafe {
        actions
            .cast::<u8>()
            .add(std::mem::size_of::<FlashListHeader>())
    };
    let mut kinds = Vec::with_capacity(action_count);
    for i in 0..action_count {
        // SAFETY: `i < action_count` is within the list block.
        let r = unsafe {
            base.add(i * rec_stride)
                .cast::<FlashRowActionRecordV2>()
                .read_unaligned()
        };
        kinds.push(r.v1.kind);
    }
    assert!(kinds.contains(&(FlashRowActionKind::Activate as u32)));
    assert!(!kinds.contains(&(FlashRowActionKind::MinimizeWindow as u32)));
    assert!(kinds.contains(&(FlashRowActionKind::CloseWindow as u32)));
    // SAFETY: `actions` was returned by `flash_row_actions`.
    unsafe { flash_list_free(actions) };

    let mut act = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: pointers are valid.
    let status = unsafe {
        flash_activate(
            core_on.raw,
            qno,
            1,
            0,
            FlashPick::Primary as u32,
            &raw mut act,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(act.kind, FlashActionKind::FocusWindow as u32);
    // SAFETY: `act.arg` is valid UTF-8 owned by the caller until `flash_string_free`.
    let arg_bytes = unsafe { std::slice::from_raw_parts(act.arg.ptr, act.arg.len) };
    assert_eq!(arg_bytes, b"w42");
    // SAFETY: `act.arg` came from `flash_activate`.
    unsafe { flash_string_free(act.arg) };
}

fn menu_items_request() -> FlashSearchRequest {
    FlashSearchRequest {
        struct_size: u32::try_from(std::mem::size_of::<FlashSearchRequest>()).unwrap_or(0),
        text: fstr(""),
        scope: FlashScope::MenuItems as u32,
        limit: 50,
        offset: 0,
        reserved: 0,
        plugin: fstr(""),
        clip_kinds: 0,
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
    }
}

#[test]
fn menu_items_validation_sentinels_and_gating() {
    let core_off = TestCore::start("menu-items-off", 0);
    let mut err: *mut FlashError = ptr::without_provenance_mut(0xAA);
    let mut qno = 0_u64;
    let req = menu_items_request();
    // SAFETY: pointers are valid for the call.
    let status = unsafe { flash_search(core_off.raw, &raw const req, &raw mut qno, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null() && err != ptr::without_provenance_mut(0xAA));
    // SAFETY: `err` was returned by `flash_search`.
    unsafe { flash_error_free(err) };

    // NULL icon_key with len 0 is allowed on every core; NULL icon_key with len > 0 is refused.
    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: count is 0 and icon_key_len is 0.
    let status = unsafe {
        flash_menu_items_set(
            core_off.raw,
            ptr::null(),
            0,
            ptr::null(),
            0,
            0,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: intentionally invalid NULL icon_key with non-zero length to verify refusal.
    let status = unsafe {
        flash_menu_items_set(
            core_off.raw,
            ptr::null(),
            4,
            ptr::null(),
            0,
            0,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null() && err != ptr::without_provenance_mut(0xAA));
    // SAFETY: `err` was returned by `flash_menu_items_set`.
    unsafe { flash_error_free(err) };

    let core_on = TestCore::start("menu-items-on", FLASH_CONFIG_FLAG_MENU_ITEMS);
    let icon = "com.apple.TextEdit";
    let bad = FlashMenuItemRecord {
        token: fstr("BAD"),
        title: fstr("Copy"),
        shortcut: fstr(""),
        parent: FLASH_MENU_ITEM_NO_PARENT,
        flags: 0,
    };
    err = ptr::without_provenance_mut(0xAA);
    // SAFETY: `bad` is valid for 1 record.
    let status = unsafe {
        flash_menu_items_set(
            core_on.raw,
            icon.as_ptr(),
            icon.len(),
            &raw const bad,
            1,
            std::mem::size_of::<FlashMenuItemRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null() && err != ptr::without_provenance_mut(0xAA));
    // SAFETY: `err` was returned by `flash_menu_items_set`.
    unsafe { flash_error_free(err) };
}

#[test]
fn menu_items_feed_search_and_activation() {
    let core_on = TestCore::start("menu-items-feed", FLASH_CONFIG_FLAG_MENU_ITEMS);
    let icon = "com.apple.TextEdit";
    let req = menu_items_request();
    let mut qno = 0_u64;
    let mut err: *mut FlashError = ptr::without_provenance_mut(0xAA);
    let records = [
        FlashMenuItemRecord {
            token: fstr("m0"),
            title: fstr("Edit"),
            shortcut: fstr(""),
            parent: FLASH_MENU_ITEM_NO_PARENT,
            flags: FLASH_MENU_ITEM_FLAG_SUBMENU,
        },
        FlashMenuItemRecord {
            token: fstr("m1"),
            title: fstr("Select All"),
            shortcut: fstr("\u{2318}A"),
            parent: 0,
            flags: FLASH_MENU_ITEM_FLAG_CHECKED,
        },
    ];
    // SAFETY: `records` has 2 valid entries.
    let status = unsafe {
        flash_menu_items_set(
            core_on.raw,
            icon.as_ptr(),
            icon.len(),
            records.as_ptr(),
            records.len(),
            std::mem::size_of::<FlashMenuItemRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: pointers are valid.
    let status = unsafe { flash_search(core_on.raw, &raw const req, &raw mut qno, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    let mut got_count = None;
    for _ in 0..8 {
        if let Ok((kind, count)) = core_on.rx.recv_timeout(Duration::from_secs(2))
            && kind == FlashEventKind::Results as u32
        {
            got_count = Some(count);
            break;
        }
    }
    assert_eq!(got_count, Some(1));

    let mut act = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: pointers are valid.
    let status = unsafe {
        flash_activate(
            core_on.raw,
            qno,
            1,
            0,
            FlashPick::Primary as u32,
            &raw mut act,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(act.kind, FlashActionKind::PressMenuItem as u32);
    // SAFETY: `act.arg` is valid UTF-8 owned by the caller until `flash_string_free`.
    let arg_bytes = unsafe { std::slice::from_raw_parts(act.arg.ptr, act.arg.len) };
    assert_eq!(arg_bytes, b"m1");
    // SAFETY: `act.arg` came from `flash_activate`.
    unsafe { flash_string_free(act.arg) };
}
