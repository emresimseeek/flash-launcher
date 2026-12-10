use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flash_store::CalendarAccountRow;

use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::sync::lock;

use super::model::{CalendarAccountState, CalendarProvider, CalendarReason};
use super::service::CalendarService;

/// Upper bound for anything a test waits on, so a broken worker fails the test instead of
/// hanging it.
const TEST_WAIT: Duration = Duration::from_secs(10);
/// How long shutdown must still be waiting while the worker is busy; well under the worker
/// join wait, so a slow machine does not turn a correct wait into a give-up.
const BUSY_WINDOW: Duration = Duration::from_millis(50);

fn service(case: &str) -> (flash_testkit::Scratch, Arc<CalendarService>) {
    let dir = flash_testkit::Scratch::new("calendar-worker", case);
    let clock = Arc::new(CoreClock::fixed(1_796_119_200_000));
    let svc = CalendarService::new(dir.path().to_path_buf(), clock, None);
    (dir, svc)
}

fn wait_until_closing(svc: &CalendarService) {
    let deadline = Instant::now() + TEST_WAIT;
    while !svc.is_closing() {
        assert!(Instant::now() < deadline, "shutdown never started");
        thread::yield_now();
    }
}

fn shutdown_on_thread(svc: &Arc<CalendarService>) -> Receiver<()> {
    let (done_tx, done_rx) = mpsc::channel();
    let svc = Arc::clone(svc);
    thread::spawn(move || {
        svc.shutdown();
        drop(svc);
        let _ = done_tx.send(());
    });
    done_rx
}

#[test]
fn worker_keeps_serving_after_a_task_panics() {
    let (_dir, svc) = service("panic");
    let calls = Arc::new(AtomicU32::new(0));
    let (calls_tx, calls_rx) = mpsc::channel();
    let counted = Arc::clone(&calls);
    svc.set_on_change(Arc::new(move |_, _| {
        let call = counted.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = calls_tx.send(call);
        assert_ne!(call, 1, "first change callback fails");
    }));

    // With Calendar off, a refresh loads the account list and reports a change.
    svc.refresh();
    assert_eq!(calls_rx.recv_timeout(TEST_WAIT), Ok(1));
    svc.refresh();
    assert_eq!(calls_rx.recv_timeout(TEST_WAIT), Ok(2));
    assert_eq!(svc.worker_stats(), (1, 1));

    svc.shutdown();
    assert_eq!(svc.worker_stats(), (0, 1));
}

#[test]
fn shutdown_waits_for_the_running_task() {
    let (_dir, svc) = service("join");
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    svc.set_on_change(Arc::new(move |_, _| {
        let _ = entered_tx.send(());
        let _ = lock(&release_rx).recv_timeout(TEST_WAIT);
    }));
    svc.refresh();
    assert_eq!(entered_rx.recv_timeout(TEST_WAIT), Ok(()));

    let done_rx = shutdown_on_thread(&svc);
    wait_until_closing(&svc);
    assert_eq!(
        done_rx.recv_timeout(BUSY_WINDOW),
        Err(RecvTimeoutError::Timeout),
        "shutdown returned while the worker was still running a task"
    );
    release_tx.send(()).unwrap();
    assert_eq!(done_rx.recv_timeout(TEST_WAIT), Ok(()));
    assert_eq!(svc.worker_stats(), (0, 1));
    assert_eq!(Arc::strong_count(&svc), 1);
}

#[test]
fn shutdown_gives_up_on_a_stuck_task() {
    let (_dir, svc) = service("stuck");
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    svc.set_on_change(Arc::new(move |_, _| {
        let _ = entered_tx.send(());
        let _ = lock(&release_rx).recv_timeout(TEST_WAIT);
    }));
    svc.refresh();
    assert_eq!(entered_rx.recv_timeout(TEST_WAIT), Ok(()));

    // The task stays blocked until shutdown has returned, as a request stuck on the network would.
    let done_rx = shutdown_on_thread(&svc);
    assert_eq!(done_rx.recv_timeout(TEST_WAIT), Ok(()));
    assert_eq!(svc.worker_stats(), (1, 1));
    release_tx.send(()).unwrap();
}

/// Counts every call that reaches the app's side.
struct CountingHost {
    calls: AtomicU32,
}

impl HostServices for CountingHost {
    fn secret_read(&self, _key: &str) -> SecretReadResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        SecretReadResult::NotFound
    }

    fn secret_write(&self, _key: &str, _value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn secret_delete(&self, _key: &str) -> Result<(), (HostStatus, i32)> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err((HostStatus::NotFound, 0))
    }
}

#[test]
fn host_calls_after_shutdown_never_reach_the_app() {
    let dir = flash_testkit::Scratch::new("calendar-worker", "host-gate");
    let clock = Arc::new(CoreClock::fixed(1_796_119_200_000));
    let app = Arc::new(CountingHost {
        calls: AtomicU32::new(0),
    });
    let svc = CalendarService::new(
        dir.path().to_path_buf(),
        clock,
        Some(Arc::clone(&app) as Arc<dyn HostServices>),
    );
    let Some(host) = svc.host.clone() else {
        panic!("the service keeps its host");
    };
    assert!(matches!(host.secret_read("k"), SecretReadResult::NotFound));
    assert_eq!(app.calls.load(Ordering::SeqCst), 1);

    // A task that outlived the shutdown wait holds this same handle.
    svc.shutdown();
    assert!(matches!(host.secret_read("k"), SecretReadResult::Failed(_)));
    assert!(host.secret_write("k", b"v").is_err());
    assert!(host.secret_delete("k").is_err());
    assert!(host.proxy_read().is_err());
    assert_eq!(app.calls.load(Ordering::SeqCst), 1);
}

fn counting_service(
    case: &str,
) -> (
    flash_testkit::Scratch,
    Arc<CountingHost>,
    Arc<CalendarService>,
) {
    let dir = flash_testkit::Scratch::new("calendar-worker", case);
    let clock = Arc::new(CoreClock::fixed(1_796_119_200_000));
    let app = Arc::new(CountingHost {
        calls: AtomicU32::new(0),
    });
    let svc = CalendarService::new(
        dir.path().to_path_buf(),
        clock,
        Some(Arc::clone(&app) as Arc<dyn HostServices>),
    );
    (dir, app, svc)
}

fn icloud_account(id: i64, removing: bool) -> CalendarAccountRow {
    CalendarAccountRow {
        id,
        provider: CalendarProvider::Icloud as u32,
        address: "someone@icloud.test".to_owned(),
        grant_id: String::new(),
        principal: String::new(),
        home_url: String::new(),
        state: CalendarAccountState::Connected as u32,
        reason: CalendarReason::None as u32,
        host_status: 0,
        synced_at: 100,
        created_at: 100,
        removing,
    }
}

#[test]
fn host_calls_inside_the_shutdown_wait_still_reach_the_app() {
    let (_dir, app, svc) = counting_service("grace");
    let Some(host) = svc.host.clone() else {
        panic!("the service keeps its host");
    };
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (read_tx, read_rx) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    svc.set_on_change(Arc::new(move |_, _| {
        let _ = entered_tx.send(());
        if lock(&release_rx).recv_timeout(TEST_WAIT).is_ok() {
            let _ = read_tx.send(matches!(host.secret_read("k"), SecretReadResult::NotFound));
        }
    }));
    svc.refresh();
    assert_eq!(entered_rx.recv_timeout(TEST_WAIT), Ok(()));

    let done_rx = shutdown_on_thread(&svc);
    wait_until_closing(&svc);
    release_tx.send(()).unwrap();
    assert_eq!(read_rx.recv_timeout(TEST_WAIT), Ok(true));
    assert_eq!(done_rx.recv_timeout(TEST_WAIT), Ok(()));
    assert_eq!(app.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_refused_password_read_after_shutdown_records_no_failure() {
    let (_dir, app, svc) = counting_service("quiet-failure");
    svc.replace_loaded_state(vec![icloud_account(1, false)], 2, Vec::new(), 1, Vec::new());
    svc.shutdown();

    assert_eq!(svc.read_icloud_password(1), None);
    let Some(row) = svc.account_row(1) else {
        panic!("the account stays loaded");
    };
    assert_eq!(row.state, CalendarAccountState::Connected as u32);
    assert_eq!(row.reason, CalendarReason::None as u32);
    assert_eq!(app.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_removal_whose_secret_delete_is_refused_keeps_the_row_for_the_next_start() {
    let (_dir, app, svc) = counting_service("removal-refused");
    svc.replace_loaded_state(vec![icloud_account(1, true)], 2, Vec::new(), 1, Vec::new());
    svc.shutdown();

    let Some(row) = svc.account_row(1) else {
        panic!("the account is loaded");
    };
    svc.finish_one_removal(&row);
    assert!(svc.account_row(1).is_some_and(|acc| acc.removing));
    assert_eq!(app.calls.load(Ordering::SeqCst), 0);
}
