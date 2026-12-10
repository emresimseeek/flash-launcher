//! CLI integration and harness checks for the first-party work plugins.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test helpers fail loudly on setup errors"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flash_pages::markdown::compile_markdown;
use flash_pages::model::{DOC_STYLE_LINK, DOC_STYLE_TASK_DONE, DOC_STYLE_TASK_OPEN, DocBlock};
use flash_testkit::Scratch;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flash")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn flash_node() -> PathBuf {
    if let Some(env_node) = std::env::var_os("FLASH_NODE")
        && !env_node.is_empty()
    {
        return PathBuf::from(env_node);
    }
    flash_plugin_host::discovery::node_on_path(None).expect("Node.js 24.12+ required")
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) {
    let link_s = link.to_string_lossy().replace('/', "\\");
    let target_s = target.to_string_lossy().replace('/', "\\");
    let status = Command::new("cmd.exe")
        .args(["/c", "mklink", "/J", &link_s, &target_s])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_all(&src_path, &dst_path);
        } else {
            fs::copy(&src_path, &dst_path).unwrap();
        }
    }
}

fn run_node_box_suite(rel_test: &str) {
    let root = repo_root();
    let out = Command::new(flash_node())
        .env("FLASH_CLI", cli_bin())
        .arg("--test")
        .arg(root.join(rel_test))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{rel_test} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn node_check_fp1b_plugins() {
    let root = repo_root();
    let node = flash_node();
    for (name, extra) in [("notion", &[][..]), ("notion", &["--os", "windows"][..])] {
        let os_tag = if extra.is_empty() { "host" } else { "windows" };
        let dir = Scratch::new("fp1b", &format!("check_{name}_{os_tag}"));
        link_dir(
            &root.join("sdk/node_modules"),
            &dir.path().join("node_modules"),
        );
        let plugin_dir = dir.path().join(name);
        copy_dir_all(&root.join("plugins").join(name), &plugin_dir);

        let mut cmd = Command::new(cli_bin());
        cmd.env("FLASH_NODE", &node).arg("check");
        cmd.args(extra);
        cmd.arg(&plugin_dir);
        let out = cmd.output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "flash check {name} ({os_tag}) failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stdout.contains("0 errors, 0 warnings"),
            "flash check {name} ({os_tag}) emitted warnings:\n{stdout}"
        );
    }
}

#[test]
fn node_harness_notion() {
    run_node_box_suite("plugins/notion/test/notion.box.test.mts");
}

#[test]
fn node_fp1b_markdown_compiles_with_flash_pages() {
    let root = repo_root();
    let notion_md_module = root.join("plugins/notion/src/markdown.ts");
    let module_specifier = if cfg!(windows) {
        format!(
            "file:///{}",
            notion_md_module.to_string_lossy().replace('\\', "/")
        )
    } else {
        notion_md_module.to_string_lossy().into_owned()
    };
    let script = format!(
        r##"
import {{ commonMarkFromNotion }} from {module_specifier:?};
const sample = [
  "# Release Plan",
  "",
  "See <mention url=\"https://app.notion.com/p/123\">Spec</mention> and <page url=\"https://app.notion.com/p/456\">Roadmap</page>.",
  "",
  "Track in <database url=\"https://app.notion.com/p/789\">Tasks</database> or <unknown url=\"https://app.notion.com/u/1\" alt=\"Embed\"/>.",
  "",
  "<callout icon=\"!\">Review access before rollout</callout>",
  "<toggle>Details inside toggle</toggle>",
  "<image alt=\"Diagram\" url=\"https://cdn.notion.test/a.png\"/>",
  "",
  "```xml",
  "<mention url=\"https://app.notion.com/p/fenced\">Keep fenced</mention>",
  "```",
].join("\n");
process.stdout.write(commonMarkFromNotion(sample));
"##
    );
    let out = Command::new(flash_node())
        .args(["--input-type=module", "-e", &script])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "notion markdown helper failed:\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let converted = String::from_utf8(out.stdout).unwrap();
    let notion_doc = compile_markdown(&converted, None, &[], false, false);
    assert!(
        notion_doc
            .runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_LINK) != 0 && r.target == "https://app.notion.com/p/123")
    );
    assert!(
        notion_doc
            .runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_LINK) != 0 && r.target == "https://app.notion.com/p/456")
    );
    for raw_tag in ["<callout", "<toggle", "<database", "<unknown"] {
        assert!(
            !notion_doc
                .runs
                .iter()
                .any(|r| r.block != DocBlock::Code && r.text.contains(raw_tag)),
            "unexpected raw Notion tag {raw_tag} in rendered runs"
        );
    }

    let gfm_sample =
        "| Check | Status |\n| --- | --- |\n| Unit | Pass |\n\n- [x] Done\n- [ ] Todo\n";
    let github_doc = compile_markdown(gfm_sample, None, &[], false, false);
    assert!(
        github_doc
            .runs
            .iter()
            .any(|r| r.block == DocBlock::TableRow)
    );
    assert!(
        github_doc
            .runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_TASK_DONE) != 0)
    );
    assert!(
        github_doc
            .runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_TASK_OPEN) != 0)
    );
}
