//! End-to-end checks that `flash-box`'s Linux self-confinement blocks filesystem opens,
//! sockets, and child processes while keeping helper threads and Wasmtime startup working.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use flash_testkit::Scratch;
use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_flash-box")
}

#[test]
fn confined_helper_blocks_file_socket_and_process_but_allows_threads() {
    let scratch = Scratch::new("flash-box", "sandbox_probe");
    let target_file = scratch.path().join("readable.txt");
    fs::write(&target_file, b"secret-fixture").unwrap();

    let output = Command::new(bin())
        .arg("probe-sandbox")
        .arg(&target_file)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "probe-sandbox failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    let report_line = stderr
        .lines()
        .find(|line| line.starts_with("flash-box-sandbox:"))
        .expect("missing flash-box-sandbox stderr line");

    let probe: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(probe["thread_ok"], true, "helper threads must keep working");
    assert_eq!(probe["no_new_privs"], true);
    assert_eq!(probe["not_dumpable"], true);
    assert_eq!(probe["core_limit"], 0);
    let nofile = probe["nofile_limit"]
        .as_u64()
        .expect("nofile_limit missing");
    assert!(nofile <= 32, "expected RLIMIT_NOFILE <= 32, got {nofile}");

    // Seccomp must block socket creation and process spawning unconditionally.
    let eperm = i64::from(libc::EPERM);
    assert_eq!(
        probe["socket_errno"].as_i64(),
        Some(eperm),
        "socket creation was not blocked with EPERM: {probe}"
    );
    assert_eq!(
        probe["spawn_errno"].as_i64(),
        Some(eperm),
        "process spawn was not blocked with EPERM: {probe}"
    );

    // Landlock must deny opening the existing readable file whenever Landlock is active.
    if report_line.contains("landlock=not_enforced") {
        assert!(
            report_line.contains("level=degraded_no_landlock"),
            "missing Landlock must report degraded level: {report_line}"
        );
    } else {
        let file_errno = probe["file_open_errno"]
            .as_i64()
            .expect("expected file open to fail under Landlock");
        assert!(
            file_errno == i64::from(libc::EACCES) || file_errno == eperm,
            "unexpected file open errno under Landlock: {file_errno} ({report_line})"
        );
    }
}

#[test]
fn confined_compile_reports_sandbox_and_rejects_bad_input() {
    let mut child = Command::new(bin())
        .arg("compile")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"not wasm").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.lines().any(|l| l.starts_with("flash-box-sandbox:")),
        "missing sandbox status line: {stderr}"
    );
    assert!(
        stderr.contains("not a component"),
        "expected clean validation error after sandbox install: {stderr}"
    );
}

#[test]
fn confined_run_initializes_engine_and_answers_stale_code() {
    let mut child = Command::new(bin())
        .args(["run", "--engine", "0000000000000000"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        // Framing-valid preamble; engine hash mismatch exits before deserialization.
        stdin.write_all(b"FLASHBOX 1\n4\ntest\n{}\n").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "run exited non-zero: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.lines().any(|l| l.starts_with("flash-box-sandbox:")),
        "missing sandbox status line: {stderr}"
    );
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["id"], "start");
    assert_eq!(
        reply["error"]["code"].as_i64(),
        Some(flash_plugin_protocol::message::error_code::STALE_CODE)
    );
}
