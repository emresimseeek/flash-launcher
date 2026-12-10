//! CLI checks, offline fixture harness, and capability policy tests for `net.transfer` and
//! `plugins/speed-test`.

use std::fmt::Display;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

#[test]
fn node_check_speed_test() {
    let root = repo_root();
    let node = flash_node();
    let dir = Scratch::new("cli", "check_speed_test");
    link_dir(
        &root.join("sdk/node_modules"),
        &dir.path().join("node_modules"),
    );
    let plugin_dir = dir.path().join("speed-test");
    copy_dir_all(&root.join("plugins/speed-test"), &plugin_dir);

    let out_win = must_ok(
        Command::new(cli_bin())
            .env("FLASH_NODE", &node)
            .args(["check", "--os", "windows"])
            .arg(&plugin_dir)
            .output(),
        "run flash check windows",
    );
    let stdout_win = String::from_utf8_lossy(&out_win.stdout);
    let stderr_win = String::from_utf8_lossy(&out_win.stderr);
    assert!(
        out_win.status.success(),
        "flash check speed-test failed:\nstdout:\n{stdout_win}\nstderr:\n{stderr_win}"
    );
    assert!(
        stdout_win.contains("0 errors, 0 warnings"),
        "flash check speed-test emitted warnings:\n{stdout_win}"
    );

    let out_mac = must_ok(
        Command::new(cli_bin())
            .env("FLASH_NODE", &node)
            .args(["check", "--os", "macos"])
            .arg(&plugin_dir)
            .output(),
        "run flash check macos",
    );
    let stdout_mac = String::from_utf8_lossy(&out_mac.stdout);
    let stderr_mac = String::from_utf8_lossy(&out_mac.stderr);
    assert!(
        out_mac.status.success(),
        "flash check speed-test macos failed:\nstdout:\n{stdout_mac}\nstderr:\n{stderr_mac}"
    );
    assert!(
        stdout_mac.contains("0 errors, 0 warnings"),
        "flash check speed-test macos emitted warnings:\n{stdout_mac}"
    );
}

#[test]
fn node_unit_speed_test() {
    let root = repo_root();
    let out = must_ok(
        Command::new(flash_node())
            .arg("--test")
            .arg(root.join("plugins/speed-test/test/speed-test.unit.test.mts"))
            .output(),
        "run speed-test unit suite",
    );
    assert!(
        out.status.success(),
        "speed-test unit suite failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn node_harness_speed_test() {
    let root = repo_root();
    let out = must_ok(
        Command::new(flash_node())
            .env("FLASH_CLI", cli_bin())
            .arg("--test")
            .arg(root.join("plugins/speed-test/test/speed-test.box.test.mts"))
            .output(),
        "run speed-test box suite",
    );
    assert!(
        out.status.success(),
        "speed-test box suite failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn node_harness_denies_transfer_without_measure_permission() {
    let dir = Scratch::new("cli", "transfer_no_measure");
    let plugin_dir = dir.path().join("probe");
    must_ok(fs::create_dir_all(&plugin_dir), "create probe dir");

    must_ok(
        fs::write(
            plugin_dir.join("plugin.json"),
            r#"{
  "id": "test/no-measure",
  "name": "No Measure",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "nomeas",
  "runtime": "node",
  "main": "main.mts",
  "permissions": { "network": ["speed.cloudflare.com"] }
}"#,
        ),
        "write manifest",
    );
    must_ok(
        fs::write(
            plugin_dir.join("main.mts"),
            r#"export default {
  async query(_text, ctx) {
    try {
      await ctx.transfer("https://speed.cloudflare.com/__down?bytes=0", {
        direction: "download",
        bytes: 0,
        maxMs: 1000,
      });
      return [{ id: "unexpected", title: "allowed" }];
    } catch (err) {
      const e = err;
      return [{ id: "denied", title: `${e.code}:${e.numericCode}` }];
    }
  }
};
"#,
        ),
        "write main",
    );

    let fixture_path = dir.path().join("fixture.json");
    must_ok(
        fs::write(
            &fixture_path,
            r#"[{"method":"GET","url":"https://speed.cloudflare.com/__down?bytes=0","status":200,"firstByteMs":5,"totalMs":5}]"#,
        ),
        "write fixture",
    );

    let mut child = must_ok(
        Command::new(cli_bin())
            .env("FLASH_NODE", flash_node())
            .arg("harness")
            .arg(&plugin_dir)
            .arg("--net-fixture")
            .arg(&fixture_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn(),
        "spawn harness",
    );

    let Some(mut stdin) = child.stdin.take() else {
        panic!("missing child stdin");
    };
    let Some(stdout) = child.stdout.take() else {
        panic!("missing child stdout");
    };
    let mut lines = BufReader::new(stdout).lines();

    let Some(hello_line) = must_ok(lines.next().transpose(), "read hello") else {
        panic!("expected hello line");
    };
    let hello: Value = must_ok(serde_json::from_str(&hello_line), "parse hello");
    assert_eq!(hello["harness"], 1);

    let req = json!({ "op": "query", "n": 1, "text": "" });
    must_ok(writeln!(stdin, "{req}"), "send query command");
    must_ok(stdin.flush(), "flush stdin");

    let Some(line) = must_ok(lines.next().transpose(), "read reply") else {
        panic!("expected query reply");
    };
    let reply: Value = must_ok(serde_json::from_str(&line), "parse line");
    assert_eq!(reply["n"], 1);
    assert_eq!(reply["rows"][0]["id"], "denied");
    assert_eq!(reply["rows"][0]["title"], "DENIED:-32001");

    drop(stdin);
    let status = must_ok(child.wait(), "wait harness");
    assert!(status.success(), "harness exit status: {status}");
}
