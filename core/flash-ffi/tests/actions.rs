//! The command list and the row action lists called the way an app calls them: outs reset first
//! and again on failure, argument checks, the list layout, home and search blocks, calls from the
//! event callback and after `flash_core_free` started. Nothing here depends on the host OS: kinds,
//! picks, shortcuts and item keys are the same in both tables, and words are never compared.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use common::{
    CallbackProbe, FreeProbe, WAIT, block_no, events_core, new_core, owned_app, search, sync,
    take_error, temp_dir, wait_results, wait_until_cancelled,
};
use flash_ffi::{
    FlashBlockSections, FlashCore, FlashHomeRequest, FlashHomeSections, FlashListHeader,
    FlashListKind, FlashResultHeader, FlashRowActionKind, FlashStatus, flash_block_sections,
    flash_command_list, flash_core_free, flash_fallback_list, flash_home, flash_list_free,
    flash_pin_set, flash_results_free, flash_row_action_shortcuts, flash_row_actions,
    flash_test_fire_event,
};

const SENTINEL: usize = 0xAAAA_AAAA_AAAA_AAAA;

/// One record of a row action list: kind, pick, key, modifiers, flags, and whether the title and
/// the footer are non-empty.
type Entry = (u32, u32, u32, u32, u32, bool, bool);

fn u32_at(base: *const u8, at: usize) -> u32 {
    // SAFETY: callers pass offsets inside a live block they checked against `total_len`.
    unsafe { base.add(at).cast::<u32>().read_unaligned() }
}

/// Checks a list block's header and every text ref, returns the records' bytes per record, and
/// frees the block.
fn records(list: *mut FlashListHeader, kind: u32, record_size: u32) -> Vec<Vec<u8>> {
    assert!(!list.is_null());
    // SAFETY: a live list block from the library, read in place and freed once below.
    let out = unsafe {
        let h = *list;
        assert_eq!(h.layout_version, 1);
        assert_eq!(h.list_kind, kind);
        assert_eq!(h.record_size, record_size);
        assert_eq!(h.text_offset, 24 + record_size * h.item_count);
        assert!(h.text_offset <= h.total_len);
        let base = list.cast::<u8>().cast_const();
        (0..h.item_count as usize)
            .map(|i| {
                let at = 24 + record_size as usize * i;
                std::slice::from_raw_parts(base.add(at), record_size as usize).to_vec()
            })
            .collect::<Vec<_>>()
    };
    // SAFETY: freed once.
    unsafe { flash_list_free(list) };
    out
}

fn texts(list: *mut FlashListHeader, refs_at: &[usize]) -> Vec<Vec<String>> {
    // SAFETY: a live list block; every ref is checked against `total_len` before it is read.
    unsafe {
        let h = *list;
        let base = list.cast::<u8>().cast_const();
        (0..h.item_count as usize)
            .map(|i| {
                let at = 24 + h.record_size as usize * i;
                refs_at
                    .iter()
                    .map(|r| {
                        let off = u32_at(base, at + r) as usize;
                        let len = u32_at(base, at + r + 4) as usize;
                        let start = h.text_offset as usize + off;
                        assert!(start + len <= h.total_len as usize, "text past total_len");
                        String::from_utf8(std::slice::from_raw_parts(base.add(start), len).to_vec())
                            .unwrap()
                    })
                    .collect()
            })
            .collect()
    }
}

fn field(record: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(record[at..at + 4].try_into().unwrap())
}

fn command_list_raw(core: *const FlashCore) -> (FlashStatus, u32, *mut FlashListHeader) {
    let mut list = SENTINEL as *mut FlashListHeader;
    let mut err = ptr::null_mut();
    // SAFETY: valid locals; the core is NULL or live.
    let status = unsafe { flash_command_list(core, &raw mut list, &raw mut err) };
    (status, take_error(err).0, list)
}

fn actions_raw(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
) -> (FlashStatus, u32, *mut FlashListHeader) {
    let mut list = SENTINEL as *mut FlashListHeader;
    let mut err = ptr::null_mut();
    // SAFETY: valid locals; the core is NULL or live.
    let status =
        unsafe { flash_row_actions(core, query_no, block_no, row, &raw mut list, &raw mut err) };
    (status, take_error(err).0, list)
}

fn shortcuts_raw(core: *const FlashCore) -> (FlashStatus, u32, *mut FlashListHeader) {
    let mut list = SENTINEL as *mut FlashListHeader;
    let mut err = ptr::null_mut();
    // SAFETY: valid locals; the core is NULL or live.
    let status = unsafe { flash_row_action_shortcuts(core, &raw mut list, &raw mut err) };
    (status, take_error(err).0, list)
}

/// Copies one text clip, then searches the clipboard scope; returns `(query_no, block_no)` of the
/// block that shows it.
fn clip_block(core: *mut FlashCore, rx: &std::sync::mpsc::Receiver<common::Ev>) -> (u64, u64) {
    let text = "template clip";
    let none = flash_ffi::FlashBytes {
        ptr: ptr::null(),
        len: 0,
    };
    let item = flash_ffi::FlashClipItem {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashClipItem>()).unwrap(),
        kind: 1,
        text: common::fs(text),
        html: none,
        rtf: none,
        png: none,
        paths: ptr::null(),
        path_count: 0,
        source_app: common::fs(""),
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core; the item and its text outlive the call; `err` is a valid local.
    unsafe {
        assert_eq!(
            flash_ffi::flash_clipboard_changed(core, &raw const item, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_ffi::flash_core_flush(core, 10_000, &raw mut err),
            FlashStatus::Ok
        );
    }
    let req = flash_ffi::FlashSearchRequest {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashSearchRequest>()).unwrap(),
        text: common::fs(""),
        scope: 1,
        limit: 0,
        offset: 0,
        plugin: flash_ffi::FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        clip_kinds: 0,
        reserved: 0,
        tag: flash_ffi::FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        filter: flash_ffi::FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: flash_ffi::FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut query_no = 0;
    // SAFETY: live core; the request outlives the call.
    let status =
        unsafe { flash_ffi::flash_search(core, &raw const req, &raw mut query_no, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    (query_no, block_no(&wait_results(rx, query_no)))
}

/// Reads each 52-byte record by its first 36 bytes only, as an app built before the front-app
/// templates does, so the stride alone keeps such an app working.
fn entries(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) -> Vec<Entry> {
    let (status, _, list) = actions_raw(core, query_no, block_no, row);
    assert_eq!(status, FlashStatus::Ok);
    let words = texts(list, &[20, 28]);
    records(list, FlashListKind::RowActions as u32, 52)
        .iter()
        .zip(words)
        .map(|(r, w)| {
            (
                field(r, 0),
                field(r, 4),
                field(r, 8),
                field(r, 12),
                field(r, 16),
                !w[0].is_empty(),
                !w[1].is_empty(),
            )
        })
        .collect()
}

#[test]
fn command_list_writes_every_command_in_table_order() {
    let core = new_core(
        temp_dir("command-list").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    let (status, _, list) = command_list_raw(core);
    assert_eq!(status, FlashStatus::Ok);
    let words = texts(list, &[0, 8, 16, 24]);
    assert_eq!(
        records(list, FlashListKind::Commands as u32, 32).len(),
        15,
        "fifteen commands"
    );
    let keys: Vec<&str> = words.iter().map(|w| w[0].as_str()).collect();
    assert_eq!(keys[0], "commands:system.lock");
    assert_eq!(keys[3], "commands:clipboard.history");
    assert_eq!(keys[13], "commands:flash.reload_apps");
    assert_eq!(keys[14], "commands:files.search");
    for w in &words {
        assert_eq!(
            w[0],
            format!("commands:{}", w[2]),
            "icon key is the stable id"
        );
        assert!(!w[1].is_empty(), "{} has a title", w[0]);
    }
    let whats_new = words.iter().find(|w| w[2] == "flash.whats_new").unwrap();
    assert!(
        !whats_new[3].is_empty(),
        "the release notes carry an accessory"
    );
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn bad_arguments_are_invalid_and_reset_the_out() {
    let core = new_core(
        temp_dir("actions-bad").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    let (status, kind, list) = command_list_raw(ptr::null());
    assert_eq!((status, kind), (FlashStatus::InvalidArgument, 1));
    assert!(list.is_null(), "out_list not reset");
    let (status, kind, list) = actions_raw(ptr::null(), 1, 1, 0);
    assert_eq!((status, kind), (FlashStatus::InvalidArgument, 1));
    assert!(list.is_null(), "out_list not reset");
    let (status, _, list) = actions_raw(core, 0, 0, 0);
    assert_eq!(status, FlashStatus::NotFound, "no delivered query");
    assert!(list.is_null());
    let mut err = ptr::null_mut();
    // SAFETY: NULL outs on purpose; `err` is a valid local.
    unsafe {
        assert_eq!(
            flash_command_list(core, ptr::null_mut(), &raw mut err),
            FlashStatus::InvalidArgument
        );
        assert_eq!(take_error(err).0, 1);
        err = ptr::null_mut();
        assert_eq!(
            flash_row_actions(core, 1, 1, 0, ptr::null_mut(), &raw mut err),
            FlashStatus::InvalidArgument
        );
        assert_eq!(take_error(err).0, 1);
        err = ptr::null_mut();
        assert_eq!(
            flash_row_action_shortcuts(core, ptr::null_mut(), &raw mut err),
            FlashStatus::InvalidArgument
        );
        assert_eq!(take_error(err).0, 1);
    }
    let (status, kind, list) = shortcuts_raw(ptr::null());
    assert_eq!((status, kind), (FlashStatus::InvalidArgument, 1));
    assert!(list.is_null(), "out_list not reset");
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn shortcut_list_holds_every_modified_shortcut_before_any_search() {
    let core = new_core(
        temp_dir("shortcut-list").to_str().unwrap(),
        None,
        ptr::null_mut(),
    );
    let (status, _, list) = shortcuts_raw(core);
    assert_eq!(status, FlashStatus::Ok);
    let combos: Vec<String> = texts(list, &[8])
        .into_iter()
        .map(|w| w[0].clone())
        .collect();
    let shortcuts: Vec<(u32, u32)> = records(list, FlashListKind::Shortcuts as u32, 16)
        .iter()
        .map(|r| (field(r, 0), field(r, 4)))
        .collect();
    // The entries both systems list the same way; each system's own extras are not pinned here.
    for shared in [(1, 1), (80, 3), (72, 3), (67, 3), (3, 5), (4, 5)] {
        assert!(shortcuts.contains(&shared), "{shared:?} in {shortcuts:?}");
    }
    assert!(shortcuts.iter().all(|(_, mods)| *mods != 0), "no bare key");
    let mut sorted = combos.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(combos, sorted, "sorted by combo, each once");
    let primary = if cfg!(target_os = "windows") {
        "ctrl+Enter"
    } else {
        "cmd+Enter"
    };
    assert!(combos.iter().any(|c| c == primary), "{combos:?}");
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn row_action_records_carry_the_front_app_templates_after_the_old_fields() {
    let (core, events, rx) = events_core("actions-templates");
    let block = clip_block(core, &rx);
    let (status, _, list) = actions_raw(core, block.0, block.1, 0);
    assert_eq!(status, FlashStatus::Ok);
    let words = texts(list, &[20, 28, 36, 44]);
    let flags: Vec<u32> = records(list, FlashListKind::RowActions as u32, 52)
        .iter()
        .map(|r| field(r, 16))
        .collect();
    assert_eq!(
        flags,
        [
            flash_ffi::FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP,
            0,
            flash_ffi::FLASH_ROW_ACTION_FLAG_DESTRUCTIVE
        ]
    );
    assert_eq!(words[0][0], "Paste", "the words without a name stay first");
    for template in &words[0][2..] {
        assert_eq!(template.matches("{app}").count(), 1, "{template}");
    }
    for entry in &words[1..] {
        assert_eq!((entry[2].as_str(), entry[3].as_str()), ("", ""));
    }
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn search_and_home_blocks_both_resolve() {
    let (core, events, rx) = events_core("actions-blocks");
    assert_eq!(
        sync(core, &[owned_app("com.apple.Safari", "Safari")]).0,
        FlashStatus::Ok
    );
    let n = search(core, "safari").unwrap();
    let ev = wait_results(&rx, n);
    let b = block_no(&ev);
    let activate = FlashRowActionKind::Activate as u32;
    let pin = FlashRowActionKind::Pin as u32;
    let list = entries(core, n, b, 0);
    assert_eq!(
        list.iter().map(|e| e.0).collect::<Vec<_>>(),
        [activate, activate, pin, 7, 8, 10],
        "Open, reveal, Pin, Add Alias, Set Hotkey, Copy Name"
    );
    assert_eq!(list[0], (activate, 0, 1, 0, 0, true, true), "Enter opens");
    assert_eq!(list[1], (activate, 1, 1, 1, 0, true, true), "primary+Enter");
    assert_eq!(list[2], (pin, 0, u32::from(b'P'), 3, 0, true, false));
    let (status, kind, out) = actions_raw(core, n, b, 1);
    assert_eq!(
        (status, kind),
        (FlashStatus::InvalidArgument, 1),
        "row past"
    );
    assert!(out.is_null());
    assert_eq!(actions_raw(core, n, b + 1, 0).0, FlashStatus::NotFound);

    let key = "apps:com.apple.Safari";
    let mut err = ptr::null_mut();
    // SAFETY: live core; `key` outlives the call.
    let s = unsafe { flash_pin_set(core, key.as_ptr(), key.len(), u32::MAX, &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::Ok, 0));
    let req = FlashHomeRequest {
        struct_size: 12,
        suggestion_limit: 0,
        flags: 0,
        fill_rows: 0,
    };
    let mut block: *mut FlashResultHeader = ptr::null_mut();
    let mut sections = FlashHomeSections::default();
    // SAFETY: valid locals; a live core.
    let s = unsafe {
        flash_home(
            core,
            &raw const req,
            &raw mut block,
            &raw mut sections,
            16,
            ptr::null_mut(),
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!((sections.flash_rows, sections.pinned), (0, 1));
    // SAFETY: a live block from flash_home.
    let (hq, hb) = unsafe { ((*block).query_no, (*block).block_no) };
    let kinds: Vec<u32> = entries(core, hq, hb, 0).iter().map(|e| e.0).collect();
    assert_eq!(
        kinds,
        [
            activate,
            activate,
            FlashRowActionKind::Unpin as u32,
            7,
            8,
            10,
            5,
            6
        ],
        "a pinned row can move"
    );
    assert_eq!(
        actions_raw(core, n, b, 0).0,
        FlashStatus::NotFound,
        "the search block is no longer the latest"
    );
    // SAFETY: freed once each, the core last.
    unsafe {
        flash_results_free(block);
        flash_core_free(core);
    }
    drop(events);
}

/// On the first results block, asks for its first row's actions, the command list, the row-action
/// shortcuts, the block's sections and the fallback list from inside the callback, as an app's
/// main-thread hop never needs to but a wrapper may.
unsafe extern "C" fn actions_in_callback(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    if kind != flash_ffi::FlashEventKind::Results as u32 || payload.is_null() {
        return;
    }
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<CallbackProbe>() };
    let block = payload.cast::<FlashResultHeader>().cast_mut();
    // SAFETY: a RESULTS payload is a live block whose ownership moved to the callback.
    let (query_no, block_no, count) =
        unsafe { ((*block).query_no, (*block).block_no, (*block).item_count) };
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let mut statuses = probe.statuses.lock().unwrap();
    if statuses.is_empty() && count > 0 {
        let (status, _, list) = actions_raw(core, query_no, block_no, 0);
        statuses.push(status);
        // SAFETY: freed once; NULL on failure is a no-op.
        unsafe { flash_list_free(list) };
        let (status, _, list) = command_list_raw(core);
        statuses.push(status);
        // SAFETY: as above.
        unsafe { flash_list_free(list) };
        let (status, _, list) = shortcuts_raw(core);
        statuses.push(status);
        // SAFETY: as above.
        unsafe { flash_list_free(list) };
        let mut parts = FlashBlockSections::default();
        let mut err = ptr::null_mut();
        // SAFETY: the live core, a valid local and a valid error out.
        let status = unsafe {
            flash_block_sections(
                core,
                query_no,
                block_no,
                &raw mut parts,
                u32::try_from(size_of::<FlashBlockSections>()).unwrap(),
                &raw mut err,
            )
        };
        statuses.push(status);
        let mut list: *mut FlashListHeader = ptr::null_mut();
        // SAFETY: the live core and valid outs.
        let status = unsafe { flash_fallback_list(core, &raw mut list, &raw mut err) };
        statuses.push(status);
        // SAFETY: as above.
        unsafe { flash_list_free(list) };
    }
    // SAFETY: the callback owns the block and frees it once.
    unsafe { flash_results_free(block) };
}

#[test]
fn every_list_call_works_inside_the_event_callback() {
    let probe = CallbackProbe::new();
    let core = new_core(
        temp_dir("actions-callback").to_str().unwrap(),
        Some(actions_in_callback),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    assert_eq!(
        sync(core, &[owned_app("com.apple.Safari", "Safari")]).0,
        FlashStatus::Ok
    );
    search(core, "safari").unwrap();
    let deadline = Instant::now() + WAIT;
    while probe.statuses.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: freed once, after the callback ran.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.statuses.lock().unwrap(), [FlashStatus::Ok; 5]);
}

unsafe extern "C" fn actions_while_freed(ctx: *mut c_void, _kind: u32, _payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<FreeProbe<Vec<FlashStatus>>>() };
    if !probe.observed.lock().unwrap().is_empty() {
        return;
    }
    probe.wait_until_freeing();
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    let mut statuses = Vec::new();
    let status = wait_until_cancelled(|| {
        let (s, _, list) = command_list_raw(core);
        if s == FlashStatus::Cancelled {
            assert!(list.is_null(), "out_list not reset");
        } else {
            // SAFETY: freed once when the call succeeded before shutdown took effect.
            unsafe { flash_list_free(list) };
        }
        s
    });
    statuses.push(status);
    let (status, _, list) = actions_raw(core, 1, 1, 0);
    assert!(list.is_null(), "out_list not reset");
    statuses.push(status);
    let (status, _, list) = shortcuts_raw(core);
    assert!(list.is_null(), "out_list not reset");
    statuses.push(status);
    *probe.observed.lock().unwrap() = statuses;
}

#[test]
fn action_list_calls_after_free_started_are_cancelled() {
    let probe = FreeProbe::new(Vec::<FlashStatus>::new());
    let core = new_core(
        temp_dir("actions-cancelled").to_str().unwrap(),
        Some(actions_while_freed),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback calls the exports while this waits for it.
    unsafe { flash_core_free(core) };
    assert_eq!(
        *probe.observed.lock().unwrap(),
        [
            FlashStatus::Cancelled,
            FlashStatus::Cancelled,
            FlashStatus::Cancelled
        ]
    );
}
