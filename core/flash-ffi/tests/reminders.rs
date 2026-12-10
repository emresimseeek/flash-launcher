//! C ABI integration tests for `flash_reminders_set`, `Scope::Reminders`, `Scope::ReminderAdd`,
//! and reminder row actions.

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
    FLASH_CONFIG_FLAG2_REMINDERS, FLASH_NO_LOCAL_DAY, FLASH_NO_LOCAL_MINUTE,
    FLASH_PLUGIN_REMINDERS, FLASH_PLUGIN_REMINDERS_TAIL, FLASH_REMINDER_FLAG_COMPLETED,
    FLASH_REMINDER_MAX_COUNT, FLASH_REMINDER_MAX_DAY_DISTANCE, FLASH_REMINDER_MAX_LIST_BYTES,
    FLASH_REMINDER_MAX_TITLE_BYTES, FLASH_REMINDER_MAX_TOKEN_BYTES, FlashAction, FlashActionKind,
    FlashConfig, FlashCore, FlashError, FlashEventKind, FlashListHeader, FlashPick,
    FlashRecordKind, FlashReminderFeed, FlashReminderRecord, FlashResultHeader, FlashScope,
    FlashStatus, flash_activate, flash_core_free, flash_core_new, flash_error_free,
    flash_list_free, flash_reminders_set, flash_results_free, flash_row_actions, flash_scope_left,
    flash_search, flash_string_free,
};

type RowSummary = (u16, String, String, String, String);
type ObservedRows = Vec<(u64, u64, Vec<RowSummary>)>;

const TODAY: i32 = 20_500;
const NOW_MIN: u32 = 720;

struct ReminderEvents {
    results: Mutex<ObservedRows>,
    stale_count: AtomicUsize,
    cv: Condvar,
}

impl ReminderEvents {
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

unsafe extern "C" fn on_reminder_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `Arc<ReminderEvents>` outlives `flash_core_free`.
    let st = unsafe { &*ctx.cast::<ReminderEvents>() };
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

fn new_reminders_core(
    dir: &Path,
    callback: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    ctx: *mut c_void,
) -> *mut FlashCore {
    let mut cfg = config(dir.to_str().unwrap(), callback, ctx);
    cfg.flags2 = FLASH_CONFIG_FLAG2_REMINDERS;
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
    list_name: &str,
    due_local_day: i32,
    due_local_minute: u16,
    flags: u16,
) -> FlashReminderRecord {
    FlashReminderRecord {
        token: fstr(token),
        title: fstr(title),
        list_name: fstr(list_name),
        due_local_day,
        due_local_minute,
        flags,
    }
}

fn feed(default_list: &str, records: &[FlashReminderRecord]) -> FlashReminderFeed {
    FlashReminderFeed {
        struct_size: u32::try_from(size_of::<FlashReminderFeed>()).unwrap(),
        today_local_day: TODAY,
        now_local_minute: NOW_MIN,
        default_list: fstr(default_list),
        records: if records.is_empty() {
            ptr::null()
        } else {
            records.as_ptr()
        },
        count: records.len(),
        record_size: size_of::<FlashReminderRecord>(),
    }
}

fn search_in(
    core: *const FlashCore,
    events: &ReminderEvents,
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

#[test]
fn reminders_set_validates_struct_size_strides_and_sentinels() {
    let dir = temp_dir("reminders_validation");
    let events = ReminderEvents::new();
    let core = new_reminders_core(
        dir.as_path(),
        Some(on_reminder_event),
        Arc::as_ptr(&events).cast_mut().cast(),
    );
    setting_set(core, "reminders.enabled", "true").unwrap();

    let valid = [rec(
        "r.1",
        "Keep me",
        "Inbox",
        TODAY,
        u16::try_from(NOW_MIN).unwrap(),
        0,
    )];
    let seed = feed("Inbox", &valid);
    let base_stale = events.stale_count.load(Ordering::Acquire);
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: live core and valid feed.
    let seed_st = unsafe { flash_reminders_set(core, &raw const seed, &raw mut err) };
    assert_eq!(seed_st, FlashStatus::Ok);
    assert!(err.is_null());
    events.wait_stale(base_stale + 1);

    // Invalid feed/record shapes are refused and keep the existing feed intact.
    let mut short_feed = seed;
    short_feed.struct_size = u32::try_from(size_of::<FlashReminderFeed>() - 1).unwrap();
    let mut bad_stride = seed;
    bad_stride.count = 0;
    bad_stride.records = ptr::null();
    bad_stride.record_size = size_of::<FlashReminderRecord>() - 1;
    let mut bad_day_sentinel = seed;
    bad_day_sentinel.today_local_day = FLASH_NO_LOCAL_DAY;
    let mut bad_now = seed;
    bad_now.now_local_minute = 1440;
    let bad_min_for_no_day = [rec("r.2", "X", "Inbox", FLASH_NO_LOCAL_DAY, 100, 0)];
    let bad_min_feed = feed("Inbox", &bad_min_for_no_day);
    let bad_dist = [rec(
        "r.3",
        "X",
        "Inbox",
        TODAY + FLASH_REMINDER_MAX_DAY_DISTANCE + 1,
        0,
        0,
    )];
    let bad_dist_feed = feed("Inbox", &bad_dist);
    let bad_flags = [rec("r.4", "X", "Inbox", TODAY, 0, 2)];
    let bad_flags_feed = feed("Inbox", &bad_flags);

    for bad in [
        &raw const short_feed,
        &raw const bad_stride,
        &raw const bad_day_sentinel,
        &raw const bad_now,
        &raw const bad_min_feed,
        &raw const bad_dist_feed,
        &raw const bad_flags_feed,
    ] {
        let mut e: *mut FlashError = ptr::null_mut();
        // SAFETY: `bad` points to an initialized stack `FlashReminderFeed`.
        let st = unsafe { flash_reminders_set(core, bad, &raw mut e) };
        assert_eq!(st, FlashStatus::InvalidArgument);
        assert!(!e.is_null());
        // SAFETY: error from `flash_reminders_set`.
        unsafe { flash_error_free(e) };
    }

    // NULL feed is refused.
    let mut null_err: *mut FlashError = ptr::null_mut();
    // SAFETY: NULL feed pointer is explicitly validated.
    let null_st = unsafe { flash_reminders_set(core, ptr::null(), &raw mut null_err) };
    assert_eq!(null_st, FlashStatus::InvalidArgument);
    // SAFETY: error returned above.
    unsafe { flash_error_free(null_err) };

    // Previous valid item stays searchable.
    let (_, _, rows) = search_in(core, &events, FlashScope::Reminders, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "Keep me");
    let _ = (
        FLASH_PLUGIN_REMINDERS,
        FLASH_PLUGIN_REMINDERS_TAIL,
        FLASH_REMINDER_MAX_COUNT,
        FLASH_REMINDER_MAX_TITLE_BYTES,
        FLASH_REMINDER_MAX_LIST_BYTES,
        FLASH_REMINDER_MAX_TOKEN_BYTES,
    );

    // SAFETY: freed once after closing checks.
    unsafe { flash_core_free(core) };
}

#[test]
fn reminders_set_succeeds_without_flag_bit() {
    let dir = temp_dir("reminders_no_bit_set");
    let cfg = config(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let new_st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(new_st, FlashStatus::Ok);
    assert!(err.is_null());

    let valid = [rec(
        "r.1",
        "Keep me",
        "Inbox",
        TODAY,
        u16::try_from(NOW_MIN).unwrap(),
        0,
    )];
    let seed = feed("Inbox", &valid);
    // SAFETY: live core and valid feed.
    let set_st = unsafe { flash_reminders_set(core, &raw const seed, &raw mut err) };
    assert_eq!(set_st, FlashStatus::Ok);
    assert!(err.is_null());

    let req = request_in("", FlashScope::Reminders);
    let mut q = 0_u64;
    // SAFETY: live core and request.
    let search_st = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut err) };
    assert_eq!(search_st, FlashStatus::InvalidArgument);
    // SAFETY: error from `flash_search`.
    unsafe { flash_error_free(err) };
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

fn assert_activate(
    core: *mut FlashCore,
    q: u64,
    b: u64,
    row: u32,
    pick: FlashPick,
    want_kind: FlashActionKind,
    want_arg: &str,
) {
    let mut act = FlashAction {
        kind: 0,
        arg: fstr(""),
    };
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: live core and block.
    let s = unsafe { flash_activate(core, q, b, row, pick as u32, &raw mut act, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(act.kind, want_kind as u32);
    assert_eq!(flash_str(act.arg), want_arg);
    // SAFETY: owned arg returned by `flash_activate`.
    unsafe { flash_string_free(act.arg) };
}

fn send_padded_reminders(core: *mut FlashCore, events: &ReminderEvents) {
    #[repr(C)]
    struct PaddedFeed {
        inner: FlashReminderFeed,
        extra: u64,
    }
    #[repr(C)]
    struct PaddedRecord {
        inner: FlashReminderRecord,
        extra: u64,
    }

    let records = [
        PaddedRecord {
            inner: rec(
                "r.2",
                "Done task",
                "Home",
                TODAY + 1,
                u16::try_from(FLASH_NO_LOCAL_MINUTE).unwrap(),
                FLASH_REMINDER_FLAG_COMPLETED,
            ),
            extra: 0xCAFE_BABE,
        },
        PaddedRecord {
            inner: rec(
                "r.1",
                "Longer open task",
                "Work",
                TODAY,
                u16::try_from(NOW_MIN).unwrap() + 60,
                0,
            ),
            extra: 0xDEAD_BEEF,
        },
    ];
    let padded_feed = PaddedFeed {
        inner: FlashReminderFeed {
            struct_size: u32::try_from(size_of::<PaddedFeed>()).unwrap(),
            today_local_day: TODAY,
            now_local_minute: NOW_MIN,
            default_list: fstr("Inbox"),
            records: (&raw const records[0].inner).cast(),
            count: records.len(),
            record_size: size_of::<PaddedRecord>(),
        },
        extra: 0x1234_5678,
    };

    let base_stale = events.stale_count.load(Ordering::Acquire);
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `padded_feed` and `records` use larger strides intentionally.
    let st =
        unsafe { flash_reminders_set(core, (&raw const padded_feed.inner).cast(), &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());
    events.wait_stale(base_stale + 1);
}

#[test]
fn reminders_larger_feed_and_record_strides_actions_and_scope_left_work() {
    let dir = temp_dir("reminders_strides_and_actions");
    let events = ReminderEvents::new();
    let core = new_reminders_core(
        dir.as_path(),
        Some(on_reminder_event),
        Arc::as_ptr(&events).cast_mut().cast(),
    );
    setting_set(core, "reminders.enabled", "true").unwrap();
    send_padded_reminders(core, &events);
    let mut err: *mut FlashError = ptr::null_mut();

    let (browse_q, browse_b, browse_rows) = search_in(core, &events, FlashScope::Reminders, "");
    assert_eq!(browse_rows.len(), 2);
    assert_eq!(browse_rows[0].0, FlashRecordKind::Reminder as u16);
    assert_eq!(browse_rows[0].1, "Longer open task");
    assert_eq!(browse_rows[0].2, "Work \u{00B7} Today 13:00");
    assert_eq!(browse_rows[1].1, "Done task");
    assert_eq!(browse_rows[1].2, "Home \u{00B7} Completed");
    let (_, _) = (browse_q, browse_b);

    let (q, b, rows) = search_in(core, &events, FlashScope::Reminders, "task");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].0, FlashRecordKind::Reminder as u16);
    assert_eq!(rows[0].1, "Done task");
    assert_eq!(rows[0].2, "Home \u{00B7} Completed");
    assert_eq!(rows[1].1, "Longer open task");
    assert_eq!(rows[1].2, "Work \u{00B7} Today 13:00");
    assert_eq!(rows[2].0, FlashRecordKind::Command as u16);
    assert_eq!(rows[2].1, "Add Reminder \u{201C}task\u{201D}");
    assert_eq!(rows[2].2, "Inbox");

    // Verify actions returned by flash_row_actions & flash_activate.
    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: live core and block.
    let actions_st = unsafe { flash_row_actions(core, q, b, 1, &raw mut list, &raw mut err) };
    assert_eq!(actions_st, FlashStatus::Ok);
    assert!(!list.is_null());
    // SAFETY: owned list from `flash_row_actions`.
    unsafe { flash_list_free(list) };

    for (row, pick, want_kind, want_arg) in [
        (
            0,
            FlashPick::Primary,
            FlashActionKind::ReopenReminder,
            "r.2",
        ),
        (
            1,
            FlashPick::Primary,
            FlashActionKind::CompleteReminder,
            "r.1",
        ),
        (
            1,
            FlashPick::Alternate,
            FlashActionKind::CopyText,
            "Longer open task",
        ),
        (2, FlashPick::Primary, FlashActionKind::AddReminder, "task"),
    ] {
        assert_activate(core, q, b, row, pick, want_kind, want_arg);
    }

    // Scope leave clears RAM feed.
    // SAFETY: live core.
    let left_st = unsafe { flash_scope_left(core, FlashScope::Reminders as u32, &raw mut err) };
    assert_eq!(left_st, FlashStatus::Ok);
    let (_, _, after_leave) = search_in(core, &events, FlashScope::Reminders, "");
    assert_eq!(after_leave, [] as [RowSummary; 0]);

    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn reminders_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(FLASH_CONFIG_FLAG2_REMINDERS, 1);
    assert_eq!(FLASH_PLUGIN_REMINDERS, PluginId::REMINDERS);
    assert_eq!(FLASH_PLUGIN_REMINDERS, 54);
    assert_eq!(FLASH_PLUGIN_REMINDERS_TAIL, PluginId::REMINDERS_TAIL);
    assert_eq!(FLASH_PLUGIN_REMINDERS_TAIL, 55);
    assert_eq!(
        FlashRecordKind::Reminder as u16,
        RecordKind::Reminder as u16
    );
    assert_eq!(FlashRecordKind::Reminder as u16, 45);
    assert_eq!(FlashScope::Reminders as u32, Scope::Reminders as u32);
    assert_eq!(FlashScope::Reminders as u32, 42);
    assert_eq!(FlashScope::ReminderAdd as u32, Scope::ReminderAdd as u32);
    assert_eq!(FlashScope::ReminderAdd as u32, 43);
    assert_eq!(
        FlashActionKind::CompleteReminder as u32,
        ActionKind::CompleteReminder as u32
    );
    assert_eq!(FlashActionKind::CompleteReminder as u32, 70);
    assert_eq!(
        FlashActionKind::ReopenReminder as u32,
        ActionKind::ReopenReminder as u32
    );
    assert_eq!(FlashActionKind::ReopenReminder as u32, 71);
    assert_eq!(
        FlashActionKind::AddReminder as u32,
        ActionKind::AddReminder as u32
    );
    assert_eq!(FlashActionKind::AddReminder as u32, 72);
    assert_eq!(FLASH_NO_LOCAL_DAY, i32::MIN);
    assert_eq!(FLASH_NO_LOCAL_MINUTE, 0xFFFF);
    assert_eq!(FLASH_REMINDER_FLAG_COMPLETED, 1);
    assert_eq!(FLASH_REMINDER_MAX_COUNT, 20_000);
    assert_eq!(FLASH_REMINDER_MAX_TITLE_BYTES, 1024);
    assert_eq!(FLASH_REMINDER_MAX_LIST_BYTES, 512);
    assert_eq!(FLASH_REMINDER_MAX_TOKEN_BYTES, 32);
    assert_eq!(FLASH_REMINDER_MAX_DAY_DISTANCE, 36_525);
    assert_eq!(size_of::<FlashConfig>(), 120);
    assert_eq!(std::mem::offset_of!(FlashConfig, flags2), 112);
    assert_eq!(size_of::<FlashReminderRecord>(), 56);
    assert_eq!(align_of::<FlashReminderRecord>(), 8);
    assert_eq!(std::mem::offset_of!(FlashReminderRecord, token), 0);
    assert_eq!(std::mem::offset_of!(FlashReminderRecord, title), 16);
    assert_eq!(std::mem::offset_of!(FlashReminderRecord, list_name), 32);
    assert_eq!(std::mem::offset_of!(FlashReminderRecord, due_local_day), 48);
    assert_eq!(
        std::mem::offset_of!(FlashReminderRecord, due_local_minute),
        52
    );
    assert_eq!(std::mem::offset_of!(FlashReminderRecord, flags), 54);
    assert_eq!(size_of::<FlashReminderFeed>(), 56);
    assert_eq!(align_of::<FlashReminderFeed>(), 8);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, struct_size), 0);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, today_local_day), 4);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, now_local_minute), 8);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, default_list), 16);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, records), 32);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, count), 40);
    assert_eq!(std::mem::offset_of!(FlashReminderFeed, record_size), 48);
}
