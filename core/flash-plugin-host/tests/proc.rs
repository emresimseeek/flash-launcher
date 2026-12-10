//! Real processes without Node: the exec fixture for the tree kill, a pipe a descendant holds,
//! the login-shell probe, and the twenty-stalled-writers measurement.
mod common;

use std::time::{Duration, Instant};

use common::{eventually, exec_plugin, real};
use flash_plugin_host::ProcessHost;
use flash_plugin_host::fake::Event;
use flash_plugin_protocol::Limits;

#[test]
fn proc_exec_plugin_answers_and_stops() {
    let r = real("proc-normal", Limits::tenth(), std::env::temp_dir());
    let folder = exec_plugin(r.scratch.path(), "normal", "serve");
    let ids = r.install(&[folder]);
    r.host.want(&ids[0], 1, "x");
    r.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    assert!(r.stop() < Duration::from_secs(2));
    assert_eq!(r.crashes(), 0);
}

/// The process group on unix, the Job Object on Windows.
#[test]
fn proc_tree_kill_ends_a_grandchild_in_the_group() {
    let r = real("proc-tree", Limits::tenth(), std::env::temp_dir());
    let folder = exec_plugin(r.scratch.path(), "tree", "tree");
    let ids = r.install(&[folder]);
    r.host.prewarm(&ids[0]);
    let watch = common::watch(&r.data_dir(&ids[0]));
    assert_eq!(watch.len(), 2);
    r.stop();
    // The grandchild lives a fixed 5 s on its own, so gone within 1 s means the tree kill ended it.
    assert!(watch.all_gone(Duration::from_secs(1)));
}

#[test]
fn proc_free_returns_while_a_descendant_holds_stdout() {
    let r = real("proc-hold", Limits::tenth(), std::env::temp_dir());
    let folder = exec_plugin(r.scratch.path(), "hold", "hold");
    let ids = r.install(&[folder]);
    r.host.prewarm(&ids[0]);
    let watch = common::watch(&r.data_dir(&ids[0]));
    assert_eq!(watch.len(), 2);
    // On unix the grandchild left the group and holds stdout, so the reader never sees EOF: the
    // stop kills the group at the end of its wait and detaches the blocked reader instead of
    // waiting for it. On Windows the grandchild stays in the job, and the job kill ends both.
    let took = r.stop();
    assert!(
        took <= Duration::from_millis(2100),
        "the stop took {took:?}"
    );
    #[cfg(windows)]
    assert!(watch.all_gone(Duration::from_secs(1)));
}

/// Windows twin of the login-shell probe: there is no shell probe, so the `--version` check of a
/// Node that never answers must end at its deadline.
#[cfg(windows)]
#[test]
fn proc_version_check_of_a_node_that_never_answers_ends_at_its_deadline() {
    use flash_plugin_host::NodeFound;
    use flash_plugin_host::discovery::ChainDiscovery;
    let r = real("proc-version-hang", Limits::tenth(), std::env::temp_dir());
    let folder = exec_plugin(r.scratch.path(), "node-hang", "serve");
    std::fs::write(folder.join("bin").join("version-hang"), "").unwrap();
    let discovery = ChainDiscovery {
        setting: Some(folder.join("bin").join("p.exe")),
        shell: None,
        path: None,
    };
    let started = Instant::now();
    assert_eq!(r.host.hooks().discover(&discovery), NodeFound::NoNode);
    assert!(started.elapsed() < Duration::from_secs(3));
    r.stop();
}

/// A NULL `lpJobAttributes` gives a handle no child inherits, so no plugin can keep the job open
/// after Flash dies.
#[cfg(windows)]
#[test]
fn proc_job_handle_is_not_inheritable() {
    use std::process::{Command, Stdio};

    use flash_plugin_host::os;
    let scratch = flash_testkit::Scratch::new("plugin-host-real", "job-handle");
    let folder = exec_plugin(scratch.path(), "job", "serve");
    let mut command = Command::new(folder.join("bin").join("p.exe"));
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    os::prepare(&mut command);
    let mut child = command.spawn().unwrap();
    let target = os::contain(&child).unwrap();
    assert!(!os::test_support::job_handle_inherits(&target).unwrap());
    target.kill_tree().unwrap();
    child.wait().unwrap();
}

/// The box helper's job: kill on close, one process, the box's committed-memory cap, and every UI
/// restriction (desktops, display settings, exit windows, global atoms, foreign USER handles, the
/// clipboard both ways, system parameters).
#[cfg(windows)]
#[test]
fn proc_box_job_holds_one_process_its_memory_cap_and_no_shared_ui() {
    use flash_plugin_host::os::test_support::{JobLimits, job_limits};
    let scratch = flash_testkit::Scratch::new("plugin-host-real", "box-job");
    let (mut child, target) = common::start_in_box_job(scratch.path(), "serve");
    let limits = job_limits(&target).unwrap();
    target.kill_tree().unwrap();
    child.wait().unwrap();
    assert_eq!(
        limits,
        JobLimits {
            // KILL_ON_JOB_CLOSE | PROCESS_MEMORY | ACTIVE_PROCESS
            limit_flags: 0x2000 | 0x0100 | 0x0008,
            active_process_limit: 1,
            // 32 MiB of guest memory, the code twice at 64 MiB, 64 MiB for the runtime.
            process_memory_limit: 224 * 1024 * 1024,
            ui_restrictions: 0xFF,
        }
    );
}

/// The compile step parses untrusted wasm, so it runs under the same job as the box helper, with a
/// memory cap sized for a compile instead of a run.
#[cfg(windows)]
#[test]
fn proc_compile_job_holds_one_process_its_memory_cap_and_no_shared_ui() {
    let scratch = flash_testkit::Scratch::new("plugin-host-real", "compile-job");
    let folder = exec_plugin(scratch.path(), "compile", "exit");
    let run = flash_plugin_host::run_compile_once(
        &folder.join("bin").join("p.exe"),
        b"\0asm",
        &scratch.path().join("cache"),
        Duration::from_secs(20),
        4096,
    )
    .unwrap();
    assert_eq!(run.exit_code, Some(0), "{}", run.stderr);
    // KILL_ON_JOB_CLOSE | PROCESS_MEMORY | ACTIVE_PROCESS, one process, 1312 MiB (the wasm read
    // twice over at 16 MiB, the compiled image once and its serialized copy twice at 64 MiB, the
    // runtime's 64 MiB and the compiler's 1 GiB), every UI restriction.
    let expected = format!("{} 1 {} 255", 0x2000 | 0x0100 | 0x0008, 1312 * 1024 * 1024);
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), expected);
}

/// The helper still speaks over its pipes once it runs under the box limits.
#[cfg(windows)]
#[test]
fn proc_box_job_child_answers_on_its_pipes() {
    use std::io::{BufRead, BufReader, Write};
    let scratch = flash_testkit::Scratch::new("plugin-host-real", "box-pipes");
    let (mut child, target) = common::start_in_box_job(scratch.path(), "serve");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":\"start\",\"method\":\"start\",\"params\":{}}\n")
        .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    target.kill_tree().unwrap();
    child.wait().unwrap();
    assert_eq!(
        line.trim_end(),
        r#"{"jsonrpc":"2.0","id":"start","result":{}}"#
    );
}

/// A process in the box helper's job cannot start another one.
#[cfg(windows)]
#[test]
fn proc_box_job_refuses_a_second_process() {
    let scratch = flash_testkit::Scratch::new("plugin-host-real", "box-tree");
    let (mut child, target) = common::start_in_box_job(scratch.path(), "tree");
    let pids = common::pids(scratch.path());
    target.kill_tree().unwrap();
    child.wait().unwrap();
    // The fixture writes 0 for a grandchild it could not start.
    assert_eq!(pids.len(), 2);
    assert_eq!(pids[1], 0);
}

#[cfg(target_os = "macos")]
#[test]
fn proc_probe_takes_the_path_kills_at_its_deadline_and_never_waits_on_a_background_child() {
    use flash_plugin_host::NodeFound;
    use flash_plugin_host::discovery::ChainDiscovery;
    // Allow 1 s for probe and version check so first-exec macOS syspolicyd checks on a freshly
    // copied fixture binary never trip the 500 ms tenth-scale deadline (hang still ends well under 3 s).
    let mut limits = Limits::tenth();
    limits.probe = Duration::from_secs(1);
    limits.version_check = Duration::from_secs(1);
    let r = real("proc-probe", limits, std::env::temp_dir());
    let shell = |mode: &str| {
        let folder = exec_plugin(
            r.scratch.path(),
            &format!("shell-{mode}"),
            &format!("shell-{mode}"),
        );
        folder.join("bin").join("p")
    };
    let found_path = shell("path");
    let discovery = ChainDiscovery {
        setting: None,
        shell: Some(found_path.clone()),
        path: Some(std::ffi::OsString::new()),
    };
    let found = r.host.hooks().discover(&discovery);
    assert_eq!(found, NodeFound::Found(found_path));

    let hang = ChainDiscovery {
        setting: None,
        shell: Some(shell("hang")),
        path: Some(std::ffi::OsString::new()),
    };
    let started = Instant::now();
    assert_eq!(r.host.hooks().discover(&hang), NodeFound::NoNode);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the probe deadline did not end it"
    );

    let bg = ChainDiscovery {
        setting: None,
        shell: Some(shell("bg")),
        path: Some(std::ffi::OsString::new()),
    };
    let started = Instant::now();
    assert!(matches!(r.host.hooks().discover(&bg), NodeFound::Found(_)));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the probe waited on the background child"
    );
    r.stop();
}

/// The host's part of a keystroke while twenty plugins have every writer blocked on a full pipe.
#[test]
fn proc_twenty_stalled_want_p99() {
    let limits = Limits {
        start: Duration::from_secs(60),
        soft: Duration::from_secs(60),
        idle: Duration::from_secs(60),
        ..Limits::tenth()
    };
    let r = real("proc-twenty", limits, std::env::temp_dir());
    let folders: Vec<_> = (0..20)
        .map(|i| exec_plugin(r.scratch.path(), &format!("stall{i}"), "stall"))
        .collect();
    let ids = r.install(&folders);
    for id in &ids {
        r.host.prewarm(id);
    }
    for id in &ids {
        eventually("started", Duration::from_secs(10), || {
            r.host.states().iter().any(|s| &s.id == id && s.running)
        });
    }
    std::thread::sleep(Duration::from_millis(200));
    for id in &ids {
        r.host.hooks().pad(id);
    }
    let mut last = vec![0; ids.len()];
    let mut stable = Instant::now();
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let now: Vec<usize> = ids.iter().map(|id| r.host.hooks().padded(id)).collect();
        if now != last {
            last = now;
            stable = Instant::now();
        } else if last.iter().all(|n| *n > 0) && stable.elapsed() >= Duration::from_millis(100) {
            break;
        }
        assert!(Instant::now() < end, "not every pipe filled");
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut times = Vec::with_capacity(1000);
    for n in 0..1000u64 {
        let id = &ids[usize::try_from(n % 20).unwrap()];
        let started = Instant::now();
        r.host.want(id, n + 10, &format!("t{n}"));
        r.host.prewarm(id);
        times.push(started.elapsed());
    }
    times.sort();
    let p50 = times[500];
    let p99 = times[990];
    let max = times[999];
    println!("twenty stalled writers: want+prewarm p50 {p50:?} p99 {p99:?} max {max:?}");
    assert!(
        p99 < Duration::from_millis(1),
        "something blocks the keystroke path"
    );
    r.stop();
}
