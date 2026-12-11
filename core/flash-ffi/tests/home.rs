//! The empty window's exports called the way an app calls them: outs reset first and again on
//! failure, argument checks, sizes and the pin and hidden-suggestion lists.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;

use common::{events_core, flash_str, new_core, owned_app, sync, take_error, temp_dir, view};
use flash_ffi::{
    FLASH_HOME_FLAG_RECENT, FLASH_HOME_FLAG_WHATS_NEW, FlashCore, FlashHomeRequest,
    FlashHomeSections, FlashListHeader, FlashListKind, FlashResultHeader, FlashStatus, FlashStr,
    flash_core_free, flash_home, flash_list_free, flash_pin_list, flash_pin_remove, flash_pin_set,
    flash_results_free, flash_row_item_key, flash_string_free, flash_suggestion_hide,
    flash_suggestion_unhide_all, flash_test_fire_event,
};

const SENTINEL: usize = 0xAAAA_AAAA_AAAA_AAAA;

fn request(limit: u32, flags: u32) -> FlashHomeRequest {
    FlashHomeRequest {
        struct_size: 12,
        suggestion_limit: limit,
        flags,
        fill_rows: 0,
    }
}

/// One `flash_home` call with 0xAA sentinels in every out.
struct HomeCall {
    status: FlashStatus,
    kind: u32,
    block: *mut FlashResultHeader,
    sections: [u8; 40],
}

fn home_raw(core: *const FlashCore, req: *const FlashHomeRequest, sections_size: u32) -> HomeCall {
    let mut block = SENTINEL as *mut FlashResultHeader;
    let mut sections = [0xAA_u8; 40];
    let mut err = ptr::null_mut();
    // SAFETY: every out is a valid local; `sections` has 40 writable bytes, at least any size
    // these tests pass.
    let status = unsafe {
        flash_home(
            core,
            req,
            &raw mut block,
            sections.as_mut_ptr().cast(),
            sections_size,
            &raw mut err,
        )
    };
    let kind = take_error(err).0;
    HomeCall {
        status,
        kind,
        block,
        sections,
    }
}

fn u32s(bytes: &[u8]) -> [u32; 4] {
    [0, 4, 8, 12].map(|at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()))
}

fn key_of(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) -> (FlashStatus, String) {
    let mut out = FlashStr {
        ptr: SENTINEL as *const u8,
        len: 7,
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core and valid locals.
    let status =
        unsafe { flash_row_item_key(core, query_no, block_no, row, &raw mut out, &raw mut err) };
    take_error(err);
    if status != FlashStatus::Ok {
        assert!(out.ptr.is_null() && out.len == 0, "out_key not reset");
        return (status, String::new());
    }
    let key = flash_str(out);
    // SAFETY: owned by the app, freed once.
    unsafe { flash_string_free(out) };
    (status, key)
}

fn pin(core: *const FlashCore, key: &str, position: u32) -> (FlashStatus, u32) {
    let mut err = ptr::null_mut();
    // SAFETY: live core; `key` outlives the call.
    let status = unsafe { flash_pin_set(core, key.as_ptr(), key.len(), position, &raw mut err) };
    (status, take_error(err).0)
}

fn pins(core: *const FlashCore) -> Vec<String> {
    let mut list: *mut FlashListHeader = SENTINEL as *mut FlashListHeader;
    let mut err = ptr::null_mut();
    // SAFETY: live core and valid locals.
    let status = unsafe { flash_pin_list(core, &raw mut list, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{}", take_error(err).1);
    // SAFETY: a live list block, read in place and freed once below.
    let keys = unsafe {
        let h = &*list;
        assert_eq!(h.list_kind, FlashListKind::Pins as u32);
        assert_eq!(h.record_size, 8);
        let base = list.cast::<u8>();
        (0..h.item_count as usize)
            .map(|i| {
                let rec = base.add(24 + 8 * i);
                let off = rec.cast::<u32>().read_unaligned() as usize;
                let len = rec.add(4).cast::<u32>().read_unaligned() as usize;
                let text = base.add(h.text_offset as usize + off);
                String::from_utf8(std::slice::from_raw_parts(text, len).to_vec()).unwrap()
            })
            .collect()
    };
    // SAFETY: freed once.
    unsafe { flash_list_free(list) };
    keys
}

fn titles(block: *const FlashResultHeader) -> Vec<String> {
    // SAFETY: a live block from flash_home.
    let v = unsafe { view(block) };
    v.records
        .iter()
        .map(|r| v.text(r.title).to_owned())
        .collect()
}

#[test]
fn home_writes_its_block_and_at_most_its_sections_version() {
    let (core, events, _rx) = events_core("home-ok");
    assert_eq!(
        sync(core, &[owned_app("com.apple.Safari", "Safari")]).0,
        FlashStatus::Ok
    );
    assert_eq!(
        pin(core, "apps:com.apple.Safari", u32::MAX),
        (FlashStatus::Ok, 0)
    );
    let req = request(0, FLASH_HOME_FLAG_WHATS_NEW);
    // A caller from before the commands part passes 16 bytes and is never overrun.
    let call = home_raw(core, &raw const req, 16);
    assert_eq!(call.status, FlashStatus::Ok);
    assert_eq!(u32s(&call.sections), [16, 1, 1, 0]);
    assert_eq!(
        &call.sections[16..],
        &[0xAA_u8; 24],
        "only 16 bytes written"
    );
    // SAFETY: freed once.
    unsafe { flash_results_free(call.block) };
    // A larger buffer gets the 36 bytes of this version and nothing past them.
    let call = home_raw(core, &raw const req, 40);
    assert_eq!(call.status, FlashStatus::Ok);
    assert_eq!(u32s(&call.sections), [36, 1, 1, 0]);
    assert_eq!(
        &call.sections[16..20],
        &[0_u8; 4],
        "no commands without fill_rows"
    );
    assert_eq!(&call.sections[20..24], &[0_u8; 4], "no store notices");
    assert_eq!(&call.sections[24..28], &[0_u8; 4], "no upcoming events");
    assert_eq!(&call.sections[28..32], &[0_u8; 4], "no upcoming window");
    assert_eq!(&call.sections[32..36], &[0_u8; 4], "no recent without flag");
    assert_eq!(&call.sections[36..], &[0xAA_u8; 4], "only 36 bytes written");
    let block = call.block;
    let got = titles(block);
    assert!(got[0].starts_with("What's New in Flash "), "{got:?}");
    assert_eq!(got[1], "Safari");
    // SAFETY: a live block.
    let (query_no, block_no) = unsafe { ((*block).query_no, (*block).block_no) };
    assert!(block_no > 0);
    assert_eq!(
        key_of(core, query_no, block_no, 1),
        (FlashStatus::Ok, "apps:com.apple.Safari".to_owned())
    );
    assert_eq!(
        key_of(core, query_no, block_no, 2).0,
        FlashStatus::InvalidArgument
    );
    assert_eq!(
        key_of(core, query_no, block_no + 1, 0).0,
        FlashStatus::NotFound
    );
    // SAFETY: the caller owns the block and frees it once; then the core.
    unsafe {
        flash_results_free(block);
        flash_core_free(core);
    }
    drop(events);
}

#[test]
fn fill_rows_is_read_only_from_a_sixteen_byte_request() {
    let (core, events, _rx) = events_core("home-fill-prefix");
    // A 12-byte caller's fourth field is never read, whatever the memory after it holds: 65 would
    // be refused.
    let mut req = request(0, 0);
    req.fill_rows = 65;
    let call = home_raw(core, &raw const req, 20);
    assert_eq!(call.status, FlashStatus::Ok);
    assert_eq!(&call.sections[16..20], &[0_u8; 4], "no commands");
    // SAFETY: freed once.
    unsafe { flash_results_free(call.block) };
    // Read from 16 bytes it is over the cap; the failed call zeroes min(size, 36) bytes only.
    req.struct_size = 16;
    let call = home_raw(core, &raw const req, 40);
    assert_eq!(call.status, FlashStatus::InvalidArgument);
    assert_eq!(&call.sections[..36], &[0_u8; 36]);
    assert_eq!(
        &call.sections[36..],
        &[0xAA_u8; 4],
        "nothing past this version's size"
    );
    // SAFETY: freed once, before its events box.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn a_newer_request_size_is_read_as_its_known_prefix() {
    #[repr(C)]
    struct Newer {
        v1: FlashHomeRequest,
        extra: u64,
    }
    let core = new_core(
        temp_dir("home-newer").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    let newer = Newer {
        v1: FlashHomeRequest {
            struct_size: u32::try_from(size_of::<Newer>()).unwrap(),
            suggestion_limit: 3,
            flags: 0,
            fill_rows: 0,
        },
        extra: u64::MAX,
    };
    let call = home_raw(core, (&raw const newer).cast(), 40);
    assert_eq!(call.status, FlashStatus::Ok);
    assert_eq!(
        u32s(&call.sections),
        [36, 1, 0, 0],
        "a cold start: the settings row"
    );
    assert_eq!(&call.sections[36..], &[0xAA_u8; 4]);
    assert_eq!(titles(call.block), ["Flash Settings"]);
    // SAFETY: freed once each.
    unsafe {
        flash_results_free(call.block);
        flash_core_free(core);
    }
}

#[test]
fn bad_home_arguments_are_invalid_and_reset_every_out() {
    let core = new_core(
        temp_dir("home-bad").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    let good = request(0, 0);
    let short = FlashHomeRequest {
        struct_size: 11,
        ..good
    };
    let cases: [(*const FlashCore, FlashHomeRequest, u32); 4] = [
        (ptr::null(), good, 16),
        (core, short, 16),
        (core, request(13, 0), 16),
        (core, request(0, 4), 16),
    ];
    for (c, req, size) in cases {
        let call = home_raw(c, &raw const req, size);
        assert_eq!((call.status, call.kind), (FlashStatus::InvalidArgument, 1));
        assert!(call.block.is_null(), "out_block not reset");
        assert_eq!(&call.sections[..16], &[0_u8; 16], "sections not zeroed");
        assert_eq!(&call.sections[16..], &[0xAA_u8; 24]);
    }
    // A NULL request.
    let call = home_raw(core, ptr::null(), 16);
    assert_eq!(call.status, FlashStatus::InvalidArgument);
    assert!(call.block.is_null());
    assert_eq!(&call.sections[..16], &[0_u8; 16]);
    // A sections size below 16 writes nothing at all.
    let call = home_raw(core, &raw const good, 15);
    assert_eq!(call.status, FlashStatus::InvalidArgument);
    assert!(call.block.is_null());
    assert_eq!(call.sections, [0xAA_u8; 40]);
    // NULL out_block and NULL out_sections.
    let mut sections = FlashHomeSections::default();
    let mut block = ptr::null_mut();
    // SAFETY: NULL on purpose; the other pointers are valid locals.
    unsafe {
        assert_eq!(
            flash_home(
                core,
                &raw const good,
                ptr::null_mut(),
                &raw mut sections,
                16,
                ptr::null_mut()
            ),
            FlashStatus::InvalidArgument
        );
        assert_eq!(
            flash_home(
                core,
                &raw const good,
                &raw mut block,
                ptr::null_mut(),
                16,
                ptr::null_mut()
            ),
            FlashStatus::InvalidArgument
        );
    }
    assert!(block.is_null());
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

/// Every bit beyond the known Home flags is refused, so a newer app's flag never means something
/// else to an older core by accident.
#[test]
fn unknown_flag_bit_is_invalid() {
    let core = new_core(
        temp_dir("home-flags").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    for bit in 2..32 {
        let req = request(0, 1 << bit);
        let call = home_raw(core, &raw const req, 16);
        assert_eq!(call.status, FlashStatus::InvalidArgument, "bit {bit}");
        assert!(call.block.is_null());
    }
    for flag in [
        FLASH_HOME_FLAG_WHATS_NEW,
        FLASH_HOME_FLAG_RECENT,
        FLASH_HOME_FLAG_WHATS_NEW | FLASH_HOME_FLAG_RECENT,
    ] {
        let req = request(0, flag);
        let call = home_raw(core, &raw const req, 36);
        assert_eq!(call.status, FlashStatus::Ok);
        // SAFETY: the block came from this call and is freed once.
        unsafe { flash_results_free(call.block) };
    }
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn row_item_key_resets_its_out_and_checks_arguments() {
    let core = new_core(
        temp_dir("row-key-bad").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    assert_eq!(key_of(ptr::null(), 1, 1, 0).0, FlashStatus::InvalidArgument);
    assert_eq!(key_of(core, 0, 0, 0).0, FlashStatus::NotFound);
    let mut err = ptr::null_mut();
    // SAFETY: NULL out on purpose.
    let s = unsafe { flash_row_item_key(core, 1, 1, 0, ptr::null_mut(), &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::InvalidArgument, 1));
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn pins_and_hides_follow_the_plugin_rules() {
    let core = new_core(temp_dir("pins").to_str().unwrap(), None, ptr::null_mut());
    assert_eq!(pins(core), Vec::<String>::new());
    assert_eq!(
        pin(core, "apps:com.apple.Safari", u32::MAX),
        (FlashStatus::Ok, 0)
    );
    assert_eq!(pin(core, "commands:system.lock", 0), (FlashStatus::Ok, 0));
    assert_eq!(
        pins(core),
        ["commands:system.lock", "apps:com.apple.Safari"]
    );
    assert_eq!(pin(core, "files:/a", 0), (FlashStatus::InvalidArgument, 1));
    let bad = [0xff_u8, 0xfe];
    let mut err = ptr::null_mut();
    // SAFETY: live core; two readable bytes that are not UTF-8.
    let s = unsafe { flash_pin_set(core, bad.as_ptr(), bad.len(), 0, &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::InvalidArgument, 1));
    let key = "apps:com.apple.Safari";
    // SAFETY: live core; `key` outlives each call.
    unsafe {
        assert_eq!(
            flash_pin_remove(core, key.as_ptr(), key.len(), ptr::null_mut()),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_pin_remove(core, key.as_ptr(), key.len(), ptr::null_mut()),
            FlashStatus::NotFound
        );
        assert_eq!(
            flash_suggestion_hide(core, key.as_ptr(), key.len(), ptr::null_mut()),
            FlashStatus::Ok
        );
        let link = "quicklinks:1";
        assert_eq!(
            flash_suggestion_hide(core, link.as_ptr(), link.len(), ptr::null_mut()),
            FlashStatus::InvalidArgument
        );
        assert_eq!(
            flash_suggestion_unhide_all(core, ptr::null_mut()),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_suggestion_unhide_all(ptr::null(), ptr::null_mut()),
            FlashStatus::InvalidArgument
        );
    }
    let mut list: *mut FlashListHeader = SENTINEL as *mut FlashListHeader;
    // SAFETY: NULL core on purpose; `list` is a valid local.
    let s = unsafe { flash_pin_list(ptr::null(), &raw mut list, ptr::null_mut()) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(list.is_null(), "out_list not reset");
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

unsafe extern "C" fn home_while_freed(ctx: *mut c_void, _kind: u32, _payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<common::FreeProbe<Option<FlashStatus>>>() };
    probe.wait_until_freeing();
    if probe.observed.lock().unwrap().is_some() {
        return;
    }
    let core = probe.core.load(Ordering::SeqCst);
    let req = request(0, 0);
    let status = common::wait_until_cancelled(|| {
        let call = home_raw(core, &raw const req, flash_ffi::FLASH_HOME_SECTIONS_V1_SIZE);
        if call.status == FlashStatus::Cancelled {
            assert!(call.block.is_null());
        } else {
            // SAFETY: freed once when the call succeeded before shutdown took effect.
            unsafe { flash_results_free(call.block) };
        }
        call.status
    });
    *probe.observed.lock().unwrap() = Some(status);
}

#[test]
fn home_after_free_started_is_cancelled() {
    let probe = common::FreeProbe::new(None::<FlashStatus>);
    let core = new_core(
        temp_dir("home-cancelled").to_str().unwrap(),
        Some(home_while_freed),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback calls flash_home while this waits for it.
    unsafe { flash_core_free(core) };
    assert_eq!(
        *probe.observed.lock().unwrap(),
        Some(FlashStatus::Cancelled)
    );
}

/// Calls every home, pin, suggestion and fallback export other than `flash_home` once
/// `flash_core_free` has started.
unsafe extern "C" fn home_family_while_freed(
    ctx: *mut c_void,
    _kind: u32,
    _payload: *const c_void,
) {
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<common::FreeProbe<Vec<(&'static str, FlashStatus)>>>() };
    if !probe.observed.lock().unwrap().is_empty() {
        return;
    }
    probe.wait_until_freeing();
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let key = "apps:com.apple.Safari";
    let mut statuses = Vec::new();
    let status = common::wait_until_cancelled(|| {
        let mut err = ptr::null_mut();
        let mut out = FlashStr {
            ptr: SENTINEL as *const u8,
            len: 7,
        };
        // SAFETY: the core is being freed but not gone (free waits for this callback); valid locals.
        let s = unsafe { flash_row_item_key(core, 1, 1, 0, &raw mut out, &raw mut err) };
        take_error(err);
        if s == FlashStatus::Cancelled {
            assert!(out.ptr.is_null() && out.len == 0, "out_key not reset");
        } else if s == FlashStatus::Ok {
            // SAFETY: owned string freed once.
            unsafe { flash_string_free(out) };
        }
        s
    });
    statuses.push(("flash_row_item_key", status));
    let mut err = ptr::null_mut();
    // SAFETY: as above; `key` outlives the call.
    let status = unsafe { flash_pin_set(core, key.as_ptr(), key.len(), u32::MAX, &raw mut err) };
    take_error(err);
    statuses.push(("flash_pin_set", status));
    err = ptr::null_mut();
    // SAFETY: as above.
    let status = unsafe { flash_pin_remove(core, key.as_ptr(), key.len(), &raw mut err) };
    take_error(err);
    statuses.push(("flash_pin_remove", status));
    err = ptr::null_mut();
    let mut list: *mut FlashListHeader = SENTINEL as *mut FlashListHeader;
    // SAFETY: as above.
    let status = unsafe { flash_pin_list(core, &raw mut list, &raw mut err) };
    take_error(err);
    assert!(list.is_null(), "out_list not reset");
    statuses.push(("flash_pin_list", status));
    err = ptr::null_mut();
    // SAFETY: as above.
    let status = unsafe { flash_suggestion_hide(core, key.as_ptr(), key.len(), &raw mut err) };
    take_error(err);
    statuses.push(("flash_suggestion_hide", status));
    err = ptr::null_mut();
    // SAFETY: as above.
    let status = unsafe { flash_suggestion_unhide_all(core, &raw mut err) };
    take_error(err);
    statuses.push(("flash_suggestion_unhide_all", status));
    err = ptr::null_mut();
    let mut parts = [0xAA_u8; size_of::<flash_ffi::FlashBlockSections>()];
    // SAFETY: as above; `parts` has 16 writable bytes.
    let status = unsafe {
        flash_ffi::flash_block_sections(
            core,
            1,
            1,
            parts.as_mut_ptr().cast(),
            u32::try_from(parts.len()).unwrap(),
            &raw mut err,
        )
    };
    take_error(err);
    assert_eq!(
        parts,
        [0; size_of::<flash_ffi::FlashBlockSections>()],
        "out not zeroed"
    );
    statuses.push(("flash_block_sections", status));
    err = ptr::null_mut();
    let mut list: *mut FlashListHeader = SENTINEL as *mut FlashListHeader;
    // SAFETY: as above.
    let status = unsafe { flash_ffi::flash_fallback_list(core, &raw mut list, &raw mut err) };
    take_error(err);
    assert!(list.is_null(), "out_list not reset");
    statuses.push(("flash_fallback_list", status));
    *probe.observed.lock().unwrap() = statuses;
}

#[test]
fn home_pin_suggestion_and_fallback_exports_after_free_started_are_cancelled() {
    let probe = common::FreeProbe::new(Vec::<(&'static str, FlashStatus)>::new());
    let core = new_core(
        temp_dir("others-cancelled").to_str().unwrap(),
        Some(home_family_while_freed),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback calls the exports while this waits for it.
    unsafe { flash_core_free(core) };
    let statuses = probe.observed.lock().unwrap().clone();
    assert_eq!(statuses.len(), 8, "every export was called");
    for (name, status) in statuses {
        assert_eq!(status, FlashStatus::Cancelled, "{name}");
    }
}
