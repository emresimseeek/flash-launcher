//! C ABI integration tests for `flash_contacts_set`, `Scope::Contacts`, and contact row actions.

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
use std::time::{Duration, Instant};

use common::{
    CallbackProbe, FreeProbe, WAIT, config, flash_str, fs as fstr, request_in, setting_set,
    temp_dir, view, wait_until_cancelled,
};
use flash_ffi::{
    FLASH_CONFIG_FLAG_CONTACTS, FLASH_CONTACT_MAX_TEXT_BYTES, FLASH_CONTACT_MAX_TOKEN_BYTES,
    FLASH_CONTACT_MAX_VALUES, FLASH_CONTACT_VALUE_EMAIL, FLASH_CONTACT_VALUE_PHONE,
    FLASH_PLUGIN_CONTACTS, FlashAction, FlashActionKind, FlashContactRecord, FlashCore, FlashError,
    FlashEventKind, FlashListHeader, FlashPick, FlashRecordKind, FlashResultHeader, FlashScope,
    FlashStatus, FlashStr, flash_activate, flash_contacts_set, flash_core_free, flash_core_new,
    flash_error_free, flash_list_free, flash_results_free, flash_row_actions, flash_scope_left,
    flash_search, flash_string_free, flash_test_fire_event,
};

type RowSummary = (u16, String, String, String, String);
type ObservedRows = Vec<(u64, u64, Vec<RowSummary>)>;

struct ContactEvents {
    results: Mutex<ObservedRows>,
    stale_count: AtomicUsize,
    cv: Condvar,
}

impl ContactEvents {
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

unsafe extern "C" fn on_contact_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `Arc<ContactEvents>` stays alive across `flash_core_free`.
    let st = unsafe { &*ctx.cast::<ContactEvents>() };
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
    // SAFETY: freeing owned result block after copying strings.
    unsafe { flash_results_free(payload.cast_mut().cast()) };
    st.results.lock().unwrap().push((q, b, rows));
    st.cv.notify_all();
}

fn sentinel_err() -> *mut FlashError {
    ptr::without_provenance_mut(usize::from_ne_bytes([0xAA; std::mem::size_of::<usize>()]))
}

fn sentinel_action() -> FlashAction {
    FlashAction {
        kind: 0xAA,
        arg: FlashStr {
            ptr: ptr::without_provenance(usize::from_ne_bytes(
                [0xAA; std::mem::size_of::<usize>()],
            )),
            len: 0xAA,
        },
    }
}

fn enable_contacts(core: *const FlashCore) {
    setting_set(core, "contacts.enabled", "true").unwrap();
}

fn new_contacts_core(
    dir: &Path,
    callback: flash_ffi::FlashEventCallback,
    ctx: *mut c_void,
) -> *mut FlashCore {
    let mut cfg = config(dir.to_str().unwrap(), callback, ctx);
    cfg.flags = FLASH_CONFIG_FLAG_CONTACTS;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

fn make_record<'a>(
    token: &'a str,
    name: &'a str,
    organization: &'a str,
    nickname: &'a str,
    value: &'a str,
    label: &'a str,
    value_kind: u32,
) -> FlashContactRecord {
    FlashContactRecord {
        token: fstr(token),
        name: fstr(name),
        organization: fstr(organization),
        nickname: fstr(nickname),
        value: fstr(value),
        label: fstr(label),
        value_kind,
    }
}

fn search_contacts(
    core: *const FlashCore,
    events: &ContactEvents,
    query: &str,
) -> (u64, u64, Vec<RowSummary>) {
    let req = request_in(query, FlashScope::Contacts);
    let mut query_no = 0_u64;
    let mut err = ptr::null_mut();
    // SAFETY: valid core and request pointers.
    let st = unsafe { flash_search(core, &raw const req, &raw mut query_no, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    let (block_no, rows) = events.wait_query(query_no);
    (query_no, block_no, rows)
}

fn activate_row(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    pick: FlashPick,
) -> (u32, String) {
    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: valid live block coordinates and out pointers.
    let st = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            row,
            pick as u32,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    let text = if action.arg.ptr.is_null() {
        String::new()
    } else {
        let copy = flash_str(action.arg);
        // SAFETY: freed once here after copying.
        unsafe { flash_string_free(action.arg) };
        copy
    };
    (action.kind, text)
}

fn row_action_count(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) -> u32 {
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut err = sentinel_err();
    // SAFETY: valid live block coordinates.
    let st =
        unsafe { flash_row_actions(core, query_no, block_no, row, &raw mut list, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    // SAFETY: `flash_row_actions` returns an owned `FlashListHeader`.
    let count = unsafe { &*list }.item_count;
    // SAFETY: owned by caller; freed once.
    unsafe { flash_list_free(list) };
    count
}

fn assert_set_refused(
    core: *const FlashCore,
    records: *const FlashContactRecord,
    count: usize,
    record_size: usize,
) {
    let mut err = sentinel_err();
    // SAFETY: caller ensures valid pointers for negative validation tests.
    let st = unsafe { flash_contacts_set(core, records, count, record_size, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };
}

fn assert_contact_picks_and_actions(core: *const FlashCore, query_no: u64, block_no: u64) {
    assert_eq!(
        activate_row(core, query_no, block_no, 0, FlashPick::Primary),
        (
            FlashActionKind::CopyText as u32,
            "ada@example.com".to_owned()
        )
    );
    assert_eq!(
        activate_row(core, query_no, block_no, 0, FlashPick::Alternate),
        (
            FlashActionKind::OpenUrl as u32,
            "mailto:ada@example.com".to_owned()
        )
    );
    assert_eq!(
        activate_row(core, query_no, block_no, 0, FlashPick::Action3),
        (
            FlashActionKind::OpenUrl as u32,
            "facetime:ada@example.com".to_owned()
        )
    );
    assert_eq!(
        activate_row(core, query_no, block_no, 1, FlashPick::Alternate),
        (
            FlashActionKind::OpenUrl as u32,
            "tel:+15551234567".to_owned()
        )
    );
    assert_eq!(
        activate_row(core, query_no, block_no, 1, FlashPick::Action3),
        (
            FlashActionKind::OpenUrl as u32,
            "facetime:+15551234567".to_owned()
        )
    );
    let mut action = sentinel_action();
    let mut err = sentinel_err();
    // SAFETY: live core and valid out pointers; `Action4` is invalid for non-plugin rows.
    let missing_st = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            1,
            FlashPick::Action4 as u32,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(missing_st, FlashStatus::InvalidArgument);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    assert!(!err.is_null());
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };
    assert_eq!(row_action_count(core, query_no, block_no, 0), 3);
    assert_eq!(row_action_count(core, query_no, block_no, 1), 3);
}

#[test]
fn contacts_abi_constants_are_pinned() {
    assert_eq!(FLASH_CONFIG_FLAG_CONTACTS, 1_u64 << 62);
    assert_eq!(FLASH_PLUGIN_CONTACTS, 53);
    assert_eq!(FlashRecordKind::Contact as u16, 44);
    assert_eq!(FlashScope::Contacts as u32, 41);
    assert_eq!(FLASH_CONTACT_VALUE_EMAIL, 1);
    assert_eq!(FLASH_CONTACT_VALUE_PHONE, 2);
    assert_eq!(FLASH_CONTACT_MAX_VALUES, 50_000);
    assert_eq!(FLASH_CONTACT_MAX_TEXT_BYTES, 512);
    assert_eq!(FLASH_CONTACT_MAX_TOKEN_BYTES, 32);
}

#[test]
fn contacts_set_validates_inputs_and_preserves_prior_feed() {
    let dir = temp_dir("contacts_validation");
    let events = ContactEvents::new();
    let core = new_contacts_core(
        dir.as_path(),
        Some(on_contact_event),
        Arc::as_ptr(&events).cast_mut().cast(),
    );
    enable_contacts(core);
    events.wait_stale(1);
    let rec_size = size_of::<FlashContactRecord>();
    let valid = [make_record(
        "c1.e0",
        "Ada Lovelace",
        "Analytical",
        "Ada",
        "ada@example.com",
        "Work",
        FLASH_CONTACT_VALUE_EMAIL,
    )];

    // NULL+len=0 is accepted on empty and posts 0 stale notifications.
    let before_empty = events.stale_count.load(Ordering::Acquire);
    let mut err = sentinel_err();
    // SAFETY: NULL `records` with zero count is valid.
    let st = unsafe { flash_contacts_set(core, ptr::null(), 0, rec_size, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    assert_eq!(events.stale_count.load(Ordering::Acquire), before_empty);

    assert_set_refused(ptr::null(), valid.as_ptr(), 1, rec_size);
    assert_set_refused(core, ptr::null(), 1, rec_size);
    assert_set_refused(core, valid.as_ptr(), 1, rec_size - 1);
    assert_set_refused(
        core,
        valid.as_ptr(),
        FLASH_CONTACT_MAX_VALUES as usize + 1,
        rec_size,
    );

    // Seed one valid contact, then verify invalid UTF-8 / token / value_kind keep it intact.
    let base_stale = events.stale_count.load(Ordering::Acquire);
    // SAFETY: `valid` points to one valid record.
    let seed_st = unsafe { flash_contacts_set(core, valid.as_ptr(), 1, rec_size, ptr::null_mut()) };
    assert_eq!(seed_st, FlashStatus::Ok);
    events.wait_stale(base_stale + 1);

    let bad_utf8 = [0xFF_u8, 0xFE_u8];
    let mut bad_name = valid[0];
    bad_name.name = FlashStr {
        ptr: bad_utf8.as_ptr(),
        len: bad_utf8.len(),
    };
    assert_set_refused(core, &raw const bad_name, 1, rec_size);

    let bad_tok = [make_record(
        "C1/bad",
        "Grace",
        "",
        "",
        "grace@example.com",
        "",
        FLASH_CONTACT_VALUE_EMAIL,
    )];
    assert_set_refused(core, bad_tok.as_ptr(), 1, rec_size);

    let bad_kind = [make_record(
        "c2.e0",
        "Grace",
        "",
        "",
        "grace@example.com",
        "",
        99,
    )];
    assert_set_refused(core, bad_kind.as_ptr(), 1, rec_size);

    let (_, _, rows) = search_contacts(core, &events, "ada");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "Ada Lovelace");
    assert_eq!(rows[0].2, "ada@example.com \u{00B7} Work");

    // SAFETY: freed once after closing checks.
    unsafe { flash_core_free(core) };
}

#[test]
fn contacts_set_larger_stride_search_actions_and_scope_left_round_trip() {
    #[repr(C)]
    struct PaddedContactRecord {
        inner: FlashContactRecord,
        extra: u64,
    }

    let dir = temp_dir("contacts_roundtrip");
    let events = ContactEvents::new();
    let core = new_contacts_core(
        dir.as_path(),
        Some(on_contact_event),
        Arc::as_ptr(&events).cast_mut().cast(),
    );
    enable_contacts(core);
    let padded = [
        PaddedContactRecord {
            inner: make_record(
                "c1.e0",
                "Ada Lovelace",
                "Analytical",
                "Ada",
                "ada@example.com",
                "Work",
                FLASH_CONTACT_VALUE_EMAIL,
            ),
            extra: 0xDEAD_BEEF,
        },
        PaddedContactRecord {
            inner: make_record(
                "c1.p0",
                "Ada Lovelace",
                "Analytical",
                "Ada",
                "+1 (555) 123-4567",
                "Mobile",
                FLASH_CONTACT_VALUE_PHONE,
            ),
            extra: 0xCAFE_BABE,
        },
    ];
    let base_stale = events.stale_count.load(Ordering::Acquire);
    let mut err = ptr::null_mut();
    // SAFETY: `padded` elements sit `sizeof(PaddedContactRecord)` bytes apart.
    let st = unsafe {
        flash_contacts_set(
            core,
            (&raw const padded[0].inner).cast(),
            padded.len(),
            size_of::<PaddedContactRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    events.wait_stale(base_stale + 1);

    let (q, b, rows) = search_contacts(core, &events, "analytical");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, FlashRecordKind::Contact as u16);
    assert_eq!(rows[0].1, "Ada Lovelace");
    assert_eq!(rows[0].2, "ada@example.com \u{00B7} Work");
    assert_eq!(rows[0].3, "contacts.email");
    assert_eq!(rows[1].1, "Ada Lovelace");
    assert_eq!(rows[1].2, "+1 (555) 123-4567 \u{00B7} Mobile");
    assert_eq!(rows[1].3, "contacts.phone");
    assert_contact_picks_and_actions(core, q, b);

    // Leaving Contacts scope clears RAM feed.
    // SAFETY: live core and valid out pointer.
    let left_st = unsafe { flash_scope_left(core, FlashScope::Contacts as u32, &raw mut err) };
    assert_eq!(left_st, FlashStatus::Ok);
    assert!(err.is_null());
    let (_, _, after_leave) = search_contacts(core, &events, "");
    assert_eq!(after_leave, [] as [RowSummary; 0]);

    // Setting then clearing explicitly emits one stale event for clearing a non-empty feed.
    // SAFETY: live core and valid padded record.
    let reseed_st = unsafe {
        flash_contacts_set(
            core,
            (&raw const padded[0].inner).cast(),
            1,
            size_of::<PaddedContactRecord>(),
            ptr::null_mut(),
        )
    };
    assert_eq!(reseed_st, FlashStatus::Ok);
    events.wait_stale(base_stale + 2);
    // SAFETY: clearing non-empty feed posts one stale event.
    let clear_st = unsafe {
        flash_contacts_set(
            core,
            ptr::null(),
            0,
            size_of::<FlashContactRecord>(),
            ptr::null_mut(),
        )
    };
    assert_eq!(clear_st, FlashStatus::Ok);
    events.wait_stale(base_stale + 3);

    // SAFETY: freed once after all calls.
    unsafe { flash_core_free(core) };
}

#[test]
fn contacts_set_works_from_callback_and_returns_cancelled_on_teardown() {
    unsafe extern "C" fn on_event(ctx: *mut c_void, _kind: u32, _payload: *const c_void) {
        // SAFETY: `CallbackProbe` stays alive across `flash_core_free`.
        let probe = unsafe { &*ctx.cast::<CallbackProbe>() };
        let core = probe.core.load(Ordering::SeqCst).cast_const();
        if core.is_null() || !probe.claim() {
            return;
        }
        let rec = [make_record(
            "c1.e0",
            "Ada",
            "",
            "",
            "ada@example.com",
            "Work",
            FLASH_CONTACT_VALUE_EMAIL,
        )];
        // SAFETY: `flash_contacts_set` is re-entrant from the callback thread.
        let status = unsafe {
            flash_contacts_set(
                core,
                rec.as_ptr(),
                rec.len(),
                size_of::<FlashContactRecord>(),
                ptr::null_mut(),
            )
        };
        probe.statuses.lock().unwrap().push(status);
    }

    unsafe extern "C" fn while_freed(ctx: *mut c_void, _kind: u32, _payload: *const c_void) {
        // SAFETY: caller keeps `FreeProbe` alive until `flash_core_free` returns.
        let probe = unsafe { &*ctx.cast::<FreeProbe<Vec<FlashStatus>>>() };
        if probe.core.load(Ordering::SeqCst).is_null() || !probe.observed.lock().unwrap().is_empty()
        {
            return;
        }
        probe.wait_until_freeing();
        let core = probe.core.load(Ordering::SeqCst).cast_const();
        let status = wait_until_cancelled(|| {
            let mut err = sentinel_err();
            // SAFETY: testing cancellation once `flash_core_free` starts.
            let s = unsafe {
                flash_contacts_set(
                    core,
                    ptr::null(),
                    0,
                    size_of::<FlashContactRecord>(),
                    &raw mut err,
                )
            };
            if !err.is_null() {
                // SAFETY: error allocated by failed/cancelled FFI call.
                unsafe { flash_error_free(err) };
            }
            s
        });
        *probe.observed.lock().unwrap() = vec![status];
    }

    let dir = temp_dir("contacts_callback_and_free");
    let probe = CallbackProbe::new();
    let core = new_contacts_core(
        dir.as_path(),
        Some(on_event),
        (&raw const *probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: valid test hook on live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    let deadline = Instant::now() + WAIT;
    while probe.statuses.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: freed once; callback completed before teardown.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.statuses.lock().unwrap(), [FlashStatus::Ok]);

    let dir2 = temp_dir("contacts_cancelled");
    let free_probe = FreeProbe::new(Vec::<FlashStatus>::new());
    let core2 = new_contacts_core(
        dir2.as_path(),
        Some(while_freed),
        (&raw const *free_probe).cast_mut().cast(),
    );
    free_probe.core.store(core2, Ordering::SeqCst);
    // SAFETY: live handle.
    let fired2 = unsafe { flash_test_fire_event(core2, ptr::null_mut()) };
    assert_eq!(fired2, FlashStatus::Ok);
    free_probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; callback waits on freeing and observes `Cancelled`.
    unsafe { flash_core_free(core2) };
    assert_eq!(
        *free_probe.observed.lock().unwrap(),
        [FlashStatus::Cancelled]
    );
}
