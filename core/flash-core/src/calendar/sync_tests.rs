//! Regression tests for calendar sync throttling, window filtering, deduplication, initial
//! connect persistence, long-running RRULE expansion, and plugin/layout behavior.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use flash_store::{CalendarAccountRow, CalendarEventRow, CalendarSourceRow, open_reader};

use crate::abi::{Pick, Scope};
use crate::abi_pages::LayoutKind;
use crate::action::Action;
use crate::clock::{CivilDate, CoreClock};
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::core::{Core, CoreConfig};
use crate::plugins::calculator::{HourCycle, Locale};
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};

use super::caldav::{
    CalDavError, CalDavSourceContext, fetch_calendars as fetch_caldav_calendars,
    parse_events_multistatus,
};
use super::google::{GoogleSourceContext, fetch_calendar_events as fetch_google_events};
use super::model::{CalendarAccountState, CalendarProvider, CalendarReason, calendar_item_key};
use super::rrule::{expand_all_day_rrule, expand_timed_rrule, parse_rrule};
use super::service::CalendarService;
use super::transport::{CalendarHttpReply, CalendarTransport, TransportError};
use super::window::compute_sync_window;
use super::worker::icloud_secret_key;

struct MemoryHost {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryHost {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            secrets: Mutex::new(HashMap::new()),
        })
    }

    fn has_secret(&self, key: &str) -> bool {
        self.secrets.lock().unwrap().contains_key(key)
    }
}

impl HostServices for MemoryHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Err((HostStatus::NotFound, 0))
    }
}

struct QueueTransport {
    replies: Mutex<Vec<Result<CalendarHttpReply, TransportError>>>,
    seen_urls: Mutex<Vec<String>>,
}

impl QueueTransport {
    fn new(replies: Vec<Result<CalendarHttpReply, TransportError>>) -> Self {
        Self {
            replies: Mutex::new(replies),
            seen_urls: Mutex::new(Vec::new()),
        }
    }

    fn urls(&self) -> Vec<String> {
        self.seen_urls.lock().unwrap().clone()
    }
}

impl CalendarTransport for QueueTransport {
    fn get(
        &self,
        _provider: CalendarProvider,
        url: &str,
        _headers: &[(&str, &str)],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.seen_urls.lock().unwrap().push(url.to_owned());
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        q.remove(0)
    }

    fn webdav(
        &self,
        _provider: CalendarProvider,
        _method: &str,
        url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.seen_urls.lock().unwrap().push(url.to_owned());
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        q.remove(0)
    }

    fn send(
        &self,
        _provider: CalendarProvider,
        _method: &str,
        url: &str,
        _headers: &[(&str, &str)],
        _body: Option<&[u8]>,
        _max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        self.seen_urls.lock().unwrap().push(url.to_owned());
        let mut q = self.replies.lock().unwrap();
        if q.is_empty() {
            return Err(TransportError::new(CalendarReason::Offline));
        }
        q.remove(0)
    }
}

fn account_row(
    id: i64,
    provider: CalendarProvider,
    address: &str,
    synced_at: i64,
) -> CalendarAccountRow {
    CalendarAccountRow {
        id,
        provider: provider as u32,
        address: address.to_owned(),
        grant_id: String::new(),
        principal: String::new(),
        home_url: String::new(),
        state: CalendarAccountState::Connected as u32,
        reason: CalendarReason::None as u32,
        host_status: 0,
        synced_at,
        created_at: synced_at,
        removing: false,
    }
}

fn source_row(
    id: i64,
    account_id: i64,
    remote_id: &str,
    synced_at: i64,
    win: &str,
) -> CalendarSourceRow {
    CalendarSourceRow {
        id,
        account_id,
        remote_id: remote_id.to_owned(),
        name: "Work".to_owned(),
        color_hex: "#0A84FF".to_owned(),
        writable: true,
        is_primary: true,
        shown: true,
        is_default: false,
        ctag: String::new(),
        sync_token: String::new(),
        synced_at,
        window_start: win.to_owned(),
    }
}

fn timed_event_row(
    account_id: u64,
    source_id: i64,
    id: &str,
    title: &str,
    start_s: i64,
    end_s: i64,
) -> CalendarEventRow {
    let cal_u64 = u64::try_from(source_id).unwrap_or(0);
    CalendarEventRow {
        source_id,
        item_key: calendar_item_key(account_id, cal_u64, id),
        instance_id: id.to_owned(),
        series_id: String::new(),
        start_s,
        end_s,
        start_date: String::new(),
        end_date: String::new(),
        all_day: false,
        title: title.to_owned(),
        location: String::new(),
        notes: String::new(),
        join_url: String::new(),
        web_url: String::new(),
        flags: 0,
        response: 1,
        href: String::new(),
        etag: String::new(),
        attendees: vec![],
    }
}

const ICLOUD_CALS_CTAG_XML: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
  xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/">
  <d:response>
    <d:href>/12345/calendars/work/</d:href>
    <d:propstat>
      <d:prop>
        <d:displayname>Work</d:displayname>
        <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
        <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
        <cs:getctag>ctag-same</cs:getctag>
        <ic:calendar-color>#0A84FFFF</ic:calendar-color>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

#[test]
fn icloud_ctag_short_circuit_advances_synced_at_and_honors_throttle() {
    let dir = flash_testkit::Scratch::new("calendar-ctag", "throttle");
    let t0_s = 1_796_119_200_i64; // 2026-12-01T10:00:00Z
    let clock = Arc::new(CoreClock::fixed(t0_s * 1_000));
    let host = MemoryHost::new();
    let svc = CalendarService::new(
        dir.path().to_path_buf(),
        Arc::clone(&clock),
        Some(host.clone()),
    );
    svc.apply_settings(true, 10, Some(false), true);
    let win = compute_sync_window(t0_s, None);
    let mut acc = account_row(1, CalendarProvider::Icloud, "ada@icloud.test", t0_s - 300);
    acc.principal = "https://caldav.icloud.com/12345/principal/".to_owned();
    acc.home_url = "https://caldav.icloud.com/12345/calendars/".to_owned();
    let mut src = source_row(
        10,
        1,
        "https://caldav.icloud.com/12345/calendars/work/",
        t0_s - 300,
        &win.start_date_ymd,
    );
    src.ctag = "ctag-same".to_owned();
    host.secret_write(&icloud_secret_key(1), b"app-pw").unwrap();
    svc.replace_loaded_state(vec![acc.clone()], 2, vec![src], 11, Vec::new());

    // Advance clock to t1 = t0 + 200s; ctag matches so no REPORT is sent, yet synced_at advances.
    let t1_s = t0_s + 200;
    clock.set_fake(t1_s * 1_000);
    let transport = QueueTransport::new(vec![Ok(CalendarHttpReply {
        status: 207,
        headers: vec![],
        body: ICLOUD_CALS_CTAG_XML.as_bytes().to_vec(),
    })]);
    let win1 = compute_sync_window(t1_s, None);
    svc.sync_icloud_account(&acc, &transport, &win1, None);

    assert_eq!(transport.urls().len(), 1);
    assert_eq!(svc.last_sync_secs(), t1_s);
    assert_eq!(svc.snapshot().oldest_sync_s, t1_s);

    // Panel shown 30s later (< 120s gap) must NOT spawn a worker.
    clock.set_fake((t1_s + 30) * 1_000);
    svc.panel_shown();
    assert_eq!(svc.worker_stats().1, 0);
}

#[test]
fn google_incremental_merge_filters_window_and_falls_back_on_recurring_master() {
    let dir = flash_testkit::Scratch::new("calendar-google", "incr");
    let t0_s = 1_796_083_200_i64; // 2026-12-01T00:00:00Z
    let clock = Arc::new(CoreClock::fixed(t0_s * 1_000));
    let svc = CalendarService::new(dir.path().to_path_buf(), clock, None);
    let win = compute_sync_window(t0_s, None);

    svc.replace_loaded_state(
        vec![],
        1,
        vec![],
        1,
        vec![
            timed_event_row(1, 10, "kept", "kept", t0_s + 3600, t0_s + 7200),
            timed_event_row(1, 10, "moved-out", "moved-out", t0_s + 7200, t0_s + 10800),
        ],
    );

    // Reschedule "moved-out" past the 14-day window and add a new out-of-window event.
    let updated = vec![
        timed_event_row(
            1,
            10,
            "moved-out",
            "moved-out",
            win.end_s + 3600,
            win.end_s + 7200,
        ),
        timed_event_row(
            1,
            10,
            "far-future",
            "far-future",
            win.end_s + 86_400,
            win.end_s + 90_000,
        ),
        timed_event_row(
            1,
            10,
            "new-in-win",
            "new-in-win",
            t0_s + 10_000,
            t0_s + 13_600,
        ),
    ];
    let merged = svc.merge_incremental_events(10, updated, &[], &win);
    let mut ids: Vec<String> = merged.into_iter().map(|e| e.instance_id).collect();
    ids.sort();
    assert_eq!(ids, vec!["kept".to_owned(), "new-in-win".to_owned()]);

    // Unexpanded recurring master in incremental response triggers full windowed singleEvents fetch.
    let master_delta = br#"{"items":[{"id":"rec-master","status":"confirmed","summary":"Weekly","start":{"dateTime":"2026-11-01T10:00:00Z"},"end":{"dateTime":"2026-11-01T10:30:00Z"},"recurrence":["RRULE:FREQ=WEEKLY"]}],"nextSyncToken":"delta-tok"}"#;
    let expanded_full = br#"{"items":[{"id":"rec-master_20261202T100000Z","status":"confirmed","summary":"Weekly","recurringEventId":"rec-master","start":{"dateTime":"2026-12-02T10:00:00Z"},"end":{"dateTime":"2026-12-02T10:30:00Z"}}],"nextSyncToken":"full-tok"}"#;
    let transport = QueueTransport::new(vec![
        Ok(CalendarHttpReply {
            status: 200,
            headers: vec![],
            body: master_delta.to_vec(),
        }),
        Ok(CalendarHttpReply {
            status: 200,
            headers: vec![],
            body: expanded_full.to_vec(),
        }),
    ]);
    let ctx = GoogleSourceContext {
        account_id: 1,
        account_address: "ada@example.test",
        calendar_id: 10,
        remote_id: "primary",
        calendar_name: "Work",
        color_hex: "#4285F4",
        writable: true,
    };
    let res = fetch_google_events(
        &transport,
        "tok",
        &ctx,
        &win.start_rfc3339,
        &win.end_rfc3339,
        Some("old-sync-token"),
    )
    .unwrap();
    assert!(!res.is_incremental);
    assert_eq!(res.next_sync_token, "full-tok");
    assert_eq!(res.events.len(), 1);
    assert_eq!(res.events[0].instance_id, "rec-master_20261202T100000Z");
    assert_eq!(transport.urls().len(), 2);
    assert!(transport.urls()[1].contains("singleEvents=true"));
}

#[test]
fn caldav_unexpanded_fallback_filters_out_of_window_overrides_and_handles_redirect() {
    let report_xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/12345/calendars/work/series.ics</d:href>
    <d:propstat>
      <d:prop>
        <d:getetag>"etag-1"</d:getetag>
        <c:calendar-data><![CDATA[BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:series-1
DTSTART:20261201T090000Z
DTEND:20261201T093000Z
RRULE:FREQ=DAILY;COUNT=2
SUMMARY:Daily Standup
END:VEVENT
BEGIN:VEVENT
UID:series-1
RECURRENCE-ID:20250101T090000Z
DTSTART:20250101T110000Z
DTEND:20250101T113000Z
SUMMARY:Ancient Override
END:VEVENT
BEGIN:VEVENT
UID:series-1
RECURRENCE-ID:20261202T090000Z
DTSTART:20261202T110000Z
DTEND:20261202T113000Z
SUMMARY:In-Window Override
END:VEVENT
END:VCALENDAR]]></c:calendar-data>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    let ctx = CalDavSourceContext {
        account_id: 1,
        account_address: "ada@icloud.test",
        calendar_id: 10,
        calendar_url: "https://caldav.icloud.com/12345/calendars/work/",
        calendar_name: "Work",
        color_hex: "#0A84FF",
        writable: true,
    };
    let win_start = 1_796_083_200_i64; // 2026-12-01T00:00:00Z
    let win_end = win_start + 14 * 86_400;
    let parsed = parse_events_multistatus(&ctx, report_xml, win_start, win_end).unwrap();
    let titles: Vec<&str> = parsed.events.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, vec!["Daily Standup", "In-Window Override"]);

    let redirect_err =
        TransportError::from(flash_http::FirstPartyError::Server("unexpected redirect"));
    let transport = QueueTransport::new(vec![Err(redirect_err)]);
    let err = fetch_caldav_calendars(
        &transport,
        "ada@icloud.test",
        "pw",
        "https://caldav.icloud.com/12345/calendars/",
    )
    .unwrap_err();
    assert_eq!(err, CalDavError::StaleHome);
}

#[test]
fn failed_initial_icloud_connect_does_not_persist_to_db_and_dedup_cleans_secret() {
    let dir = flash_testkit::Scratch::new("calendar-connect", "fail-and-dedup");
    let fixture_dir = dir.path().join("fixtures");
    let icloud_dir = fixture_dir.join("icloud");
    std::fs::create_dir_all(&icloud_dir).unwrap();
    std::fs::write(icloud_dir.join("principal.xml"), b"unauthorized").unwrap();
    std::fs::write(icloud_dir.join("principal.status"), b"401").unwrap();

    let data_dir = dir.path().join("data");
    let host = MemoryHost::new();
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: data_dir.clone(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(1_796_119_200_000))),
        host_services: Some(host.clone()),
        calendar: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.setting_set("calendar.enabled", "true").unwrap();
    core.test_set_calendar_source(fixture_dir.to_str().unwrap())
        .unwrap();
    core.calendar_account_add(
        CalendarProvider::Icloud,
        Some("bad@icloud.test"),
        Some("wrong-pass"),
    )
    .unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut saw_error_in_ram = false;
    while std::time::Instant::now() < deadline {
        let _ = rx.recv_timeout(std::time::Duration::from_millis(50));
        if let Some(a) = core.calendar_service().accounts().first()
            && a.state == CalendarAccountState::NeedsPassword
            && a.reason == CalendarReason::WrongPassword
        {
            saw_error_in_ram = true;
            break;
        }
    }
    assert!(saw_error_in_ram, "UI should see WrongPassword error in RAM");

    core.setting_set("calendar.upcoming_minutes", "15").unwrap();
    let reader = open_reader(&data_dir.join("db")).unwrap();
    let (db_accounts, _) = reader.load_calendar_accounts().unwrap();
    assert_eq!(db_accounts.len(), 0);

    // Duplicate account deduplication deletes old Keychain secret and prunes events in RAM.
    let svc = core.calendar_service();
    host.secret_write(&icloud_secret_key(10), b"old-pw")
        .unwrap();
    let old_acc = account_row(10, CalendarProvider::Icloud, "dup@icloud.test", 100);
    let old_src = source_row(20, 10, "r1", 100, "");
    let old_ev = timed_event_row(10, 20, "ev-dup", "Old Event", 1_796_119_500, 1_796_120_000);
    svc.replace_loaded_state(vec![old_acc], 11, vec![old_src], 21, vec![old_ev]);
    let new_acc = account_row(11, CalendarProvider::Icloud, "DUP@icloud.test", 200);
    svc.dedup_and_commit_account(new_acc);
    assert!(!host.has_secret(&icloud_secret_key(10)));
    assert_eq!(svc.snapshot().events.len(), 0);
}

#[test]
fn long_running_rrule_without_count_expands_into_current_window() {
    let daily = parse_rrule("FREQ=DAILY;INTERVAL=1").unwrap();
    let start_2011 = 1_322_733_600_i64; // 2011-12-01T10:00:00Z
    let win_start = 1_796_083_200_i64; // 2026-12-01T00:00:00Z
    let win_end = win_start + 3 * 86_400;
    let expanded = expand_timed_rrule(
        &daily,
        start_2011,
        Some("UTC"),
        win_start,
        win_end,
        &HashSet::new(),
        &[],
        &HashSet::new(),
    );
    assert_eq!(expanded.len(), 3);
    assert_eq!(expanded[0], win_start + 10 * 3600);

    let biweekly = parse_rrule("FREQ=WEEKLY;INTERVAL=2").unwrap();
    let start_d = CivilDate {
        year: 2011,
        month: 12,
        day: 5,
    };
    let range_start = CivilDate {
        year: 2026,
        month: 12,
        day: 1,
    };
    let range_end = CivilDate {
        year: 2026,
        month: 12,
        day: 15,
    };
    let dates = expand_all_day_rrule(
        &biweekly,
        start_d,
        range_start,
        range_end,
        &HashSet::new(),
        &HashSet::new(),
    );
    assert_eq!(dates.len(), 1);
    let delta_days = crate::clock::days_from_civil(dates[0].year, dates[0].month, dates[0].day)
        - crate::clock::days_from_civil(start_d.year, start_d.month, start_d.day);
    assert_eq!(delta_days % 14, 0);
}

#[test]
fn root_event_without_join_link_and_root_layout_and_dev_mode_behave_correctly() {
    let dir = flash_testkit::Scratch::new("calendar-plugin", "root-and-layout");
    let now_s = 1_796_119_200_i64; // 2026-12-01T10:00:00Z
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().join("data"),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(now_s * 1_000))),
        calendar: true,
        ..CoreConfig::default()
    })
    .unwrap();

    core.setting_set("core.developer_mode", "true").unwrap();
    core.setting_set("calendar.enabled", "true").unwrap();
    assert!(core.calendar_service().developer_mode());

    core.set_locale(&Locale {
        time_zone: Some("UTC".to_owned()),
        hour_cycle: HourCycle::TwentyFour,
        currency: None,
    })
    .unwrap();

    let acc = account_row(1, CalendarProvider::Google, "ada@example.test", now_s);
    let src = source_row(1, 1, "primary", now_s, "2026-12-01");
    let ev = timed_event_row(
        1,
        1,
        "coffee-1",
        "Coffee Chat ZZZUnique",
        now_s + 300,
        now_s + 1800,
    );
    let item_key = ev.item_key.clone();
    core.calendar_service()
        .replace_loaded_state(vec![acc], 2, vec![src], 2, vec![ev]);

    let q_root = core
        .search(&SearchRequest {
            text: "Coffee Chat ZZZUnique",
            scope: Scope::Root,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let root_block = wait_block(&rx, q_root);
    let (root_layout, root_records) = core.block_layout(q_root, root_block).unwrap();
    assert_eq!(root_layout.kind, LayoutKind::List);
    assert!(root_records.is_none());
    assert_eq!(
        core.row_actions(q_root, root_block, 0).unwrap()[0].title,
        "Show in My Schedule"
    );
    assert_eq!(
        core.activate(q_root, root_block, 0, Pick::Primary).unwrap(),
        Action::ShowList("calendar".to_owned())
    );
    assert_eq!(
        core.activate(q_root, root_block, 0, Pick::Alternate)
            .unwrap(),
        Action::OpenCalendarWindow(item_key.clone())
    );

    let q_cal = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Calendar,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let cal_block = wait_block(&rx, q_cal);
    let (cal_layout, cal_records) = core.block_layout(q_cal, cal_block).unwrap();
    assert_eq!(cal_layout.kind, LayoutKind::Agenda);
    assert!(cal_records.is_some());
    assert_eq!(
        core.row_actions(q_cal, cal_block, 0).unwrap()[0].title,
        "Open in Calendar"
    );
    assert_eq!(
        core.activate(q_cal, cal_block, 0, Pick::Primary).unwrap(),
        Action::OpenCalendarWindow(item_key)
    );
}

fn wait_block(rx: &std::sync::mpsc::Receiver<Got>, target: u64) -> u64 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Ok(Got::Results {
            query_no, block_no, ..
        }) = rx.recv_timeout(std::time::Duration::from_millis(50))
            && query_no == target
        {
            return block_no;
        }
    }
    panic!("timed out waiting for query {target}");
}
