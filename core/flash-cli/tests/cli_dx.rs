//! Integration tests for the M1 developer experience CLI commands:
//! `new`, `dev`, `test`, `run`, `logs`, `doctor`, `build --local`, and `install-cli`.
#![expect(
    clippy::unwrap_used,
    reason = "integration tests unwrap fixture setup and command output"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flash_testkit::Scratch;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flash")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn flash_node() -> String {
    std::env::var("FLASH_NODE").unwrap_or_else(|_| "node".to_owned())
}

#[cfg(unix)]
fn link_dir(src: &Path, dst: &Path) {
    std::os::unix::fs::symlink(src, dst).unwrap();
}

#[cfg(windows)]
fn link_dir(src: &Path, dst: &Path) {
    std::os::windows::fs::symlink_dir(src, dst).unwrap();
}

#[test]
fn new_lists_templates_and_scaffolds_oauth_and_list() {
    let list_out = Command::new(cli_bin())
        .args(["new", "--list-templates"])
        .output()
        .unwrap();
    assert!(list_out.status.success());
    let list_stdout = String::from_utf8_lossy(&list_out.stdout);
    assert!(list_stdout.contains("list"), "{list_stdout}");
    assert!(list_stdout.contains("oauth"), "{list_stdout}");

    let scratch = Scratch::new("cli-dx", "new_oauth");
    let out = Command::new(cli_bin())
        .args([
            "new",
            "My OAuth Demo",
            "--template",
            "oauth",
            "--author",
            "acme",
            "--dir",
            scratch.path().to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let created = scratch.path().join("my-oauth-demo");
    assert!(created.join("plugin.json").is_file());
    assert!(created.join("main.ts").is_file());
    assert!(created.join("flash/index.d.ts").is_file());
    assert!(created.join("test/main.test.mts").is_file());

    // Duplicate folder name fails cleanly.
    let dup = Command::new(cli_bin())
        .args([
            "new",
            "My OAuth Demo",
            "--dir",
            scratch.path().to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(dup.status.code(), Some(1));
}

#[test]
fn logs_reads_newest_file_by_folder_and_id() {
    let scratch = Scratch::new("cli-dx", "logs");
    let data = scratch.path().join("data");
    let log_dir = data.join("logs").join("plugins");
    fs::create_dir_all(&log_dir).unwrap();
    fs::write(
        log_dir.join("acme_demo.2026-12-06.log"),
        "old-line-1\nold-line-2\n",
    )
    .unwrap();
    fs::write(
        log_dir.join("acme_demo.2026-12-07.log"),
        "line-1\nline-2\nline-3\n",
    )
    .unwrap();

    let by_id = Command::new(cli_bin())
        .args([
            "logs",
            "acme/demo",
            "--data-dir",
            data.to_str().unwrap(),
            "-n",
            "2",
        ])
        .output()
        .unwrap();
    assert!(by_id.status.success());
    let stdout = String::from_utf8_lossy(&by_id.stdout);
    assert_eq!(stdout, "line-2\nline-3\n");

    // Also resolves by folder containing plugin.json.
    let plugin = scratch.path().join("plugin");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        r#"{"id":"acme/demo","name":"Demo","version":"1.0.0","api":"1.0","runtime":"node","main":"main.mjs"}"#,
    )
    .unwrap();
    fs::write(
        plugin.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();

    let by_dir = Command::new(cli_bin())
        .args([
            "logs",
            plugin.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(by_dir.status.success());
    assert!(String::from_utf8_lossy(&by_dir.stdout).contains("line-1"));
}

#[test]
fn doctor_reports_checks_and_detects_old_typescript() {
    let scratch = Scratch::new("cli-dx", "doctor");
    let data = scratch.path().join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("config.toml"), "[core]\ndeveloper_mode = true\n").unwrap();
    fs::create_dir_all(scratch.path().join("node_modules/typescript")).unwrap();
    fs::write(
        scratch.path().join("node_modules/typescript/package.json"),
        r#"{ "version": "5.7.0" }"#,
    )
    .unwrap();

    let out = Command::new(cli_bin())
        .env("FLASH_NODE", flash_node())
        .args([
            "doctor",
            "--data-dir",
            data.to_str().unwrap(),
            scratch.path().to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("[ok]   developer_mode: enabled"),
        "{stdout}"
    );
    assert!(
        stdout.contains("[fail] TypeScript: found 5.7.0"),
        "{stdout}"
    );
}

#[test]
fn dev_once_registers_pin_in_config_and_enforces_eight_folder_cap() {
    let scratch = Scratch::new("cli-dx", "dev_once");
    let data = scratch.path().join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(
        data.join("config.toml"),
        "# keep my comment\n[core]\ndeveloper_mode = true\n",
    )
    .unwrap();

    let plugin = scratch.path().join("demo");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        r#"{"id":"acme/demo","name":"Demo","version":"1.0.0","api":"1.0","runtime":"node","main":"main.mjs"}"#,
    )
    .unwrap();
    fs::write(
        plugin.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();

    let out = Command::new(cli_bin())
        .args([
            "dev",
            plugin.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--once",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let cfg = fs::read_to_string(data.join("config.toml")).unwrap();
    assert!(cfg.contains("# keep my comment"), "{cfg}");
    assert!(cfg.contains("blake3:"), "{cfg}");
    assert!(cfg.contains("[plugins.local]"), "{cfg}");
    assert!(cfg.contains("dev = ["), "{cfg}");

    // Running again is idempotent (still 1 entry in dev).
    let again = Command::new(cli_bin())
        .args([
            "dev",
            plugin.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--once",
        ])
        .output()
        .unwrap();
    assert!(again.status.success());
    let cfg2 = fs::read_to_string(data.join("config.toml")).unwrap();
    assert_eq!(cfg, cfg2);

    // 8 existing dev folders blocks adding a 9th.
    let full_data = scratch.path().join("full");
    fs::create_dir_all(&full_data).unwrap();
    let entries: Vec<String> = (0..8).map(|i| format!("\"/tmp/fake-dev-{i}\"")).collect();
    fs::write(
        full_data.join("config.toml"),
        format!("[plugins]\ndev = [{}]\n", entries.join(", ")),
    )
    .unwrap();
    let full_out = Command::new(cli_bin())
        .args([
            "dev",
            plugin.to_str().unwrap(),
            "--data-dir",
            full_data.to_str().unwrap(),
            "--once",
        ])
        .output()
        .unwrap();
    assert_eq!(full_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&full_out.stderr).contains("already has 8 folders"),
        "{}",
        String::from_utf8_lossy(&full_out.stderr)
    );
}

#[test]
fn build_local_creates_clean_output_and_requires_esbuild_for_npm_deps() {
    let scratch = Scratch::new("cli-dx", "build_local");
    let plugin = scratch.path().join("clean");
    fs::create_dir_all(plugin.join("test")).unwrap();
    fs::create_dir_all(plugin.join("node_modules/ignored-pkg")).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        r#"{"id":"acme/clean","name":"Clean","version":"1.0.0","api":"1.0","runtime":"node","main":"main.mjs"}"#,
    )
    .unwrap();
    fs::write(
        plugin.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();
    fs::write(plugin.join("help.md"), "# Help\n").unwrap();
    fs::write(plugin.join("test/unit.test.mts"), "// excluded\n").unwrap();
    fs::write(
        plugin.join("node_modules/ignored-pkg/index.js"),
        "// excluded\n",
    )
    .unwrap();

    let out = Command::new(cli_bin())
        .args(["build", "--local", plugin.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let dist = plugin.join("dist");
    assert!(dist.join("plugin.json").is_file());
    assert!(dist.join("main.mjs").is_file());
    assert!(dist.join("help.md").is_file());
    assert!(!dist.join("node_modules").exists());
    assert!(!dist.join("test").exists());

    // Declaring npm dependencies without esbuild gives a clear error.
    let npm_plugin = scratch.path().join("with_deps");
    fs::create_dir_all(&npm_plugin).unwrap();
    fs::write(
        npm_plugin.join("plugin.json"),
        r#"{"id":"acme/deps","name":"Deps","version":"1.0.0","api":"1.0","runtime":"node","main":"main.mjs"}"#,
    )
    .unwrap();
    fs::write(
        npm_plugin.join("package.json"),
        r#"{"type":"module","dependencies":{"left-pad":"1.0.0"}}"#,
    )
    .unwrap();
    fs::write(
        npm_plugin.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();
    let npm_out = Command::new(cli_bin())
        .args(["build", "--local", npm_plugin.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(npm_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&npm_out.stderr).contains("esbuild"),
        "{}",
        String::from_utf8_lossy(&npm_out.stderr)
    );
}

#[test]
fn install_cli_links_into_explicit_dir_and_respects_force() {
    let scratch = Scratch::new("cli-dx", "install_cli");
    let bin_dir = scratch.path().join("bin");

    let out = Command::new(cli_bin())
        .args(["install-cli", "--dir", bin_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let installed = bin_dir.join(if cfg!(windows) { "flash.exe" } else { "flash" });
    assert!(installed.exists());

    // Replace with a regular file -> fails without --force, succeeds with --force.
    fs::remove_file(&installed).unwrap();
    fs::write(&installed, "not flash").unwrap();
    let refused = Command::new(cli_bin())
        .args(["install-cli", "--dir", bin_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1));

    let forced = Command::new(cli_bin())
        .args(["install-cli", "--dir", bin_dir.to_str().unwrap(), "--force"])
        .output()
        .unwrap();
    assert!(forced.status.success());
}

#[test]
fn node_cli_new_check_run_and_test_end_to_end() {
    let root = repo_root();
    let node = flash_node();
    let scratch = Scratch::new("cli-dx", "e2e_flow");
    link_dir(
        &root.join("sdk/node_modules"),
        &scratch.path().join("node_modules"),
    );

    // 1. Scaffold a new plugin using `flash new`.
    let new_out = Command::new(cli_bin())
        .args([
            "new",
            "End To End",
            "--template",
            "list",
            "--author",
            "acme",
            "--dir",
            scratch.path().to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(new_out.status.success());
    let plugin_dir = scratch.path().join("end-to-end");

    // 2. `flash check` passes with 0 errors, 0 warnings.
    let check_out = Command::new(cli_bin())
        .env("FLASH_NODE", &node)
        .args(["check", plugin_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        check_out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&check_out.stdout),
        String::from_utf8_lossy(&check_out.stderr)
    );
    assert!(String::from_utf8_lossy(&check_out.stdout).contains("0 errors, 0 warnings"));

    // 3. `flash run` queries the plugin in human and JSON modes and runs action 0:0.
    let run_out = Command::new(cli_bin())
        .env("FLASH_NODE", &node)
        .args([
            "run",
            plugin_dir.to_str().unwrap(),
            "docs",
            "--action",
            "0:0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        run_out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&run_out.stdout).unwrap();
    assert_eq!(parsed["query"]["rows"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["query"]["rows"][0]["id"], "docs");
    assert!(parsed["action"]["then"].is_object());

    // 4. `flash test` discovers test/main.test.mts and wires FLASH_CLI automatically.
    let test_out = Command::new(cli_bin())
        .env("FLASH_NODE", &node)
        .args(["test", plugin_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        test_out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
}
