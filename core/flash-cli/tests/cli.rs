//! Integration tests for the `flash` CLI (`check`, `sdk`, `harness`, `--version`, `--help`).
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test helpers fail loudly on setup errors"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flash_pages::markdown::compile_markdown;
use flash_pages::model::{DOC_STYLE_EMPHASIS, DOC_STYLE_LINE_BREAK, DOC_STYLE_LINK, DocBlock};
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

fn copy_plugin_for_tsc(dir: &Path, main_ts: &str, tsconfig: &str) -> PathBuf {
    let plugin_dir = dir.join("plugin");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.json"),
        r#"{
  "id": "you/tsc-test",
  "name": "Tsc Test",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts"
}"#,
    )
    .unwrap();
    fs::write(
        plugin_dir.join("package.json"),
        r##"{ "type": "module", "imports": { "#flash": "./flash/index.d.ts", "#flash/*": "./flash/*.mts" } }"##,
    )
    .unwrap();
    fs::write(plugin_dir.join("tsconfig.json"), tsconfig).unwrap();
    fs::write(plugin_dir.join("main.ts"), main_ts).unwrap();
    let status = Command::new(cli_bin())
        .args(["sdk", plugin_dir.to_str().unwrap()])
        .status()
        .unwrap();
    assert!(status.success());
    plugin_dir
}

#[test]
fn version_help_and_unknown_command() {
    let ver = Command::new(cli_bin()).arg("--version").output().unwrap();
    assert_eq!(ver.status.code(), Some(0));
    let ver_out = String::from_utf8_lossy(&ver.stdout);
    assert!(ver_out.starts_with("flash "), "got: {ver_out}");
    assert!(ver_out.contains("(harness 1)"), "got: {ver_out}");

    let help = Command::new(cli_bin()).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("flash check"));

    let none = Command::new(cli_bin()).output().unwrap();
    assert_eq!(none.status.code(), Some(2));

    let bad = Command::new(cli_bin()).arg("bogus").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn check_missing_folder_and_bad_manifest_and_script_kind() {
    let missing = Command::new(cli_bin())
        .args(["check", "/definitely/nonexistent/flash-folder-xyz"])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));

    let dir = Scratch::new("cli", "bad_manifest");
    fs::write(
        dir.path().join("plugin.json"),
        r#"{
  "id": "you/bad",
  "name": "Bad",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "bad keyword!",
  "exec": { "macos": "run", "windows": "run.exe" }
}"#,
    )
    .unwrap();
    let out = Command::new(cli_bin())
        .args(["check", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout
            .contains("plugin.json:6:3: error manifest/field: keyword: 1-16 letters, digits or -"),
        "got: {stdout}"
    );
    assert!(
        stdout.contains("failed: plugin you/bad, 1 error, 0 warnings"),
        "got: {stdout}"
    );

    // Clean script folder detected automatically.
    let sdir = Scratch::new("cli", "clean_scripts");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = sdir.path().join("hi.sh");
        fs::write(&p, "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Hi\n# @flash.mode compact\necho hi\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    {
        let p = sdir.path().join("hi.cmd");
        fs::write(
            &p,
            "REM @flash.schemaVersion 1\nREM @flash.title Hi\nREM @flash.mode compact\necho hi\n",
        )
        .unwrap();
    }
    let sout = Command::new(cli_bin())
        .args(["check", sdir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(sout.status.code(), Some(0));
    let script_stdout = String::from_utf8_lossy(&sout.stdout);
    assert!(
        script_stdout.contains("ok: scripts scripts/"),
        "got: {script_stdout}"
    );
}

#[test]
fn sdk_writes_six_files_leaves_extras_and_clears_stale_warnings() {
    let dir = Scratch::new("cli", "sdk_write");
    fs::create_dir_all(dir.path().join("flash")).unwrap();
    fs::write(dir.path().join("flash/extra.txt"), "keep me").unwrap();
    fs::write(dir.path().join("flash/index.d.ts"), "stale").unwrap();
    fs::write(
        dir.path().join("plugin.json"),
        r#"{
  "id": "you/sdk",
  "name": "Sdk",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.mjs"
}"#,
    )
    .unwrap();
    fs::write(dir.path().join("main.mjs"), "export {};\n").unwrap();
    fs::write(
        dir.path().join("package.json"),
        r##"{ "imports": { "#flash": "./flash/index.d.ts", "#flash/*": "./flash/*.mts" } }"##,
    )
    .unwrap();

    let before = Command::new(cli_bin())
        .args(["check", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(before.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&before.stdout).contains("sdk/stale"));

    let sdk = Command::new(cli_bin())
        .args(["sdk", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(sdk.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(dir.path().join("flash/extra.txt")).unwrap(),
        "keep me"
    );

    let after = Command::new(cli_bin())
        .args(["check", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(after.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&after.stdout);
    assert!(!stdout.contains("sdk/stale"), "got: {stdout}");
    assert!(
        stdout.contains("ok: plugin you/sdk, 0 errors, 0 warnings"),
        "got: {stdout}"
    );
}

#[test]
fn node_check_type_error_is_one_finding() {
    let dir = Scratch::new("cli", "tsc_type_error");
    link_dir(
        &repo_root().join("sdk/node_modules"),
        &dir.path().join("node_modules"),
    );
    let plugin = copy_plugin_for_tsc(
        dir.path(),
        "const x: string = 123;\nexport default { query() { return []; } };\n",
        r#"{ "compilerOptions": { "noEmit": true, "strict": true, "module": "nodenext", "moduleResolution": "nodenext", "types": [] }, "include": ["main.ts", "flash/*.d.ts"] }"#,
    );
    let out = Command::new(cli_bin())
        .env("FLASH_NODE", flash_node())
        .args(["check", plugin.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("main.ts:1:7: error ts/TS2322:"),
        "got: {stdout}"
    );
}

#[test]
fn node_check_enum_fails_despite_tsconfig() {
    let dir = Scratch::new("cli", "tsc_enum_override");
    link_dir(
        &repo_root().join("sdk/node_modules"),
        &dir.path().join("node_modules"),
    );
    let plugin = copy_plugin_for_tsc(
        dir.path(),
        "enum Bad { A = 1 }\nexport default { query() { return [{ id: String(Bad.A), title: 'x', actions: [] }]; } };\n",
        r#"{ "compilerOptions": { "noEmit": true, "strict": true, "erasableSyntaxOnly": false, "module": "nodenext", "moduleResolution": "nodenext", "types": [] }, "include": ["main.ts", "flash/*.d.ts"] }"#,
    );
    let out = Command::new(cli_bin())
        .env("FLASH_NODE", flash_node())
        .args(["check", plugin.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("error ts/TS"), "got: {stdout}");
}

#[test]
fn node_check_missing_wrong_ts_and_no_node() {
    // Missing typescript
    let dir = Scratch::new("cli", "tsc_missing");
    let plugin = copy_plugin_for_tsc(dir.path(), "export {};\n", "{}");
    let out = Command::new(cli_bin())
        .env("FLASH_NODE", flash_node())
        .args(["check", plugin.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("error ts/missing:"));

    // TypeScript older than 5.8 is rejected with ts/version.
    let dir2 = Scratch::new("cli", "tsc_wrong_ver");
    fs::create_dir_all(dir2.path().join("node_modules/typescript")).unwrap();
    fs::write(
        dir2.path().join("node_modules/typescript/package.json"),
        r#"{ "version": "5.7.0" }"#,
    )
    .unwrap();
    let plugin2 = copy_plugin_for_tsc(dir2.path(), "export {};\n", "{}");
    let out2 = Command::new(cli_bin())
        .env("FLASH_NODE", flash_node())
        .args(["check", plugin2.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out2.stdout).contains("error ts/version:"));

    // No node
    let out3 = Command::new(cli_bin())
        .env("FLASH_NODE", "/definitely/missing/node")
        .args(["check", plugin.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out3.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out3.stdout).contains("error ts/node:"));
}

#[test]
fn node_harness_sdk() {
    let root = repo_root();
    let output = Command::new(flash_node())
        .env("FLASH_CLI", cli_bin())
        .arg("--test")
        .arg(root.join("sdk/test-harness/testing.test.mts"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "node_harness_sdk failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn node_harness_uuid() {
    let root = repo_root();
    let output = Command::new(flash_node())
        .env("FLASH_CLI", cli_bin())
        .arg("--test")
        .arg(root.join("tests/fixtures/plugins/uuid/test/uuid.test.mts"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "node_harness_uuid failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn harness_os_flag_judges_platforms() {
    let dir = Scratch::new("cli", "harness_os_flag");
    let plugin = dir.path().join("win-only");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        r#"{
  "id": "acme/winonly",
  "name": "WinOnly",
  "version": "1.0.0",
  "api": "1.0",
  "platforms": ["windows"],
  "runtime": "node",
  "main": "main.ts"
}"#,
    )
    .unwrap();
    fs::write(
        plugin.join("main.ts"),
        "export default { query() { return []; } };\n",
    )
    .unwrap();

    let denied = Command::new(cli_bin())
        .args(["harness", "--os", "macos", plugin.to_str().unwrap()])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(denied.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("does not support macos"),
        "stderr: {}",
        String::from_utf8_lossy(&denied.stderr)
    );

    let allowed = Command::new(cli_bin())
        .args(["harness", "--os", "windows", plugin.to_str().unwrap()])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        allowed.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    assert!(String::from_utf8_lossy(&allowed.stdout).contains("\"harness\":1"));
}

fn markdown_via_node_and_compile(root: &Path, sample: &str) -> flash_pages::model::Document {
    let script = r#"
import { markdownFromPlainText } from "./sdk/types/helpers.mts";
const md = markdownFromPlainText(process.argv[1]);
process.stdout.write(md);
"#;
    let out = Command::new(flash_node())
        .current_dir(root)
        .args(["--input-type=module", "-e", script, sample])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let md = String::from_utf8(out.stdout).unwrap();
    compile_markdown(&md, None, &[], false, false)
}

fn collect_paragraph_lines(doc: &flash_pages::model::Document) -> Vec<(u32, bool, String)> {
    assert!(
        doc.runs.iter().all(|run| run.block == DocBlock::Paragraph
            && (run.style & (DOC_STYLE_LINK | DOC_STYLE_EMPHASIS)) == 0),
        "unexpected non-paragraph or formatted run: {:?}",
        doc.runs
    );
    // pulldown-cmark emits separate Text events around backslash escapes; reconstruct each line.
    let mut lines: Vec<(u32, bool, String)> = Vec::new();
    for run in &doc.runs {
        let is_break = (run.style & DOC_STYLE_LINE_BREAK) != 0;
        if let Some(last) = lines.last_mut()
            && last.0 == run.block_no
            && !is_break
        {
            last.2.push_str(&run.text);
        } else {
            lines.push((run.block_no, is_break, run.text.clone()));
        }
    }
    lines
}

#[test]
fn node_markdown_from_plain_text_matches_flash_pages() {
    let root = repo_root();
    let sample = "*a* [b](c)\nline 2\n\npara 2 # h\n1. item";
    let doc = markdown_via_node_and_compile(&root, sample);
    let lines = collect_paragraph_lines(&doc);

    assert_eq!(lines.len(), 4, "lines: {lines:?}");
    assert_eq!(lines[0].2, "*a* [b](c)");
    assert!(!lines[0].1);
    assert_eq!(lines[1].0, lines[0].0);
    assert!(lines[1].1);
    assert_eq!(lines[1].2, "line 2");

    assert_ne!(lines[2].0, lines[0].0);
    assert_eq!(lines[2].2, "para 2 # h");
    assert!(!lines[2].1);
    assert_eq!(lines[3].0, lines[2].0);
    assert!(lines[3].1);
    assert_eq!(lines[3].2, "1. item");

    let spaces_lines =
        collect_paragraph_lines(&markdown_via_node_and_compile(&root, "    *hello*"));
    assert_eq!(spaces_lines.len(), 1);
    assert_eq!(spaces_lines[0].2, "\u{00A0}\u{00A0}\u{00A0}\u{00A0}*hello*");

    let tab_lines = collect_paragraph_lines(&markdown_via_node_and_compile(&root, "\t*hello*"));
    assert_eq!(tab_lines.len(), 1);
    assert_eq!(tab_lines[0].2, "\u{00A0}*hello*");

    let trailing_ws_lines =
        collect_paragraph_lines(&markdown_via_node_and_compile(&root, "hello\n   "));
    assert_eq!(trailing_ws_lines.len(), 1);
    assert_eq!(trailing_ws_lines[0].2, "hello");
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

#[test]
fn node_check_first_party_plugins() {
    let root = repo_root();
    let node = flash_node();
    for (idx, (name, extra)) in [
        ("google-translate", &[][..]),
        ("google-translate", &["--os", "windows"][..]),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = Scratch::new("cli", &format!("check_{name}_{idx}"));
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
            "flash check {name} failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stdout.contains("0 errors, 0 warnings"),
            "flash check {name} emitted warnings:\n{stdout}"
        );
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
fn node_harness_google_translate() {
    run_node_box_suite("plugins/google-translate/test/translate.box.test.mts");
}

fn run_net_fixture_probe(
    test_name: &str,
    declared_host: &str,
    main_ts: &str,
    fixture_json: &str,
    checks_js: &str,
) {
    let root = repo_root();
    let dir = Scratch::new("cli", test_name);
    let plugin = dir.path().join("probe");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        format!(
            r#"{{
  "id": "acme/netprobe",
  "name": "NetProbe",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts",
  "permissions": {{
    "network": [{declared_host:?}]
  }}
}}"#
        ),
    )
    .unwrap();
    fs::write(plugin.join("main.ts"), main_ts).unwrap();
    let fixture = dir.path().join("fixture.json");
    fs::write(&fixture, fixture_json).unwrap();

    let script = format!(
        r#"
import assert from "node:assert/strict";
import {{ startPlugin }} from "./sdk/types/testing.mts";
const s = await startPlugin({:?}, {{ netFixture: {:?} }});
try {{
{checks_js}
}} finally {{
  await s.close();
}}
"#,
        plugin.to_str().unwrap(),
        fixture.to_str().unwrap(),
    );
    let out = Command::new(flash_node())
        .current_dir(&root)
        .env("FLASH_CLI", cli_bin())
        .args(["--input-type=module", "-e", &script])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{test_name} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn node_harness_net_fixture_enforces_hosts_and_503() {
    run_net_fixture_probe(
        "harness_net_fixture",
        "api.example.invalid",
        r#"export default {
  async query(text: string) {
    if (text === "ok") {
      const r = await fetch("https://api.example.invalid/v1?q=1");
      return [{ id: "ok", title: `${r.status}:${await r.text()}` }];
    }
    if (text === "miss") {
      const r = await fetch("https://api.example.invalid/unmatched");
      return [{ id: "miss", title: `${r.status}` }];
    }
    try {
      await fetch("https://undeclared.invalid/nope");
      return [{ id: "evil", title: "unexpected" }];
    } catch {
      return [{ id: "evil", title: "denied" }];
    }
  }
};
"#,
        r#"[{"method":"GET","url":"https://api.example.invalid/v1?q=1","status":200,"body":"pong"}]"#,
        r#"
  const ok = await s.query("ok");
  assert.equal(ok.rows[0].title, "200:pong");
  const miss = await s.query("miss");
  assert.equal(miss.rows[0].title, "503");
  const evil = await s.query("evil");
  assert.equal(evil.rows[0].title, "denied");
  const reqs = s.requests();
  assert.equal(reqs.length, 3);
  assert.equal(reqs[0].urlWithoutQuery, "https://api.example.invalid/v1");
  assert.equal(reqs[0].status, 200);
  assert.equal(reqs[0].denied, false);
  assert.equal(reqs[1].status, 503);
  assert.equal(reqs[2].denied, true);
  assert.equal(reqs[2].status, null);
"#,
    );
}

#[test]
fn node_harness_net_fixture_checks_request_headers_hostnames_and_204() {
    run_net_fixture_probe(
        "harness_net_request_204",
        "*.example.invalid",
        r#"export default {
  async query(text: string) {
    if (text === "req-forbidden") {
      try {
        await fetch(new Request("https://api.example.invalid/v1", { headers: { host: "evil.invalid" } }));
        return [{ id: "r", title: "unexpected" }];
      } catch (err) {
        return [{ id: "r", title: String((err as { code?: unknown }).code ?? "err") }];
      }
    }
    if (text === "req-post") {
      const r = await fetch(new Request("https://api.example.invalid/post", { method: "POST", body: "abc" }));
      return [{ id: "r", title: `${r.status}:${await r.text()}` }];
    }
    if (text === "no-content") {
      const r = await fetch("https://api.example.invalid/empty");
      return [{ id: "r", title: `${r.status}:${r.body === null}:${await r.text()}` }];
    }
    if (text === "bad-hosts") {
      const longLabel = "a".repeat(64);
      const urls = [
        "https://-bad.example.invalid/x",
        "https://a..example.invalid/x",
        `https://${longLabel}.example.invalid/x`,
        "https://bad host.example.invalid/x",
        "https://sub.example.invalid/x\u0085",
      ];
      let denied = 0;
      for (const u of urls) {
        try {
          await fetch(u);
        } catch {
          denied += 1;
        }
      }
      return [{ id: "r", title: `denied:${denied}` }];
    }
    return [];
  }
};
"#,
        r#"[
  {"method":"POST","url":"https://api.example.invalid/post","status":200,"body":"ok"},
  {"method":"GET","url":"https://api.example.invalid/empty","status":204}
]"#,
        r#"
  const forb = await s.query("req-forbidden");
  assert.equal(forb.rows[0].title, "DENIED");
  const post = await s.query("req-post");
  assert.equal(post.rows[0].title, "200:ok");
  const empty = await s.query("no-content");
  assert.equal(empty.rows[0].title, "204:true:");
  const bad = await s.query("bad-hosts");
  assert.equal(bad.rows[0].title, "denied:5");

  const reqs = s.requests();
  assert.equal(reqs.length, 8);
  assert.equal(reqs[0].denied, true);
  assert.ok(reqs[0].headerNames.includes("host"));
  assert.equal(reqs[1].method, "POST");
  assert.equal(reqs[1].bodyBytes, 3);
  assert.equal(reqs[2].status, 204);
  for (let i = 3; i < 8; i += 1) {
    assert.equal(reqs[i].denied, true);
  }
"#,
    );
}
