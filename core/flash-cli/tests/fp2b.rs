//! CLI `flash check` and OAuth harness integration tests for Notion, Linear, and GitHub.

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

fn next_line(lines: &mut Lines<BufReader<ChildStdout>>, label: &str) -> String {
    let Some(line_res) = lines.next() else {
        panic!("missing {label}");
    };
    must_ok(line_res, label)
}

fn harness_query(
    plugin_dir: &Path,
    fixture: &Path,
    token: Option<&str>,
    token_on_refresh: Option<&str>,
    settings: Option<Value>,
    query: &str,
) -> Value {
    let mut cmd = Command::new(cli_bin());
    cmd.arg("harness").arg("--net-fixture").arg(fixture);
    if let Some(tok) = token {
        cmd.arg("--token").arg(tok);
    }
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
    let hello: Value = must_ok(serde_json::from_str(&hello_line), "parse hello");
    assert_eq!(hello["harness"], 1);

    let mut seq = 1_u64;
    if let Some(values) = settings {
        let req = json!({ "op": "settings", "n": seq, "values": values });
        must_ok(writeln!(stdin, "{req}"), "write settings");
        let reply_line = next_line(&mut lines, "settings reply");
        let reply: Value = must_ok(serde_json::from_str(&reply_line), "parse settings reply");
        assert!(reply.get("error").is_none(), "settings error: {reply}");
        seq += 1;
    }

    let query_req = json!({ "op": "query", "n": seq, "text": query });
    must_ok(writeln!(stdin, "{query_req}"), "write query");
    must_ok(stdin.flush(), "flush query");
    let reply_line = next_line(&mut lines, "query reply");
    drop(stdin);

    let status = must_ok(child.wait(), "wait harness child");
    assert!(status.success(), "harness exited non-zero: {status}");
    let reply: Value = must_ok(serde_json::from_str(&reply_line), "parse query reply");
    assert!(reply.get("error").is_none(), "query error: {reply}");
    reply
}

#[test]
fn node_check_fp2b_upgraded_manifests_and_targets() {
    let root = repo_root();
    let node = flash_node();
    let sdk_modules = root.join("sdk").join("node_modules");
    assert!(
        sdk_modules.exists(),
        "run `just sdk-setup` before running flash check tests"
    );

    for (name, extra) in [("notion", &[][..]), ("notion", &["--os", "windows"][..])] {
        let os_tag = if extra.is_empty() { "host" } else { "windows" };
        let scratch = Scratch::new("fp2b", &format!("check_{name}_{os_tag}"));
        link_dir(&sdk_modules, &scratch.path().join("node_modules"));
        let plugin_dst = scratch.path().join(name);
        copy_dir_all(&root.join("plugins").join(name), &plugin_dst);

        let out = must_ok(
            Command::new(cli_bin())
                .arg("check")
                .args(extra)
                .arg(&plugin_dst)
                .env("FLASH_NODE", &node)
                .output(),
            "run flash check",
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "flash check {name} ({os_tag}) failed:\nstdout={stdout}\nstderr={stderr}"
        );
        assert!(
            stdout.contains("0 errors, 0 warnings"),
            "flash check {name} ({os_tag}) expected 0 errors, 0 warnings:\n{stdout}"
        );
    }
}

#[test]
fn node_harness_fp2b_oauth_sign_in_and_refresh() {
    let root = repo_root();
    let cases = [(
        "notion",
        "notion-oauth.json",
        "New Page…",
        Some(("empty", "No pages found")),
    )];

    for (name, fixture_name, first_title, second_row) in cases {
        let plugin_dir = root.join("plugins").join(name);
        let fixture = plugin_dir.join("test").join("fixtures").join(fixture_name);
        let stale = format!("test-token-not-real-{name}-stale");
        let fresh = format!("test-token-not-real-{name}-fresh");
        let reply = harness_query(&plugin_dir, &fixture, Some(&stale), Some(&fresh), None, "");
        assert_eq!(reply["state"], "ready", "plugin={name} reply={reply}");
        assert_eq!(reply["rows"][0]["title"], first_title);
        if let Some((expected_id, expected_title)) = second_row {
            let rows = must_ok(reply["rows"].as_array().ok_or("rows array"), "rows array");
            assert!(
                rows.iter()
                    .any(|row| row["id"] == expected_id && row["title"] == expected_title),
                "expected row `{expected_id}` / `{expected_title}` for {name}, got {rows:?}"
            );
        }
    }
}

#[test]
fn node_harness_fp2b_missing_setup_and_pasted_fallback() {
    let root = repo_root();
    let cases = [(
        "notion",
        "notion-oauth.json",
        "Sign in to Notion",
        "Sign in to Notion again",
        "Or paste a token in settings",
        "New Page…",
    )];

    for (name, fixture_name, sign_in_title, sign_in_again_title, detail, fallback_title) in cases {
        let plugin_dir = root.join("plugins").join(name);
        let fixture = plugin_dir.join("test").join("fixtures").join(fixture_name);

        // Neither OAuth nor pasted token: ready state with single setup row and 0 requests.
        let none_reply = harness_query(&plugin_dir, &fixture, None, None, None, "flash");
        assert_eq!(none_reply["state"], "ready");
        assert_eq!(
            none_reply["rows"],
            json!([{
                "id": "error",
                "title": sign_in_title,
                "subtitle": detail,
                "actions": [{ "kind": "openSettings", "title": "Open Settings" }],
            }])
        );

        // Stale OAuth token without refresh or pasted fallback: surfaces sign-in-again row.
        let expired_reply = harness_query(
            &plugin_dir,
            &fixture,
            Some("test-token-not-real-expired"),
            None,
            None,
            "",
        );
        let expired_rows = must_ok(
            expired_reply["rows"].as_array().ok_or("expired rows"),
            "expired rows",
        );
        assert!(
            expired_rows
                .iter()
                .any(|row| row["title"] == sign_in_again_title),
            "expected `{sign_in_again_title}` for {name}, got {expired_rows:?}"
        );

        // Stale OAuth token without refresh + pasted token setting: falls back to pasted token.
        let fallback_reply = harness_query(
            &plugin_dir,
            &fixture,
            Some("test-token-not-real-expired"),
            None,
            Some(json!({ "token": "test-token-not-real-pasted" })),
            "",
        );
        let fallback_rows = must_ok(
            fallback_reply["rows"].as_array().ok_or("fallback rows"),
            "fallback rows",
        );
        assert!(
            !fallback_rows.iter().any(|row| row["id"] == "error"),
            "unexpected error row on fallback for {name}: {fallback_rows:?}"
        );
        assert!(
            fallback_rows
                .iter()
                .any(|row| row["title"] == fallback_title),
            "expected fallback row `{fallback_title}` for {name}, got {fallback_rows:?}"
        );
    }
}
