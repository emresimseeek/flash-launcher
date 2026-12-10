//! FFI tests for `flash://` deeplinks (`flash_link_parse`, `flash_link_item_block`,
//! `flash_link_for`, and `FLASH_CONFIG_FLAG_LINK_ENTRIES`).

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use flash_ffi::{
    FLASH_CONFIG_FLAG_LINK_ENTRIES, FLASH_LINK_KIND_ITEM, FLASH_LINK_KIND_SEARCH, FlashAction,
    FlashActionKind, FlashConfig, FlashCore, FlashError, FlashEventKind, FlashLinkRecord,
    FlashListHeader, FlashListKind, FlashPick, FlashResultHeader, FlashRowActionKind,
    FlashRowActionRecordV2, FlashScope, FlashStatus, FlashStr, FlashTextRef, flash_activate,
    flash_core_free, flash_core_new, flash_error_free, flash_link_for, flash_link_item_block,
    flash_link_parse, flash_list_free, flash_results_free, flash_row_actions, flash_string_free,
    flash_test_fire_event,
};
use flash_testkit::Scratch;

fn fstr(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn read_text<'a>(header: *const FlashListHeader, t: FlashTextRef) -> &'a str {
    // SAFETY: `header` is a valid list block returned by the core and `t` points within its text area.
    let bytes = unsafe {
        let base = header.cast::<u8>().add((*header).text_offset as usize);
        std::slice::from_raw_parts(base.add(t.offset as usize), t.len as usize)
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        panic!("invalid UTF-8 in list text");
    };
    text
}

fn start_core(dir: &Scratch, flags: u64) -> *mut FlashCore {
    let path = dir.path().to_string_lossy().into_owned();
    let cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap_or(0),
        data_dir: fstr(&path),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg`, `core`, and `err` are valid stack locals for this call.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

#[test]
fn link_exports_check_null_core_and_reset_sentinels() {
    let sentinel_list = ptr::without_provenance_mut::<FlashListHeader>(0xAAAA_AAAA);
    let sentinel_block = ptr::without_provenance_mut::<FlashResultHeader>(0xAAAA_AAAA);
    let sentinel_str = FlashStr {
        ptr: ptr::without_provenance::<u8>(0xAAAA_AAAA),
        len: 0xAAAA_AAAA,
    };

    let mut out_list = sentinel_list;
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: testing NULL core contract with valid out pointers.
    let status = unsafe {
        flash_link_parse(
            ptr::null(),
            b"flash://search".as_ptr(),
            14,
            &raw mut out_list,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(out_list.is_null());
    // SAFETY: `err` was returned by the core on failure.
    unsafe { flash_error_free(err) };

    let mut out_block = sentinel_block;
    let mut err = ptr::null_mut();
    // SAFETY: testing NULL core contract with valid out pointers.
    let status = unsafe {
        flash_link_item_block(
            ptr::null(),
            b"commands:system.lock".as_ptr(),
            20,
            ptr::null(),
            0,
            &raw mut out_block,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(out_block.is_null());
    // SAFETY: `err` was returned by the core on failure.
    unsafe { flash_error_free(err) };

    let mut out_link = sentinel_str;
    let mut err = ptr::null_mut();
    // SAFETY: testing NULL core contract with valid out pointers.
    let status = unsafe {
        flash_link_for(
            ptr::null(),
            b"commands:system.lock".as_ptr(),
            20,
            &raw mut out_link,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(out_link.ptr.is_null());
    assert_eq!(out_link.len, 0);
    // SAFETY: `err` was returned by the core on failure.
    unsafe { flash_error_free(err) };
}

#[test]
fn link_exports_check_bad_utf8_and_reset_sentinels() {
    let dir = Scratch::new("ffi", "links-bad-utf8");
    let core = start_core(&dir, FLASH_CONFIG_FLAG_LINK_ENTRIES);
    let bad_utf8: [u8; 2] = [0xFF, 0xFE];

    let mut out_list = ptr::without_provenance_mut::<FlashListHeader>(0xAAAA_AAAA);
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and `bad_utf8` is readable for 2 bytes.
    let status = unsafe {
        flash_link_parse(
            core,
            bad_utf8.as_ptr(),
            bad_utf8.len(),
            &raw mut out_list,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(out_list.is_null());
    // SAFETY: `err` was returned by the core on failure.
    unsafe { flash_error_free(err) };

    let mut out_block = ptr::without_provenance_mut::<FlashResultHeader>(0xAAAA_AAAA);
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and `bad_utf8` is readable for 2 bytes.
    let status = unsafe {
        flash_link_item_block(
            core,
            bad_utf8.as_ptr(),
            bad_utf8.len(),
            ptr::null(),
            0,
            &raw mut out_block,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(out_block.is_null());
    // SAFETY: `err` was returned by the core on failure.
    unsafe { flash_error_free(err) };

    let mut out_link = FlashStr {
        ptr: ptr::without_provenance::<u8>(0xAAAA_AAAA),
        len: 0xAAAA_AAAA,
    };
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and `bad_utf8` is readable for 2 bytes.
    let status = unsafe {
        flash_link_for(
            core,
            bad_utf8.as_ptr(),
            bad_utf8.len(),
            &raw mut out_link,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(out_link.ptr.is_null());
    assert_eq!(out_link.len, 0);
    // SAFETY: `err` was returned by the core on failure.
    unsafe { flash_error_free(err) };

    // SAFETY: `core` is a live handle owned by this test.
    unsafe { flash_core_free(core) };
}

#[test]
fn link_parse_and_link_for_round_trip() {
    let dir = Scratch::new("ffi", "links-round-trip");
    let core = start_core(&dir, FLASH_CONFIG_FLAG_LINK_ENTRIES);

    let key = "commands:system.lock";
    let mut out_link = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    let mut err = ptr::null_mut();
    // SAFETY: `core` is live and `key` is valid UTF-8.
    let status = unsafe {
        flash_link_for(
            core,
            key.as_ptr(),
            key.len(),
            &raw mut out_link,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    // SAFETY: `out_link` is an owned UTF-8 string returned by `flash_link_for`.
    let bytes = unsafe { std::slice::from_raw_parts(out_link.ptr, out_link.len) };
    let Ok(link_str) = std::str::from_utf8(bytes).map(str::to_owned) else {
        panic!("invalid UTF-8 in link_for output");
    };
    assert_eq!(link_str, "flash://item/commands%3Asystem.lock");
    // SAFETY: `out_link` came from `flash_link_for`.
    unsafe { flash_string_free(out_link) };

    let mut list = ptr::null_mut();
    // SAFETY: `core` is live and `link_str` is readable for its length.
    let status = unsafe {
        flash_link_parse(
            core,
            link_str.as_ptr(),
            link_str.len(),
            &raw mut list,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!list.is_null());
    // SAFETY: `list` is a valid `FlashListKind::Link` block.
    unsafe {
        assert_eq!((*list).list_kind, FlashListKind::Link as u32);
        assert_eq!((*list).item_count, 1);
        let rec = ptr::read_unaligned(
            list.cast::<u8>()
                .add(size_of::<FlashListHeader>())
                .cast::<FlashLinkRecord>(),
        );
        assert_eq!(rec.kind, FLASH_LINK_KIND_ITEM);
        assert_eq!(rec.scope, FlashScope::Root as u32);
        assert_eq!(read_text(list, rec.text), "");
        assert_eq!(read_text(list, rec.item_key), key);
        flash_list_free(list);
    }

    let search_url = "flash://search?text=budget&scope=files";
    let mut list = ptr::null_mut();
    // SAFETY: `core` is live and `search_url` is readable.
    let status = unsafe {
        flash_link_parse(
            core,
            search_url.as_ptr(),
            search_url.len(),
            &raw mut list,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: `list` is a valid `FlashListKind::Link` block.
    unsafe {
        let rec = ptr::read_unaligned(
            list.cast::<u8>()
                .add(size_of::<FlashListHeader>())
                .cast::<FlashLinkRecord>(),
        );
        assert_eq!(rec.kind, FLASH_LINK_KIND_SEARCH);
        assert_eq!(rec.scope, FlashScope::Files as u32);
        assert_eq!(read_text(list, rec.text), "budget");
        assert_eq!(read_text(list, rec.item_key), "");
        flash_list_free(list);
        flash_core_free(core);
    }
}

#[test]
fn link_item_block_lists_copy_link_and_activates() {
    let dir = Scratch::new("ffi", "links-item-block");
    let core = start_core(&dir, FLASH_CONFIG_FLAG_LINK_ENTRIES);
    let key = "commands:system.lock";
    let mut err = ptr::null_mut();

    let mut block = ptr::null_mut();
    // SAFETY: `core` is live and `key` is readable.
    let status = unsafe {
        flash_link_item_block(
            core,
            key.as_ptr(),
            key.len(),
            ptr::null(),
            0,
            &raw mut block,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!block.is_null());
    // SAFETY: `block` is a valid result block returned by `flash_link_item_block`.
    let (query_no, block_no) = unsafe {
        assert_eq!((*block).item_count, 1);
        ((*block).query_no, (*block).block_no)
    };

    let mut actions = ptr::null_mut();
    // SAFETY: `core` is live and `actions` is a valid out pointer.
    let status =
        unsafe { flash_row_actions(core, query_no, block_no, 0, &raw mut actions, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    // SAFETY: `actions` is a valid `RowActions` list block.
    let has_copy_link = unsafe {
        let count = (*actions).item_count as usize;
        let stride = (*actions).record_size as usize;
        let base = actions.cast::<u8>().add(size_of::<FlashListHeader>());
        let found = (0..count).any(|i| {
            let rec = ptr::read_unaligned(base.add(i * stride).cast::<FlashRowActionRecordV2>());
            rec.v1.kind == FlashRowActionKind::CopyLink as u32
        });
        flash_list_free(actions);
        found
    };
    assert!(has_copy_link);

    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: `core` is live and `action` is a valid out pointer.
    let status = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            0,
            FlashPick::Primary as u32,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::System as u32);
    // SAFETY: `action.arg`, `block`, and `core` are owned by this test.
    unsafe {
        flash_string_free(action.arg);
        flash_results_free(block);
        flash_core_free(core);
    }
}

struct CallbackState {
    core: *mut FlashCore,
    ok: AtomicBool,
    done: Mutex<Option<mpsc::Sender<()>>>,
}

unsafe extern "C" fn reenter_callback(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    if kind == FlashEventKind::Results as u32 && !payload.is_null() {
        // SAFETY: result block payload is owned by the callback.
        unsafe { flash_results_free(payload.cast::<FlashResultHeader>().cast_mut()) };
    } else {
        return;
    }
    // SAFETY: `ctx` points to `CallbackState` alive for the core's lifetime.
    let state = unsafe { &*(ctx.cast::<CallbackState>()) };
    let mut err = ptr::null_mut();
    let mut list = ptr::null_mut();
    let url = "flash://search?text=ok";
    // SAFETY: `state.core` is live during the callback.
    let s1 = unsafe {
        flash_link_parse(
            state.core,
            url.as_ptr(),
            url.len(),
            &raw mut list,
            &raw mut err,
        )
    };
    if s1 == FlashStatus::Ok && !list.is_null() {
        // SAFETY: `list` came from `flash_link_parse`.
        unsafe { flash_list_free(list) };
    }
    let key = "commands:system.lock";
    let mut link = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    // SAFETY: `state.core` is live during the callback.
    let s2 = unsafe {
        flash_link_for(
            state.core,
            key.as_ptr(),
            key.len(),
            &raw mut link,
            &raw mut err,
        )
    };
    if s2 == FlashStatus::Ok {
        // SAFETY: `link` came from `flash_link_for`.
        unsafe { flash_string_free(link) };
    }
    if s1 == FlashStatus::Ok && s2 == FlashStatus::Ok {
        state.ok.store(true, Ordering::Release);
    }
    if let Ok(mut guard) = state.done.lock()
        && let Some(tx) = guard.take()
    {
        let _ = tx.send(());
    }
}

#[test]
fn link_parse_and_link_for_are_allowed_inside_event_callback() {
    let dir = Scratch::new("ffi", "links-callback");
    let path = dir.path().to_string_lossy().into_owned();
    let (tx, rx) = mpsc::channel();
    let mut state = Box::new(CallbackState {
        core: ptr::null_mut(),
        ok: AtomicBool::new(false),
        done: Mutex::new(Some(tx)),
    });
    let cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap_or(0),
        data_dir: fstr(&path),
        callback: Some(reenter_callback),
        ctx: (&raw mut *state).cast::<c_void>(),
        decimal_separator: 0,
        flags: 0,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg`, `core`, and `err` are valid stack locals.
    let created = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(created, FlashStatus::Ok);
    state.core = core;
    // SAFETY: `core` is live; fires a `Results` event to the callback.
    let fired = unsafe { flash_test_fire_event(core, &raw mut err) };
    assert_eq!(fired, FlashStatus::Ok);
    assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
    // SAFETY: `core` is live; freeing joins the search thread after the callback finishes.
    unsafe { flash_core_free(core) };
    assert!(state.ok.load(Ordering::Acquire));
}
