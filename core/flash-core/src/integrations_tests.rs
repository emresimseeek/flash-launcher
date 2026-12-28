//! Integration tests for Shell, Terminals, and Homebrew (Packages) plugins.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use crate::abi::{Pick, PluginId, ProgramDone, ProgramOutcome, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::{Error, ErrorKind};
use crate::plugins::terminals::{LINUX_TERMINALS, MAC_TERMINALS, WINDOWS_TERMINALS};
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::records::app;
use crate::test_support::start::{T0, config as core_config, temp_dir_in};

struct ResultBlock {
    query_no: u64,
    block_no: u64,
    rows: Vec<Row>,
}

fn start_core(
    tag: &str,
    configure: impl FnOnce(&mut CoreConfig),
) -> (PathBuf, Core, Receiver<Got>) {
    let dir = temp_dir_in("int2", tag);
    let clock = Arc::new(CoreClock::fixed(T0));
    let (sink, rx) = channel_sink();
    let mut cfg = core_config(&dir, Some(sink), &clock);
    configure(&mut cfg);
    let core = Core::new(cfg).unwrap();
    (dir, core, rx)
}

fn wait_block(rx: &Receiver<Got>, query_no: u64) -> ResultBlock {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Got::Results {
                query_no: got_q,
                block_no,
                rows,
                ..
            }) if got_q == query_no => {
                return ResultBlock {
                    query_no: got_q,
                    block_no,
                    rows,
                };
            }
            Ok(_) => {}
            Err(e) => panic!("timed out waiting for block {query_no}: {e}"),
        }
    }
}

#[cfg(target_os = "macos")]
fn wait_stale(rx: &Receiver<Got>) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Got::Stale) => return,
            Ok(_) => {}
            Err(e) => panic!("timed out waiting for Stale: {e}"),
        }
    }
}

fn wait_program_done(rx: &Receiver<Got>, run_id: u64) -> ProgramDone {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Got::ProgramDone(done)) if done.run_id == run_id => return done,
            Ok(_) => {}
            Err(e) => panic!("timed out waiting for ProgramDone {run_id}: {e}"),
        }
    }
}

fn search_in(core: &Core, rx: &Receiver<Got>, scope: Scope, text: &str) -> ResultBlock {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            offset: 0,
            limit: 50,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    wait_block(rx, q)
}

#[test]
fn shell_prefix_runs_streams_filters_and_persists_history() {
    let (dir, core, rx) = start_core("shell-flow", |cfg| {
        cfg.shell = true;
        cfg.terminals = true;
    });
    core.test_set_shell_fake(b"hello world\nsecond line\n", 0)
        .unwrap();

    // Non-`>` query produces no shell rows.
    let plain = search_in(&core, &rx, Scope::Root, "echo");
    assert!(plain.rows.iter().all(|r| r.plugin != PluginId::SHELL));

    // `> echo hi` shows the Run row.
    let block = search_in(&core, &rx, Scope::Root, "> echo hi");
    assert_ne!(block.rows.len(), 0);
    assert_eq!(block.rows[0].plugin, PluginId::SHELL);
    assert_eq!(block.rows[0].title, "Run \u{201c}echo hi\u{201d}");

    // Primary activation returns RunWithOutput.
    let action = core
        .activate(block.query_no, block.block_no, 0, Pick::Primary)
        .unwrap();
    let Action::RunWithOutput(run_payload) = action else {
        panic!("expected RunWithOutput, got {action:?}");
    };
    let (run_key, run_cmd) = run_payload.split_once('\n').expect("run_key\\ncommand");
    assert!(run_key.starts_with("shell:"));
    assert_eq!(run_cmd, "echo hi");

    // Enter output scope and start the program.
    core.scope_shown(Scope::Output).unwrap();
    let run_id = core.run_program(run_key).unwrap();
    let done = wait_program_done(&rx, run_id);
    assert_eq!(done.outcome, ProgramOutcome::Exited);
    assert_eq!(done.exit_code, 0);

    // Output scope lists status row + both lines.
    let out_block = search_in(&core, &rx, Scope::Output, "");
    assert_eq!(out_block.rows.len(), 3);
    assert_eq!(out_block.rows[0].kind, RecordKind::OutputLine as u16);
    assert_eq!(out_block.rows[1].title, "hello world");
    assert_eq!(out_block.rows[2].title, "second line");

    // Filtering narrows output lines and Enter copies the selected line.
    let filtered = search_in(&core, &rx, Scope::Output, "second");
    let line_idx = filtered
        .rows
        .iter()
        .position(|r| r.title == "second line")
        .expect("filtered output line");
    let copy_line = core
        .activate(
            filtered.query_no,
            filtered.block_no,
            u32::try_from(line_idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(copy_line, Action::CopyText("second line".to_owned()));

    // Alternate copies all output.
    let copy_all = core
        .activate(
            filtered.query_no,
            filtered.block_no,
            u32::try_from(line_idx).unwrap(),
            Pick::Alternate,
        )
        .unwrap();
    let Action::CopyText(all_text) = copy_all else {
        panic!("expected CopyText, got {copy_all:?}");
    };
    assert!(all_text.contains("hello world"));
    assert!(all_text.contains("second line"));

    // Leaving Output scope clears the buffer.
    core.scope_shown(Scope::Root).unwrap();
    let empty_out = search_in(&core, &rx, Scope::Output, "");
    assert!(
        empty_out
            .rows
            .iter()
            .all(|r| r.title != "hello world" && r.title != "second line"),
        "output lines should be cleared on scope leave"
    );

    // Hotkey on a shell:* item is refused.
    let hk_err = core
        .hotkey_set("shell:history.1", "cmd+shift+KeyR")
        .unwrap_err();
    assert_eq!(hk_err.kind(), ErrorKind::InvalidArgument);

    // Flush and reopen to verify shell history survived restart.
    core.flush(Duration::from_secs(2)).unwrap();
    drop(core);

    let clock2 = Arc::new(CoreClock::fixed(T0 + 5_000));
    let (sink2, rx2) = channel_sink();
    let mut cfg2 = core_config(&dir, Some(sink2), &clock2);
    cfg2.shell = true;
    let core2 = Core::new(cfg2).unwrap();
    let hist = search_in(&core2, &rx2, Scope::Root, ">");
    assert!(
        hist.rows.iter().any(|r| r.title == "echo hi"),
        "expected persisted shell history row"
    );

    // Clearing history removes it immediately.
    core2.clear_shell_history().unwrap();
    let cleared = search_in(&core2, &rx2, Scope::Root, ">");
    assert!(cleared.rows.iter().all(|r| r.title != "echo hi"));
}

#[cfg(target_os = "macos")]
#[test]
fn terminals_sync_resolve_preferred_and_open_folder() {
    let (_dir, core, rx) = start_core("terminals-flow", |cfg| {
        cfg.terminals = true;
    });
    core.apps_sync(&[
        app("com.apple.Terminal", "Terminal"),
        app("com.googlecode.iterm2", "iTerm"),
        app("com.mitchellh.ghostty", "Ghostty"),
    ])
    .unwrap();
    wait_stale(&rx);

    // Root search finds New Tab rows for installed terminals.
    let block = search_in(&core, &rx, Scope::Root, "ghostty");
    assert!(
        block.rows.iter().any(|r| r.plugin == PluginId::TERMINALS),
        "expected Ghostty terminal row"
    );

    // Default preferred is terminal; switching to iterm resolves to iterm.
    let Action::OpenTerminal(default_payload) = core.terminal_open_action("/tmp").unwrap() else {
        panic!("expected OpenTerminal");
    };
    assert!(default_payload.contains("terminal"));
    assert!(default_payload.contains("/tmp"));

    core.setting_set("terminals.preferred", "\"iterm\"")
        .unwrap();
    let Action::OpenTerminal(iterm_payload) = core.terminal_open_action("/tmp").unwrap() else {
        panic!("expected OpenTerminal");
    };
    assert!(iterm_payload.contains("iterm"));

    // Setting preferred to an uninstalled terminal (warp) falls back to terminal.
    core.setting_set("terminals.preferred", "\"warp\"").unwrap();
    let Action::OpenTerminal(fallback_payload) = core.terminal_open_action("/tmp").unwrap() else {
        panic!("expected OpenTerminal");
    };
    assert!(fallback_payload.contains("terminal"));
}

#[test]
fn terminal_open_action_refuses_a_control_character_in_the_folder() {
    let (_dir, core, _rx) = start_core("terminals-control", |cfg| {
        cfg.terminals = true;
    });
    let default_terminal = if cfg!(windows) {
        &WINDOWS_TERMINALS[0]
    } else if cfg!(target_os = "linux") {
        &LINUX_TERMINALS[0]
    } else {
        &MAC_TERMINALS[0]
    };
    core.apps_sync(&[app(default_terminal.app_id, default_terminal.name)])
        .unwrap();
    let folder = if cfg!(windows) { r"C:\work" } else { "/work" };
    assert_eq!(
        core.terminal_open_action(folder).unwrap(),
        Action::OpenTerminal(format!("{}\nwindow\n{folder}\n\n", default_terminal.id))
    );
    for ch in ['\n', '\r', '\0'] {
        let refused = core.terminal_open_action(&format!("{folder}{ch}x"));
        assert!(
            matches!(refused, Err(Error::InvalidArgument { what: "folder" })),
            "{ch:?}: {refused:?}"
        );
    }
}

#[cfg(target_os = "linux")]
struct CannedPacmanRunner {
    sl: &'static [u8],
    qm: &'static [u8],
    q: &'static [u8],
    qu: &'static [u8],
}

#[cfg(target_os = "linux")]
impl crate::program_runs::ProgramRunner for CannedPacmanRunner {
    fn execute(
        &self,
        spec: &flash_plugin_host::RunSpec,
        stop: &flash_plugin_host::RunStop,
    ) -> flash_plugin_host::RunResult {
        if stop.is_stopped() {
            return flash_plugin_host::RunResult::empty(flash_plugin_host::RunOutcome::Cancelled);
        }
        match spec.purpose {
            "pacman_sl" => flash_plugin_host::RunResult::plain(
                flash_plugin_host::RunOutcome::Exited(0),
                self.sl.to_vec(),
            ),
            "pacman_qm" => flash_plugin_host::RunResult::plain(
                flash_plugin_host::RunOutcome::Exited(0),
                self.qm.to_vec(),
            ),
            "pacman_q" => flash_plugin_host::RunResult::plain(
                flash_plugin_host::RunOutcome::Exited(0),
                self.q.to_vec(),
            ),
            "pacman_qu" => flash_plugin_host::RunResult::plain(
                flash_plugin_host::RunOutcome::Exited(0),
                self.qu.to_vec(),
            ),
            _ => flash_plugin_host::RunResult::empty(flash_plugin_host::RunOutcome::Exited(1)),
        }
    }
}

fn install_fake_packages(
    core: &Core,
    sl: &'static [u8],
    q: &'static [u8],
    qu: &'static [u8],
    brew_json: &[u8],
) {
    #[cfg(target_os = "linux")]
    {
        let _ = brew_json;
        core.test_set_packages_fake_json(br"{}").unwrap();
        core.test_set_program_runner(Arc::new(CannedPacmanRunner { sl, qm: b"", q, qu }))
            .unwrap();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (sl, q, qu);
        core.test_set_packages_fake_json(brew_json).unwrap();
    }
}

fn assert_ripgrep_install_action(core: &Core, rx: &Receiver<Got>, install_action: Action) {
    #[cfg(target_os = "linux")]
    {
        let _ = (core, rx);
        let Action::OpenTerminal(payload) = install_action else {
            panic!("expected OpenTerminal on Linux, got {install_action:?}");
        };
        assert!(
            payload.contains("ripgrep") && payload.contains("-S"),
            "got: {payload}"
        );
    }
    #[cfg(not(target_os = "linux"))]
    {
        let Action::RunProgram(op_key) = install_action else {
            panic!("expected RunProgram, got {install_action:?}");
        };
        assert!(op_key.starts_with("packages:op."));

        let run_id = core.run_program(&op_key).unwrap();
        let done = wait_program_done(rx, run_id);
        assert_eq!(done.outcome, ProgramOutcome::Exited);
        assert_eq!(done.exit_code, 0);
        assert!(
            done.message.contains("Installed ripgrep"),
            "got: {}",
            done.message
        );
    }
}

#[test]
fn packages_off_by_default_loads_in_scope_and_installs() {
    let (_dir, core, rx) = start_core("packages-flow", |cfg| {
        cfg.packages = true;
        cfg.terminals = true;
    });

    // Off by default: no root rows.
    let off_root = search_in(
        &core,
        &rx,
        Scope::Root,
        if cfg!(target_os = "linux") {
            "pacman"
        } else {
            "homebrew"
        },
    );
    assert!(off_root.rows.iter().all(|r| r.plugin != PluginId::PACKAGES));

    // Install fake payload and enable packages.
    let fake_json = br#"{
        "formulae": "ripgrep\nfd\nbat\n",
        "casks": "firefox\n",
        "installed": "{\"formulae\":[{\"name\":\"bat\",\"full_name\":\"bat\",\"desc\":\"Clone of cat\",\"installed\":[{\"version\":\"0.24.0\"}]}],\"casks\":[]}",
        "outdated": "{\"formulae\":[{\"name\":\"bat\",\"installed_versions\":[\"0.24.0\"],\"current_version\":\"0.25.0\"}],\"casks\":[]}"
    }"#;
    install_fake_packages(
        &core,
        b"extra ripgrep 14.1.0-1\nextra fd 10.2.0-1\nextra bat 0.24.0-1 [installed]\n",
        b"bat 0.24.0-1\n",
        b"bat 0.24.0-1 -> 0.25.0-1\n",
        fake_json,
    );
    core.setting_set("packages.enabled", "true").unwrap();

    // Root now lists the packages search row.
    let root_title = if cfg!(target_os = "linux") {
        "Search Packages"
    } else {
        "Search Homebrew"
    };
    let on_root = search_in(&core, &rx, Scope::Root, root_title);
    let idx = on_root
        .rows
        .iter()
        .position(|r| r.plugin == PluginId::PACKAGES && r.title == root_title)
        .expect("packages search root row");
    let show = core
        .activate(
            on_root.query_no,
            on_root.block_no,
            u32::try_from(idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(show, Action::ShowList("packages".to_owned()));

    // Entering Scope::Packages triggers the 4-step fake load chain.
    core.scope_shown(Scope::Packages).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let scope_block = search_in(&core, &rx, Scope::Packages, "");
        if scope_block
            .rows
            .iter()
            .any(|r| r.title == "bat" && r.accessory.contains("0.25.0"))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for packages catalog"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // Search for uninstalled package `ripgrep` and activate.
    let rg_block = search_in(&core, &rx, Scope::Packages, "ripgrep");
    let rg_idx = rg_block
        .rows
        .iter()
        .position(|r| r.title == "ripgrep")
        .expect("ripgrep row");
    assert_eq!(rg_block.rows[rg_idx].kind, RecordKind::Package as u16);
    let install_action = core
        .activate(
            rg_block.query_no,
            rg_block.block_no,
            u32::try_from(rg_idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_ripgrep_install_action(&core, &rx, install_action);

    // Hotkey on a package row is refused; hotkey on the root search row is allowed.
    let bad_hk = core
        .hotkey_set("packages:brew.formula.ripgrep", "cmd+shift+KeyP")
        .unwrap_err();
    assert_eq!(bad_hk.kind(), ErrorKind::InvalidArgument);
    core.hotkey_set("packages:brew.search", "cmd+shift+KeyB")
        .unwrap();

    // Leaving Scope::Packages drops the catalog.
    core.scope_shown(Scope::Root).unwrap();
}

#[test]
fn installed_packages_win_search_ties_over_uninstalled() {
    let (_dir, core, rx) = start_core("packages-ties", |cfg| {
        cfg.packages = true;
    });
    let fake_json = br#"{
        "formulae": "foo-a\nfoo-b\n",
        "casks": "",
        "installed": "{\"formulae\":[{\"name\":\"foo-b\",\"full_name\":\"foo-b\",\"desc\":\"Installed one\",\"installed\":[{\"version\":\"1.0.0\"}]}],\"casks\":[]}",
        "outdated": "{\"formulae\":[],\"casks\":[]}"
    }"#;
    install_fake_packages(
        &core,
        b"extra foo-a 1.0.0-1\nextra foo-b 1.0.0-1 [installed]\n",
        b"foo-b 1.0.0-1\n",
        b"",
        fake_json,
    );
    core.setting_set("packages.enabled", "true").unwrap();
    core.scope_shown(Scope::Packages).unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let block = search_in(&core, &rx, Scope::Packages, "");
        if block.rows.iter().any(|r| r.title == "foo-b") {
            break;
        }
        assert!(Instant::now() < deadline, "timed out loading packages");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Both `foo-a` and `foo-b` have equal fuzzy score and equal length for `"foo"`;
    // `foo-b` is installed so it must rank ahead of alphabetically-earlier `foo-a`.
    let results = search_in(&core, &rx, Scope::Packages, "foo");
    let pos_b = results
        .rows
        .iter()
        .position(|r| r.title == "foo-b")
        .expect("foo-b row");
    let pos_a = results
        .rows
        .iter()
        .position(|r| r.title == "foo-a")
        .expect("foo-a row");
    assert!(
        pos_b < pos_a,
        "expected installed foo-b ({pos_b}) ahead of uninstalled foo-a ({pos_a})"
    );
}

#[test]
fn cancel_program_on_idle_shell_and_package_keys_has_no_side_effects() {
    let (_dir, core, rx) = start_core("cancel-idle", |cfg| {
        cfg.shell = true;
        cfg.packages = true;
    });
    core.test_set_shell_fake(b"keep this line\n", 0).unwrap();

    let block = search_in(&core, &rx, Scope::Root, "> echo keep");
    let Action::RunWithOutput(payload) = core
        .activate(block.query_no, block.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected RunWithOutput");
    };
    let (run_key, _) = payload.split_once('\n').unwrap();
    core.scope_shown(Scope::Output).unwrap();
    let run_id = core.run_program(run_key).unwrap();
    let _ = wait_program_done(&rx, run_id);

    // Cancelling the finished shell run must NOT clear or reset live_output.
    core.cancel_program(run_key).unwrap();
    let out = search_in(&core, &rx, Scope::Output, "");
    assert!(
        out.rows.iter().any(|r| r.title == "keep this line"),
        "idle cancel_program must not reset shell output"
    );

    // Cancelling an idle packages op key succeeds without mutating state.
    core.cancel_program("packages:op.99").unwrap();

    // Non-program keys are refused.
    assert_eq!(
        core.cancel_program("quicklinks:1").unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

struct BlockingRunner {
    gate_rx: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    entered_tx: std::sync::mpsc::Sender<&'static str>,
    saw_stop: Arc<std::sync::atomic::AtomicBool>,
}

impl crate::program_runs::ProgramRunner for BlockingRunner {
    fn execute(
        &self,
        spec: &flash_plugin_host::RunSpec,
        stop: &flash_plugin_host::RunStop,
    ) -> flash_plugin_host::RunResult {
        let _ = self.entered_tx.send(spec.purpose);
        if spec.purpose == "apple_shortcuts.list" {
            return flash_plugin_host::RunResult::plain(
                flash_plugin_host::RunOutcome::Exited(0),
                concat!(
                    "One (11111111-1111-1111-1111-111111111111)\n",
                    "Two (22222222-2222-2222-2222-222222222222)\n",
                    "Three (33333333-3333-3333-3333-333333333333)\n",
                    "Four (44444444-4444-4444-4444-444444444444)\n",
                )
                .as_bytes()
                .to_vec(),
            );
        }
        let first_purpose = if cfg!(target_os = "linux") {
            "pacman_sl"
        } else {
            "brew_formulae"
        };
        if spec.purpose == first_purpose {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !stop.is_stopped() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if stop.is_stopped() {
                self.saw_stop
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if let Some(rx) = self.gate_rx.lock().unwrap().take() {
                let _ = rx.recv_timeout(Duration::from_secs(3));
            }
            let out = if cfg!(target_os = "linux") {
                b"extra ripgrep 14.1.0-1\n".as_slice()
            } else {
                b"ripgrep\n".as_slice()
            };
            return flash_plugin_host::RunResult::plain(
                flash_plugin_host::RunOutcome::Exited(0),
                out.to_vec(),
            );
        }
        // Hold concurrent program slots until cancelled or timed out.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !stop.is_stopped() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        flash_plugin_host::RunResult::empty(flash_plugin_host::RunOutcome::Cancelled)
    }
}

#[test]
fn leaving_packages_scope_cancels_inflight_load_and_does_not_repopulate_ram() {
    let (_dir, core, rx) = start_core("packages-cancel-load", |cfg| {
        cfg.packages = true;
    });
    let (gate_tx, gate_rx) = std::sync::mpsc::channel();
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let saw_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let runner = Arc::new(BlockingRunner {
        gate_rx: std::sync::Mutex::new(Some(gate_rx)),
        entered_tx,
        saw_stop: Arc::clone(&saw_stop),
    });
    // Set synthetic brew path first via fake hook, then replace runner with BlockingRunner.
    core.test_set_packages_fake_json(br#"{"formulae":""}"#)
        .unwrap();
    core.test_set_program_runner(runner).unwrap();
    core.setting_set("packages.enabled", "true").unwrap();

    // Enter Scope::Packages -> wait until load chain enters the first catalog command.
    let expected_purpose = if cfg!(target_os = "linux") {
        "pacman_sl"
    } else {
        "brew_formulae"
    };
    core.scope_shown(Scope::Packages).unwrap();
    let purpose = entered_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("load chain entered first catalog command");
    assert_eq!(purpose, expected_purpose);

    // Leave Scope::Packages while load is in flight.
    core.scope_shown(Scope::Root).unwrap();
    let _ = gate_tx.send(());

    // Wait briefly for worker thread to observe stop and exit.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !saw_stop.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        saw_stop.load(std::sync::atomic::Ordering::SeqCst),
        "scope_left must stop the in-flight load chain"
    );
    std::thread::sleep(Duration::from_millis(50));

    // Catalog must remain empty (the cancelled load must not repopulate RAM).
    let block = search_in(&core, &rx, Scope::Packages, "ripgrep");
    assert!(
        block.rows.iter().all(|r| r.title != "ripgrep"),
        "stale load chain must not populate catalog after scope_left"
    );
}

#[cfg(target_os = "macos")]
fn occupy_four_program_slots(core: &Core, rx: &Receiver<Got>, uuids: [&str; 4]) -> Vec<String> {
    let (_gate_tx, gate_rx) = std::sync::mpsc::channel();
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let runner = Arc::new(BlockingRunner {
        gate_rx: std::sync::Mutex::new(Some(gate_rx)),
        entered_tx,
        saw_stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    });
    core.test_set_program_runner(runner).unwrap();
    core.refresh_apple_shortcuts().unwrap();
    let _ = entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let b = search_in(core, rx, Scope::Root, "One");
        if b.rows.iter().any(|r| r.title == "One") {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for shortcuts");
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut held_keys = Vec::new();
    for uuid in uuids {
        let key = format!("apple_shortcuts:{uuid}");
        let _ = core.run_program(&key).unwrap();
        let _ = entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        held_keys.push(key);
    }
    held_keys
}

#[cfg(target_os = "macos")]
#[test]
fn busy_program_runs_marks_shell_busy_and_clears_packages_pending_op() {
    let (_dir, core, rx) = start_core("busy-cleanup", |cfg| {
        cfg.shell = true;
        cfg.packages = true;
        cfg.apple_shortcuts = cfg!(target_os = "macos");
    });
    let uuids = [
        "11111111-1111-1111-1111-111111111111",
        "22222222-2222-2222-2222-222222222222",
        "33333333-3333-3333-3333-333333333333",
        "44444444-4444-4444-4444-444444444444",
    ];
    let fake_json = r#"{
        "formulae": "ripgrep\n",
        "casks": "",
        "installed": "{\"formulae\":[],\"casks\":[]}",
        "outdated": "{\"formulae\":[],\"casks\":[]}"
    }"#;
    core.test_set_packages_fake_json(fake_json.as_bytes())
        .unwrap();
    core.setting_set("packages.enabled", "true").unwrap();
    core.scope_shown(Scope::Packages).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let b = search_in(&core, &rx, Scope::Packages, "ripgrep");
        if b.rows.iter().any(|r| r.title == "ripgrep") {
            break;
        }
        assert!(Instant::now() < deadline, "timed out loading packages");
        std::thread::sleep(Duration::from_millis(20));
    }
    let held_keys = occupy_four_program_slots(&core, &rx, uuids);

    // 5th run (Shell): hits Busy and marks OutputBuffer busy instead of staying on "Running…".
    let b5 = search_in(&core, &rx, Scope::Root, "> echo fifth");
    let Action::RunWithOutput(payload5) = core
        .activate(b5.query_no, b5.block_no, 0, Pick::Primary)
        .unwrap()
    else {
        panic!("expected RunWithOutput");
    };
    let (key5, _) = payload5.split_once('\n').unwrap();
    let run5 = core.run_program(key5).unwrap();
    let done5 = wait_program_done(&rx, run5);
    assert_eq!(done5.outcome, ProgramOutcome::Busy);
    let out5 = search_in(&core, &rx, Scope::Output, "");
    assert!(
        out5.rows[0]
            .subtitle
            .contains("Flash is already running 4 programs"),
        "expected busy status subtitle, got: {:?}",
        out5.rows[0].subtitle
    );

    // 6th run (Packages): hits Busy and clears pending_op so Packages is NOT wedged.
    let rg = search_in(&core, &rx, Scope::Packages, "ripgrep");
    let rg_idx = rg.rows.iter().position(|r| r.title == "ripgrep").unwrap();
    let Action::RunProgram(pkg_key) = core
        .activate(
            rg.query_no,
            rg.block_no,
            u32::try_from(rg_idx).unwrap(),
            Pick::Primary,
        )
        .unwrap()
    else {
        panic!("expected RunProgram");
    };
    let pkg_run = core.run_program(&pkg_key).unwrap();
    let pkg_done = wait_program_done(&rx, pkg_run);
    assert_eq!(pkg_done.outcome, ProgramOutcome::Busy);

    // Cancel all 4 held runs, then verify Packages can immediately accept a new op (not wedged).
    for key in &held_keys {
        core.cancel_program(key).unwrap();
    }
    let retry_block = search_in(&core, &rx, Scope::Packages, "ripgrep");
    let retry_idx = retry_block
        .rows
        .iter()
        .position(|r| r.title == "ripgrep")
        .unwrap();
    let retry_action = core
        .activate(
            retry_block.query_no,
            retry_block.block_no,
            u32::try_from(retry_idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert!(
        matches!(retry_action, Action::RunProgram(_)),
        "packages pending_op should have been cleared after Busy, got {retry_action:?}"
    );
}
