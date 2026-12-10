//! C ABI integration tests for native Calendar exports, list blocks, home Up Next, and My Schedule.

#![expect(
    clippy::unwrap_used,
    reason = "integration tests assert concrete test fixture outcomes"
)]
#![expect(
    unsafe_code,
    reason = "integration tests call extern \"C\" exports directly"
)]

use crate::common;

use std::collections::HashMap;
use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use common::{WAIT, config, fs as fstr, request_in, temp_dir, view};
use flash_ffi::{
    FLASH_CALENDAR_FLAG_SHOWN, FLASH_CALENDAR_NOTICE_OPEN_SETTINGS, FLASH_CONFIG_FLAG_CALENDAR,
    FLASH_HOST_NOT_FOUND, FLASH_HOST_OK, FLASH_HOST_TOO_LARGE, FLASH_HOUR_CYCLE_24,
    FLASH_LOCALE_V2_SIZE, FlashAction, FlashActionKind, FlashBlockLayout,
    FlashCalendarAccountRecord, FlashCalendarAccountState, FlashCalendarChange,
    FlashCalendarEventRecord, FlashCalendarProvider, FlashCalendarRecord, FlashCore, FlashError,
    FlashEventKind, FlashHomeRequest, FlashHomeSections, FlashHostServices, FlashLayoutKind,
    FlashListHeader, FlashListKind, FlashLocale, FlashPick, FlashRecordKind, FlashResultHeader,
    FlashScope, FlashStatus, FlashStr, FlashTextRef, flash_activate, flash_block_layout,
    flash_calendar_account_add, flash_calendar_account_remove, flash_calendar_accounts,
    flash_calendar_events, flash_calendar_list, flash_calendar_refresh, flash_calendar_set,
    flash_core_free, flash_core_new, flash_error_free, flash_home, flash_list_free,
    flash_locale_set, flash_panel_shown, flash_results_free, flash_search, flash_setting_set,
    flash_string_free, flash_test_set_calendar_source, flash_test_set_clock,
};

struct MemorySecrets {
    map: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemorySecrets {
    fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }
}

unsafe extern "C" fn secret_read(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    buf: *mut u8,
    buf_len: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: test passes a valid MemorySecrets pointer and C buffers for the call duration.
    let (store, key_bytes) = unsafe {
        (
            &*ctx.cast::<MemorySecrets>(),
            std::slice::from_raw_parts(key, key_len),
        )
    };
    let key_s = std::str::from_utf8(key_bytes).unwrap();
    let map = store.map.lock().unwrap();
    let Some(val) = map.get(key_s) else {
        // SAFETY: out pointers are valid writable slots provided by the core.
        unsafe {
            *out_len = 0;
            *out_os_status = 0;
        }
        return FLASH_HOST_NOT_FOUND;
    };
    if val.len() > buf_len {
        return FLASH_HOST_TOO_LARGE;
    }
    // SAFETY: `buf` has at least `buf_len >= val.len()` writable bytes and out pointers are valid.
    unsafe {
        ptr::copy_nonoverlapping(val.as_ptr(), buf, val.len());
        *out_len = val.len();
        *out_os_status = 0;
    }
    FLASH_HOST_OK
}

unsafe extern "C" fn secret_write(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: test passes a valid MemorySecrets pointer and non-null slices for the call duration.
    let (store, key_bytes, val_bytes) = unsafe {
        (
            &*ctx.cast::<MemorySecrets>(),
            std::slice::from_raw_parts(key, key_len),
            std::slice::from_raw_parts(value, value_len).to_vec(),
        )
    };
    let key_s = std::str::from_utf8(key_bytes).unwrap();
    store
        .map
        .lock()
        .unwrap()
        .insert(key_s.to_owned(), val_bytes);
    // SAFETY: `out_os_status` is a valid writable slot provided by the core.
    unsafe { *out_os_status = 0 };
    FLASH_HOST_OK
}

unsafe extern "C" fn secret_delete(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: test passes a valid MemorySecrets pointer and key buffer for the call duration.
    let (store, key_bytes) = unsafe {
        (
            &*ctx.cast::<MemorySecrets>(),
            std::slice::from_raw_parts(key, key_len),
        )
    };
    let key_s = std::str::from_utf8(key_bytes).unwrap();
    store.map.lock().unwrap().remove(key_s);
    // SAFETY: `out_os_status` is a valid writable slot provided by the core.
    unsafe { *out_os_status = 0 };
    FLASH_HOST_OK
}

unsafe extern "C" fn proxy_read(
    _ctx: *mut c_void,
    _buf: *mut u8,
    _buf_len: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: out pointers are valid writable slots provided by the core.
    unsafe {
        *out_len = 0;
        *out_os_status = 0;
    }
    FLASH_HOST_NOT_FOUND
}

type QueryRows = (u64, u64, Vec<(u16, String)>);

struct CalEvents {
    changes: Mutex<Vec<u32>>,
    results: Mutex<Vec<QueryRows>>,
    cv: Condvar,
}

impl CalEvents {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            changes: Mutex::new(Vec::new()),
            results: Mutex::new(Vec::new()),
            cv: Condvar::new(),
        })
    }

    fn wait_query(&self, q: u64) -> (u64, Vec<(u16, String)>) {
        let mut guard = self.results.lock().unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(pos) = guard.iter().position(|(qn, _, _)| *qn == q) {
                let (_, b, rows) = guard.remove(pos);
                return (b, rows);
            }
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "timed out waiting for query {q}");
            guard = self.cv.wait_timeout(guard, rem).unwrap().0;
        }
    }
}

unsafe extern "C" fn on_cal_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `ctx` is an `Arc<CalEvents>` owned by the test until `flash_core_free` returns.
    let state = unsafe { &*ctx.cast::<CalEvents>() };
    if kind == FlashEventKind::CalendarChanged as u32 && !payload.is_null() {
        // SAFETY: `CalendarChanged` delivers a valid borrowed `FlashCalendarChange`.
        let ev = unsafe { *payload.cast::<FlashCalendarChange>() };
        assert_eq!(ev.struct_size, 8);
        state.changes.lock().unwrap().push(ev.notices);
        state.cv.notify_all();
    } else if kind == FlashEventKind::Results as u32 && !payload.is_null() {
        // SAFETY: `Results` delivers an owned `FlashResultHeader` freed via `flash_results_free`.
        let (q, b, rows) = unsafe {
            let bv = view(payload.cast::<FlashResultHeader>());
            let rows = bv
                .records
                .iter()
                .map(|r| (r.kind, bv.text(r.title).to_owned()))
                .collect();
            let q = bv.header.query_no;
            let b = bv.header.block_no;
            flash_results_free(payload.cast_mut().cast());
            (q, b, rows)
        };
        state.results.lock().unwrap().push((q, b, rows));
        state.cv.notify_all();
    }
}

unsafe fn list_text<'a>(hdr: *const FlashListHeader, r: FlashTextRef) -> &'a str {
    let base = hdr.cast::<u8>();
    // SAFETY: `hdr` is a valid list block returned by the core and `r` is in-bounds.
    let slice = unsafe {
        let text_off = (*hdr).text_offset as usize;
        std::slice::from_raw_parts(base.add(text_off + r.offset as usize), r.len as usize)
    };
    std::str::from_utf8(slice).unwrap()
}

fn write_icloud_fixture(dir: &Path) {
    let icloud = dir.join("icloud");
    fs::create_dir_all(&icloud).unwrap();
    fs::write(
        icloud.join("principal.xml"),
        br#"<d:multistatus xmlns:d="DAV:"><d:response><d:propstat><d:prop>
            <d:current-user-principal><d:href>/99/principal/</d:href></d:current-user-principal>
        </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
    )
    .unwrap();
    fs::write(
        icloud.join("home.xml"),
        br#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
            <d:response><d:propstat><d:prop>
                <c:calendar-home-set><d:href>https://caldav.icloud.com/99/calendars/</d:href></c:calendar-home-set>
            </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
        </d:multistatus>"#,
    )
    .unwrap();
    fs::write(
        icloud.join("calendars.xml"),
        br#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
            xmlns:cs="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/">
            <d:response>
                <d:href>/99/calendars/work/</d:href>
                <d:propstat><d:prop>
                    <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
                    <d:displayname>Work</d:displayname>
                    <a:calendar-color>#3B82F6FF</a:calendar-color>
                    <cs:getctag>ctag-ffi-1</cs:getctag>
                    <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
            </d:response>
        </d:multistatus>"#,
    )
    .unwrap();
    fs::write(
        icloud.join("report.xml"),
        br#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
            <d:response>
                <d:href>/99/calendars/work/sync.ics</d:href>
                <d:propstat><d:prop>
                    <d:getetag>"etag-1"</d:getetag>
                    <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:ffi-standup
DTSTART:20261201T100500Z
DTEND:20261201T103000Z
SUMMARY:FFI Standup
LOCATION:https://meet.google.com/abc-defg-hij
END:VEVENT
END:VCALENDAR</c:calendar-data>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
            </d:response>
        </d:multistatus>"#,
    )
    .unwrap();
}

#[test]
fn calendar_exports_refused_without_feature_bit() {
    let dir = temp_dir("calendar-off");
    let cfg = config(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `cfg`, `core`, and `err` are valid stack pointers for the FFI call.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: `core` is an active core handle and `err` is a valid out pointer.
    let shown = unsafe { flash_panel_shown(core, &raw mut err) };
    assert_eq!(shown, FlashStatus::Ok);
    assert!(err.is_null());

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core`, `list`, and `err` are valid pointers; feature bit is unset so NotFound.
    let acc_status = unsafe { flash_calendar_accounts(core, &raw mut list, &raw mut err) };
    assert_eq!(acc_status, FlashStatus::NotFound);
    assert!(list.is_null());
    // SAFETY: `err` was allocated by the failing FFI call above.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: `core`, `list`, and `err` are valid pointers.
    let ev_status = unsafe { flash_calendar_events(core, &raw mut list, &raw mut err) };
    assert_eq!(ev_status, FlashStatus::NotFound);
    // SAFETY: `err` and `core` are owned FFI handles.
    unsafe {
        flash_error_free(err);
        flash_core_free(core);
    }
}

fn wait_for_event_count(core: *mut FlashCore, expected: u32) -> u32 {
    let deadline = Instant::now() + WAIT;
    let mut count = u32::MAX;
    let mut err: *mut FlashError = ptr::null_mut();
    while Instant::now() < deadline {
        let mut ev_list: *mut FlashListHeader = ptr::null_mut();
        // SAFETY: `core`, `ev_list`, and `err` are valid pointers.
        let st = unsafe { flash_calendar_events(core, &raw mut ev_list, &raw mut err) };
        assert_eq!(st, FlashStatus::Ok);
        // SAFETY: `ev_list` was returned with `FlashStatus::Ok` and is freed immediately after.
        count = unsafe {
            let n = (*ev_list).item_count;
            flash_list_free(ev_list);
            n
        };
        if count == expected {
            return count;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    count
}

unsafe fn read_first_record<T: Copy>(hdr: *const FlashListHeader) -> T {
    // SAFETY: `hdr` is a valid list block with at least one `T` record immediately after the header.
    unsafe {
        hdr.cast::<u8>()
            .add(std::mem::size_of::<FlashListHeader>())
            .cast::<T>()
            .read_unaligned()
    }
}

fn assert_calendar_lists_after_sync(core: *mut FlashCore) -> (u64, u64) {
    let mut err: *mut FlashError = ptr::null_mut();
    let mut acc_list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core`, `acc_list`, and `err` are valid pointers.
    let acc_st = unsafe { flash_calendar_accounts(core, &raw mut acc_list, &raw mut err) };
    assert_eq!(acc_st, FlashStatus::Ok);
    // SAFETY: `acc_list` is a valid `CalendarAccounts` block returned with `FlashStatus::Ok`.
    let acc_id = unsafe {
        assert_eq!(
            (*acc_list).list_kind,
            FlashListKind::CalendarAccounts as u32
        );
        assert_eq!((*acc_list).item_count, 1);
        assert_eq!(
            (*acc_list).record_size as usize,
            std::mem::size_of::<FlashCalendarAccountRecord>()
        );
        let rec: FlashCalendarAccountRecord = read_first_record(acc_list);
        assert_eq!(rec.provider, FlashCalendarProvider::Icloud as u32);
        assert_eq!(rec.state, FlashCalendarAccountState::Connected as u32);
        assert_eq!(list_text(acc_list, rec.address), "ada@icloud.test");
        let raw_bytes =
            std::slice::from_raw_parts(acc_list.cast::<u8>(), (*acc_list).total_len as usize);
        assert!(
            !raw_bytes
                .windows(b"secret-app-pw-canary".len())
                .any(|w| w == b"secret-app-pw-canary")
        );
        flash_list_free(acc_list);
        rec.account_id
    };

    let mut cal_list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core`, `cal_list`, and `err` are valid pointers.
    let cal_st = unsafe { flash_calendar_list(core, acc_id, &raw mut cal_list, &raw mut err) };
    assert_eq!(cal_st, FlashStatus::Ok);
    // SAFETY: `cal_list` is a valid `Calendars` block returned with `FlashStatus::Ok`.
    let cal_id = unsafe {
        assert_eq!((*cal_list).list_kind, FlashListKind::Calendars as u32);
        assert_eq!((*cal_list).item_count, 1);
        let rec: FlashCalendarRecord = read_first_record(cal_list);
        assert_eq!(list_text(cal_list, rec.name), "Work");
        assert_eq!(list_text(cal_list, rec.color_hex), "#3B82F6");
        assert_ne!(rec.flags & FLASH_CALENDAR_FLAG_SHOWN, 0);
        flash_list_free(cal_list);
        rec.calendar_id
    };

    let mut ev_list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core`, `ev_list`, and `err` are valid pointers.
    let ev_st = unsafe { flash_calendar_events(core, &raw mut ev_list, &raw mut err) };
    assert_eq!(ev_st, FlashStatus::Ok);
    // SAFETY: `ev_list` is a valid `CalendarEvents` block returned with `FlashStatus::Ok`.
    unsafe {
        assert_eq!((*ev_list).list_kind, FlashListKind::CalendarEvents as u32);
        assert_eq!((*ev_list).item_count, 1);
        let rec: FlashCalendarEventRecord = read_first_record(ev_list);
        assert_eq!(list_text(ev_list, rec.title), "FFI Standup");
        assert_eq!(
            list_text(ev_list, rec.join_url),
            "https://meet.google.com/abc-defg-hij"
        );
        flash_list_free(ev_list);
    }
    (acc_id, cal_id)
}

fn assert_calendar_home_and_scope(core: *mut FlashCore, events: &CalEvents) {
    let mut err: *mut FlashError = ptr::null_mut();
    let home_req = FlashHomeRequest {
        struct_size: u32::try_from(std::mem::size_of::<FlashHomeRequest>()).unwrap(),
        suggestion_limit: 0,
        flags: 0,
        fill_rows: 0,
    };
    let mut home_block: *mut FlashResultHeader = ptr::null_mut();
    let mut home_sections = FlashHomeSections::default();
    let sec_size = u32::try_from(std::mem::size_of::<FlashHomeSections>()).unwrap();
    // SAFETY: all pointers are valid stack locals for the `flash_home` call.
    let home_st = unsafe {
        flash_home(
            core,
            &raw const home_req,
            &raw mut home_block,
            &raw mut home_sections,
            sec_size,
            &raw mut err,
        )
    };
    assert_eq!(home_st, FlashStatus::Ok);
    assert_eq!(home_sections.upcoming, 1);
    assert_eq!(home_sections.upcoming_valid_s, 300);
    // SAFETY: `home_block` was allocated by `flash_home`.
    unsafe { flash_results_free(home_block) };

    let req = request_in("", FlashScope::Calendar);
    let mut q = 0_u64;
    // SAFETY: `core`, `req`, `q`, and `err` are valid pointers.
    let search_st = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut err) };
    assert_eq!(search_st, FlashStatus::Ok);
    let (block_no, rows) = events.wait_query(q);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, FlashRecordKind::CalendarEvent as u16);
    assert_eq!(rows[0].1, "FFI Standup");

    let mut layout_info = FlashBlockLayout {
        struct_size: u32::try_from(std::mem::size_of::<FlashBlockLayout>()).unwrap(),
        kind: 0,
        columns: 0,
        aspect_w: 0,
        aspect_h: 0,
        flags: 0,
    };
    let mut layout_list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: `core`, `layout_info`, `layout_list`, and `err` are valid pointers.
    let layout_st = unsafe {
        flash_block_layout(
            core,
            q,
            block_no,
            &raw mut layout_info,
            layout_info.struct_size,
            &raw mut layout_list,
            &raw mut err,
        )
    };
    assert_eq!(layout_st, FlashStatus::Ok);
    assert_eq!(layout_info.kind, FlashLayoutKind::Agenda as u32);
    assert!(!layout_list.is_null());
    // SAFETY: `layout_list` was allocated by `flash_block_layout`.
    unsafe { flash_list_free(layout_list) };

    let mut act = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: `core`, `act`, and `err` are valid pointers.
    let act_st = unsafe {
        flash_activate(
            core,
            q,
            block_no,
            0,
            FlashPick::Primary as u32,
            &raw mut act,
            &raw mut err,
        )
    };
    assert_eq!(act_st, FlashStatus::Ok);
    assert_eq!(act.kind, FlashActionKind::OpenUrl as u32);
    // SAFETY: `act.arg` is an owned UTF-8 string returned by `flash_activate`.
    unsafe {
        let url = std::str::from_utf8(std::slice::from_raw_parts(act.arg.ptr, act.arg.len))
            .unwrap()
            .to_owned();
        flash_string_free(act.arg);
        assert_eq!(url, "https://meet.google.com/abc-defg-hij");
    }
}

fn configure_fixture_calendar(core: *mut FlashCore, fixture_dir: &Path) {
    let mut err: *mut FlashError = ptr::null_mut();
    let locale = FlashLocale {
        struct_size: FLASH_LOCALE_V2_SIZE,
        hour_cycle: FLASH_HOUR_CYCLE_24,
        time_zone: fstr("UTC"),
        currency: fstr(""),
    };
    let key = b"calendar.enabled";
    let val = b"true";
    let fixture_s = fixture_dir.to_str().unwrap();
    let user = b"ada@icloud.test";
    let pass = b"secret-app-pw-canary";
    // SAFETY: `core` is active and all slices/structs are valid for each FFI call.
    unsafe {
        assert_eq!(
            flash_test_set_clock(core, 1_796_119_200_000, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_locale_set(core, &raw const locale, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_setting_set(
                core,
                key.as_ptr(),
                key.len(),
                val.as_ptr(),
                val.len(),
                &raw mut err,
            ),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_test_set_calendar_source(core, fixture_s.as_ptr(), fixture_s.len(), &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_calendar_account_add(
                core,
                FlashCalendarProvider::Icloud as u32,
                user.as_ptr(),
                user.len(),
                pass.as_ptr(),
                pass.len(),
                &raw mut err,
            ),
            FlashStatus::Ok
        );
    }
}

#[test]
fn calendar_ffi_offline_fixture_sync_home_and_scope() {
    let dir = temp_dir("calendar-e2e");
    let fixture_dir = dir.join("fixtures");
    write_icloud_fixture(&fixture_dir);
    let data_dir = dir.join("data");
    fs::create_dir_all(&data_dir).unwrap();

    let secrets = MemorySecrets::new();
    let secrets_ptr: *mut c_void = (&raw const secrets).cast_mut().cast();
    let host = FlashHostServices {
        struct_size: u32::try_from(std::mem::size_of::<FlashHostServices>()).unwrap(),
        ctx: secrets_ptr,
        secret_read: Some(secret_read),
        secret_write: Some(secret_write),
        secret_delete: Some(secret_delete),
        proxy_read: Some(proxy_read),
    };
    let events = CalEvents::new();
    let ev_ptr: *mut c_void = Arc::as_ptr(&events).cast_mut().cast();

    let mut cfg = config(data_dir.to_str().unwrap(), Some(on_cal_event), ev_ptr);
    cfg.flags = FLASH_CONFIG_FLAG_CALENDAR;
    cfg.host_services = &raw const host;

    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `cfg`, `host`, `secrets`, and `events` outlive `core`.
    let new_st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(new_st, FlashStatus::Ok);

    configure_fixture_calendar(core, &fixture_dir);

    assert_eq!(wait_for_event_count(core, 1), 1);
    assert!(
        events
            .changes
            .lock()
            .unwrap()
            .iter()
            .any(|&n| (n & FLASH_CALENDAR_NOTICE_OPEN_SETTINGS) != 0)
    );

    let (acc_id, cal_id) = assert_calendar_lists_after_sync(core);
    assert_calendar_home_and_scope(core, &events);

    // SAFETY: `core` is active and all out pointers are valid stack locals.
    unsafe {
        assert_eq!(
            flash_calendar_set(core, acc_id, cal_id, 0, &raw mut err),
            FlashStatus::Ok
        );
    }
    assert_eq!(wait_for_event_count(core, 0), 0);
    // SAFETY: `core` is active and freed last while `secrets` and `events` are still alive.
    unsafe {
        assert_eq!(flash_calendar_refresh(core, &raw mut err), FlashStatus::Ok);
        assert_eq!(flash_panel_shown(core, &raw mut err), FlashStatus::Ok);
        assert_eq!(
            flash_calendar_account_remove(core, acc_id, &raw mut err),
            FlashStatus::Ok
        );
        flash_core_free(core);
    }
}

#[test]
fn calendar_ffi_rejects_oversized_lengths_before_forming_slices() {
    let dir = temp_dir("calendar-oversize");
    let data_dir = dir.join("data");
    fs::create_dir_all(&data_dir).unwrap();

    let mut cfg = config(data_dir.to_str().unwrap(), None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_CALENDAR;

    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `cfg` and out pointers are valid stack locals.
    let new_st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(new_st, FlashStatus::Ok);

    let dummy = b"a";
    // SAFETY: `check_len` must refuse `usize::MAX` before forming any slice from `dummy`.
    unsafe {
        let st_user = flash_calendar_account_add(
            core,
            FlashCalendarProvider::Icloud as u32,
            dummy.as_ptr(),
            usize::MAX,
            dummy.as_ptr(),
            1,
            &raw mut err,
        );
        assert_eq!(st_user, FlashStatus::InvalidArgument);
        flash_error_free(err);
        err = ptr::null_mut();

        let st_pass = flash_calendar_account_add(
            core,
            FlashCalendarProvider::Icloud as u32,
            dummy.as_ptr(),
            1,
            dummy.as_ptr(),
            usize::MAX,
            &raw mut err,
        );
        assert_eq!(st_pass, FlashStatus::InvalidArgument);
        flash_error_free(err);
        err = ptr::null_mut();

        let st_folder =
            flash_test_set_calendar_source(core, dummy.as_ptr(), usize::MAX, &raw mut err);
        assert_eq!(st_folder, FlashStatus::InvalidArgument);
        flash_error_free(err);
        err = ptr::null_mut();

        let op = b"create";
        let st_key = flash_ffi::flash_calendar_event_action(
            core,
            dummy.as_ptr(),
            usize::MAX,
            op.as_ptr(),
            op.len(),
            &raw mut err,
        );
        assert_eq!(st_key, FlashStatus::InvalidArgument);
        flash_error_free(err);
        err = ptr::null_mut();

        let st_op = flash_ffi::flash_calendar_event_action(
            core,
            ptr::null(),
            0,
            dummy.as_ptr(),
            usize::MAX,
            &raw mut err,
        );
        assert_eq!(st_op, FlashStatus::InvalidArgument);
        flash_error_free(err);
        err = ptr::null_mut();

        let st_null_op = flash_ffi::flash_calendar_event_action(
            core,
            ptr::null(),
            0,
            ptr::null(),
            0,
            &raw mut err,
        );
        assert_eq!(st_null_op, FlashStatus::InvalidArgument);
        flash_error_free(err);

        flash_core_free(core);
    }
}

fn setup_write_fixture(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = temp_dir(name);
    let data_dir = dir.join("data");
    let fixture_dir = dir.join("fixtures");
    fs::create_dir_all(&data_dir).unwrap();
    let gdir = fixture_dir.join("google");
    fs::create_dir_all(&gdir).unwrap();
    fs::write(
        gdir.join("calendarList.json"),
        r#"{"items":[{"id":"owner@example.test","summary":"Work","accessRole":"owner","primary":true,"selected":true}]}"#,
    )
    .unwrap();
    fs::write(
        gdir.join("events.json"),
        r#"{"items":[{"id":"ev1","summary":"Demo","start":{"dateTime":"2026-12-09T10:00:00Z"},"end":{"dateTime":"2026-12-09T10:30:00Z"},"organizer":{"self":true}}]}"#,
    )
    .unwrap();
    (data_dir, fixture_dir)
}

unsafe fn wait_for_calendar_count(core: *mut FlashCore, expected: u32) -> u32 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut cal_count = 0_u32;
    let mut err: *mut FlashError = ptr::null_mut();
    while std::time::Instant::now() < deadline {
        let mut list: *mut FlashListHeader = ptr::null_mut();
        // SAFETY: caller passes a live core handle.
        unsafe {
            if flash_calendar_list(core, 0, &raw mut list, &raw mut err) == FlashStatus::Ok
                && !list.is_null()
            {
                cal_count = (*list).item_count;
                flash_list_free(list);
                if cal_count == expected {
                    break;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    cal_count
}

#[test]
fn calendar_ffi_event_action_and_default_flag_round_trip() {
    let (data_dir, fixture_dir) = setup_write_fixture("calendar-write-ffi");
    let mut cfg = config(data_dir.to_str().unwrap(), None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_CALENDAR | flash_ffi::FLASH_CONFIG_FLAG_PLUGIN_VIEWS;

    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid stack locals.
    unsafe {
        assert_eq!(
            flash_core_new(&raw const cfg, &raw mut core, &raw mut err),
            FlashStatus::Ok
        );
        let (key, val) = (b"calendar.enabled", b"true");
        assert_eq!(
            flash_setting_set(
                core,
                key.as_ptr(),
                key.len(),
                val.as_ptr(),
                val.len(),
                &raw mut err
            ),
            FlashStatus::Ok
        );
        let fpath = fixture_dir.to_str().unwrap();
        assert_eq!(
            flash_test_set_calendar_source(core, fpath.as_ptr(), fpath.len(), &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_calendar_account_add(
                core,
                FlashCalendarProvider::Google as u32,
                ptr::null(),
                0,
                ptr::null(),
                0,
                &raw mut err,
            ),
            FlashStatus::Ok
        );
        assert_eq!(wait_for_calendar_count(core, 1), 1);

        let create = b"create";
        assert_eq!(
            flash_ffi::flash_calendar_event_action(
                core,
                ptr::null(),
                0,
                create.as_ptr(),
                create.len(),
                &raw mut err,
            ),
            FlashStatus::Ok
        );
        let owner = b"native.calendar";
        let mut info = flash_ffi::FlashPageInfo {
            struct_size: u32::try_from(std::mem::size_of::<flash_ffi::FlashPageInfo>()).unwrap(),
            kind: 0,
            page_no: 0,
            depth: 0,
            flags: 0,
            keep_ms: 0,
        };
        let mut form_list: *mut FlashListHeader = ptr::null_mut();
        assert_eq!(
            flash_ffi::flash_page_get(
                core,
                owner.as_ptr(),
                owner.len(),
                1,
                &raw mut info,
                info.struct_size,
                &raw mut form_list,
                &raw mut err,
            ),
            FlashStatus::Ok
        );
        assert_eq!(info.kind, flash_ffi::FlashPageKind::Form as u32);
        assert!(!form_list.is_null());
        flash_list_free(form_list);

        let mut new_top = 99_u32;
        assert_eq!(
            flash_ffi::flash_page_close(
                core,
                owner.as_ptr(),
                owner.len(),
                1,
                &raw mut new_top,
                &raw mut err,
            ),
            FlashStatus::Ok
        );
        assert_eq!(new_top, 0);

        flash_core_free(core);
    }
}
