//! C ABI integration tests for `flash_app_notes_set`, `Scope::AppNotes`, `Scope::AppNoteCreate`,
//! and note / create row actions.

#![expect(
    clippy::unwrap_used,
    reason = "integration tests assert concrete test fixture outcomes"
)]
#![expect(
    unsafe_code,
    reason = "integration tests call extern \"C\" exports directly"
)]

use crate::common;

use std::ffi::c_void;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use common::{WAIT, config, flash_str, fs as fstr, request_in, setting_set, temp_dir, view};
use flash_core::abi::{ActionKind, PluginId, RecordKind, Scope};
use flash_ffi::{
    FLASH_APP_NOTE_FLAG_LOCKED, FLASH_CONFIG_FLAG2_APP_NOTE_CREATE, FLASH_CONFIG_FLAG2_APP_NOTES,
    FLASH_NO_LOCAL_DAY, FLASH_NO_LOCAL_MINUTE, FLASH_PLUGIN_APP_NOTES, FLASH_PLUGIN_APP_NOTES_TAIL,
    FlashAction, FlashActionKind, FlashAppNoteFeed, FlashAppNoteRecord, FlashCore, FlashError,
    FlashEventKind, FlashListHeader, FlashPick, FlashRecordKind, FlashResultHeader, FlashScope,
    FlashStatus, FlashStr, flash_activate, flash_app_notes_set, flash_core_free, flash_core_new,
    flash_error_free, flash_list_free, flash_results_free, flash_row_actions, flash_scope_left,
    flash_search, flash_string_free,
};

type RowSummary = (u16, String, String, String, String);
type ObservedRows = Vec<(u64, u64, Vec<RowSummary>)>;

const TODAY: i32 = 20_500;
const NOW_MIN: u32 = 720;

struct NoteEvents {
    results: Mutex<ObservedRows>,
    stale_count: AtomicUsize,
    cv: Condvar,
}

impl NoteEvents {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            results: Mutex::new(Vec::new()),
            stale_count: AtomicUsize::new(0),
            cv: Condvar::new(),
        })
    }

    fn wait_query(&self, query_no: u64) -> (u64, Vec<RowSummary>) {
        let mut guard = self.results.lock().unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(pos) = guard.iter().position(|(q, _, _)| *q == query_no) {
                let (_, block_no, rows) = guard.remove(pos);
                return (block_no, rows);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for query {query_no}"
            );
            guard = self.cv.wait_timeout(guard, remaining).unwrap().0;
        }
    }

    fn wait_stale(&self, min_count: usize) {
        let mut guard = self.results.lock().unwrap();
        let deadline = Instant::now() + WAIT;
        while self.stale_count.load(Ordering::Acquire) < min_count {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "timed out waiting for RESULTS_STALE");
            guard = self.cv.wait_timeout(guard, remaining).unwrap().0;
        }
    }
}

unsafe extern "C" fn on_note_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `Arc<NoteEvents>` outlives `flash_core_free`.
    let st = unsafe { &*ctx.cast::<NoteEvents>() };
    if kind == FlashEventKind::ResultsStale as u32 {
        st.stale_count.fetch_add(1, Ordering::Release);
        st.cv.notify_all();
        return;
    }
    if kind != FlashEventKind::Results as u32 || payload.is_null() {
        return;
    }
    // SAFETY: owned `FlashResultHeader` delivered on callback thread.
    let bv = unsafe { view(payload.cast::<FlashResultHeader>()) };
    let q = bv.header.query_no;
    let b = bv.header.block_no;
    let rows = bv
        .records
        .iter()
        .map(|r| {
            (
                r.kind,
                bv.text(r.title).to_owned(),
                bv.text(r.subtitle).to_owned(),
                bv.text(r.icon_key).to_owned(),
                bv.text(r.accessory).to_owned(),
            )
        })
        .collect();
    // SAFETY: `payload` belongs to this delivery callback and is freed once.
    unsafe { flash_results_free(payload.cast::<FlashResultHeader>().cast_mut()) };
    let mut guard = st.results.lock().unwrap();
    guard.push((q, b, rows));
    st.cv.notify_all();
}

fn new_notes_core(
    dir: &Path,
    flags2: u64,
    callback: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    ctx: *mut c_void,
) -> *mut FlashCore {
    let mut cfg = config(dir.to_str().unwrap(), callback, ctx);
    cfg.flags2 = flags2;
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

fn rec(
    token: &str,
    title: &str,
    folder: &str,
    modified_local_day: i32,
    modified_local_minute: u16,
    flags: u16,
) -> FlashAppNoteRecord {
    FlashAppNoteRecord {
        token: fstr(token),
        title: fstr(title),
        folder: fstr(folder),
        modified_local_day,
        modified_local_minute,
        flags,
    }
}

fn feed(default_folder: &str, records: &[FlashAppNoteRecord]) -> FlashAppNoteFeed {
    FlashAppNoteFeed {
        struct_size: u32::try_from(size_of::<FlashAppNoteFeed>()).unwrap(),
        today_local_day: TODAY,
        now_local_minute: NOW_MIN,
        default_folder: fstr(default_folder),
        records: if records.is_empty() {
            ptr::null()
        } else {
            records.as_ptr()
        },
        count: records.len(),
        record_size: size_of::<FlashAppNoteRecord>(),
    }
}

fn search_in(
    core: *const FlashCore,
    events: &NoteEvents,
    scope: FlashScope,
    query: &str,
) -> (u64, u64, Vec<RowSummary>) {
    let req = request_in(query, scope);
    let mut q = 0_u64;
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: live core and valid request/out pointers.
    let st = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    let (b, rows) = events.wait_query(q);
    (q, b, rows)
}

fn assert_activate(
    core: *const FlashCore,
    q: u64,
    b: u64,
    row: u32,
    pick: FlashPick,
    want_kind: FlashActionKind,
    want_arg: &str,
) {
    let mut action = FlashAction {
        kind: 0,
        arg: fstr(""),
    };
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: live core and valid out action.
    let st = unsafe { flash_activate(core, q, b, row, pick as u32, &raw mut action, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    assert_eq!(action.kind, want_kind as u32);
    assert_eq!(flash_str(action.arg), want_arg);
    // SAFETY: owned by caller from `flash_activate`.
    unsafe { flash_string_free(action.arg) };
}

#[test]
fn validation_and_flag_requirements_reject_bad_calls() {
    let dir_bad = temp_dir("ffi-app-notes-bad-flag");
    let mut bad_cfg = config(dir_bad.to_str().unwrap(), None, ptr::null_mut());
    bad_cfg.flags2 = FLASH_CONFIG_FLAG2_APP_NOTE_CREATE;
    let mut out_core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: testing invalid config flag pair.
    let st = unsafe { flash_core_new(&raw const bad_cfg, &raw mut out_core, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(out_core.is_null());
    // SAFETY: owned error.
    unsafe { flash_error_free(err) };

    let dir = temp_dir("ffi-app-notes-args");
    let core = new_notes_core(&dir, 0, None, ptr::null_mut());
    let empty = feed("", &[]);

    // Feed calls succeed even on a core without the opt-in bits.
    err = ptr::null_mut();
    // SAFETY: valid core and feed.
    let st = unsafe { flash_app_notes_set(core, &raw const empty, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    // NULL core / NULL feed / small struct_size / small record_size are InvalidArgument.
    // SAFETY: testing NULL core guard.
    let st = unsafe { flash_app_notes_set(ptr::null(), &raw const empty, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: owned error.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();
    // SAFETY: testing NULL feed guard.
    let st = unsafe { flash_app_notes_set(core, ptr::null(), &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: owned error.
    unsafe { flash_error_free(err) };

    let small_feed = FlashAppNoteFeed {
        struct_size: 52,
        ..empty
    };
    err = ptr::null_mut();
    // SAFETY: testing struct_size guard.
    let st = unsafe { flash_app_notes_set(core, &raw const small_feed, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: owned error.
    unsafe { flash_error_free(err) };

    let small_rec = FlashAppNoteFeed {
        record_size: 52,
        ..empty
    };
    err = ptr::null_mut();
    // SAFETY: testing record_size guard even when count == 0.
    let st = unsafe { flash_app_notes_set(core, &raw const small_rec, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: owned error.
    unsafe { flash_error_free(err) };

    // Bad UTF-8 title fails cleanly.
    let bad_utf8 = [0xFF_u8, 0xFE];
    let bad_rec = FlashAppNoteRecord {
        token: fstr("n.1"),
        title: FlashStr {
            ptr: bad_utf8.as_ptr(),
            len: bad_utf8.len(),
        },
        folder: fstr("Notes"),
        modified_local_day: TODAY,
        modified_local_minute: u16::try_from(FLASH_NO_LOCAL_MINUTE).unwrap(),
        flags: 0,
    };
    let bad_feed = feed("Notes", std::slice::from_ref(&bad_rec));
    err = ptr::null_mut();
    // SAFETY: testing bad UTF-8 title.
    let st = unsafe { flash_app_notes_set(core, &raw const bad_feed, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: owned error.
    unsafe { flash_error_free(err) };

    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

fn verify_browse_and_actions(core: *const FlashCore, events: &NoteEvents) {
    let (q, b, rows) = search_in(core, events, FlashScope::AppNotes, "");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].0, FlashRecordKind::AppNote as u16);
    assert_eq!(rows[0].1, "Vault Keys");
    assert_eq!(rows[0].2, "Security \u{00B7} Today 15:00 \u{00B7} Locked");
    assert_eq!(rows[0].3, "app_notes.locked");
    assert_eq!(rows[1].1, "Yesterday Idea");
    assert_eq!(rows[1].2, "Archive \u{00B7} Yesterday");
    assert_eq!(rows[1].3, "app_notes.note");
    assert_eq!(rows[2].1, "Undated Draft");
    assert_eq!(rows[2].2, "");

    assert_activate(
        core,
        q,
        b,
        0,
        FlashPick::Primary,
        FlashActionKind::ShowAppNote,
        "n.lock",
    );
    assert_activate(
        core,
        q,
        b,
        0,
        FlashPick::Alternate,
        FlashActionKind::CopyText,
        "Vault Keys",
    );

    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: live core and query.
    let st = unsafe { flash_row_actions(core, q, b, 0, &raw mut list, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(!list.is_null());
    // SAFETY: owned list.
    unsafe { flash_list_free(list) };
}

#[test]
fn feed_search_create_and_activate_round_trip() {
    let dir = temp_dir("ffi-app-notes-roundtrip");
    let events = NoteEvents::new();
    let ctx = Arc::as_ptr(&events).cast_mut().cast();
    let core = new_notes_core(
        &dir,
        FLASH_CONFIG_FLAG2_APP_NOTES | FLASH_CONFIG_FLAG2_APP_NOTE_CREATE,
        Some(on_note_event),
        ctx,
    );
    setting_set(core, "app_notes.enabled", "true").unwrap();

    let records = [
        rec("n.old", "Yesterday Idea", "Archive", TODAY - 1, 900, 0),
        rec(
            "n.lock",
            "Vault Keys",
            "Security",
            TODAY,
            900,
            FLASH_APP_NOTE_FLAG_LOCKED,
        ),
        rec(
            "n.unk",
            "Undated Draft",
            "",
            FLASH_NO_LOCAL_DAY,
            u16::try_from(FLASH_NO_LOCAL_MINUTE).unwrap(),
            0,
        ),
    ];
    let stale_before = events.stale_count.load(Ordering::Acquire);
    let f = feed("Daily", &records);
    let mut err = ptr::null_mut();
    // SAFETY: valid core and feed.
    let st = unsafe { flash_app_notes_set(core, &raw const f, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    events.wait_stale(stale_before + 1);

    verify_browse_and_actions(core, &events);

    // Typed query appends create tail row.
    let (qt, bt, trows) = search_in(core, &events, FlashScope::AppNotes, "vault");
    assert_eq!(trows.len(), 2);
    assert_eq!(trows[1].0, FlashRecordKind::Command as u16);
    assert_eq!(trows[1].2, "Daily");
    assert_eq!(trows[1].3, "app_notes.create");
    assert_activate(
        core,
        qt,
        bt,
        1,
        FlashPick::Primary,
        FlashActionKind::CreateAppNote,
        "vault",
    );

    // Create scope checks.
    let (qc, bc, crows) = search_in(core, &events, FlashScope::AppNoteCreate, "new topic");
    assert_eq!(crows.len(), 1);
    assert_activate(
        core,
        qc,
        bc,
        0,
        FlashPick::Primary,
        FlashActionKind::CreateAppNote,
        "new topic",
    );

    // Scope leave clears RAM feed.
    // SAFETY: live core.
    let st = unsafe { flash_scope_left(core, FlashScope::AppNotes as u32, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    let (_, _, after_leave) = search_in(core, &events, FlashScope::AppNotes, "");
    assert_eq!(after_leave, Vec::<RowSummary>::new());

    let _ = (FLASH_PLUGIN_APP_NOTES, FLASH_PLUGIN_APP_NOTES_TAIL);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn app_notes_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTES, 2);
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTE_CREATE, 4);
    assert_eq!(flash_ffi::FLASH_PLUGIN_APP_NOTES, PluginId::APP_NOTES);
    assert_eq!(flash_ffi::FLASH_PLUGIN_APP_NOTES, 56);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_APP_NOTES_TAIL,
        PluginId::APP_NOTES_TAIL
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_APP_NOTES_TAIL, 57);
    assert_eq!(FlashRecordKind::AppNote as u16, RecordKind::AppNote as u16);
    assert_eq!(FlashRecordKind::AppNote as u16, 46);
    assert_eq!(FlashScope::AppNotes as u32, Scope::AppNotes as u32);
    assert_eq!(FlashScope::AppNotes as u32, 44);
    assert_eq!(
        FlashScope::AppNoteCreate as u32,
        Scope::AppNoteCreate as u32
    );
    assert_eq!(FlashScope::AppNoteCreate as u32, 45);
    assert_eq!(
        FlashActionKind::ShowAppNote as u32,
        ActionKind::ShowAppNote as u32
    );
    assert_eq!(FlashActionKind::ShowAppNote as u32, 73);
    assert_eq!(
        FlashActionKind::CreateAppNote as u32,
        ActionKind::CreateAppNote as u32
    );
    assert_eq!(FlashActionKind::CreateAppNote as u32, 74);
    assert_eq!(flash_ffi::FLASH_APP_NOTE_FLAG_LOCKED, 1);
    assert_eq!(flash_ffi::FLASH_APP_NOTE_MAX_COUNT, 50_000);
    assert_eq!(flash_ffi::FLASH_APP_NOTE_MAX_TEXT_BYTES, 1024);
    assert_eq!(flash_ffi::FLASH_APP_NOTE_MAX_LIST_BYTES, 512);
    assert_eq!(flash_ffi::FLASH_APP_NOTE_MAX_TOKEN_BYTES, 32);
    assert_eq!(flash_ffi::FLASH_APP_NOTE_MAX_DAY_DISTANCE, 36_525);
    assert_eq!(size_of::<flash_ffi::FlashAppNoteRecord>(), 56);
    assert_eq!(align_of::<flash_ffi::FlashAppNoteRecord>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteRecord, token),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteRecord, title),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteRecord, folder),
        32
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteRecord, modified_local_day),
        48
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteRecord, modified_local_minute),
        52
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteRecord, flags),
        54
    );
    assert_eq!(size_of::<flash_ffi::FlashAppNoteFeed>(), 56);
    assert_eq!(align_of::<flash_ffi::FlashAppNoteFeed>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, struct_size),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, today_local_day),
        4
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, now_local_minute),
        8
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, default_folder),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, records),
        32
    );
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, count), 40);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashAppNoteFeed, record_size),
        48
    );
}
