//! Tests for host end signals, one-shot script runs, and `run_once`.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_plugin_host::fake::{
    Event, ExtraEvent, FakeClock, FakeSpawn, FixedFolders, FixedManifests, Recorder, ScriptedNode,
};
#[cfg(unix)]
use flash_plugin_host::spawn::OsSpawn;
use flash_plugin_host::{
    ActionEnd, Deps, FolderVerdict, HostConfig, Installed, InstalledScripts, ProcessHost,
    ScriptOutcome, ThreadHost,
};
#[cfg(unix)]
use flash_plugin_host::{SpawnSpec, UtcNow, run_once};
use flash_plugin_protocol::Limits;
use flash_plugin_protocol::manifest::{Manifest, Runtime};
use flash_testkit::Scratch;

fn demo_manifest() -> Manifest {
    Manifest {
        id: "you/demo".to_owned(),
        name: "Demo".to_owned(),
        version: "1.0.0".to_owned(),
        description: String::new(),
        author: String::new(),
        api: "1.0".to_owned(),
        platforms: None,
        keyword: None,
        icon: None,
        runtime: Some(Runtime::Node),
        main: Some("main.ts".to_owned()),
        exec: None,
        permissions: None,
        settings: Vec::new(),
        menu_bar: None,
        oauth: None,
        instant: false,
        window: None,
        commands: Vec::new(),
    }
}

fn make_fake_host(
    name: &str,
) -> (
    Scratch,
    Arc<FakeClock>,
    Arc<FakeSpawn>,
    Arc<Recorder>,
    ThreadHost,
) {
    let dir = Scratch::new("host_devkit", name);
    let clock = Arc::new(FakeClock::default());
    let spawn = Arc::new(FakeSpawn::default());
    let recorder = Arc::new(Recorder::default());
    let host = ThreadHost::new(
        HostConfig {
            data_root: dir.path().to_path_buf(),
            flash_version: "0.1.0".to_owned(),
            limits: Limits::tenth(),
            box_helper: None,
            secrets_enabled: false,
            views_enabled: false,
            menu_bar_enabled: false,
            commands_enabled: false,
            rich_ui_enabled: false,
        },
        Deps {
            spawn: Arc::clone(&spawn) as _,
            clock: Arc::clone(&clock) as _,
            folders: Arc::new(FixedFolders::new(FolderVerdict::Matches)),
            manifests: Arc::new(FixedManifests(Mutex::new(Ok(demo_manifest())))),
            node: Arc::new(ScriptedNode::at(PathBuf::from("/usr/local/bin/node"))),
        },
        Arc::clone(&recorder) as _,
    );
    (dir, clock, spawn, recorder, host)
}

fn install_demo(host: &ThreadHost, folder: PathBuf) {
    let m = demo_manifest();
    let settings = Arc::new(m.default_settings());
    host.set_installed(vec![Installed {
        id: "you/demo".to_owned(),
        folder,
        pin: "blake3:0".to_owned(),
        manifest: Arc::new(m),
        enabled: true,
        kind: flash_plugin_host::InstalledKind::Local,
        settings,
        is_dev: false,
        menu_bar_on: false,
    }]);
}

#[test]
fn query_failed_fires_before_empty_rows_and_not_for_real_empty() {
    let (dir, clock, spawn, recorder, host) = make_fake_host("query_failed");
    install_demo(&host, dir.path().to_path_buf());

    host.want("you/demo", 1, "ok");
    let proc = spawn.next().unwrap();
    let start = proc.read_json().unwrap();
    assert_eq!(start["method"], "start");
    proc.write_line(r#"{"jsonrpc":"2.0","id":"start","result":{}}"#);
    let q1 = proc.read_json().unwrap();
    assert_eq!(q1["id"], 1);
    proc.write_line(r#"{"jsonrpc":"2.0","id":1,"result":{"rows":[]}}"#);
    assert!(
        recorder
            .wait_for(|e| matches!(e, Event::Rows(_, r) if r.query_no == 1))
            .is_some()
    );
    assert_eq!(recorder.extra_events(), Vec::new());

    // Failing twice fires query_failed then empty rows.
    host.want("you/demo", 2, "boom");
    let q2a = proc.read_json().unwrap();
    assert_eq!(q2a["id"], 2);
    proc.write_line(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"boom1"}}"#);
    let mut q2b = None;
    for _ in 0..200 {
        clock.advance(Duration::from_millis(5));
        if let Some(line) = proc.read_line_within(Duration::from_millis(5)) {
            q2b = Some(serde_json::from_str::<serde_json::Value>(&line).unwrap());
            break;
        }
    }
    let q2b = q2b.expect("retry query never arrived");
    assert_eq!(q2b["id"], 2);
    proc.write_line(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"boom2"}}"#);

    assert!(
        recorder
            .wait_for(|e| matches!(e, Event::Rows(_, r) if r.query_no == 2))
            .is_some()
    );
    assert_eq!(
        recorder.extra_events(),
        vec![ExtraEvent::QueryFailed("you/demo".to_owned(), 2)]
    );

    host.begin_stop();
    proc.exit();
    host.finish_stop(Duration::from_secs(1));
}

#[test]
fn action_done_covers_replied_empty_error_and_crash() {
    let (dir, _clock, spawn, recorder, host) = make_fake_host("action_done");
    install_demo(&host, dir.path().to_path_buf());

    host.prewarm("you/demo");
    let proc = spawn.next().unwrap();
    let _ = proc.read_json().unwrap();
    proc.write_line(r#"{"jsonrpc":"2.0","id":"start","result":{}}"#);

    // Timely reply with neither then nor refresh -> ActionEnd::Replied.
    host.run("you/demo", "r1", "a1", None);
    let a1 = proc.read_json().unwrap();
    let id1 = a1["id"].as_str().unwrap();
    proc.write_line(&format!(
        r#"{{"jsonrpc":"2.0","id":"{id1}","result":{{}}}}"#
    ));
    assert!(
        recorder
            .wait_for_extra(|e| {
                *e == ExtraEvent::ActionDone("you/demo".to_owned(), ActionEnd::Replied)
            })
            .is_some()
    );

    // Error reply -> ActionEnd::Failed.
    host.run("you/demo", "r1", "a2", None);
    let a2 = proc.read_json().unwrap();
    let id2 = a2["id"].as_str().unwrap();
    proc.write_line(&format!(
        r#"{{"jsonrpc":"2.0","id":"{id2}","error":{{"code":-32000,"message":"nope"}}}}"#
    ));
    assert!(
        recorder
            .wait_for_extra(|e| {
                *e == ExtraEvent::ActionDone("you/demo".to_owned(), ActionEnd::Failed)
            })
            .is_some()
    );

    // Crash with action in flight -> ActionEnd::Failed.
    host.run("you/demo", "r1", "a3", None);
    let _a3 = proc.read_json().unwrap();
    proc.exit();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while recorder
        .extra_events()
        .iter()
        .filter(|e| **e == ExtraEvent::ActionDone("you/demo".to_owned(), ActionEnd::Failed))
        .count()
        < 2
    {
        assert!(
            std::time::Instant::now() < deadline,
            "second ActionEnd::Failed never arrived"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    host.begin_stop();
    proc.exit();
    host.finish_stop(Duration::from_secs(1));
}

#[test]
fn scripts_idle_has_no_threads_and_busy_and_callback_lock_free() {
    let (dir, _clock, spawn, recorder, host) = make_fake_host("scripts_fake");
    let script_dir = dir.path().join("my-scripts");
    fs::create_dir_all(&script_dir).unwrap();
    fs::write(
        script_dir.join("hi.sh"),
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Hi\n# @flash.mode compact\necho ok\n",
    )
    .unwrap();

    host.set_scripts(vec![InstalledScripts {
        id: "scripts/my-scripts".to_owned(),
        folder: script_dir,
        pin: "blake3:0".to_owned(),
        enabled: true,
    }]);

    // Idle: no supervisor and no threads.
    assert_eq!(host.hooks().threads(), (false, 0));

    let host_ref = Arc::new(host);
    let host_cb = Arc::clone(&host_ref);
    *recorder.on_script_finished.lock().unwrap() = Some(Box::new(move |_, _| {
        // Calling back into host must not deadlock.
        let _ = host_cb.states();
    }));

    host_ref.run_script("scripts/my-scripts", "hi.sh", None);
    let proc = spawn.next().unwrap();
    // Second run of the same command while first is active -> Busy.
    host_ref.run_script("scripts/my-scripts", "hi.sh", None);
    assert!(
        recorder
            .wait_for_extra(|e| {
                matches!(
                    e,
                    ExtraEvent::ScriptFinished(p, f, ScriptOutcome::Busy)
                        if p == "scripts/my-scripts" && f == "hi.sh"
                )
            })
            .is_some()
    );

    proc.write_line("line1");
    proc.write_line("final line");
    proc.exit();
    assert!(
        recorder
            .wait_for_extra(|e| {
                matches!(
                    e,
                    ExtraEvent::ScriptFinished(p, f, ScriptOutcome::Exited { code: 0, last_line })
                        if p == "scripts/my-scripts" && f == "hi.sh" && last_line == "final line"
                )
            })
            .is_some()
    );

    host_ref.begin_stop();
    host_ref.finish_stop(Duration::from_secs(1));
}

#[test]
fn removed_script_folder_emits_reaped_only_after_active_script_exits() {
    let (dir, _clock, spawn, recorder, host) = make_fake_host("scripts_reap_order");
    let script_dir = dir.path().join("my-scripts");
    fs::create_dir_all(&script_dir).unwrap();
    fs::write(
        script_dir.join("hi.sh"),
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Hi\n# @flash.mode compact\necho ok\n",
    )
    .unwrap();

    host.set_scripts(vec![InstalledScripts {
        id: "scripts/my-scripts".to_owned(),
        folder: script_dir,
        pin: "blake3:0".to_owned(),
        enabled: true,
    }]);

    spawn
        .ignore_kills
        .store(true, std::sync::atomic::Ordering::Release);
    host.run_script("scripts/my-scripts", "hi.sh", None);
    let proc = spawn.next().unwrap();

    // Drop the script folder while its script process is still running; the host requests a kill
    // but must not emit `reaped` until the process has actually exited and been reaped.
    host.set_scripts(Vec::new());
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        proc.kills.load(std::sync::atomic::Ordering::Acquire) >= 1,
        "set_scripts did not request kill on active script"
    );
    assert!(
        !recorder.events().iter().any(
            |e| matches!(e, flash_plugin_host::fake::Event::Reaped(id) if id == "scripts/my-scripts")
        ),
        "reaped fired while script process was still alive"
    );

    // Once the script exits and is reaped, HostEvents::reaped arrives.
    proc.exit();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !recorder.events().iter().any(
        |e| matches!(e, flash_plugin_host::fake::Event::Reaped(id) if id == "scripts/my-scripts"),
    ) {
        assert!(
            std::time::Instant::now() < deadline,
            "HostEvents::reaped never arrived after script exit"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    host.begin_stop();
    host.finish_stop(Duration::from_secs(1));
}

#[cfg(unix)]
#[test]
fn proc_script_unix_last_line_arg_cwd_and_exit_code() {
    use std::os::unix::fs::PermissionsExt;

    let dir = Scratch::new("host_devkit", "proc_script_unix");
    let script_dir = dir.path().join("scripts");
    fs::create_dir_all(&script_dir).unwrap();
    let script = script_dir.join("echo.sh");
    fs::write(
        &script,
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Echo\n# @flash.mode compact\n# @flash.keyword echo\n# @flash.argument Text\necho first\necho \"arg=$1 cwd=$(pwd)\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let fail_script = script_dir.join("fail.sh");
    fs::write(
        &fail_script,
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Fail\n# @flash.mode compact\necho bad news\nexit 7\n",
    )
    .unwrap();
    fs::set_permissions(&fail_script, fs::Permissions::from_mode(0o755)).unwrap();

    let clock = Arc::new(flash_plugin_host::fake::RealClock::new(UtcNow {
        year: 2026,
        month: 12,
        day: 3,
        millis: 0,
    }));
    let recorder = Arc::new(Recorder::default());
    let host = ThreadHost::new(
        HostConfig {
            data_root: dir.path().to_path_buf(),
            flash_version: "0.1.0".to_owned(),
            limits: Limits::tenth(),
            box_helper: None,
            secrets_enabled: false,
            views_enabled: false,
            menu_bar_enabled: false,
            commands_enabled: false,
            rich_ui_enabled: false,
        },
        Deps {
            spawn: Arc::new(OsSpawn),
            clock,
            folders: Arc::new(FixedFolders::new(FolderVerdict::Matches)),
            manifests: Arc::new(FixedManifests(Mutex::new(Ok(demo_manifest())))),
            node: Arc::new(ScriptedNode::at(PathBuf::from("/usr/local/bin/node"))),
        },
        Arc::clone(&recorder) as _,
    );
    host.set_scripts(vec![InstalledScripts {
        id: "scripts/scripts".to_owned(),
        folder: script_dir,
        pin: "blake3:0".to_owned(),
        enabled: true,
    }]);

    host.run_script("scripts/scripts", "echo.sh", Some("hello world"));
    let ev = recorder
        .wait_for_extra(|e| matches!(e, ExtraEvent::ScriptFinished(_, f, _) if f == "echo.sh"))
        .unwrap();
    let expected_cwd = fs::canonicalize(dir.path().join("plugins/data/scripts_scripts")).unwrap();
    match ev {
        ExtraEvent::ScriptFinished(_, _, ScriptOutcome::Exited { code: 0, last_line }) => {
            assert!(
                last_line.starts_with("arg=hello world cwd="),
                "got: {last_line}"
            );
            let got_cwd =
                fs::canonicalize(last_line.trim_start_matches("arg=hello world cwd=")).unwrap();
            assert_eq!(got_cwd, expected_cwd);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    host.run_script("scripts/scripts", "fail.sh", None);
    let fail_ev = recorder
        .wait_for_extra(|e| matches!(e, ExtraEvent::ScriptFinished(_, f, _) if f == "fail.sh"))
        .unwrap();
    assert_eq!(
        fail_ev,
        ExtraEvent::ScriptFinished(
            "scripts/scripts".to_owned(),
            "fail.sh".to_owned(),
            ScriptOutcome::Exited {
                code: 7,
                last_line: "bad news".to_owned(),
            }
        )
    );

    host.begin_stop();
    host.finish_stop(Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn proc_once_unix_exit_cwd_cap_and_timeout() {
    let dir = Scratch::new("host_devkit", "proc_once_unix");

    // Exit code & cwd.
    let run = run_once(
        &SpawnSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "pwd; exit 3".into()],
            cwd: dir.path().to_path_buf(),
        },
        Duration::from_secs(5),
        1024,
    )
    .unwrap();
    assert_eq!(run.exit_code, Some(3));
    assert!(!run.is_timed_out);
    assert!(!run.is_truncated);
    assert_eq!(
        fs::canonicalize(run.output.trim()).unwrap(),
        fs::canonicalize(dir.path()).unwrap()
    );

    // Output truncated at cap: child is killed past cap, so exit_code is None.
    let trunc = run_once(
        &SpawnSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "printf '0123456789abcdef'".into()],
            cwd: dir.path().to_path_buf(),
        },
        Duration::from_secs(5),
        8,
    )
    .unwrap();
    assert_eq!(trunc.exit_code, None);
    assert!(trunc.is_truncated);
    assert_eq!(trunc.output, "01234567");

    // Timeout kills child.
    let timed = run_once(
        &SpawnSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "sleep 10".into()],
            cwd: dir.path().to_path_buf(),
        },
        Duration::from_millis(80),
        1024,
    )
    .unwrap();
    assert!(timed.is_timed_out);
    assert_eq!(timed.exit_code, None);
}
