//! FFI integration tests for browser history, bookmarks, and `flash_bookmarks_supply`.

#![expect(
    unsafe_code,
    reason = "integration tests call extern \"C\" exports directly"
)]
use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;

use flash_ffi::{
    FLASH_BROWSER_FLAG_CAN_RELOAD, FLASH_BROWSER_TAB_FLAG_ACTIVE,
    FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW, FLASH_CONFIG_FLAG_BROWSER_TABS,
    FLASH_CONFIG_FLAG_BROWSERS, FLASH_PLUGIN_BOOKMARKS, FLASH_PLUGIN_BROWSER_HISTORY,
    FLASH_PLUGIN_BROWSER_TABS, FLASH_PLUGIN_BROWSERS_TAIL, FlashAction, FlashActionKind,
    FlashBookmarkRecord, FlashBookmarkSource, FlashBrowserState, FlashBrowserTab,
    FlashBrowserTabsFeed, FlashBrowserTabsState, FlashConfig, FlashCore, FlashError,
    FlashEventKind, FlashRecordKind, FlashResultHeader, FlashRowActionKind, FlashScope,
    FlashSearchRequest, FlashStatus, FlashStr, flash_activate, flash_address_bar_url,
    flash_bookmarks_supply, flash_browser_tabs_set, flash_core_free, flash_core_new,
    flash_error_free, flash_results_free, flash_scope_left, flash_scope_shown, flash_search,
    flash_string_free, flash_test_fire_event,
};

unsafe extern "C" fn noop_event(_ctx: *mut c_void, _kind: u32, _payload: *const c_void) {}

fn str_ref(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn new_browsers_core(dir: &std::path::Path, flags: u64) -> *mut FlashCore {
    let dir_s = dir.to_string_lossy();
    let cfg = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap_or(0),
        decimal_separator: 0,
        data_dir: str_ref(&dir_s),
        callback: Some(noop_event),
        ctx: ptr::null_mut(),
        flags,
        random_key: [0; 32],
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    assert!(!core.is_null());
    core
}

#[test]
fn browser_abi_constants_are_pinned() {
    assert_eq!(FLASH_CONFIG_FLAG_BROWSERS, 1_u64 << 54);
    assert_eq!(FLASH_PLUGIN_BROWSER_HISTORY, 45);
    assert_eq!(FLASH_PLUGIN_BOOKMARKS, 46);
    assert_eq!(FLASH_PLUGIN_BROWSERS_TAIL, 47);
    assert_eq!(FlashRecordKind::WebPage as u16, 40);
    assert_eq!(FlashRecordKind::Bookmark as u16, 41);
    assert_eq!(FlashRowActionKind::CopyUrl as u32, 58);
    assert_eq!(FlashScope::BrowserHistory as u32, 35);
    assert_eq!(FlashScope::Bookmarks as u32, 36);
    assert_eq!(FlashScope::BrowserTabs as u32, 38);
    assert_eq!(FLASH_CONFIG_FLAG_BROWSER_TABS, 1_u64 << 57);
    assert_eq!(FLASH_PLUGIN_BROWSER_TABS, 49);
    assert_eq!(FlashActionKind::BrowserTab as u32, 60);
    assert_eq!(FLASH_BROWSER_TAB_FLAG_ACTIVE, 1);
    assert_eq!(FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW, 2);
    assert_eq!(FLASH_BROWSER_FLAG_CAN_RELOAD, 1);
    assert_eq!(FlashBrowserTabsState::Listed as u32, 1);
    assert_eq!(FlashBrowserTabsState::Failed as u32, 6);
    assert_eq!(FlashBookmarkSource::Safari as u32, 1);
}

#[test]
fn bookmarks_supply_valid_invalid_and_sentinel() {
    let dir = flash_testkit::Scratch::new("flash-ffi", "browsers_supply");
    let core = new_browsers_core(dir.path(), FLASH_CONFIG_FLAG_BROWSERS);
    let safari = FlashBookmarkSource::Safari as u32;

    let sentinel = ptr::without_provenance_mut::<FlashError>(usize::from_ne_bytes(
        [0xAA; std::mem::size_of::<usize>()],
    ));
    let mut err = sentinel;
    // Empty supply with NULL records succeeds and resets out_err.
    // SAFETY: valid core handle; NULL records allowed when count is 0.
    let st = unsafe { flash_bookmarks_supply(core, safari, ptr::null(), 0, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    // Valid Safari bookmark record succeeds.
    let rec = FlashBookmarkRecord {
        id: str_ref("saf-uuid-1"),
        title: str_ref("Apple Developer"),
        url: str_ref("https://developer.apple.com/"),
        folder: str_ref("Favorites\nReading List"),
    };
    err = sentinel;
    // SAFETY: valid core and single readable record.
    let st = unsafe { flash_bookmarks_supply(core, safari, &raw const rec, 1, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    // NULL core is INVALID_ARGUMENT.
    err = sentinel;
    // SAFETY: testing NULL core refusal.
    let st = unsafe { flash_bookmarks_supply(ptr::null(), safari, ptr::null(), 0, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error returned by flash_bookmarks_supply.
    unsafe { flash_error_free(err) };

    // Unknown source (0) is INVALID_ARGUMENT.
    err = sentinel;
    // SAFETY: testing unknown source refusal.
    let st = unsafe { flash_bookmarks_supply(core, 0, ptr::null(), 0, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error returned by flash_bookmarks_supply.
    unsafe { flash_error_free(err) };

    // Nonzero count with NULL records is INVALID_ARGUMENT.
    err = sentinel;
    // SAFETY: testing NULL records with count > 0.
    let st = unsafe { flash_bookmarks_supply(core, safari, ptr::null(), 1, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error returned by flash_bookmarks_supply.
    unsafe { flash_error_free(err) };

    // Empty id is INVALID_ARGUMENT.
    let bad_id = FlashBookmarkRecord {
        id: str_ref(""),
        title: str_ref("T"),
        url: str_ref("https://example.com/"),
        folder: str_ref(""),
    };
    err = sentinel;
    // SAFETY: valid core and record.
    let st = unsafe { flash_bookmarks_supply(core, safari, &raw const bad_id, 1, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error returned by flash_bookmarks_supply.
    unsafe { flash_error_free(err) };

    // scope_left accepts both new browser scopes.
    err = sentinel;
    // SAFETY: valid core handle.
    let st = unsafe { flash_scope_left(core, FlashScope::BrowserHistory as u32, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    err = sentinel;
    // SAFETY: valid core handle.
    let st = unsafe { flash_scope_left(core, FlashScope::Bookmarks as u32, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: live handle from flash_core_new.
    unsafe { flash_core_free(core) };
}

#[test]
fn bookmarks_supply_rejects_oversized_lengths_before_slice_read() {
    let dir = flash_testkit::Scratch::new("flash-ffi", "browsers_oversized");
    let core = new_browsers_core(dir.path(), FLASH_CONFIG_FLAG_BROWSERS);
    let safari = FlashBookmarkSource::Safari as u32;
    let sentinel = ptr::without_provenance_mut::<FlashError>(usize::from_ne_bytes(
        [0xAA; std::mem::size_of::<usize>()],
    ));

    // Only 1 byte is actually backed; oversized lengths (including usize::MAX) must be rejected
    // before `slice::from_raw_parts` is called.
    let single_byte = b"a".as_ptr();
    let max_id = flash_core::plugins::browsers::limits::MAX_BOOKMARK_ID_BYTES;
    let max_url = flash_core::plugins::browsers::limits::MAX_URL_BYTES;
    let max_str = flash_core::abi::MAX_APP_STRING_BYTES;
    let make = |id, title, url, folder| FlashBookmarkRecord {
        id,
        title,
        url,
        folder,
    };
    let ok_id = str_ref("saf-1");
    let ok_title = str_ref("T");
    let ok_url = str_ref("https://example.com/");
    let ok_folder = str_ref("");
    let bad = |len| FlashStr {
        ptr: single_byte,
        len,
    };
    let cases = [
        make(bad(max_id + 1), ok_title, ok_url, ok_folder),
        make(bad(usize::MAX), ok_title, ok_url, ok_folder),
        make(ok_id, bad(max_str + 1), ok_url, ok_folder),
        make(ok_id, bad(usize::MAX), ok_url, ok_folder),
        make(ok_id, ok_title, bad(max_url + 1), ok_folder),
        make(ok_id, ok_title, bad(usize::MAX), ok_folder),
        make(ok_id, ok_title, ok_url, bad(max_str + 1)),
        make(ok_id, ok_title, ok_url, bad(usize::MAX)),
    ];

    for rec in cases {
        let mut err = sentinel;
        // SAFETY: valid core and single FlashBookmarkRecord; oversized FlashStr len is rejected before reading.
        let st = unsafe { flash_bookmarks_supply(core, safari, &raw const rec, 1, &raw mut err) };
        assert_eq!(st, FlashStatus::InvalidArgument);
        assert!(!err.is_null());
        assert_ne!(err, sentinel);
        // SAFETY: error returned by flash_bookmarks_supply.
        unsafe { flash_error_free(err) };
    }

    for bad_count in [
        u32::try_from(flash_core::plugins::browsers::limits::MAX_SUPPLIED_BOOKMARKS + 1).unwrap(),
        u32::MAX,
    ] {
        let valid_rec = make(ok_id, ok_title, ok_url, ok_folder);
        let mut err = sentinel;
        // SAFETY: valid core; oversized count is rejected before `slice::from_raw_parts`.
        let st = unsafe {
            flash_bookmarks_supply(core, safari, &raw const valid_rec, bad_count, &raw mut err)
        };
        assert_eq!(st, FlashStatus::InvalidArgument);
        assert!(!err.is_null());
        assert_ne!(err, sentinel);
        // SAFETY: error returned by flash_bookmarks_supply.
        unsafe { flash_error_free(err) };
    }

    // SAFETY: live handle from flash_core_new.
    unsafe { flash_core_free(core) };
}

fn sentinel_ptr<T>() -> *mut T {
    ptr::without_provenance_mut::<T>(usize::from_ne_bytes([0xAA; std::mem::size_of::<usize>()]))
}

struct TabsHandle {
    core: *mut FlashCore,
    _tx: Box<std::sync::mpsc::Sender<(u64, u64, u32)>>,
    rx: std::sync::mpsc::Receiver<(u64, u64, u32)>,
}

unsafe extern "C" fn collect_tabs_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    if kind == FlashEventKind::Results as u32 && !payload.is_null() {
        // SAFETY: callback contract hands ownership of FlashResultHeader to app.
        let hdr = unsafe { &*payload.cast::<FlashResultHeader>() };
        // SAFETY: `ctx` is `&std::sync::mpsc::Sender<(u64, u64, u32)>` alive for core lifetime.
        let tx = unsafe { &*ctx.cast::<std::sync::mpsc::Sender<(u64, u64, u32)>>() };
        let _ = tx.send((hdr.query_no, hdr.block_no, hdr.item_count));
        // SAFETY: free the result block immediately after inspecting header.
        unsafe { flash_results_free(payload.cast_mut().cast()) };
    }
}

fn empty_tabs_feed() -> FlashBrowserTabsFeed {
    FlashBrowserTabsFeed {
        struct_size: u32::try_from(std::mem::size_of::<FlashBrowserTabsFeed>()).unwrap_or(0),
        tab_count: 0,
        tabs: ptr::null(),
        state_count: 0,
        reserved: 0,
        states: ptr::null(),
    }
}

fn start_tabs_core(dir: &std::path::Path) -> TabsHandle {
    let (tx, rx) = std::sync::mpsc::channel::<(u64, u64, u32)>();
    let tx_box = Box::new(tx);
    let tx_ptr = (&raw const *tx_box).cast_mut().cast::<c_void>();
    let dir_s = dir.to_string_lossy();
    let cfg = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap_or(0),
        decimal_separator: 0,
        data_dir: str_ref(&dir_s),
        callback: Some(collect_tabs_event),
        ctx: tx_ptr,
        flags: FLASH_CONFIG_FLAG_BROWSERS | FLASH_CONFIG_FLAG_BROWSER_TABS,
        random_key: [0; 32],
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    TabsHandle {
        core,
        _tx: tx_box,
        rx,
    }
}

fn tabs_search_count(
    core: *mut FlashCore,
    rx: &std::sync::mpsc::Receiver<(u64, u64, u32)>,
) -> (u64, u64, u32) {
    let req = FlashSearchRequest {
        struct_size: u32::try_from(std::mem::size_of::<FlashSearchRequest>()).unwrap_or(0),
        text: str_ref(""),
        scope: FlashScope::BrowserTabs as u32,
        limit: 0,
        offset: 0,
        plugin: str_ref(""),
        clip_kinds: 0,
        reserved: 0,
        tag: str_ref(""),
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut q = 0_u64;
    let mut e = sentinel_ptr::<FlashError>();
    // SAFETY: valid request and out pointers.
    let status = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut e) };
    assert_eq!(status, FlashStatus::Ok);
    let Ok((rq, rb, count)) = rx.recv_timeout(std::time::Duration::from_secs(5)) else {
        panic!("missing tab search results");
    };
    assert_eq!(rq, q);
    (rq, rb, count)
}

#[test]
fn browser_tabs_feed_searches_activates_and_clears() {
    let dir = flash_testkit::Scratch::new("flash-ffi", "browser_tabs_feed");
    let handle = start_tabs_core(dir.path());
    let core = handle.core;
    let feed_empty = empty_tabs_feed();
    let mut e = sentinel_ptr::<FlashError>();
    // SAFETY: valid core and empty feed.
    let st = unsafe { flash_browser_tabs_set(core, &raw const feed_empty, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(e.is_null());
    // SAFETY: valid core and scope.
    let st = unsafe { flash_scope_shown(core, FlashScope::BrowserTabs as u32, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);

    let tab = FlashBrowserTab {
        app: str_ref("com.apple.Safari"),
        window: str_ref("42"),
        tab: str_ref("2"),
        title: str_ref("Apple"),
        url: str_ref("https://apple.com/"),
        flags: FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW | FLASH_BROWSER_TAB_FLAG_ACTIVE,
        reserved: 0,
    };
    let st_rec = FlashBrowserState {
        app: str_ref("com.apple.Safari"),
        state: FlashBrowserTabsState::Listed as u32,
        flags: 0,
    };
    let good_feed = FlashBrowserTabsFeed {
        struct_size: u32::try_from(std::mem::size_of::<FlashBrowserTabsFeed>()).unwrap_or(0),
        tab_count: 1,
        tabs: &raw const tab,
        state_count: 1,
        reserved: 0,
        states: &raw const st_rec,
    };
    e = sentinel_ptr::<FlashError>();
    // SAFETY: valid core and feed.
    let st = unsafe { flash_browser_tabs_set(core, &raw const good_feed, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(e.is_null());

    let (rq, rb, count) = tabs_search_count(core, &handle.rx);
    assert_eq!(count, 1);
    let mut act = FlashAction {
        kind: 0,
        arg: str_ref(""),
    };
    // SAFETY: valid core, query/block ids, and out pointers.
    let st = unsafe { flash_activate(core, rq, rb, 0, 0, &raw mut act, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(act.kind, FlashActionKind::BrowserTab as u32);
    // SAFETY: owned FlashStr returned by flash_activate.
    let arg_bytes = unsafe { std::slice::from_raw_parts(act.arg.ptr, act.arg.len) };
    assert_eq!(
        std::str::from_utf8(arg_bytes),
        Ok("switch\ncom.apple.Safari\n42\n2\nhttps://apple.com/")
    );
    // SAFETY: owned FlashStr from flash_activate.
    unsafe { flash_string_free(act.arg) };

    e = sentinel_ptr::<FlashError>();
    // SAFETY: valid core and empty feed.
    let st = unsafe { flash_browser_tabs_set(core, &raw const feed_empty, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(e.is_null());
    assert_eq!(tabs_search_count(core, &handle.rx).2, 0);

    // SAFETY: live handle from flash_core_new.
    unsafe { flash_core_free(core) };
}

#[test]
fn browser_tabs_invalid_feeds_and_scope_gate() {
    let dir = flash_testkit::Scratch::new("flash-ffi", "browser_tabs_guards");
    let handle = start_tabs_core(dir.path());
    let core = handle.core;
    let mut e = sentinel_ptr::<FlashError>();
    // SAFETY: valid core and scope.
    let st = unsafe { flash_scope_shown(core, FlashScope::BrowserTabs as u32, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    let tab = FlashBrowserTab {
        app: str_ref("com.apple.Safari"),
        window: str_ref("42"),
        tab: str_ref("2"),
        title: str_ref("Apple"),
        url: str_ref("https://apple.com/"),
        flags: FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW | FLASH_BROWSER_TAB_FLAG_ACTIVE,
        reserved: 0,
    };
    let st_rec = FlashBrowserState {
        app: str_ref("com.apple.Safari"),
        state: FlashBrowserTabsState::Listed as u32,
        flags: 0,
    };
    let good_feed = FlashBrowserTabsFeed {
        struct_size: u32::try_from(std::mem::size_of::<FlashBrowserTabsFeed>()).unwrap_or(0),
        tab_count: 1,
        tabs: &raw const tab,
        state_count: 1,
        reserved: 0,
        states: &raw const st_rec,
    };
    // SAFETY: valid core and feed.
    let st = unsafe { flash_browser_tabs_set(core, &raw const good_feed, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);

    let bad_reserved = FlashBrowserTabsFeed {
        reserved: 1,
        ..good_feed
    };
    let short_feed = FlashBrowserTabsFeed {
        struct_size: 28,
        ..good_feed
    };
    for (core_arg, feed_arg) in [
        (core.cast_const(), &raw const bad_reserved),
        (core.cast_const(), &raw const short_feed),
        (core.cast_const(), ptr::null()),
        (ptr::null(), &raw const good_feed),
    ] {
        e = sentinel_ptr::<FlashError>();
        // SAFETY: intentionally invalid args under C ABI contract.
        let st = unsafe { flash_browser_tabs_set(core_arg, feed_arg, &raw mut e) };
        assert_eq!(st, FlashStatus::InvalidArgument);
        assert!(!e.is_null());
        // SAFETY: error allocated by core.
        unsafe { flash_error_free(e) };
    }
    assert_eq!(tabs_search_count(core, &handle.rx).2, 1);

    // Non-empty feed outside BrowserTabs scope is dropped.
    e = sentinel_ptr::<FlashError>();
    // SAFETY: valid core and scope.
    let st = unsafe { flash_scope_left(core, FlashScope::BrowserTabs as u32, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    // SAFETY: valid core and feed.
    let st = unsafe { flash_browser_tabs_set(core, &raw const good_feed, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    // SAFETY: valid core and scope.
    let st = unsafe { flash_scope_shown(core, FlashScope::BrowserTabs as u32, &raw mut e) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(tabs_search_count(core, &handle.rx).2, 0);

    // SAFETY: live handle from flash_core_new.
    unsafe { flash_core_free(core) };
}

unsafe extern "C" fn tabs_while_freed(ctx: *mut c_void, kind: u32, payload: *const c_void) {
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
    let feed = empty_tabs_feed();
    let status = common::wait_until_cancelled(|| {
        let mut e: *mut FlashError = ptr::null_mut();
        // SAFETY: valid core pointer during in-flight `flash_core_free`.
        let st = unsafe { flash_browser_tabs_set(core, &raw const feed, &raw mut e) };
        if !e.is_null() {
            // SAFETY: error allocated by core.
            unsafe { flash_error_free(e) };
        }
        st
    });
    let mut url_out = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    let mut url_err: *mut FlashError = ptr::null_mut();
    // SAFETY: core is in shutdown (`flash_browser_tabs_set` already observed `Cancelled`).
    let url_status = unsafe {
        flash_address_bar_url(
            core,
            b"example.com".as_ptr(),
            11,
            &raw mut url_out,
            &raw mut url_err,
        )
    };
    if !url_err.is_null() {
        // SAFETY: error allocated by core.
        unsafe { flash_error_free(url_err) };
    }
    probe
        .observed
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .extend([status, url_status]);
}

#[test]
fn browser_tabs_set_after_free_started_is_cancelled() {
    let dir = flash_testkit::Scratch::new("flash-ffi", "browser_tabs_cancelled");
    let dir_str = dir.path().to_string_lossy();
    let probe = common::FreeProbe::new(Vec::<FlashStatus>::new());
    let cfg = common::config(
        &dir_str,
        Some(tabs_while_freed),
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
    let st = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(st, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; callback calls exports while this waits.
    unsafe { flash_core_free(core) };
    assert_eq!(
        *probe
            .observed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        [FlashStatus::Cancelled, FlashStatus::Cancelled]
    );
}

#[test]
fn address_bar_url_table_and_contracts() {
    let dir = flash_testkit::Scratch::new("flash-ffi", "address_bar_url");
    let core = new_browsers_core(dir.path(), 0);
    let sentinel_str = FlashStr {
        ptr: b"sentinel".as_ptr(),
        len: 8,
    };

    for (input, want) in [
        ("github.com/x", "https://github.com/x"),
        ("https://a.b/c?d", "https://a.b/c?d"),
        ("localhost:8080/x", "https://localhost:8080/x"),
        ("www.example.com", "https://www.example.com"),
    ] {
        let mut out = sentinel_str;
        let mut e = sentinel_ptr::<FlashError>();
        // SAFETY: valid core and buffers.
        let st = unsafe {
            flash_address_bar_url(core, input.as_ptr(), input.len(), &raw mut out, &raw mut e)
        };
        assert_eq!(st, FlashStatus::Ok, "{input}");
        assert!(e.is_null());
        // SAFETY: owned output FlashStr.
        let bytes = unsafe { std::slice::from_raw_parts(out.ptr, out.len) };
        assert_eq!(std::str::from_utf8(bytes), Ok(want));
        // SAFETY: owned output FlashStr freed once.
        unsafe { flash_string_free(out) };
    }

    for miss in [
        "search words",
        "chrome://settings",
        "about:blank",
        "file:///C:/x",
        "",
    ] {
        let mut out = sentinel_str;
        let mut e = sentinel_ptr::<FlashError>();
        // SAFETY: valid core and buffers.
        let st = unsafe {
            flash_address_bar_url(core, miss.as_ptr(), miss.len(), &raw mut out, &raw mut e)
        };
        assert_eq!(st, FlashStatus::NotFound, "{miss:?}");
        assert!(out.ptr.is_null() && out.len == 0);
        assert!(!e.is_null());
        // SAFETY: allocated error.
        unsafe { flash_error_free(e) };
    }

    let over = "a".repeat(8_193);
    let text_ok = b"a.b";
    let mut out = sentinel_str;
    for (c, ptr_arg, len_arg, out_ptr) in [
        (core.cast_const(), over.as_ptr(), over.len(), &raw mut out),
        (ptr::null(), text_ok.as_ptr(), 3, &raw mut out),
        (core.cast_const(), text_ok.as_ptr(), 3, ptr::null_mut()),
        (core.cast_const(), ptr::null(), 3, &raw mut out),
    ] {
        out = sentinel_str;
        let mut e = sentinel_ptr::<FlashError>();
        // SAFETY: intentionally invalid args under C ABI contract.
        let st = unsafe { flash_address_bar_url(c, ptr_arg, len_arg, out_ptr, &raw mut e) };
        assert_eq!(st, FlashStatus::InvalidArgument);
        if !out_ptr.is_null() {
            assert!(out.ptr.is_null() && out.len == 0);
        }
        assert!(!e.is_null());
        // SAFETY: allocated error.
        unsafe { flash_error_free(e) };
    }

    // SAFETY: live handle from flash_core_new.
    unsafe { flash_core_free(core) };
}
