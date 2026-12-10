//! Commands across the C bridge: the config's decimal separator, list blocks, the
//! new exports' argument rules, and one walk through calculator, quicklink and alias.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use crate::common;

use std::ffi::c_void;
use std::ptr;

use common::{
    Ev, add_quicklink, block_no, collect_events, config, events_core, flash_str, fs, owned_app,
    search, status, sync, take_error, temp_dir, titles, wait_results,
};
use flash_ffi::{
    FlashAction, FlashActionKind, FlashAliasRecord, FlashConfig, FlashCore, FlashEventCallback,
    FlashHotkeyRecord, FlashListHeader, FlashListKind, FlashQuicklinkRecord, FlashRecordKind,
    FlashStatus, FlashStr, FlashTextRef, flash_activate, flash_alias_add, flash_alias_list,
    flash_alias_remove, flash_core_free, flash_core_new, flash_hotkey_fired, flash_hotkey_list,
    flash_hotkey_remove, flash_hotkey_set, flash_list_free, flash_quicklink_add,
    flash_quicklink_list, flash_quicklink_remove, flash_quicklink_update, flash_string_free,
};

const INVALID: (FlashStatus, u32) = (FlashStatus::InvalidArgument, 1);
const BAD_UTF8: [u8; 2] = [0xff, 0xfe];
const GH: &str = "https://github.com/search?q={query}";
const SAFARI: &str = "apps:com.apple.Safari";

// --- the config's decimal separator ---------------------------------------------------------------

/// The first `FlashConfig`: 40 bytes, without `decimal_separator`, so reading past it would read
/// past the app's struct.
#[repr(C)]
struct ConfigV1 {
    struct_size: u32,
    data_dir: FlashStr,
    callback: FlashEventCallback,
    ctx: *mut c_void,
}

const _: () = assert!(size_of::<ConfigV1>() == 40);

fn new_with(cfg: *const FlashConfig) -> Result<*mut FlashCore, (FlashStatus, u32)> {
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: cfg points to a live config of at least its struct_size; out-pointers are locals.
    let s = unsafe { flash_core_new(cfg, &raw mut core, &raw mut err) };
    if s == FlashStatus::Ok {
        take_error(err);
        Ok(core)
    } else {
        Err(status(s, err))
    }
}

/// The first row's title and kind for `text`.
fn first_row(
    core: *const FlashCore,
    rx: &std::sync::mpsc::Receiver<Ev>,
    text: &str,
) -> Option<(String, u16)> {
    let n = search(core, text).unwrap();
    match wait_results(rx, n) {
        Ev::Results { titles, kinds, .. } => titles.into_iter().zip(kinds).next(),
        _ => None,
    }
}

fn boxed_events() -> (Box<common::Events>, std::sync::mpsc::Receiver<Ev>) {
    let (tx, rx) = std::sync::mpsc::channel();
    (
        Box::new(common::Events {
            tx: std::sync::Mutex::new(tx),
        }),
        rx,
    )
}

#[test]
fn a_forty_byte_v1_config_still_works_and_uses_a_dot() {
    let dir = temp_dir("config-v1");
    let dir = dir.to_str().unwrap();
    let (events, rx) = boxed_events();
    let v1 = ConfigV1 {
        struct_size: 40,
        data_dir: fs(dir),
        callback: Some(collect_events),
        ctx: (&raw const *events).cast_mut().cast(),
    };
    let core = new_with((&raw const v1).cast::<FlashConfig>()).unwrap();
    let calc = FlashRecordKind::Calc as u16;
    assert_eq!(first_row(core, &rx, "1.5+1"), Some(("2.5".into(), calc)));
    assert_ne!(first_row(core, &rx, "3,5+1").map(|r| r.1), Some(calc));
    // SAFETY: the live handle, freed once, before `events` is dropped.
    unsafe { flash_core_free(core) };
}

#[test]
fn a_comma_config_reads_and_writes_commas() {
    let dir = temp_dir("config-comma");
    let dir = dir.to_str().unwrap();
    let (events, rx) = boxed_events();
    let mut cfg = config(
        dir,
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    assert_eq!(cfg.struct_size, 120);
    cfg.decimal_separator = 0x2C;
    let core = new_with(&raw const cfg).unwrap();
    let calc = FlashRecordKind::Calc as u16;
    assert_eq!(first_row(core, &rx, "3,5+1"), Some(("4,5".into(), calc)));
    assert_eq!(
        first_row(core, &rx, "1234,5*2"),
        Some(("2.469".into(), calc))
    );
    // SAFETY: the live handle, freed once, before `events` is dropped.
    unsafe { flash_core_free(core) };
}

#[test]
fn bad_config_sizes_and_separators_are_invalid() {
    let dir = temp_dir("config-bad");
    let dir = dir.to_str().unwrap();
    let mut cfg = config(dir, None, ptr::null_mut());
    cfg.struct_size = 39;
    assert_eq!(new_with(&raw const cfg).err(), Some(INVALID));
    cfg.struct_size = 48;
    cfg.decimal_separator = 0x3B;
    assert_eq!(new_with(&raw const cfg).err(), Some(INVALID));
    cfg.decimal_separator = 0;
    let core = new_with(&raw const cfg).unwrap();
    // SAFETY: the live handle, freed once.
    unsafe { flash_core_free(core) };
}

// --- list blocks ----------------------------------------------------------------------------------

/// A plain core without callback, freed on drop.
struct Plain(*mut FlashCore);

impl Plain {
    fn new(name: &str) -> Plain {
        let dir = temp_dir(name);
        Plain(common::new_core(
            dir.to_str().unwrap(),
            None,
            ptr::null_mut(),
        ))
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        // SAFETY: the handle from `new_core`, freed exactly once here.
        unsafe { flash_core_free(self.0) };
    }
}

/// A list block copied out: header fields and every record's raw bytes, freed before returning.
struct List {
    header: FlashListHeader,
    texts: Vec<Vec<String>>,
    ids: Vec<i64>,
}

/// Reads a list block with the list block bounds rules, then frees it.
///
/// # Safety
/// `list` must be a live list block from the library.
unsafe fn read_list(list: *mut FlashListHeader, texts_per_record: usize) -> List {
    assert!(!list.is_null());
    // SAFETY: a live, 8-aligned block starting with its header.
    let header = unsafe { *list };
    assert_eq!(header.layout_version, 1);
    assert_eq!(
        header.text_offset as usize,
        24 + header.record_size as usize * header.item_count as usize
    );
    // SAFETY: the block is `total_len` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(list.cast::<u8>(), header.total_len as usize) };
    let text = |r: FlashTextRef| {
        let start = header.text_offset as usize + r.offset as usize;
        let end = start + r.len as usize;
        assert!(end <= bytes.len(), "a text ref past total_len");
        String::from_utf8(bytes[start..end].to_vec()).unwrap()
    };
    let mut texts = Vec::new();
    let mut ids = Vec::new();
    for i in 0..header.item_count as usize {
        let at = 24 + i * header.record_size as usize;
        let refs_at = if header.list_kind == FlashListKind::Quicklinks as u32 {
            ids.push(i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()));
            at + 8
        } else {
            at
        };
        let refs = (0..texts_per_record)
            .map(|k| {
                let r = refs_at + 8 * k;
                text(FlashTextRef {
                    offset: u32::from_le_bytes(bytes[r..r + 4].try_into().unwrap()),
                    len: u32::from_le_bytes(bytes[r + 4..r + 8].try_into().unwrap()),
                })
            })
            .collect();
        texts.push(refs);
    }
    // SAFETY: freed exactly once, here.
    unsafe { flash_list_free(list) };
    List { header, texts, ids }
}

type ListFn = unsafe extern "C" fn(
    *const FlashCore,
    *mut *mut FlashListHeader,
    *mut *mut flash_ffi::FlashError,
) -> FlashStatus;

fn list_of(core: *const FlashCore, f: ListFn) -> *mut FlashListHeader {
    let mut out = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: a live core and valid out-pointers.
    let s = unsafe { f(core, &raw mut out, &raw mut err) };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    out
}

#[test]
fn empty_lists_are_a_bare_header() {
    let core = Plain::new("lists-empty");
    for (f, kind, size) in [
        (
            flash_quicklink_list as ListFn,
            FlashListKind::Quicklinks,
            48,
        ),
        (flash_alias_list as ListFn, FlashListKind::Aliases, 16),
        (flash_hotkey_list as ListFn, FlashListKind::Hotkeys, 16),
    ] {
        // SAFETY: a fresh list block from the library.
        let list = unsafe { read_list(list_of(core.0, f), 2) };
        assert_eq!(list.header.item_count, 0);
        assert_eq!(list.header.total_len, 24);
        assert_eq!(list.header.list_kind, kind as u32);
        assert_eq!(list.header.record_size as usize, size);
    }
    assert_eq!(size_of::<FlashQuicklinkRecord>(), 24);
    assert_eq!(
        size_of::<FlashAliasRecord>() + size_of::<FlashHotkeyRecord>(),
        32
    );
    // SAFETY: NULL is a no-op by contract.
    unsafe { flash_list_free(ptr::null_mut()) };
}

fn alias_add(core: *const FlashCore, key: &str, alias: &str) -> (FlashStatus, u32) {
    let mut err = ptr::null_mut();
    // SAFETY: a live core; the strings are valid locals.
    let s = unsafe {
        flash_alias_add(
            core,
            key.as_ptr(),
            key.len(),
            alias.as_ptr(),
            alias.len(),
            &raw mut err,
        )
    };
    status(s, err)
}

fn hotkey_set(core: *const FlashCore, key: &str, combo: &str) -> (FlashStatus, u32) {
    let mut err = ptr::null_mut();
    // SAFETY: a live core; the strings are valid locals.
    let s = unsafe {
        flash_hotkey_set(
            core,
            key.as_ptr(),
            key.len(),
            combo.as_ptr(),
            combo.len(),
            &raw mut err,
        )
    };
    status(s, err)
}

#[test]
fn filled_lists_carry_their_records_in_bounds() {
    let core = Plain::new("lists-filled");
    assert_eq!(add_quicklink(core.0, "gh", GH), Ok(1));
    assert_eq!(add_quicklink(core.0, "Search Wikipedia", GH), Ok(2));
    assert_eq!(alias_add(core.0, SAFARI, "web"), (FlashStatus::Ok, 0));
    assert_eq!(
        hotkey_set(core.0, SAFARI, "cmd+shift+KeyS"),
        (FlashStatus::Ok, 0)
    );
    // SAFETY: fresh list blocks from the library.
    let (quick, aliases, hotkeys) = unsafe {
        (
            read_list(list_of(core.0, flash_quicklink_list), 2),
            read_list(list_of(core.0, flash_alias_list), 2),
            read_list(list_of(core.0, flash_hotkey_list), 2),
        )
    };
    assert_eq!(quick.ids, [1, 2]);
    assert_eq!(quick.texts[1], ["Search Wikipedia", GH]);
    assert_eq!(aliases.texts, [["web", SAFARI]]);
    assert_eq!(hotkeys.texts, [["shift+cmd+KeyS", SAFARI]]);
}

// --- argument rules of every new export -----------------------------------------------------------

#[test]
fn new_exports_refuse_null_cores_null_outs_and_bad_utf8() {
    let core = Plain::new("args-commands");
    let c = core.0.cast_const();
    let none: *const FlashCore = ptr::null();
    let mut err = ptr::null_mut();
    let mut id = 9_i64;
    let mut action = FlashAction {
        kind: 99,
        arg: FlashStr {
            ptr: ptr::dangling(),
            len: 3,
        },
    };
    let bad = BAD_UTF8.as_ptr();
    let url = GH.as_ptr();
    let key = SAFARI.as_ptr();
    // SAFETY: NULL pointers and bad bytes on purpose; everything else is a valid local or the live
    // core, and every length matches its buffer.
    unsafe {
        let s = flash_quicklink_add(
            none,
            b"a".as_ptr(),
            1,
            url,
            GH.len(),
            &raw mut id,
            &raw mut err,
        );
        assert_eq!((status(s, err), id), (INVALID, 0));
        let s = flash_quicklink_add(
            c,
            b"a".as_ptr(),
            1,
            url,
            GH.len(),
            ptr::null_mut(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        id = 9;
        let s = flash_quicklink_add(c, bad, 2, url, GH.len(), &raw mut id, &raw mut err);
        assert_eq!((status(s, err), id), (INVALID, 0));
        let s = flash_quicklink_add(c, b"a".as_ptr(), 1, bad, 2, &raw mut id, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_quicklink_update(none, 1, b"a".as_ptr(), 1, url, GH.len(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_quicklink_update(c, 1, bad, 2, url, GH.len(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_quicklink_update(c, 1, b"a".as_ptr(), 1, url, GH.len(), &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        let s = flash_quicklink_remove(none, 1, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_quicklink_remove(c, 1, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        for f in [
            flash_quicklink_list as ListFn,
            flash_alias_list,
            flash_hotkey_list,
        ] {
            let mut list: *mut FlashListHeader = ptr::dangling_mut();
            let s = f(none, &raw mut list, &raw mut err);
            assert_eq!((status(s, err), list.is_null()), (INVALID, true));
            let s = f(c, ptr::null_mut(), &raw mut err);
            assert_eq!(status(s, err), INVALID);
        }
        let s = flash_alias_add(none, key, SAFARI.len(), b"web".as_ptr(), 3, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_alias_add(c, bad, 2, b"web".as_ptr(), 3, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_alias_add(c, key, SAFARI.len(), bad, 2, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_alias_remove(none, b"web".as_ptr(), 3, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_alias_remove(c, bad, 2, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_alias_remove(c, b"web".as_ptr(), 3, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        let s = flash_hotkey_set(none, key, SAFARI.len(), b"F5".as_ptr(), 2, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_set(c, bad, 2, b"F5".as_ptr(), 2, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_set(c, key, SAFARI.len(), bad, 2, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_remove(none, key, SAFARI.len(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_remove(c, bad, 2, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_remove(c, key, SAFARI.len(), &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        let s = flash_hotkey_fired(none, b"F5".as_ptr(), 2, &raw mut action, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        assert_eq!(
            (action.kind, action.arg.ptr.is_null()),
            (FlashActionKind::None as u32, true)
        );
        let s = flash_hotkey_fired(c, b"F5".as_ptr(), 2, ptr::null_mut(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_fired(c, bad, 2, &raw mut action, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_hotkey_fired(c, b"alt+Space".as_ptr(), 9, &raw mut action, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
    }
}

// --- one walk -------------------------------------------------------------------------------------

fn activate(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) -> (u32, String) {
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: a live core and valid out-pointers.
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
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    let arg = flash_str(action.arg);
    // SAFETY: the app-owned argument, freed once.
    unsafe { flash_string_free(action.arg) };
    (action.kind, arg)
}

#[test]
fn calculator_quicklink_and_alias_through_the_bridge() {
    let (core, events, rx) = events_core("bridge-commands");
    assert_eq!(
        sync(
            core,
            &[
                owned_app("com.apple.Safari", "Safari"),
                owned_app("com.tinyspeck.slackmacgap", "Slack")
            ]
        ),
        (FlashStatus::Ok, 0)
    );
    let n = search(core, "5/2").unwrap();
    let ev = wait_results(&rx, n);
    assert_eq!(titles(&ev)[0], "2.5");
    assert_eq!(
        activate(core, n, block_no(&ev), 0),
        (FlashActionKind::CopyText as u32, "2.5".into())
    );

    assert_eq!(add_quicklink(core, "gh", GH), Ok(1));
    let n = search(core, "gh rust lang").unwrap();
    let ev = wait_results(&rx, n);
    assert_eq!(titles(&ev)[0], "gh");
    assert_eq!(
        activate(core, n, block_no(&ev), 0),
        (
            FlashActionKind::OpenUrl as u32,
            "https://github.com/search?q=rust%20lang".into()
        )
    );

    assert_eq!(
        alias_add(core, "apps:com.tinyspeck.slackmacgap", "chat"),
        (FlashStatus::Ok, 0)
    );
    let n = search(core, "chat").unwrap();
    assert_eq!(titles(&wait_results(&rx, n))[0], "Slack");

    assert_eq!(hotkey_set(core, SAFARI, "F5"), (FlashStatus::Ok, 0));
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: a live core and valid out-pointers.
    let s = unsafe { flash_hotkey_fired(core, b"F5".as_ptr(), 2, &raw mut action, &raw mut err) };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    assert_eq!(action.kind, FlashActionKind::OpenApp as u32);
    assert_eq!(flash_str(action.arg), "/Applications/Safari.app");
    // SAFETY: the app-owned argument, freed once.
    unsafe { flash_string_free(action.arg) };
    // SAFETY: the live handle, freed once, before `events` is dropped.
    unsafe { flash_core_free(core) };
    drop(events);
}
