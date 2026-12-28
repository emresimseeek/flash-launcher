//! Unit and core integration tests for screen capture and the image-text lane.

use std::ffi::OsString;
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(target_os = "macos")]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
use flash_plugin_host::{RunOutcome, RunResult, RunSpec, RunStop};
use flash_testkit::Scratch;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::abi::Pick;
use crate::abi::PluginId;
#[cfg(target_os = "macos")]
use crate::abi::{ImageTextPurpose, ImageTextRequest, ImageTextStatus, ProgramOutcome};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::action::Action;
#[cfg(target_os = "macos")]
use crate::core::Event;
use crate::core::{Core, CoreConfig};
#[cfg(not(target_os = "linux"))]
use crate::error::ErrorKind;
#[cfg(target_os = "macos")]
use crate::image_text::EMPTY_IMAGE_TEXT_MESSAGE;
use crate::image_text::ImageTextLane;
use crate::plugin::Plugin;
use crate::plugins::capture::{
    CAPTURE_DIR_NAME, CAPTURE_INTERACTIVE_DEADLINE, CAPTURE_SCREEN_DEADLINE,
    CAPTURE_TEXT_FILE_NAME, CapturePlugin, SCREENCAPTURE_PATH,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::plugins::commands::{CommandGroups, CommandsPlugin};
use crate::plugins::commands::{MAC_COMMANDS, WINDOWS_COMMANDS};
#[cfg(target_os = "macos")]
use crate::program_runs::ProgramRunner;
use crate::search::Shared;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::req;
use crate::test_support::wait::wait_for;

#[cfg(target_os = "macos")]
#[derive(Clone)]
struct RecordedRun {
    program: PathBuf,
    args: Vec<OsString>,
    deadline: Duration,
    purpose: &'static str,
}

#[cfg(target_os = "macos")]
struct RecordingCaptureRunner {
    recorded: Mutex<Vec<RecordedRun>>,
    outcome: Mutex<RunOutcome>,
    gate: Option<Arc<(Mutex<bool>, Condvar)>>,
    calls: AtomicUsize,
}

#[cfg(target_os = "macos")]
impl RecordingCaptureRunner {
    fn new(outcome: RunOutcome) -> Arc<Self> {
        Arc::new(Self {
            recorded: Mutex::new(Vec::new()),
            outcome: Mutex::new(outcome),
            gate: None,
            calls: AtomicUsize::new(0),
        })
    }

    fn gated(outcome: RunOutcome) -> (Arc<Self>, Arc<(Mutex<bool>, Condvar)>) {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let runner = Arc::new(Self {
            recorded: Mutex::new(Vec::new()),
            outcome: Mutex::new(outcome),
            gate: Some(Arc::clone(&gate)),
            calls: AtomicUsize::new(0),
        });
        (runner, gate)
    }
}

#[cfg(target_os = "macos")]
impl ProgramRunner for RecordingCaptureRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.recorded.lock().unwrap().push(RecordedRun {
            program: spec.program.clone(),
            args: spec.args.clone(),
            deadline: spec.deadline,
            purpose: spec.purpose,
        });
        if let Some(gate) = &self.gate {
            let (lock, cv) = &**gate;
            let mut open = lock.lock().unwrap();
            while !*open && !stop.is_stopped() {
                let (g, _) = cv.wait_timeout(open, Duration::from_millis(10)).unwrap();
                open = g;
            }
        }
        if stop.is_stopped() {
            return RunResult::empty(RunOutcome::Cancelled);
        }
        RunResult::empty(*self.outcome.lock().unwrap())
    }
}

fn wait_for_results(
    rx: &std::sync::mpsc::Receiver<Got>,
    q: u64,
) -> (u64, Vec<crate::test_support::block::Row>) {
    let Got::Results { block_no, rows, .. } = wait_for(
        rx,
        |e| matches!(e, Got::Results { query_no, .. } if *query_no == q),
    ) else {
        unreachable!()
    };
    (block_no, rows)
}

#[cfg(target_os = "macos")]
fn take_from_inbox<T>(
    rx: &std::sync::mpsc::Receiver<Got>,
    stash: &mut Vec<Got>,
    mut match_fn: impl FnMut(&Got) -> Option<T>,
) -> T {
    for (idx, item) in stash.iter().enumerate() {
        if let Some(hit) = match_fn(item) {
            stash.remove(idx);
            return hit;
        }
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let ev = rx
            .recv_timeout(left)
            .expect("expected event did not arrive");
        if let Some(hit) = match_fn(&ev) {
            return hit;
        }
        stash.push(ev);
    }
}

#[cfg(target_os = "macos")]
fn wait_program_done_preserving(
    rx: &std::sync::mpsc::Receiver<Got>,
    stash: &mut Vec<Got>,
    run_id: u64,
) -> (ProgramOutcome, i32) {
    take_from_inbox(rx, stash, |e| match e {
        Got::ProgramDone(d) if d.run_id == run_id => Some((d.outcome, d.exit_code)),
        _ => None,
    })
}

#[cfg(target_os = "macos")]
fn wait_image_text_preserving(
    rx: &std::sync::mpsc::Receiver<Got>,
    stash: &mut Vec<Got>,
) -> ImageTextRequest {
    take_from_inbox(rx, stash, |e| match e {
        Got::ImageTextWanted(req) => Some(req.clone()),
        _ => None,
    })
}

#[cfg(target_os = "macos")]
fn wait_for_image_text(rx: &std::sync::mpsc::Receiver<Got>) -> ImageTextRequest {
    let Got::ImageTextWanted(req) = wait_for(rx, |e| matches!(e, Got::ImageTextWanted(_))) else {
        unreachable!()
    };
    req
}

// (stable id, query, title, program key) for the rows both platforms list, then the macOS-only ones.
#[cfg(any(target_os = "macos", target_os = "windows"))]
const SHARED_CAPTURE_ROWS: [(&str, &str, &str, &str); 2] = [
    (
        "capture.area",
        "capture area",
        "Capture Area",
        "capture:area",
    ),
    (
        "capture.copy",
        "quick copy area",
        "Capture Area to Clipboard",
        "capture:copy",
    ),
];
#[cfg(any(target_os = "macos", target_os = "windows"))]
const MAC_ONLY_CAPTURE_ROWS: [(&str, &str, &str, &str); 3] = [
    (
        "capture.window",
        "capture window",
        "Capture Window",
        "capture:window",
    ),
    (
        "capture.screen",
        "capture screen",
        "Capture Screen",
        "capture:screen",
    ),
    (
        "capture.text",
        "ocr",
        "Copy Text from Screen",
        "capture:text",
    ),
];

#[test]
fn capture_rows_are_listed_per_platform_table() {
    let mac_ids = [
        "capture.area",
        "capture.window",
        "capture.screen",
        "capture.text",
        "capture.copy",
    ];
    let windows_ids = ["capture.area", "capture.copy"];
    for (table, expected) in [
        (MAC_COMMANDS.as_slice(), mac_ids.as_slice()),
        (WINDOWS_COMMANDS.as_slice(), windows_ids.as_slice()),
    ] {
        let capture_ids: Vec<&str> = table
            .iter()
            .filter(|c| c.stable_id.starts_with("capture."))
            .map(|c| c.stable_id)
            .collect();
        assert_eq!(capture_ids, expected);
    }
}

#[test]
fn capture_rows_need_the_capture_bit() {
    let off_dir = Scratch::new("capture", "rows_off");
    let (off_sink, off_rx) = channel_sink();
    let off_core = Core::new(CoreConfig {
        data_dir: off_dir.path().to_path_buf(),
        events: Some(off_sink),
        ..CoreConfig::default()
    })
    .unwrap();
    for query in [
        "capture area",
        "quick copy area",
        "capture window",
        "capture screen",
        "copy text from screen",
    ] {
        let q = off_core.search(&req(query)).unwrap();
        let (_, rows) = wait_for_results(&off_rx, q);
        assert!(
            rows.iter()
                .all(|r| !r.title.contains("Capture") && r.title != "Copy Text from Screen"),
            "{query} must be absent without capture bit"
        );
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn capture_rows_activate_per_platform() {
    let is_mac = cfg!(target_os = "macos");
    let on = CommandsPlugin::with_groups(CommandGroups {
        capture: true,
        ..CommandGroups::default()
    });
    for (id, _, _, expected_key) in SHARED_CAPTURE_ROWS {
        assert_eq!(
            on.activate(id, "", Pick::Primary).unwrap(),
            Action::RunProgram(expected_key.to_owned())
        );
    }
    for (id, _, _, expected_key) in MAC_ONLY_CAPTURE_ROWS {
        let res = on.activate(id, "", Pick::Primary);
        if is_mac {
            assert_eq!(res.unwrap(), Action::RunProgram(expected_key.to_owned()));
        } else {
            assert_eq!(res.unwrap_err().kind(), ErrorKind::NotFound, "{id}");
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn capture_rows_are_found_with_the_bit_and_only_macos_runs_the_plugin() {
    let is_mac = cfg!(target_os = "macos");
    let on_dir = Scratch::new("capture", "rows_on");
    let (on_sink, on_rx) = channel_sink();
    let on_core = Core::new(CoreConfig {
        data_dir: on_dir.path().to_path_buf(),
        events: Some(on_sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();
    for (_, query, expected_title, expected_key) in SHARED_CAPTURE_ROWS {
        let q = on_core.search(&req(query)).unwrap();
        let (block_no, rows) = wait_for_results(&on_rx, q);
        assert_eq!(rows[0].title, expected_title);
        assert_eq!(
            on_core.activate(q, block_no, 0, Pick::Primary).unwrap(),
            Action::RunProgram(expected_key.to_owned())
        );
    }
    for (_, query, expected_title, expected_key) in MAC_ONLY_CAPTURE_ROWS {
        let q = on_core.search(&req(query)).unwrap();
        let (block_no, rows) = wait_for_results(&on_rx, q);
        if is_mac {
            assert_eq!(rows[0].title, expected_title);
            assert_eq!(
                on_core.activate(q, block_no, 0, Pick::Primary).unwrap(),
                Action::RunProgram(expected_key.to_owned())
            );
        } else {
            assert!(
                rows.iter().all(|r| r.title != expected_title),
                "{query} must stay macOS-only"
            );
        }
    }

    // Windows answers the rows in the app, so the core must not own a capture plugin there.
    assert_eq!(
        on_core.plugins.iter().any(|p| p.id() == PluginId::CAPTURE),
        is_mac
    );
    if !is_mac {
        assert_eq!(
            on_core.run_program("capture:area").unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }
}

#[test]
fn the_capture_bit_is_refused_off_macos_and_windows() {
    let dir = Scratch::new("capture", "bit_os");
    let res = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        capture: true,
        ..CoreConfig::default()
    });
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    assert!(res.is_ok());
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    assert_eq!(res.err().unwrap().kind(), ErrorKind::InvalidArgument);
}

#[test]
fn each_mode_answers_its_argv() {
    let dir = Scratch::new("capture", "argv");
    let lane = ImageTextLane::new(Shared::new(), true, false);
    let plugin = CapturePlugin::new(dir.path(), lane);
    let expected_file = dir
        .path()
        .join(CAPTURE_DIR_NAME)
        .join(CAPTURE_TEXT_FILE_NAME);
    assert_eq!(plugin.text_capture_path(), expected_file.as_path());
    assert_eq!(plugin.id(), PluginId::CAPTURE);
    assert!(!plugin.runs_for(crate::abi::Scope::Root, &flash_search::FoldedQuery::new()));

    let expected = [
        (
            "area",
            vec!["-i", "-s", "-p"],
            CAPTURE_INTERACTIVE_DEADLINE,
            "capture.area",
        ),
        (
            "copy",
            vec!["-i", "-s", "-c"],
            CAPTURE_INTERACTIVE_DEADLINE,
            "capture.copy",
        ),
        (
            "window",
            vec!["-i", "-w", "-p"],
            CAPTURE_INTERACTIVE_DEADLINE,
            "capture.window",
        ),
        (
            "screen",
            vec!["-p"],
            CAPTURE_SCREEN_DEADLINE,
            "capture.screen",
        ),
        (
            "text",
            vec![
                "-i",
                "-s",
                "-x",
                "-t",
                "png",
                expected_file.to_str().unwrap(),
            ],
            CAPTURE_INTERACTIVE_DEADLINE,
            "capture.text",
        ),
    ];
    for (mode, args, deadline, purpose) in expected {
        let spec = plugin.program(mode).unwrap();
        assert_eq!(spec.program, PathBuf::from(SCREENCAPTURE_PATH));
        assert_eq!(
            spec.args,
            args.into_iter().map(OsString::from).collect::<Vec<_>>()
        );
        assert_eq!(spec.deadline, deadline);
        assert_eq!(spec.purpose, purpose);
        assert!(spec.capture.is_none());
    }
    assert!(plugin.program("unknown").is_none());
    assert!(plugin.program("").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn no_query_row_or_quicklink_runs_a_capture() {
    let dir = Scratch::new("capture", "security");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();

    for bad in [
        "external:author/plugin",
        "quicklinks:1",
        "commands:capture.area",
        "capture:",
        "capture:area -c",
        "capture:unknown",
    ] {
        assert_eq!(
            core.run_program(bad).unwrap_err().kind(),
            ErrorKind::NotFound,
            "bad key: {bad}"
        );
    }

    let q = core.search(&req("copy text from screen")).unwrap();
    let (block_no, rows) = wait_for_results(&rx, q);
    assert_eq!(rows[0].title, "Copy Text from Screen");
    assert_eq!(
        core.activate(q, block_no, 0, Pick::Primary).unwrap(),
        Action::RunProgram("capture:text".to_owned())
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_capture_folder_is_emptied_at_start() {
    let dir = Scratch::new("capture", "empty_start");
    let capture_dir = dir.path().join(CAPTURE_DIR_NAME);
    std::fs::create_dir_all(capture_dir.join("nested")).unwrap();
    std::fs::write(capture_dir.join(CAPTURE_TEXT_FILE_NAME), b"stale").unwrap();
    std::fs::write(capture_dir.join("nested").join("old.png"), b"old").unwrap();

    let _core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();

    assert_eq!(std::fs::read_dir(&capture_dir).unwrap().count(), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn a_text_run_ending_exit_0_posts_one_request() {
    let dir = Scratch::new("capture", "exit0_req");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let png = b"\x89PNG\r\n\x1a\nfake";
    core.test_set_capture_fake(png).unwrap();
    let mut stash = Vec::new();

    let run_area = core.run_program("capture:area").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run_area),
        (ProgramOutcome::Exited, 0)
    );
    let capture_path = dir
        .path()
        .join(CAPTURE_DIR_NAME)
        .join(CAPTURE_TEXT_FILE_NAME);
    assert!(!capture_path.exists());

    let run_text = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run_text),
        (ProgramOutcome::Exited, 0)
    );
    let wanted = wait_image_text_preserving(&rx, &mut stash);
    assert_eq!(wanted.purpose, ImageTextPurpose::ScreenArea);
    assert!(wanted.request_id > 0);
    assert_eq!(PathBuf::from(&wanted.path), capture_path);
    assert_eq!(std::fs::read(&capture_path).unwrap(), png);
}

#[cfg(target_os = "macos")]
#[test]
fn esc_posts_nothing_and_deletes_the_file() {
    let dir = Scratch::new("capture", "esc");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let capture_dir = dir.path().join(CAPTURE_DIR_NAME);
    let capture_path = capture_dir.join(CAPTURE_TEXT_FILE_NAME);
    std::fs::create_dir_all(&capture_dir).unwrap();
    std::fs::write(&capture_path, b"leftover").unwrap();

    let mut stash = Vec::new();
    core.test_set_capture_fake(&[]).unwrap();
    let run_id = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run_id),
        (ProgramOutcome::Exited, 1)
    );
    assert!(!capture_path.exists());
    assert!(stash.iter().all(|e| !matches!(e, Got::ImageTextWanted(_))));
    assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());

    // TimedOut and Signalled outcomes also delete any partial file and post no request.
    let runner = RecordingCaptureRunner::new(RunOutcome::TimedOut);
    core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
        .unwrap();
    std::fs::write(&capture_path, b"partial").unwrap();
    let timed_run = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, timed_run),
        (ProgramOutcome::TimedOut, 0)
    );
    let rec = runner.recorded.lock().unwrap();
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].program, PathBuf::from(SCREENCAPTURE_PATH));
    assert_eq!(rec[0].deadline, CAPTURE_INTERACTIVE_DEADLINE);
    assert_eq!(rec[0].purpose, "capture.text");
    assert_eq!(rec[0].args.last().unwrap(), capture_path.as_os_str());
    assert!(!capture_path.exists());
    assert!(stash.iter().all(|e| !matches!(e, Got::ImageTextWanted(_))));
    assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn the_lane_posts_its_next_only_after_an_answer() {
    let dir = Scratch::new("capture", "lane_serial");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let lane = Arc::clone(&core.image_text);
    let p1 = dir.path().join(CAPTURE_DIR_NAME).join("1.png");
    let p2 = dir.path().join(CAPTURE_DIR_NAME).join("2.png");
    std::fs::create_dir_all(p1.parent().unwrap()).unwrap();
    std::fs::write(&p1, b"one").unwrap();
    std::fs::write(&p2, b"two").unwrap();

    let id1 = lane
        .enqueue(ImageTextPurpose::ScreenArea, p1.clone())
        .unwrap();
    let id2 = lane
        .enqueue(ImageTextPurpose::ScreenArea, p2.clone())
        .unwrap();
    assert!(id2 > id1);

    let first = wait_for_image_text(&rx);
    assert_eq!(first.request_id, id1);
    assert!(
        rx.recv_timeout(Duration::from_millis(80)).is_err(),
        "second request must wait"
    );

    let action = core
        .image_text_recognized(id1, ImageTextStatus::Read, "ok")
        .unwrap();
    assert_eq!(action, Action::CopyText("ok".to_owned()));
    assert!(!p1.exists());

    let second = wait_for_image_text(&rx);
    assert_eq!(second.request_id, id2);
    assert_ne!(second.request_id, first.request_id);
}

#[cfg(target_os = "macos")]
#[test]
fn screen_area_text_copies_and_empty_text_shows_the_message() {
    let dir = Scratch::new("capture", "outcomes");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.test_set_capture_fake(b"png-data").unwrap();
    let capture_path = dir
        .path()
        .join(CAPTURE_DIR_NAME)
        .join(CAPTURE_TEXT_FILE_NAME);
    let mut stash = Vec::new();

    let r1 = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, r1),
        (ProgramOutcome::Exited, 0)
    );
    let req1 = wait_image_text_preserving(&rx, &mut stash);
    let a1 = core
        .image_text_recognized(
            req1.request_id,
            ImageTextStatus::Read,
            "  hello \r\n world  ",
        )
        .unwrap();
    assert_eq!(a1, Action::CopyText("hello\nworld".to_owned()));
    assert!(!capture_path.exists());
    assert_eq!(
        core.image_text_recognized(req1.request_id, ImageTextStatus::Read, "x")
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );

    let r2 = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, r2),
        (ProgramOutcome::Exited, 0)
    );
    let req2 = wait_image_text_preserving(&rx, &mut stash);
    assert!(req2.request_id > req1.request_id);
    let a2 = core
        .image_text_recognized(req2.request_id, ImageTextStatus::Read, " \r\n\t ")
        .unwrap();
    assert_eq!(a2, Action::ShowMessage(EMPTY_IMAGE_TEXT_MESSAGE.to_owned()));
    assert!(!capture_path.exists());

    let r3 = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, r3),
        (ProgramOutcome::Exited, 0)
    );
    let req3 = wait_image_text_preserving(&rx, &mut stash);
    let a3 = core
        .image_text_recognized(req3.request_id, ImageTextStatus::NotRead, "")
        .unwrap();
    assert_eq!(a3, Action::ShowMessage(EMPTY_IMAGE_TEXT_MESSAGE.to_owned()));
    assert!(!capture_path.exists());
}

#[cfg(target_os = "macos")]
#[test]
fn no_event_after_free() {
    let dir = Scratch::new("capture", "no_after_free");
    let closed = Arc::new(AtomicBool::new(false));
    let events_after_close = Arc::new(AtomicUsize::new(0));
    let closed_ref = Arc::clone(&closed);
    let count_ref = Arc::clone(&events_after_close);
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(Arc::new(move |ev: Event| {
            if closed_ref.load(Ordering::Acquire) {
                count_ref.fetch_add(1, Ordering::SeqCst);
            }
            sink(ev);
        })),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let (runner, gate) = RecordingCaptureRunner::gated(RunOutcome::Exited(0));
    core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
        .unwrap();
    let capture_dir = dir.path().join(CAPTURE_DIR_NAME);
    std::fs::create_dir_all(&capture_dir).unwrap();
    std::fs::write(capture_dir.join(CAPTURE_TEXT_FILE_NAME), b"png").unwrap();

    let _ = core.run_program("capture:text").unwrap();
    while runner.calls.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    core.shutdown();
    closed.store(true, Ordering::Release);
    assert_eq!(events_after_close.load(Ordering::SeqCst), 0);
    while rx.try_recv().is_ok() {}
}

#[cfg(target_os = "macos")]
#[test]
fn overlapping_text_capture_while_ocr_pending_returns_already_running_without_touching_file() {
    struct PayloadCaptureRunner {
        payload: Mutex<Vec<u8>>,
        text_calls: AtomicUsize,
        other_calls: AtomicUsize,
    }

    impl ProgramRunner for PayloadCaptureRunner {
        fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
            if stop.is_stopped() {
                return RunResult::empty(RunOutcome::Cancelled);
            }
            if spec.purpose == "capture.text" {
                self.text_calls.fetch_add(1, Ordering::SeqCst);
                let path = PathBuf::from(spec.args.last().unwrap());
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&path, &*self.payload.lock().unwrap()).unwrap();
            } else {
                self.other_calls.fetch_add(1, Ordering::SeqCst);
            }
            RunResult::empty(RunOutcome::Exited(0))
        }
    }

    let dir = Scratch::new("capture", "overlap_ocr");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        capture: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let runner = Arc::new(PayloadCaptureRunner {
        payload: Mutex::new(b"first-png".to_vec()),
        text_calls: AtomicUsize::new(0),
        other_calls: AtomicUsize::new(0),
    });
    core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
        .unwrap();

    let capture_path = dir
        .path()
        .join(CAPTURE_DIR_NAME)
        .join(CAPTURE_TEXT_FILE_NAME);
    let mut stash = Vec::new();

    let run1 = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run1),
        (ProgramOutcome::Exited, 0)
    );
    let wanted = wait_image_text_preserving(&rx, &mut stash);
    assert_eq!(runner.text_calls.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read(&capture_path).unwrap(), b"first-png");

    // Mutate payload to prove a blocked second run neither overwrites nor unlinks the file.
    *runner.payload.lock().unwrap() = b"second-png".to_vec();
    let run2 = core.run_program("capture:text").unwrap();
    assert_ne!(run2, run1);
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run2),
        (ProgramOutcome::AlreadyRunning, 0)
    );
    assert_eq!(runner.text_calls.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read(&capture_path).unwrap(), b"first-png");

    // Non-text capture modes still run normally while OCR is pending.
    let run_area = core.run_program("capture:area").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run_area),
        (ProgramOutcome::Exited, 0)
    );
    assert_eq!(runner.other_calls.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read(&capture_path).unwrap(), b"first-png");

    // Answering OCR unlinks the first PNG and unlocks capture:text again.
    let action = core
        .image_text_recognized(wanted.request_id, ImageTextStatus::Read, "done")
        .unwrap();
    assert_eq!(action, Action::CopyText("done".to_owned()));
    assert!(!capture_path.exists());

    let run3 = core.run_program("capture:text").unwrap();
    assert_eq!(
        wait_program_done_preserving(&rx, &mut stash, run3),
        (ProgramOutcome::Exited, 0)
    );
    let wanted2 = wait_image_text_preserving(&rx, &mut stash);
    assert!(wanted2.request_id > wanted.request_id);
    assert_eq!(runner.text_calls.load(Ordering::SeqCst), 2);
    assert_eq!(std::fs::read(&capture_path).unwrap(), b"second-png");
}
