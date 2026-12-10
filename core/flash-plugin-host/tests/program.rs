//! Tests for the unified one-shot program runner (`run`, `RunStop`, `HostProbe`).
#![cfg_attr(
    unix,
    expect(clippy::unwrap_used, reason = "tests panic on setup failure")
)]

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use flash_plugin_host::{
    Capture, ChunkSink, DRAIN_DEADLINE, NodeDiscovery, NodeFound, ProbeRun, ProcessHost,
    RUN_POLL_SLOW, RunOutcome, RunSpec, RunStop, SHUTDOWN_RUN_WAIT, SecretBytes, run,
};
use flash_plugin_protocol::Limits;
use flash_testkit::Scratch;

fn fixture_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_flash-program-fixture"))
}

fn spec(args: &[&str], deadline: Duration, capture: Option<Capture>) -> RunSpec {
    RunSpec {
        program: fixture_bin(),
        args: args.iter().map(OsString::from).collect(),
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline,
        capture,
        purpose: "test.program",
        is_secret: false,
    }
}

fn cap(cap_bytes: usize, with_stderr: bool) -> Capture {
    Capture::plain(cap_bytes, with_stderr)
}

fn wait_for_pids(path: &Path, expected: usize, within: Duration) -> Vec<u32> {
    let end = Instant::now() + within;
    loop {
        if let Ok(text) = fs::read_to_string(path) {
            let pids: Vec<u32> = text
                .lines()
                .filter_map(|line| line.trim().parse::<u32>().ok())
                .collect();
            if pids.len() >= expected {
                return pids;
            }
        }
        assert!(
            Instant::now() < end,
            "timed out waiting for pids in {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
fn wait_pids_gone(pids: &[u32], within: Duration) -> bool {
    pids.iter().all(|&pid| {
        flash_plugin_host::os::test_support::pid_gone(i32::try_from(pid).unwrap(), within)
    })
}

#[cfg(windows)]
fn wait_pids_gone(pids: &[u32], within: Duration) -> bool {
    let watches: Vec<_> = pids
        .iter()
        .filter_map(|&pid| flash_plugin_host::os::test_support::ProcessWatch::open(pid))
        .collect();
    watches.iter().all(|w| w.wait(within))
}

#[test]
fn a_run_returns_its_exit_code() {
    let stop = RunStop::new();
    let ok = run(&spec(&["exit", "0"], Duration::from_secs(5), None), &stop);
    assert_eq!(ok.outcome, RunOutcome::Exited(0));
    assert_eq!(ok.output.len(), 0);

    let stop2 = RunStop::new();
    let err = run(&spec(&["exit", "3"], Duration::from_secs(5), None), &stop2);
    assert_eq!(err.outcome, RunOutcome::Exited(3));
}

#[test]
fn the_deadline_kills_the_tree() {
    let dir = Scratch::new("host_program", "deadline_tree");
    let pid_file = dir.path().join("pids.txt");
    let pid_arg = pid_file.to_string_lossy().into_owned();
    let stop = RunStop::new();
    let res = run(
        &spec(&["tree", &pid_arg], Duration::from_millis(300), None),
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::TimedOut);
    let pids = wait_for_pids(&pid_file, 2, Duration::from_secs(1));
    assert!(wait_pids_gone(&pids, Duration::from_secs(1)));
}

#[test]
fn stopping_one_run_leaves_the_other() {
    let dir = Scratch::new("host_program", "stop_one");
    let file_a = dir.path().join("a.txt");
    let file_b = dir.path().join("b.txt");
    let stop_a = Arc::new(RunStop::new());
    let stop_b = Arc::new(RunStop::new());

    let sa = Arc::clone(&stop_a);
    let pa = file_a.to_string_lossy().into_owned();
    let ha = thread::spawn(move || run(&spec(&["tree", &pa], Duration::from_secs(10), None), &sa));
    let sb = Arc::clone(&stop_b);
    let pb = file_b.to_string_lossy().into_owned();
    let hb = thread::spawn(move || run(&spec(&["tree", &pb], Duration::from_secs(10), None), &sb));

    let pids_a = wait_for_pids(&file_a, 2, Duration::from_secs(2));
    let pids_b = wait_for_pids(&file_b, 2, Duration::from_secs(2));

    stop_a.stop();
    let res_a = ha.join().unwrap();
    assert_eq!(res_a.outcome, RunOutcome::Cancelled);
    assert!(wait_pids_gone(&pids_a, Duration::from_secs(1)));

    // Second run is still alive until stopped.
    assert!(!hb.is_finished());
    stop_b.stop();
    let res_b = hb.join().unwrap();
    assert_eq!(res_b.outcome, RunOutcome::Cancelled);
    assert!(wait_pids_gone(&pids_b, Duration::from_secs(1)));
}

#[test]
fn a_stop_kills_every_running_tree() {
    let dir = Scratch::new("host_program", "stop_all");
    let file_a = dir.path().join("a.txt");
    let file_b = dir.path().join("b.txt");
    let stop_a = Arc::new(RunStop::new());
    let stop_b = Arc::new(RunStop::new());

    let sa = Arc::clone(&stop_a);
    let pa = file_a.to_string_lossy().into_owned();
    let ha = thread::spawn(move || run(&spec(&["tree", &pa], Duration::from_secs(10), None), &sa));
    let sb = Arc::clone(&stop_b);
    let pb = file_b.to_string_lossy().into_owned();
    let hb = thread::spawn(move || {
        run(
            &spec(
                &["tree", &pb],
                Duration::from_secs(10),
                Some(Capture::plain(4096, false)),
            ),
            &sb,
        )
    });

    let pids_a = wait_for_pids(&file_a, 2, Duration::from_secs(2));
    let pids_b = wait_for_pids(&file_b, 2, Duration::from_secs(2));

    let started = Instant::now();
    stop_a.stop();
    stop_b.stop();
    assert_eq!(ha.join().unwrap().outcome, RunOutcome::Cancelled);
    assert_eq!(hb.join().unwrap().outcome, RunOutcome::Cancelled);
    assert!(
        started.elapsed() < SHUTDOWN_RUN_WAIT,
        "stop took {:?}",
        started.elapsed()
    );
    assert!(wait_pids_gone(&pids_a, Duration::from_secs(1)));
    assert!(wait_pids_gone(&pids_b, Duration::from_secs(1)));
}

#[test]
fn a_stop_in_the_slow_phase_waits_no_tick() {
    let stop = Arc::new(RunStop::new());
    let s = Arc::clone(&stop);
    let handle = thread::spawn(move || run(&spec(&["park"], Duration::from_secs(10), None), &s));

    let wait_end = Instant::now() + Duration::from_secs(3);
    while !stop.is_in_slow_phase() {
        assert!(Instant::now() < wait_end, "run never entered slow phase");
        thread::sleep(Duration::from_millis(10));
    }

    let started = Instant::now();
    stop.stop();
    let res = handle.join().unwrap();
    let took = started.elapsed();
    assert_eq!(res.outcome, RunOutcome::Cancelled);
    assert!(
        took < RUN_POLL_SLOW,
        "stop in slow phase waited {took:?} (limit {RUN_POLL_SLOW:?})"
    );
}

#[test]
fn output_past_the_cap_kills_the_run() {
    let cap_bytes = 64 * 1024;
    let stop = RunStop::new();
    let res = run(
        &spec(
            &["flood", "2097152"],
            Duration::from_secs(5),
            Some(Capture::plain(cap_bytes, false)),
        ),
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::OutputCapped);
    assert_eq!(res.output.len(), cap_bytes);
}

#[cfg(unix)]
#[test]
fn a_helper_in_another_group_cannot_hold_the_run() {
    use std::os::unix::net::UnixListener;

    // sun_path[104] in sys/un.h on macOS.
    const MAX_UNIX_SOCK_PATH: usize = 103;

    struct SockGuard(Option<PathBuf>);
    impl Drop for SockGuard {
        fn drop(&mut self) {
            if let Some(path) = self.0.take() {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    let dir = Scratch::new("host_program", "esc");
    let candidate = dir.path().join("h.sock");
    let (sock_path, _guard) = if candidate.to_string_lossy().len() <= MAX_UNIX_SOCK_PATH {
        (candidate, SockGuard(None))
    } else {
        let name = format!("fl-h-{}.sock", std::process::id());
        let env_tmp = std::env::temp_dir().join(&name);
        let short = if env_tmp.to_string_lossy().len() <= MAX_UNIX_SOCK_PATH {
            env_tmp
        } else {
            PathBuf::from("/tmp").join(name)
        };
        let _ = std::fs::remove_file(&short);
        (short.clone(), SockGuard(Some(short)))
    };
    let sock_str = sock_path.to_string_lossy().into_owned();
    assert!(
        sock_str.len() <= MAX_UNIX_SOCK_PATH,
        "socket path exceeds sun_path limit ({} > {}): {sock_str}",
        sock_str.len(),
        MAX_UNIX_SOCK_PATH
    );

    let listener = UnixListener::bind(&sock_path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let pid_file = dir.path().join("esc.pid");
    let pid_str = pid_file.to_string_lossy().into_owned();

    let accept_thread = thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            match listener.accept() {
                Ok(pair) => return Some(pair),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= end {
                        return None;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return None,
            }
        }
    });

    let started = Instant::now();
    let stop = RunStop::new();
    let res = run(
        &spec(
            &["escaped_parent", &sock_str, &pid_str],
            Duration::from_secs(5),
            Some(Capture::plain(4096, false)),
        ),
        &stop,
    );
    let took = started.elapsed();
    let pids = wait_for_pids(&pid_file, 1, Duration::from_secs(2));

    // Drop the accepted stream so the escaped grandchild sees EOF and exits cleanly.
    let accepted = accept_thread.join().unwrap();
    assert!(accepted.is_some(), "escaped grandchild never connected");
    drop(accepted);
    assert!(wait_pids_gone(&pids, Duration::from_secs(2)));

    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.output, b"before-escape\n");
    assert!(
        took < Duration::from_secs(1),
        "escaped helper held the run for {took:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_timed_out_read_is_a_poll_tick() {
    use std::io::Read;
    use std::os::unix::net::UnixStream;

    let (mut reader, _writer) = UnixStream::pair().unwrap();
    reader
        .set_read_timeout(Some(Duration::from_millis(15)))
        .unwrap();
    let mut buf = [0u8; 16];
    let err = reader.read(&mut buf).unwrap_err();
    assert!(
        matches!(
            err.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ),
        "unexpected read timeout error kind: {:?}",
        err.kind()
    );
}

#[test]
fn a_missing_program_is_not_started() {
    let stop = RunStop::new();
    let res = run(
        &RunSpec {
            program: PathBuf::from("/nonexistent/flash-missing-program-99999"),
            args: Vec::new(),
            cwd: None,
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline: Duration::from_secs(1),
            capture: None,
            purpose: "test.missing",
            is_secret: false,
        },
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::NotStarted);
}

#[test]
fn stderr_joins_the_capture_only_when_asked() {
    let stop1 = RunStop::new();
    let without = run(
        &spec(
            &["stdout_stderr"],
            Duration::from_secs(5),
            Some(Capture::plain(4096, false)),
        ),
        &stop1,
    );
    assert_eq!(without.outcome, RunOutcome::Exited(0));
    let text_without = String::from_utf8_lossy(&without.output);
    assert!(text_without.contains("out-line"));
    assert!(!text_without.contains("err-line"));

    let stop2 = RunStop::new();
    let with = run(
        &spec(
            &["stdout_stderr"],
            Duration::from_secs(5),
            Some(Capture::plain(4096, true)),
        ),
        &stop2,
    );
    assert_eq!(with.outcome, RunOutcome::Exited(0));
    let text_with = String::from_utf8_lossy(&with.output);
    assert!(text_with.contains("out-line"));
    assert!(text_with.contains("err-line"));
}

#[test]
fn the_cwd_is_the_requested_folder() {
    let dir = Scratch::new("host_program", "cwd");
    let stop = RunStop::new();
    let res = run(
        &RunSpec {
            program: fixture_bin(),
            args: vec![OsString::from("cwd")],
            cwd: Some(dir.path().to_path_buf()),
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline: Duration::from_secs(5),
            capture: Some(Capture::plain(4096, false)),
            purpose: "test.cwd",
            is_secret: false,
        },
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    let got = String::from_utf8_lossy(&res.output).trim().to_owned();
    assert_eq!(
        fs::canonicalize(got).unwrap(),
        fs::canonicalize(dir.path()).unwrap()
    );
}

#[test]
fn a_finished_run_ends_on_eof_not_on_the_drain() {
    // Warm the fixture binary once so first-launch OS overhead does not skew the EOF check.
    let warm_stop = RunStop::new();
    let _ = run(
        &spec(&["exit", "0"], Duration::from_secs(5), None),
        &warm_stop,
    );

    let started = Instant::now();
    let stop = RunStop::new();
    let res = run(
        &spec(
            &["print", "fast-eof"],
            Duration::from_secs(5),
            Some(Capture::plain(4096, false)),
        ),
        &stop,
    );
    let took = started.elapsed();
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.output, b"fast-eof");
    // Must complete promptly on EOF rather than waiting out the 100 ms drain deadline.
    assert!(
        took < DRAIN_DEADLINE,
        "finished run took {took:?} (limit {DRAIN_DEADLINE:?})"
    );
}

struct ParkProbeDiscovery {
    program: PathBuf,
}

impl NodeDiscovery for ParkProbeDiscovery {
    fn discover(&self, probe: &dyn ProbeRun, _limits: &Limits) -> NodeFound {
        let _ = probe.run(&self.program, &["park"], Duration::from_secs(10), 4096);
        NodeFound::NoNode
    }
}

#[test]
fn free_stops_a_probe_in_its_slow_phase() {
    let r = common::real("probe_slow", Limits::default(), std::env::temp_dir());
    let discovery = ParkProbeDiscovery {
        program: fixture_bin(),
    };
    let took = thread::scope(|s| {
        let probe_thread = s.spawn(|| r.host.hooks().discover(&discovery));

        let wait_end = Instant::now() + Duration::from_secs(3);
        while !r.host.hooks().any_probe_in_slow_phase() {
            assert!(Instant::now() < wait_end, "probe never entered slow phase");
            thread::sleep(Duration::from_millis(10));
        }

        let started = Instant::now();
        r.host.begin_stop();
        r.host.finish_stop(Duration::from_secs(2));
        let _ = probe_thread.join().unwrap();
        started.elapsed()
    });
    assert!(
        took < SHUTDOWN_RUN_WAIT,
        "finish_stop waited {took:?} for slow-phase probe"
    );
}

#[test]
fn chunks_arrive_while_the_run_lasts() {
    use std::sync::{Condvar, Mutex};

    let dir = Scratch::new("host_program", "chunks");
    let marker = dir.path().join("go.flag");
    let marker_str = marker.to_string_lossy().into_owned();
    let seen = Arc::new((Mutex::new(Vec::<u8>::new()), Condvar::new()));
    let seen_cb = Arc::clone(&seen);
    let stop = Arc::new(RunStop::new());
    let stop_bg = Arc::clone(&stop);

    let handle = thread::spawn(move || {
        let mut s = spec(&["stream", &marker_str], Duration::from_secs(10), None);
        s.capture = Some(Capture {
            cap_bytes: 4096,
            with_stderr: true,
            tail: false,
            on_chunk: Some(ChunkSink::new(move |chunk| {
                let mut guard = seen_cb.0.lock().unwrap();
                guard.extend_from_slice(chunk);
                seen_cb.1.notify_all();
            })),
            secret: false,
            stderr_cap_bytes: None,
        });
        run(&s, &stop_bg)
    });

    let deadline = Instant::now() + Duration::from_secs(5);
    {
        let mut guard = seen.0.lock().unwrap();
        while !String::from_utf8_lossy(&guard).contains("first-line\n") {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "timed out waiting for first chunk");
            let (g, _) = seen.1.wait_timeout(guard, rem).unwrap();
            guard = g;
        }
    }
    assert!(!handle.is_finished(), "child exited before marker");
    fs::write(&marker, b"1").unwrap();

    let res = handle.join().unwrap();
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(
        String::from_utf8_lossy(&res.output),
        "first-line\nsecond-line\n"
    );
}

#[test]
fn merged_streams_keep_their_order() {
    let stop = RunStop::new();
    let res = run(
        &spec(
            &["interleave"],
            Duration::from_secs(5),
            Some(cap(4096, true)),
        ),
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(
        String::from_utf8_lossy(&res.output),
        "out-1\nerr-1\nout-2\nerr-2\nout-3\nerr-3\n"
    );
}

#[test]
fn a_tail_capture_keeps_the_last_bytes() {
    let stop = RunStop::new();
    let res = run(
        &spec(
            &["tail_flood", "10240"],
            Duration::from_secs(5),
            Some(Capture {
                cap_bytes: 4096,
                with_stderr: true,
                tail: true,
                on_chunk: None,
                secret: false,
                stderr_cap_bytes: None,
            }),
        ),
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.output.len(), 4096);
    assert!(
        String::from_utf8_lossy(&res.output).ends_with("END-MARKER\n"),
        "tail did not keep the end marker"
    );
}

#[test]
fn env_additions_reach_the_child() {
    let stop = RunStop::new();
    let mut s = spec(
        &["env", "FLASH_TEST_ENV_KEY"],
        Duration::from_secs(5),
        Some(cap(4096, false)),
    );
    s.env_add.push((
        OsString::from("FLASH_TEST_ENV_KEY"),
        OsString::from("hello-env"),
    ));
    let res = run(&s, &stop);
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.output, b"hello-env");
}

#[cfg(unix)]
#[test]
fn jobs_of_an_interactive_shell_die_with_the_group() {
    let dir = Scratch::new("host_program", "sh_group");
    let pid_file = dir.path().join("pids.txt");
    let pid_str = pid_file.to_string_lossy().into_owned();
    let bin = fixture_bin().to_string_lossy().into_owned();
    let cmd = format!("'{bin}' park_pid '{pid_str}' | '{bin}' park_pid '{pid_str}' & wait");

    let (shell, args): (&str, Vec<OsString>) = if cfg!(target_os = "macos") {
        (
            "/bin/zsh",
            vec![
                OsString::from("-f"),
                OsString::from("-i"),
                OsString::from("-c"),
                OsString::from(cmd),
            ],
        )
    } else {
        ("/bin/sh", vec![OsString::from("-c"), OsString::from(cmd)])
    };

    let stop = Arc::new(RunStop::new());
    let stop_bg = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        run(
            &RunSpec {
                program: PathBuf::from(shell),
                args,
                cwd: None,
                env_add: vec![(OsString::from("ENV"), OsString::new())],
                env_secret: Vec::new(),
                env_remove: Vec::new(),
                deadline: Duration::from_secs(15),
                capture: Some(cap(4096, true)),
                purpose: "test.shell_group",
                is_secret: false,
            },
            &stop_bg,
        )
    });

    let pids = wait_for_pids(&pid_file, 2, Duration::from_secs(3));
    stop.stop();
    let res = handle.join().unwrap();
    assert_eq!(res.outcome, RunOutcome::Cancelled);
    assert!(wait_pids_gone(&pids, Duration::from_secs(2)));
}

#[test]
fn os_wipe_zeroes_a_slice() {
    let mut buf = [0xABu8; 64];
    flash_plugin_host::os::wipe(&mut buf);
    assert!(buf.iter().all(|&b| b == 0));
}

#[test]
fn a_secret_capture_never_reallocates() {
    let mut buf = SecretBytes::with_capacity(4096);
    let ptr_before = buf.as_ptr();
    let cap_before = buf.capacity();
    let chunk = [b'S'; 1024];
    for _ in 0..4 {
        assert!(!buf.push_capped(&chunk, 4096));
    }
    assert_eq!(buf.len(), 4096);
    assert_eq!(buf.as_ptr(), ptr_before);
    assert_eq!(buf.capacity(), cap_before);
    assert!(buf.push_capped(b"overflow", 4096));
    assert_eq!(buf.as_ptr(), ptr_before);
}

#[test]
fn stdout_and_stderr_are_captured_apart() {
    let stop = RunStop::new();
    let mut run_spec = spec(
        &["stdout_stderr"],
        Duration::from_secs(5),
        Some(Capture::secret(4096, 4096)),
    );
    run_spec.is_secret = true;
    let res = run(&run_spec, &stop);
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.output, [] as [u8; 0]);
    assert_eq!(res.secret_output.as_bytes(), b"out-line\n");
    assert_eq!(res.stderr.as_bytes(), b"err-line\n");
    assert_eq!(res.stderr_dropped_bytes, 0);
}

#[test]
fn a_chatty_stderr_never_stalls_stdout() {
    let out_size = 16 * 1024 * 1024;
    let err_size = 1024 * 1024;
    let stderr_cap = 4096;
    let stop = RunStop::new();
    let started = Instant::now();
    let mut run_spec = spec(
        &["interleave", &out_size.to_string(), &err_size.to_string()],
        Duration::from_secs(15),
        Some(Capture::secret(out_size, stderr_cap)),
    );
    run_spec.is_secret = true;
    let res = run(&run_spec, &stop);
    let took = started.elapsed();
    assert_eq!(res.outcome, RunOutcome::Exited(0), "took {took:?}");
    assert_eq!(res.secret_output.len(), out_size);
    assert_eq!(res.stderr.len(), stderr_cap);
    assert_eq!(res.stderr_dropped_bytes, err_size - stderr_cap);
}

#[test]
fn stderr_past_its_cap_is_dropped_without_a_kill() {
    let stop = RunStop::new();
    let res = run(
        &spec(
            &["interleave", "128", "16384"],
            Duration::from_secs(5),
            Some(Capture::secret(4096, 256)),
        ),
        &stop,
    );
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.secret_output.len(), 128);
    assert_eq!(res.stderr.len(), 256);
    assert_eq!(res.stderr_dropped_bytes, 16384 - 256);
}

#[test]
fn env_secret_reaches_the_child_and_debug_hides_it() {
    let stop = RunStop::new();
    let mut debug_spec = spec(&["exit", "0"], Duration::from_secs(5), None);
    debug_spec.env_secret.push((
        OsString::from("FLASH_TEST_SECRET_VAR"),
        SecretBytes::from_slice(b"s3cr3t-canary"),
    ));
    let debug = format!("{debug_spec:?}");
    assert!(!debug.contains("s3cr3t-canary"));
    assert!(debug.contains("FLASH_TEST_SECRET_VAR"));

    let mut run_spec = spec(
        &["check_env", "FLASH_TEST_SECRET_VAR", "s3cr3t-canary"],
        Duration::from_secs(5),
        Some(Capture::secret(64, 64)),
    );
    run_spec.env_secret.push((
        OsString::from("FLASH_TEST_SECRET_VAR"),
        SecretBytes::from_slice(b"s3cr3t-canary"),
    ));
    let res = run(&run_spec, &stop);
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.secret_output.as_bytes(), b"match");
}

#[test]
fn env_remove_hides_an_inherited_variable() {
    let stop = RunStop::new();
    let mut run_spec = spec(
        &["check_env", "PATH", "anything"],
        Duration::from_secs(5),
        Some(Capture::plain(64, false)),
    );
    run_spec.env_remove.push(OsString::from("PATH"));
    let res = run(&run_spec, &stop);
    assert_eq!(res.outcome, RunOutcome::Exited(0));
    assert_eq!(res.output, b"missing");
}
