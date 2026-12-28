//! Core integration tests for Settings panes, Apple Shortcuts, and `ProgramRuns`.

#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(target_os = "macos")]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::time::Duration;
#[cfg(target_os = "macos")]
use std::time::Instant;

#[cfg(target_os = "macos")]
use flash_plugin_host::{RunOutcome, RunResult, RunSpec, RunStop};
use flash_testkit::Scratch;

#[cfg(target_os = "macos")]
use crate::abi::ProgramDone;
#[cfg(target_os = "macos")]
use crate::abi::ProgramOutcome;
use crate::abi::RecordKind;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::abi::{Pick, PluginId};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::action::Action;
#[cfg(target_os = "macos")]
use crate::core::Event;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::home::HomeRequest;
use crate::plugins::apple_shortcuts::{MAX_APPLE_SHORTCUTS, parse_list};
#[cfg(target_os = "macos")]
use crate::program_runs::ProgramRunner;
#[cfg(target_os = "macos")]
use crate::row_actions::RowActionKind;
use crate::test_support::block::Block;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::test_support::block::read_block;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::req;
use crate::test_support::wait::wait_for;

const UUID_1: &str = "11111111-1111-1111-1111-111111111111";
const UUID_2: &str = "22222222-2222-2222-2222-222222222222";
#[cfg(target_os = "macos")]
const UUID_3: &str = "33333333-3333-3333-3333-333333333333";
#[cfg(target_os = "macos")]
const UUID_4: &str = "44444444-4444-4444-4444-444444444444";
#[cfg(target_os = "macos")]
const UUID_5: &str = "55555555-5555-5555-5555-555555555555";

fn wait_for_results(rx: &std::sync::mpsc::Receiver<Got>, q: u64) -> Block {
    let Got::Results {
        query_no,
        block_no,
        rows,
        ..
    } = wait_for(
        rx,
        |e| matches!(e, Got::Results { query_no, .. } if *query_no == q),
    )
    else {
        unreachable!()
    };
    Block {
        query_no,
        block_no,
        rows,
    }
}

#[cfg(target_os = "macos")]
fn wait_for_stale(rx: &std::sync::mpsc::Receiver<Got>) {
    let _ = wait_for(rx, |e| matches!(e, Got::Stale));
}

#[cfg(target_os = "macos")]
fn wait_for_program_done(rx: &std::sync::mpsc::Receiver<Got>, run_id: u64) -> ProgramDone {
    let Got::ProgramDone(done) = wait_for(
        rx,
        |e| matches!(e, Got::ProgramDone(d) if d.run_id == run_id),
    ) else {
        unreachable!()
    };
    done
}

#[test]
fn bluet_finds_bluetooth_in_root() {
    let dir = Scratch::new("catalog", "bluet");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        settings_panes: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let q = core.search(&req("bluet")).unwrap();
    let block = wait_for_results(&rx, q);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        assert!(!block.rows.is_empty() && block.rows[0].title == "Bluetooth");
        assert_eq!(block.rows[0].kind, RecordKind::SettingsPane as u16);
        assert_eq!(block.rows[0].plugin, PluginId::SETTINGS_PANES);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    assert!(
        block
            .rows
            .iter()
            .all(|r| r.kind != RecordKind::SettingsPane as u16),
        "Linux has no settings panes yet, got {:?}",
        block.rows
    );
}

#[test]
fn pane_rows_learn() {
    let dir = Scratch::new("catalog", "pane_learn");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        settings_panes: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let q = core.search(&req("bluetooth")).unwrap();
    let block = wait_for_results(&rx, q);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let action = core.activate(q, block.block_no, 0, Pick::Primary).unwrap();
        #[cfg(target_os = "macos")]
        assert_eq!(
            action,
            Action::OpenUrl("x-apple.systempreferences:com.apple.BluetoothSettings".into())
        );
        #[cfg(target_os = "windows")]
        assert_eq!(action, Action::OpenUrl("ms-settings:bluetooth".into()));

        core.flush(Duration::from_secs(2)).unwrap();
        let (home_bytes, sections) = core
            .home(&HomeRequest {
                suggestion_limit: 8,
                whats_new: false,
                fill_rows: 0,
                ..HomeRequest::default()
            })
            .unwrap();
        let home = read_block(&home_bytes);
        assert!(sections.suggested >= 1);
        assert!(
            home.rows
                .iter()
                .any(|r| r.kind == RecordKind::SettingsPane as u16 && r.title == "Bluetooth")
        );
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    assert!(
        block
            .rows
            .iter()
            .all(|r| r.kind != RecordKind::SettingsPane as u16),
        "Linux has no settings panes yet, got {:?}",
        block.rows
    );
}

#[test]
fn a_pane_key_is_dangling_without_the_flag() {
    let dir = Scratch::new("catalog", "pane_dangling");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        settings_panes: false,
        ..CoreConfig::default()
    })
    .unwrap();
    #[cfg(target_os = "macos")]
    let key = "settings_panes:com.apple.BluetoothSettings";
    #[cfg(not(target_os = "macos"))]
    let key = "settings_panes:bluetooth";
    core.alias_add(key, "bt").unwrap();
    let dangling = core.dangling_shortcuts().unwrap();
    assert_eq!(dangling.aliases, 1);
}

#[test]
fn parses_name_and_identifier() {
    let input = format!("Resize Images ({UUID_1})\nDaily Note ({UUID_2})\n");
    let parsed = parse_list(input.as_bytes());
    assert_eq!(parsed.items.len(), 2);
    assert_eq!(parsed.items[0].name, "Resize Images");
    assert_eq!(parsed.items[0].id, UUID_1);
    assert_eq!(parsed.items[1].name, "Daily Note");
    assert_eq!(parsed.items[1].id, UUID_2);
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn a_name_with_parentheses_parses() {
    let input = format!("Resize (Web) ({UUID_1})\n");
    let parsed = parse_list(input.as_bytes());
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.items[0].name, "Resize (Web)");
    assert_eq!(parsed.items[0].id, UUID_1);
}

#[test]
fn crlf_and_empty_lines_are_tolerated() {
    let input = format!("\r\n  \nOne ({UUID_1})\r\n\r\nTwo ({UUID_2})\r\n");
    let parsed = parse_list(input.as_bytes());
    assert_eq!(parsed.items.len(), 2);
    assert_eq!(parsed.items[0].name, "One");
    assert_eq!(parsed.items[1].name, "Two");
}

#[test]
fn a_repeated_identifier_keeps_the_first() {
    let input = format!("First ({UUID_1})\nSecond ({UUID_1})\n");
    let parsed = parse_list(input.as_bytes());
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.items[0].name, "First");
    assert_eq!(parsed.skipped, 1);
}

#[test]
fn bad_lines_are_skipped_and_counted() {
    let mut raw = Vec::new();
    raw.extend_from_slice(b"not a uuid line\n");
    raw.extend_from_slice(&[0xff, 0xfe, b'\n']);
    raw.extend_from_slice(format!("Valid ({UUID_1})\n").as_bytes());
    let parsed = parse_list(&raw);
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.skipped, 2);
}

#[test]
fn the_list_stops_at_5000() {
    use std::fmt::Write;
    let mut buf = String::new();
    for i in 0..5005_u32 {
        let _ = writeln!(buf, "Item {i} ({i:08x}-1111-1111-1111-111111111111)");
    }
    let parsed = parse_list(buf.as_bytes());
    assert_eq!(parsed.items.len(), MAX_APPLE_SHORTCUTS);
    assert_eq!(parsed.overflow, 5);
}

#[test]
fn an_empty_output_is_no_shortcuts() {
    let parsed = parse_list(b"");
    assert_eq!(parsed.items.len(), 0);
    assert!(!parsed.had_non_empty_lines);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn apple_shortcuts_flag_is_refused_off_macos() {
    let dir = Scratch::new("catalog", "as_off_mac");
    let err = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        apple_shortcuts: true,
        ..CoreConfig::default()
    })
    .err()
    .expect("apple_shortcuts must be refused off macOS");
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[cfg(target_os = "macos")]
mod mac_shortcuts_tests {
    use super::*;

    struct RecordedSpec {
        args: Vec<std::ffi::OsString>,
        purpose: &'static str,
    }

    struct ScriptedRunner {
        list_responses: Mutex<Vec<(RunOutcome, Vec<u8>)>>,
        recorded_specs: Mutex<Vec<RecordedSpec>>,
        gate: Option<Arc<(Mutex<bool>, Condvar)>>,
        list_calls: AtomicUsize,
        run_calls: AtomicUsize,
    }

    impl ScriptedRunner {
        fn new(list_responses: Vec<(RunOutcome, Vec<u8>)>) -> Self {
            Self {
                list_responses: Mutex::new(list_responses),
                recorded_specs: Mutex::new(Vec::new()),
                gate: None,
                list_calls: AtomicUsize::new(0),
                run_calls: AtomicUsize::new(0),
            }
        }

        fn gated(
            list_responses: Vec<(RunOutcome, Vec<u8>)>,
        ) -> (Arc<Self>, Arc<(Mutex<bool>, Condvar)>) {
            let gate = Arc::new((Mutex::new(false), Condvar::new()));
            let runner = Arc::new(Self {
                list_responses: Mutex::new(list_responses),
                recorded_specs: Mutex::new(Vec::new()),
                gate: Some(Arc::clone(&gate)),
                list_calls: AtomicUsize::new(0),
                run_calls: AtomicUsize::new(0),
            });
            (runner, gate)
        }
    }

    impl ProgramRunner for ScriptedRunner {
        fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
            self.recorded_specs.lock().unwrap().push(RecordedSpec {
                args: spec.args.clone(),
                purpose: spec.purpose,
            });
            if spec.purpose == "apple_shortcuts.list" {
                self.list_calls.fetch_add(1, Ordering::SeqCst);
                if let Some(gate) = &self.gate {
                    let (lock, cv) = &**gate;
                    let mut open = lock.lock().unwrap();
                    while !*open && !stop.is_stopped() {
                        let (g, _) = cv.wait_timeout(open, Duration::from_millis(10)).unwrap();
                        open = g;
                    }
                }
                let mut responses = self.list_responses.lock().unwrap();
                let (outcome, output) = if responses.len() > 1 {
                    responses.remove(0)
                } else {
                    responses
                        .first()
                        .cloned()
                        .unwrap_or((RunOutcome::Exited(0), Vec::new()))
                };
                RunResult::plain(outcome, output)
            } else {
                self.run_calls.fetch_add(1, Ordering::SeqCst);
                if let Some(gate) = &self.gate {
                    let (lock, cv) = &**gate;
                    let mut open = lock.lock().unwrap();
                    while !*open && !stop.is_stopped() {
                        let (g, _) = cv.wait_timeout(open, Duration::from_millis(10)).unwrap();
                        open = g;
                    }
                }
                if stop.is_stopped() {
                    RunResult::empty(RunOutcome::Cancelled)
                } else {
                    RunResult::empty(RunOutcome::Exited(0))
                }
            }
        }
    }

    #[test]
    fn apple_shortcuts_flag_is_accepted_and_actions_work() {
        let dir = Scratch::new("catalog", "as_actions");
        let (sink, rx) = channel_sink();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        let list = format!("A&B=C #1 ({UUID_1})\nSecond ({UUID_2})\n");
        let runner = Arc::new(ScriptedRunner::new(vec![(
            RunOutcome::Exited(0),
            list.into_bytes(),
        )]));
        core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
            .unwrap();
        core.refresh_apple_shortcuts().unwrap();
        wait_for_stale(&rx);

        let q = core.search(&req("a&b")).unwrap();
        let block = wait_for_results(&rx, q);
        assert_eq!(block.rows.len(), 1);
        assert_eq!(block.rows[0].kind, RecordKind::AppleShortcut as u16);
        assert_eq!(block.rows[0].title, "A&B=C #1");

        // Primary returns RunProgram with item key.
        let primary = core.activate(q, block.block_no, 0, Pick::Primary).unwrap();
        assert_eq!(
            primary,
            Action::RunProgram(format!("apple_shortcuts:{UUID_1}"))
        );

        // Alternate returns encoded shortcuts://open-shortcut URL.
        let alt = core
            .activate(q, block.block_no, 0, Pick::Alternate)
            .unwrap();
        assert_eq!(
            alt,
            Action::OpenUrl("shortcuts://open-shortcut?name=A%26B%3DC%20%231".into())
        );

        // Row actions read like footer.
        let actions = core.row_actions(q, block.block_no, 0).unwrap();
        assert_eq!(actions[0].title, "Run Shortcut");
        assert_eq!(actions[0].footer, "Run Shortcut");
        assert_eq!(actions[1].title, "Open in Shortcuts");
        assert_eq!(actions[1].footer, "Open in Shortcuts");

        // Running passes the identifier (never the name) to /usr/bin/shortcuts run <id>.
        let run_id = core
            .run_program(&format!("apple_shortcuts:{UUID_1}"))
            .unwrap();
        let done = wait_for_program_done(&rx, run_id);
        assert_eq!(done.outcome, ProgramOutcome::Exited);
        assert_eq!(done.exit_code, 0);
        assert_eq!(done.plugin, PluginId::APPLE_SHORTCUTS);

        let specs = runner.recorded_specs.lock().unwrap();
        let run_spec = specs
            .iter()
            .find(|s| s.purpose == "apple_shortcuts.run")
            .unwrap();
        assert_eq!(run_spec.args, vec!["run", UUID_1]);
    }

    #[test]
    fn failed_and_unparseable_lists_keep_previous_and_unchanged_sends_no_stale() {
        let dir = Scratch::new("catalog", "as_keep_prev");
        let (sink, rx) = channel_sink();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        let good = format!("Keep Me ({UUID_1})\n").into_bytes();
        let runner = Arc::new(ScriptedRunner::new(vec![
            (RunOutcome::Exited(0), good.clone()),
            (RunOutcome::Exited(0), good),
            (RunOutcome::Exited(0), b"unparseable garbage\n".to_vec()),
            (RunOutcome::OutputCapped, b"truncated".to_vec()),
        ]));
        core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
            .unwrap();

        core.refresh_apple_shortcuts().unwrap();
        wait_for_stale(&rx);

        // Unchanged list -> no stale.
        core.refresh_apple_shortcuts().unwrap();
        while runner.list_calls.load(Ordering::SeqCst) < 2 {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Unparseable list -> keeps previous.
        core.refresh_apple_shortcuts().unwrap();
        while runner.list_calls.load(Ordering::SeqCst) < 3 {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Capped list -> keeps previous.
        core.refresh_apple_shortcuts().unwrap();
        while runner.list_calls.load(Ordering::SeqCst) < 4 {
            std::thread::sleep(Duration::from_millis(5));
        }

        let q = core.search(&req("keep me")).unwrap();
        let block = wait_for_results(&rx, q);
        assert_eq!(block.rows.len(), 1);
        assert_eq!(block.rows[0].title, "Keep Me");
    }

    #[test]
    fn a_refresh_during_a_list_runs_once_more() {
        let dir = Scratch::new("catalog", "as_coalesce");
        let (sink, _rx) = channel_sink();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        let (runner, gate) = ScriptedRunner::gated(vec![
            (
                RunOutcome::Exited(0),
                format!("One ({UUID_1})\n").into_bytes(),
            ),
            (
                RunOutcome::Exited(0),
                format!("Two ({UUID_2})\n").into_bytes(),
            ),
        ]);
        core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
            .unwrap();

        core.refresh_apple_shortcuts().unwrap();
        while runner.list_calls.load(Ordering::SeqCst) < 1 {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Two refreshes while first is in flight coalesce into one extra run.
        core.refresh_apple_shortcuts().unwrap();
        core.refresh_apple_shortcuts().unwrap();

        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();

        let end = Instant::now() + Duration::from_secs(3);
        while runner.list_calls.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(runner.list_calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn dangling_and_pins_and_never_suggested() {
        let dir = Scratch::new("catalog", "as_dangling");
        let (sink, rx) = channel_sink();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        let key1 = format!("apple_shortcuts:{UUID_1}");
        core.hotkey_set(&key1, "shift+cmd+KeyK").unwrap();
        // Before first published list: not counted as dangling.
        assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 0);

        let runner = Arc::new(ScriptedRunner::new(vec![
            (
                RunOutcome::Exited(0),
                format!("Alpha ({UUID_1})\n").into_bytes(),
            ),
            (RunOutcome::Exited(0), Vec::new()),
        ]));
        core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
            .unwrap();

        // Arm dangling with an empty apps sync first.
        core.apps_sync(&[]).unwrap();

        core.refresh_apple_shortcuts().unwrap();
        wait_for_stale(&rx);
        assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 0);

        // Pin works, and picking does not put it into suggestions.
        core.pin_set(&key1, u32::MAX).unwrap();
        let q = core.search(&req("alpha")).unwrap();
        let block = wait_for_results(&rx, q);
        let _ = core.activate(q, block.block_no, 0, Pick::Primary).unwrap();
        core.flush(Duration::from_secs(2)).unwrap();

        let (home_bytes, sections) = core
            .home(&HomeRequest {
                suggestion_limit: 8,
                whats_new: false,
                fill_rows: 0,
                ..HomeRequest::default()
            })
            .unwrap();
        let home = read_block(&home_bytes);
        assert_eq!(sections.pinned, 1);
        assert_eq!(home.rows[0].title, "Alpha");
        // Unpin -> must never appear in suggestions.
        core.pin_remove(&key1).unwrap();
        let (_, sections2) = core
            .home(&HomeRequest {
                suggestion_limit: 8,
                whats_new: false,
                fill_rows: 0,
                ..HomeRequest::default()
            })
            .unwrap();
        assert_eq!(sections2.suggested, 0);

        // Removing the shortcut from the list makes it dangling and pushes DanglingChanged.
        core.refresh_apple_shortcuts().unwrap();
        wait_for_stale(&rx);
        assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 1);
    }

    #[test]
    fn concurrency_already_running_busy_and_cancel() {
        let dir = Scratch::new("catalog", "as_runs");
        let (sink, rx) = channel_sink();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        let list = format!(
            "First ({UUID_1})\nSecond ({UUID_2})\nThird ({UUID_3})\nFourth ({UUID_4})\nFifth ({UUID_5})\n"
        );
        let (runner, gate) =
            ScriptedRunner::gated(vec![(RunOutcome::Exited(0), list.into_bytes())]);
        core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
            .unwrap();

        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        core.refresh_apple_shortcuts().unwrap();
        wait_for_stale(&rx);

        // Close gate so program runs stay live.
        *gate.0.lock().unwrap() = false;

        let k1 = format!("apple_shortcuts:{UUID_1}");
        let k2 = format!("apple_shortcuts:{UUID_2}");
        let k3 = format!("apple_shortcuts:{UUID_3}");
        let k4 = format!("apple_shortcuts:{UUID_4}");
        let k5 = format!("apple_shortcuts:{UUID_5}");

        let r1 = core.run_program(&k1).unwrap();
        // Second run of same key -> AlreadyRunning.
        let r1_dup = core.run_program(&k1).unwrap();
        assert_eq!(
            wait_for_program_done(&rx, r1_dup).outcome,
            ProgramOutcome::AlreadyRunning
        );

        // While k1 is running, row_actions includes StopProgram.
        let q = core.search(&req("first")).unwrap();
        let block = wait_for_results(&rx, q);
        let actions = core.row_actions(q, block.block_no, 0).unwrap();
        assert!(actions.iter().any(|a| a.kind == RowActionKind::StopProgram));

        // 3 more distinct keys fill the 4-run cap; 5th is Busy.
        let r2 = core.run_program(&k2).unwrap();
        let r3 = core.run_program(&k3).unwrap();
        let r4 = core.run_program(&k4).unwrap();
        let r5 = core.run_program(&k5).unwrap();
        assert_eq!(wait_for_program_done(&rx, r5).outcome, ProgramOutcome::Busy);

        // Cancel k1 -> Cancelled while others keep running.
        core.cancel_program(&k1).unwrap();
        assert_eq!(
            wait_for_program_done(&rx, r1).outcome,
            ProgramOutcome::Cancelled
        );

        // Release remaining runs; they may complete in any order.
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        let mut remaining = std::collections::HashMap::new();
        while remaining.len() < 3 {
            let Got::ProgramDone(done) = wait_for(&rx, |e| matches!(e, Got::ProgramDone(_))) else {
                unreachable!()
            };
            remaining.insert(done.run_id, done);
        }
        assert_eq!(remaining[&r2].outcome, ProgramOutcome::Exited);
        assert_eq!(remaining[&r3].outcome, ProgramOutcome::Exited);
        assert_eq!(remaining[&r4].outcome, ProgramOutcome::Exited);
    }

    #[test]
    fn free_joins_every_run_thread_and_posts_nothing_after_closing() {
        let dir = Scratch::new("catalog", "as_shutdown");
        let events_after_close = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sink_log, rx) = channel_sink();
        let after = Arc::clone(&events_after_close);
        let closed_flag = Arc::clone(&closed);
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(Arc::new(move |ev: Event| {
                if closed_flag.load(Ordering::Acquire) {
                    after.fetch_add(1, Ordering::SeqCst);
                }
                sink_log(ev);
            })),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        let (runner, gate) = ScriptedRunner::gated(vec![(
            RunOutcome::Exited(0),
            format!("One ({UUID_1})\n").into_bytes(),
        )]);
        core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
            .unwrap();
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        core.refresh_apple_shortcuts().unwrap();
        wait_for_stale(&rx);

        *gate.0.lock().unwrap() = false;
        let _ = core
            .run_program(&format!("apple_shortcuts:{UUID_1}"))
            .unwrap();

        core.shutdown();
        closed.store(true, Ordering::Release);
        assert_eq!(events_after_close.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn security_boundaries_block_non_catalog_keys() {
        let dir = Scratch::new("catalog", "as_security");
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            apple_shortcuts: true,
            ..CoreConfig::default()
        })
        .unwrap();

        for bad_key in [
            "external:author/plugin",
            "quicklinks:1",
            "commands:system.lock",
            &format!("apple_shortcuts:{UUID_1}"),
        ] {
            let err = core.run_program(bad_key).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::NotFound, "key {bad_key} should fail");
        }
    }
}
