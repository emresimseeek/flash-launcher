//! A plugin that speaks the protocol without Node, for the process tests. Its mode is the text of
//! the `mode` file next to the executable (an exec plugin gets no arguments). Every mode ends by
//! itself within 20 s, so a killed test never leaves it running.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const CAP: Duration = Duration::from_secs(20);

fn here() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default()
}

fn write_pids(pids: &[u32]) {
    let text: Vec<String> = pids.iter().map(u32::to_string).collect();
    let _ = std::fs::write("pids.tmp", text.join("\n"));
    let _ = std::fs::rename("pids.tmp", "pids");
}

fn reply(out: &mut impl Write, line: &str) {
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

fn id_of(line: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    value.get("id").cloned()
}

/// Answers `start` and every query with one row, until `shutdown` or stdin EOF.
fn serve(stop_reading_after_start: bool) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { return };
        if line.contains("\"method\":\"shutdown\"") {
            return;
        }
        let Some(id) = id_of(&line) else { continue };
        if line.contains("\"method\":\"start\"") {
            reply(&mut out, r#"{"jsonrpc":"2.0","id":"start","result":{}}"#);
            if stop_reading_after_start {
                std::thread::sleep(CAP);
                return;
            }
        } else if line.contains("\"method\":\"query\"") {
            let rows = serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {"rows": [{"id": "r1", "title": "row"}]}});
            reply(&mut out, &rows.to_string());
        }
    }
}

fn spawn_self(arg: &str, own_group: bool, stdout: Stdio) -> Option<u32> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::null());
    #[cfg(unix)]
    if own_group {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    let _ = own_group;
    command.spawn().ok().map(|c| c.id())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            // A Node that never answers, for the version check's deadline.
            if here().join("version-hang").exists() {
                std::thread::sleep(CAP);
                return;
            }
            let version = std::fs::read_to_string(here().join("version"))
                .unwrap_or_else(|_| "v24.12.0".to_owned());
            println!("{}", version.trim());
            return;
        }
        Some("loop-child") => {
            // A fixed life, not "until orphaned": only the group kill can end it early, so a test that
            // finds it gone at once proves the kill.
            std::thread::sleep(Duration::from_secs(5));
            return;
        }
        Some("hold-stdout") => {
            // Holds the inherited stdout for a fixed 5 s; it must not leave when orphaned.
            std::thread::sleep(Duration::from_secs(5));
            return;
        }
        Some("bg-child") => {
            std::thread::sleep(Duration::from_secs(5));
            return;
        }
        Some("compile") => {
            report_own_job();
            return;
        }
        _ => {}
    }
    let mode = std::fs::read_to_string(here().join("mode")).unwrap_or_default();
    match mode.trim() {
        "exit" => {}
        "stall" => {
            write_pids(&[std::process::id()]);
            serve(true);
        }
        "tree" => {
            let me = std::process::id();
            let child = spawn_self_with_parent(me);
            write_pids(&[me, child.unwrap_or(0)]);
            serve(false);
        }
        "hold" => {
            let me = std::process::id();
            let child = spawn_self("hold-stdout", true, Stdio::inherit());
            write_pids(&[me, child.unwrap_or(0)]);
            // Ignores shutdown and stdin EOF: only the kill at the end of the grace ends it.
            let reader = std::thread::spawn(|| serve(false));
            let _ = reader.join();
            std::thread::sleep(CAP);
        }
        "shell-path" => {
            println!("motd noise\nmore noise");
            println!(
                "{}",
                std::env::current_exe().map_or_else(|_| String::new(), |p| p.display().to_string())
            );
        }
        "shell-hang" => std::thread::sleep(CAP),
        "shell-bg" => {
            let _ = spawn_self("bg-child", true, Stdio::inherit());
            println!(
                "{}",
                std::env::current_exe().map_or_else(|_| String::new(), |p| p.display().to_string())
            );
        }
        _ => serve(false),
    }
}

fn spawn_self_with_parent(parent: u32) -> Option<u32> {
    let _ = parent;
    let mut command = Command::new(std::env::current_exe().ok()?);
    command
        .arg("loop-child")
        .arg(parent.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.spawn().ok().map(|c| c.id())
}

/// Stands in for `flash-box compile`: drains the wasm on stdin, then prints the limits of the job
/// it runs in as `flags active memory ui`, or `none` when they cannot be read.
fn report_own_job() {
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
    #[cfg(all(windows, feature = "test-hooks"))]
    if let Ok(limits) = flash_plugin_host::os::test_support::own_job_limits() {
        println!(
            "{} {} {} {}",
            limits.limit_flags,
            limits.active_process_limit,
            limits.process_memory_limit,
            limits.ui_restrictions
        );
        return;
    }
    println!("none");
}
