//! End-to-end CLI `flash check`, `#flash/testing` box suite, and `flash harness` smoke tests
//! for the five zero-network pure-TS first-party plugins.

use std::fmt::Display;
use std::fs;
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Command, Stdio};

use flash_testkit::Scratch;
use serde_json::{Value, json};

fn must_ok<T, E: Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(value) => value,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flash")
}

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let Some(core_dir) = manifest_dir.parent() else {
        panic!("missing core parent for {}", manifest_dir.display());
    };
    let Some(root_dir) = core_dir.parent() else {
        panic!("missing repo root for {}", core_dir.display());
    };
    root_dir.to_path_buf()
}

fn flash_node() -> PathBuf {
    match std::env::var_os("FLASH_NODE") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::from("node"),
    }
}

fn link_dir(src: &Path, dst: &Path) {
    #[cfg(unix)]
    {
        must_ok(std::os::unix::fs::symlink(src, dst), "symlink directory");
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(src, dst).is_err() {
            copy_dir_all(src, dst);
        }
    }
}

fn copy_dir_all(src: &Path, dst: &Path) {
    must_ok(fs::create_dir_all(dst), "create dir");
    for entry_res in must_ok(fs::read_dir(src), "read dir") {
        let entry = must_ok(entry_res, "dir entry");
        let ty = must_ok(entry.file_type(), "file type");
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else if ty.is_file() {
            must_ok(fs::copy(entry.path(), &target), "copy file");
        }
    }
}

fn assert_check_clean(plugin_name: &str) {
    let root = repo_root();
    let sdk_modules = root.join("sdk").join("node_modules");
    assert!(
        sdk_modules.exists(),
        "run `just sdk-setup` before running flash check tests"
    );

    for extra in [&[][..], &["--os", "windows"][..]] {
        let os_tag = if extra.is_empty() { "host" } else { "windows" };
        let scratch = Scratch::new("pack_plugins_a", &format!("{plugin_name}-{os_tag}"));
        link_dir(&sdk_modules, &scratch.path().join("node_modules"));

        let plugin_dst = scratch.path().join(plugin_name);
        copy_dir_all(&root.join("plugins").join(plugin_name), &plugin_dst);

        let mut cmd = Command::new(cli_bin());
        cmd.arg("check")
            .args(extra)
            .arg(&plugin_dst)
            .env("FLASH_NODE", flash_node());
        let output = must_ok(cmd.output(), "run flash check");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "flash check failed for {plugin_name} ({os_tag}): stdout={stdout} stderr={stderr}"
        );
        assert!(
            stdout.contains("0 errors, 0 warnings"),
            "expected clean check summary for {plugin_name} ({os_tag}): stdout={stdout} stderr={stderr}"
        );
    }
}

fn run_node_test(rel_test: &str) {
    let root = repo_root();
    let output = must_ok(
        Command::new(flash_node())
            .env("FLASH_CLI", cli_bin())
            .arg("--test")
            .arg(root.join(rel_test))
            .output(),
        "run node test",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "node test failed for {rel_test}: stdout={stdout} stderr={stderr}"
    );
}

fn next_line(lines: &mut Lines<BufReader<ChildStdout>>, label: &str) -> String {
    let Some(line_res) = lines.next() else {
        panic!("missing {label}");
    };
    must_ok(line_res, label)
}

fn harness_smoke(plugin_name: &str, settings: Option<Value>, query: &str) -> Value {
    let plugin_dir = repo_root().join("plugins").join(plugin_name);
    let mut cmd = Command::new(cli_bin());
    cmd.arg("harness")
        .arg(&plugin_dir)
        .env("FLASH_NODE", flash_node())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = must_ok(cmd.spawn(), "spawn flash harness");
    let mut stdin = must_ok(child.stdin.take().ok_or("missing stdin"), "piped stdin");
    let stdout = must_ok(child.stdout.take().ok_or("missing stdout"), "piped stdout");
    let mut lines = BufReader::new(stdout).lines();

    let hello_line = next_line(&mut lines, "hello line");
    let hello: Value = must_ok(serde_json::from_str(&hello_line), "parse hello");
    assert_eq!(hello["harness"], 1);

    let mut seq = 1_u64;
    if let Some(values) = settings {
        let req = json!({ "op": "settings", "n": seq, "values": values });
        must_ok(writeln!(stdin, "{req}"), "write settings");
        let reply_line = next_line(&mut lines, "settings reply");
        let reply: Value = must_ok(serde_json::from_str(&reply_line), "parse settings reply");
        assert!(reply.get("failed").is_none(), "settings failed: {reply}");
        seq += 1;
    }

    let query_req = json!({ "op": "query", "n": seq, "text": query });
    must_ok(writeln!(stdin, "{query_req}"), "write query");
    must_ok(stdin.flush(), "flush query");
    let query_line = next_line(&mut lines, "query reply");
    let query_reply: Value = must_ok(serde_json::from_str(&query_line), "parse query reply");
    assert_eq!(
        query_reply["state"], "ready",
        "unexpected state: {query_reply}"
    );
    assert!(
        query_reply.get("failed").is_none(),
        "query failed for {plugin_name}: {query_reply}"
    );

    seq += 1;
    let log_req = json!({ "op": "log", "n": seq });
    must_ok(writeln!(stdin, "{log_req}"), "write log");
    must_ok(stdin.flush(), "flush log");
    let log_line = next_line(&mut lines, "log reply");
    let log_reply: Value = must_ok(serde_json::from_str(&log_line), "parse log reply");
    assert_eq!(
        log_reply["lines"].as_array().map(Vec::len),
        Some(0),
        "expected zero plugin log lines for {plugin_name}: {log_reply}"
    );

    drop(stdin);
    let status = must_ok(child.wait(), "wait child");
    assert!(
        status.success(),
        "harness exited non-zero for {plugin_name}: {status}"
    );
    query_reply
}

#[test]
fn node_check_pdf_tools() {
    assert_check_clean("pdf-tools");
}

#[test]
fn node_check_symbols() {
    assert_check_clean("symbols");
}

#[test]
fn node_unit_pdf_tools() {
    run_node_test("plugins/pdf-tools/test/pdf-tools.unit.test.mts");
}

#[test]
fn node_unit_symbols() {
    run_node_test("plugins/symbols/test/symbols.unit.test.mts");
}

#[test]
fn node_harness_pdf_tools() {
    run_node_test("plugins/pdf-tools/test/pdf-tools.box.test.mts");
}

#[test]
fn node_harness_symbols() {
    run_node_test("plugins/symbols/test/symbols.box.test.mts");
}

#[test]
fn node_harness_smoke_pdf_and_symbols() {
    let pdf = harness_smoke("pdf-tools", None, "merge");
    assert_eq!(pdf["rows"][0]["id"], "pdf-merge");

    let sym = harness_smoke("symbols", None, "->");
    assert_eq!(sym["rows"][0]["id"], "arr-right");
    assert_eq!(sym["rows"][0]["accessory"], "U+2192");
}
