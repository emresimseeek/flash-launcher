//! Integration tests for the store approval worker CLI contract:
//! - A1: `flash check --store --source-only --format json [--previous <file>] <folder>`
//! - A2: `flash build <folder> --out <dir> --format json`
//! - A3: `flash audit --format json <package>`
//! - `flash bundle <folder> --out <file>`

use std::fs;
use std::process::Command;

use flash_testkit::Scratch;
use flash_types::store::Report;

fn flash_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flash")
}

#[test]
fn store_check_build_and_audit_emit_valid_report_json_and_never_exit_usage() {
    let scratch = Scratch::new("store-cli", "selftest-contract");
    let src = scratch.path().join("src");
    let out = scratch.path().join("out");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&out).unwrap();
    fs::write(
        src.join("plugin.json"),
        r#"{
  "id": "flash/selftest",
  "version": "1.0.0",
  "api": "1.0",
  "name": "Toolchain Self-Test",
  "description": "Fixture for store worker self-test contract.",
  "keyword": "selftest",
  "icon": "icon.png",
  "runtime": "typescript",
  "main": "src/index.ts"
}
"#,
    )
    .unwrap();
    fs::write(src.join("src/index.ts"), "export default {};\n").unwrap();

    // Stage A1: check --store --source-only --format json
    let a1 = Command::new(flash_bin())
        .args([
            "check",
            "--store",
            "--source-only",
            "--format",
            "json",
            src.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ne!(
        a1.status.code(),
        Some(2),
        "A1 must never return usage exit 2"
    );
    let _report_a1: Report = serde_json::from_slice(&a1.stdout).unwrap_or_else(|e| {
        panic!(
            "A1 stdout is not valid Report JSON ({e}): {}",
            String::from_utf8_lossy(&a1.stdout)
        )
    });

    // Stage A2: build <src> --out <out> --format json
    let a2 = Command::new(flash_bin())
        .args([
            "build",
            src.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_ne!(
        a2.status.code(),
        Some(2),
        "A2 must never return usage exit 2"
    );
    let _report_a2: Report = serde_json::from_slice(&a2.stdout).unwrap_or_else(|e| {
        panic!(
            "A2 stdout is not valid Report JSON ({e}): {}",
            String::from_utf8_lossy(&a2.stdout)
        )
    });

    // Stage A3: audit --format json <out>
    let a3 = Command::new(flash_bin())
        .args(["audit", "--format", "json", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert_ne!(
        a3.status.code(),
        Some(2),
        "A3 must never return usage exit 2"
    );
    let _report_a3: Report = serde_json::from_slice(&a3.stdout).unwrap_or_else(|e| {
        panic!(
            "A3 stdout is not valid Report JSON ({e}): {}",
            String::from_utf8_lossy(&a3.stdout)
        )
    });
}

#[test]
fn store_check_previous_manifest_enforces_version_bump() {
    let scratch = Scratch::new("store-cli", "previous-manifest");
    let prev = scratch.path().join("previous.json");
    let bundle_file = scratch.path().join("symbols.bundle");
    let symbols_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/symbols");
    fs::write(&prev, r#"{"id":"flash/symbols","version":"9.9.9"}"#).unwrap();

    let out = Command::new(flash_bin())
        .args([
            "check",
            "--store",
            "--source-only",
            "--format",
            "json",
            "--previous",
            prev.to_str().unwrap(),
            symbols_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "compat/version-not-bumped"),
        "expected compat/version-not-bumped, got {:?}",
        report.findings
    );

    // Also verify `flash bundle` encodes plugins/symbols cleanly.
    let bundle_out = Command::new(flash_bin())
        .args([
            "bundle",
            symbols_dir.to_str().unwrap(),
            "--out",
            bundle_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        bundle_out.status.code(),
        Some(0),
        "bundle failed: {}",
        String::from_utf8_lossy(&bundle_out.stderr)
    );
    assert!(bundle_file.is_file());
}
