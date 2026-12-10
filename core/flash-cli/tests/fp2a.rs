use std::fmt::Display;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

fn next_line(
    lines: &mut std::io::Lines<BufReader<std::process::ChildStdout>>,
    label: &str,
) -> String {
    let Some(line_res) = lines.next() else {
        panic!("missing {label}");
    };
    must_ok(line_res, label)
}

fn query_once_via_cli(
    plugin_dir: &Path,
    fixture: &Path,
    token: &str,
    token_on_refresh: Option<&str>,
    query: &str,
) -> serde_json::Value {
    let mut cmd = Command::new(cli_bin());
    cmd.arg("harness")
        .arg("--token")
        .arg(token)
        .arg("--net-fixture")
        .arg(fixture);
    if let Some(refreshed) = token_on_refresh {
        cmd.arg("--token-on-refresh").arg(refreshed);
    }
    cmd.arg(plugin_dir)
        .env("FLASH_NODE", flash_node())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = must_ok(cmd.spawn(), "spawn flash harness");
    let mut stdin = must_ok(child.stdin.take().ok_or("missing stdin"), "piped stdin");
    let stdout = must_ok(child.stdout.take().ok_or("missing stdout"), "piped stdout");
    let mut lines = BufReader::new(stdout).lines();

    let hello_line = next_line(&mut lines, "hello line");
    let hello: serde_json::Value = must_ok(serde_json::from_str(&hello_line), "parse hello");
    assert_eq!(hello["harness"], 1);

    let req = serde_json::json!({ "op": "query", "n": 2, "text": query });
    must_ok(writeln!(stdin, "{req}"), "write query");
    must_ok(stdin.flush(), "flush query");
    let reply_line = next_line(&mut lines, "query reply");
    drop(stdin);
    let status = must_ok(child.wait(), "wait child");
    assert!(status.success(), "harness exited non-zero: {status}");
    let reply: serde_json::Value = must_ok(serde_json::from_str(&reply_line), "parse query reply");
    assert!(reply.get("error").is_none(), "query error: {reply}");
    reply
}

#[test]
fn node_harness_token_on_refresh_cli_flags() {
    let bad = must_ok(
        Command::new(cli_bin())
            .args(["harness", "--token-on-refresh"])
            .output(),
        "run flash harness missing token-on-refresh value",
    );
    assert_eq!(bad.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("--token-on-refresh"), "stderr={stderr}");

    let root = repo_root();
    let notion_dir = root.join("plugins").join("notion");
    let fixture = notion_dir
        .join("test")
        .join("fixtures")
        .join("notion-oauth.json");

    // Without --token-on-refresh, forced refresh rejects (-32007) and Notion surfaces sign-in prompt.
    let without = query_once_via_cli(
        &notion_dir,
        &fixture,
        "test-token-not-real-notion-stale",
        None,
        "flash",
    );
    assert!(
        without["rows"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["title"] == "Sign in to Notion again")),
        "expected Sign in to Notion again row, got {without}"
    );

    // With --token-on-refresh, forced refresh yields the second token and completes the request.
    let with_refresh = query_once_via_cli(
        &notion_dir,
        &fixture,
        "test-token-not-real-notion-stale",
        Some("test-token-not-real-notion-fresh"),
        "",
    );
    assert_eq!(with_refresh["rows"][0]["title"], "New Page…");
}
