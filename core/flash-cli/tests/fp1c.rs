use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flash_testkit::Scratch;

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
    let scratch = Scratch::new("fp1c", plugin_name);
    let sdk_modules = root.join("sdk").join("node_modules");
    assert!(
        sdk_modules.exists(),
        "run `just sdk-setup` before running flash check tests"
    );
    link_dir(&sdk_modules, &scratch.path().join("node_modules"));

    let plugin_dst = scratch.path().join(plugin_name);
    copy_dir_all(&root.join("plugins").join(plugin_name), &plugin_dst);

    let output = must_ok(
        Command::new(cli_bin())
            .arg("check")
            .arg(&plugin_dst)
            .env("FLASH_NODE", flash_node())
            .output(),
        "run flash check",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "flash check failed for {plugin_name}: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("0 errors, 0 warnings"),
        "expected clean check summary for {plugin_name}: stdout={stdout} stderr={stderr}"
    );
}

fn run_box_suite(rel_test: &str) {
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
        "box test failed for {rel_test}: stdout={stdout} stderr={stderr}"
    );
}

#[test]
fn node_check_web_search() {
    assert_check_clean("web-search");
}

#[test]
fn node_harness_web_search() {
    run_box_suite("plugins/web-search/test/web-search.box.test.mts");
}
