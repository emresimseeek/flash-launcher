//! Unit tests for the shared plugin and script folder rule set.

use std::fs;
use std::path::Path;

use flash_testkit::Scratch;

use crate::{
    FolderKind, RULES, SCRIPT_HEADER_BYTES, ScriptMode, Severity, Tier, TypeScriptFound, WalkCaps,
    WalkError, check, check_package_imports, check_sdk_copy, check_with_caps, find_typescript,
    parse_script_header, parse_tsc_output, script_folder_slug, should_check_sdk, walk_with_caps,
};

fn write(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, body).unwrap();
}

#[cfg(unix)]
fn make_exec(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn valid_manifest(extra: &str) -> String {
    format!(
        r#"{{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts"{extra}
}}"#
    )
}

#[test]
fn rule_ids_are_the_pinned_append_only_list() {
    let ids: Vec<&str> = RULES.iter().map(|r| r.id).collect();
    assert_eq!(
        ids,
        vec![
            "folder/empty",
            "folder/link-outside",
            "folder/link-dangling",
            "folder/too-large",
            "manifest/size",
            "manifest/json",
            "manifest/field",
            "manifest/api",
            "manifest/path",
            "manifest/unknown-field",
            "script/header",
            "script/argument-without-keyword",
            "script/name",
            "script/too-many",
            "script/not-executable",
            "script/keyword-duplicate",
            "script/other-os",
            "script/unknown-key",
            "sdk/stale",
            "sdk/imports",
            "ts/missing",
            "ts/version",
            "ts/node",
            "ts/TS<code>",
            "box/entry",
            "box/wasm",
            "box/host",
            "box/files",
            "build/jco-missing",
            "build/jco-version",
            "build/import",
            "build/failed",
            "manifest/api-feature",
            "manifest/platforms",
            "manifest/platforms-exec",
            "manifest/platforms-unused",
            "manifest/other-os",
            "manifest/settings-count",
            "manifest/secret-default",
            "manifest/required-default",
            "manifest/placeholder",
            "sdk/env-stale",
            "manifest/menu-icon",
            "manifest/input-value",
            "box/exports",
            "manifest/oauth-shape",
            "manifest/oauth-registration",
            "manifest/oauth-hosts",
            "oauth/api-host",
            "manifest/local-network",
            "manifest/system-permissions",
            "manifest/data-permissions",
            "manifest/commands",
        ]
    );
}

#[test]
fn box_package_rules_and_local_permission_warnings() {
    let dir = Scratch::new("check", "box_ok");
    write(
        &dir.path().join("plugin.json"),
        r#"{"id":"acme/gif","name":"GIF","version":"1.0.0","api":"1.0","permissions":{"network":["api.example.com","*.cdn.example.com"]}}"#,
    );
    std::fs::write(dir.path().join("plugin.wasm"), crate::WASM_COMPONENT_MAGIC).unwrap();
    let ok = check(dir.path(), Tier::Box).unwrap();
    assert_eq!(ok.error_count(), 0, "{:?}", ok.findings);

    let bad = Scratch::new("check", "box_bad");
    write(
        &bad.path().join("plugin.json"),
        r#"{"id":"acme/gif","name":"GIF","version":"1.0.0","api":"1.0","runtime":"node","main":"main.ts","permissions":{"network":["127.0.0.1"],"files":["/tmp"]}}"#,
    );
    let res = check(bad.path(), Tier::Box).unwrap();
    let rules: Vec<&str> = res.findings.iter().map(|f| f.rule.as_str()).collect();
    assert!(rules.contains(&"box/entry"), "{rules:?}");
    assert!(rules.contains(&"box/wasm"), "{rules:?}");
    assert!(rules.contains(&"box/host"), "{rules:?}");
    assert!(rules.contains(&"box/files"), "{rules:?}");
}

#[test]
fn clean_plugin_has_no_findings() {
    let dir = Scratch::new("check", "clean_plugin");
    write(&dir.path().join("plugin.json"), &valid_manifest(""));
    write(&dir.path().join("main.ts"), "export {};\n");
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.kind, FolderKind::Plugin);
    assert_eq!(out.id, "you/demo");
    assert_eq!(out.findings, Vec::new());
    assert_eq!(
        out.summary_line(),
        "ok: plugin you/demo, 0 errors, 0 warnings"
    );
}

#[test]
fn empty_folder_is_folder_empty() {
    let dir = Scratch::new("check", "empty_folder");
    write(&dir.path().join("README.md"), "not a script\n");
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.kind, FolderKind::Empty);
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].rule, "folder/empty");
}

#[test]
fn manifest_size_over_64k_fails() {
    let dir = Scratch::new("check", "manifest_size");
    let big = " ".repeat(64 * 1024 + 10);
    write(&dir.path().join("plugin.json"), &big);
    let out = check(dir.path(), Tier::Install).unwrap();
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].rule, "manifest/size");
    assert_eq!(
        out.findings[0].to_string(),
        "plugin.json: error manifest/size: plugin.json is over 64 KiB"
    );
}

#[test]
fn manifest_syntax_and_eof_errors_carry_line_and_col() {
    let dir = Scratch::new("check", "manifest_syntax");
    write(&dir.path().join("plugin.json"), "{\n  \"id\": \n}");
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].rule, "manifest/json");
    assert_eq!(out.findings[0].line, 3);
    assert_eq!(out.findings[0].col, 1);

    write(&dir.path().join("plugin.json"), "{\"id\": \"you/demo\"");
    let eof = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(eof.findings[0].rule, "manifest/json");
    assert_eq!(eof.findings[0].line, 1);
}

#[test]
fn manifest_shape_errors_use_fixed_message_and_serde_position() {
    let dir = Scratch::new("check", "manifest_shape");
    // Number where keyword expects a string.
    write(
        &dir.path().join("plugin.json"),
        "{\n  \"id\": \"you/demo\",\n  \"name\": \"Demo\",\n  \"version\": \"1.0.0\",\n  \"api\": \"1.0\",\n  \"keyword\": 42\n}",
    );
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].rule, "manifest/field");
    assert_eq!(out.findings[0].line, 6);
    assert_eq!(
        out.findings[0].message,
        "a field is missing or has the wrong type"
    );

    // Missing required field.
    write(
        &dir.path().join("plugin.json"),
        "{\n  \"id\": \"you/demo\"\n}",
    );
    let missing = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(missing.findings.len(), 1);
    assert_eq!(missing.findings[0].rule, "manifest/field");
    assert_eq!(
        missing.findings[0].message,
        "a field is missing or has the wrong type"
    );
}

#[test]
fn manifest_field_positions_for_key_absent_and_settings() {
    let dir = Scratch::new("check", "manifest_positions");
    write(&dir.path().join("main.ts"), "");

    // Bad keyword -> position of "keyword" key.
    write(
        &dir.path().join("plugin.json"),
        &valid_manifest(",\n  \"keyword\": \"bad keyword!\""),
    );
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.findings[0].rule, "manifest/field");
    assert_eq!(out.findings[0].line, 8);
    assert_eq!(out.findings[0].col, 3);
    assert_eq!(
        out.findings[0].to_string(),
        "plugin.json:8:3: error manifest/field: keyword: 1-16 letters, digits or -"
    );

    // Absent main with runtime -> 1:1.
    write(
        &dir.path().join("plugin.json"),
        "{\n  \"id\": \"you/demo\",\n  \"name\": \"Demo\",\n  \"version\": \"1.0.0\",\n  \"api\": \"1.0\",\n  \"runtime\": \"node\"\n}",
    );
    let absent = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(absent.findings[0].rule, "manifest/field");
    assert_eq!(absent.findings[0].line, 1);
    assert_eq!(absent.findings[0].col, 1);

    // Bad settings[2].key -> position of 3rd setting's key.
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts",
  "settings": [
    { "key": "a", "type": "text", "title": "A" },
    { "key": "b", "type": "text", "title": "B" },
    { "key": "a", "type": "text", "title": "Dup" }
  ]
}"#,
    );
    let dup = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(dup.findings[0].rule, "manifest/field");
    assert_eq!(dup.findings[0].line, 11);
    assert_eq!(dup.findings[0].col, 7);
}

#[test]
fn manifest_api_path_and_unknown_field_rules() {
    let dir = Scratch::new("check", "manifest_api_path");
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.0.0",
  "api": "9.0",
  "runtime": "node",
  "main": "main.ts",
  "keywrod": "typo"
}"#,
    );
    let out = check(dir.path(), Tier::Author).unwrap();
    assert!(
        out.findings
            .iter()
            .any(|f| f.rule == "manifest/api" && f.line == 5)
    );
    assert!(
        out.findings
            .iter()
            .any(|f| f.rule == "manifest/unknown-field"
                && f.line == 8
                && f.severity == Severity::Warning)
    );

    let install = check(dir.path(), Tier::Install).unwrap();
    assert!(
        !install
            .findings
            .iter()
            .any(|f| f.rule == "manifest/unknown-field")
    );

    // Missing main file -> manifest/path.
    write(&dir.path().join("plugin.json"), &valid_manifest(""));
    let missing_main = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(missing_main.findings[0].rule, "manifest/path");
    assert_eq!(missing_main.findings[0].line, 7);
}

#[test]
fn rule_scope_for_mjs_and_exec_plugins() {
    let dir = Scratch::new("check", "rule_scope");
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/mjs",
  "name": "Mjs",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.mjs"
}"#,
    );
    write(&dir.path().join("main.mjs"), "export {};\n");
    let out = check(dir.path(), Tier::Author).unwrap();
    let manifest = out.manifest.as_ref().unwrap();
    assert!(!crate::needs_tsc(manifest));
    assert!(!should_check_sdk(dir.path(), manifest));

    // Once flash/ exists, sdk rules apply to mjs.
    fs::create_dir_all(dir.path().join("flash")).unwrap();
    assert!(should_check_sdk(dir.path(), manifest));

    // Exec plugin gets neither ts/* nor sdk/*.
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/exec",
  "name": "Exec",
  "version": "1.0.0",
  "api": "1.0",
  "exec": { "macos": "run", "windows": "run.exe" }
}"#,
    );
    write(&dir.path().join("run"), "");
    write(&dir.path().join("run.exe"), "");
    let exec_out = check(dir.path(), Tier::Author).unwrap();
    let exec_manifest = exec_out.manifest.as_ref().unwrap();
    assert!(!crate::needs_tsc(exec_manifest));
    assert!(!should_check_sdk(dir.path(), exec_manifest));
}

#[test]
fn script_header_prefixes_keys_and_8k_cap() {
    let prefixes = [
        "# @flash.schemaVersion 1\n# @flash.title T\n# @flash.mode compact\n",
        "// @flash.schemaVersion 1\n// @flash.title T\n// @flash.mode silent\n",
        "-- @flash.schemaVersion 1\n-- @flash.title T\n-- @flash.mode compact\n",
        "REM @flash.schemaVersion 1\nREM @flash.title T\nREM @flash.mode compact\n",
        ":: @flash.schemaVersion 1\n:: @flash.title T\n:: @flash.mode silent\n",
    ];
    for text in prefixes {
        let parsed = parse_script_header(text, "s.sh", true).unwrap();
        assert!(
            parsed.findings.is_empty(),
            "unexpected findings for {text}: {:?}",
            parsed.findings
        );
        assert_eq!(parsed.header.unwrap().title, "T");
    }

    // Duplicate key, bad mode, unknown key.
    let bad = "# @flash.schemaVersion 1\n# @flash.title A\n# @flash.title B\n# @flash.mode bogus\n# @flash.extra foo\n";
    let parsed = parse_script_header(bad, "bad.sh", true).unwrap();
    assert!(parsed.header.is_none());
    assert!(
        parsed
            .findings
            .iter()
            .any(|f| f.rule == "script/header" && f.line == 3)
    );
    assert!(
        parsed
            .findings
            .iter()
            .any(|f| f.rule == "script/header" && f.line == 4)
    );
    assert!(
        parsed
            .findings
            .iter()
            .any(|f| f.rule == "script/unknown-key"
                && f.line == 5
                && f.severity == Severity::Warning)
    );

    // argument without keyword.
    let no_kw = "# @flash.schemaVersion 1\n# @flash.title A\n# @flash.mode compact\n# @flash.argument Query\n";
    let parsed = parse_script_header(no_kw, "arg.sh", true).unwrap();
    assert!(
        parsed
            .findings
            .iter()
            .any(|f| f.rule == "script/argument-without-keyword")
    );

    // Key past 8 KiB cap is not read.
    let pad = "a".repeat(SCRIPT_HEADER_BYTES + 16);
    let late = format!(
        "# @flash.schemaVersion 1\n# @flash.title A\n# @flash.mode compact\n# {pad}\n# @flash.keyword late\n"
    );
    let parsed = parse_script_header(&late, "late.sh", true).unwrap();
    assert_eq!(parsed.header.unwrap().keyword, None);

    // Valid with keyword, description, argument.
    let full = "# @flash.schemaVersion 1\n# @flash.title Backup\n# @flash.mode compact\n# @flash.keyword bak\n# @flash.description Back up notes\n# @flash.argument Target\n";
    let parsed = parse_script_header(full, "bak.sh", true).unwrap();
    assert_eq!(parsed.findings, Vec::new());
    let hdr = parsed.header.unwrap();
    assert_eq!(hdr.mode, ScriptMode::Compact);
    assert_eq!(hdr.keyword.as_deref(), Some("bak"));
    assert_eq!(hdr.description.as_deref(), Some("Back up notes"));
    assert_eq!(hdr.argument.as_deref(), Some("Target"));
}

#[test]
fn script_folder_rules_name_duplicate_keyword_and_too_many() {
    let dir = Scratch::new("check", "scripts_rules");
    // Invalid name (space) + duplicate keyword on second file.
    let ext = if cfg!(windows) { "ps1" } else { "sh" };
    let bad_name = dir.path().join(format!("bad name.{ext}"));
    write(
        &bad_name,
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Bad\n# @flash.mode compact\n",
    );
    let a = dir.path().join(format!("a.{ext}"));
    write(
        &a,
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title First\n# @flash.mode compact\n# @flash.keyword dup\n",
    );
    let b = dir.path().join(format!("b.{ext}"));
    write(
        &b,
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Second\n# @flash.mode compact\n# @flash.keyword dup\n",
    );
    #[cfg(unix)]
    {
        make_exec(&bad_name);
        make_exec(&a);
        make_exec(&b);
    }
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.kind, FolderKind::Scripts);
    assert!(
        out.findings
            .iter()
            .any(|f| f.rule == "script/name" && f.path == format!("bad name.{ext}"))
    );
    assert!(
        out.findings
            .iter()
            .any(|f| f.rule == "script/keyword-duplicate" && f.path == format!("b.{ext}"))
    );

    // 65 scripts -> 65th gets script/too-many.
    let many = Scratch::new("check", "scripts_65");
    for i in 0..65 {
        let p = many.path().join(format!("s_{i:02}.sh"));
        write(
            &p,
            "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title S\n# @flash.mode silent\n",
        );
        #[cfg(unix)]
        make_exec(&p);
    }
    let many_out = check(many.path(), Tier::Install).unwrap();
    assert_eq!(
        many_out
            .findings
            .iter()
            .filter(|f| f.rule == "script/too-many")
            .count(),
        1
    );
}

#[test]
fn script_runnability_and_header_checked_before_other_os() {
    let dir = Scratch::new("check", "scripts_os");
    let sh = dir.path().join("hello.sh");
    write(
        &sh,
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Hello\n# @flash.mode compact\n",
    );
    let cmd = dir.path().join("hello.cmd");
    write(
        &cmd,
        "REM @flash.schemaVersion 1\nREM @flash.title Hello\nREM @flash.mode compact\n",
    );
    let broken_other = dir.path().join("broken.cmd");
    write(
        &broken_other,
        "REM @flash.schemaVersion 1\nREM @flash.title Broken\n",
    );

    let out = check(dir.path(), Tier::Author).unwrap();
    // Broken header on the other OS's file still reports script/header on every OS.
    assert!(
        out.findings
            .iter()
            .any(|f| f.rule == "script/header" && f.path == "broken.cmd")
    );

    #[cfg(unix)]
    {
        assert!(
            out.findings
                .iter()
                .any(|f| f.rule == "script/not-executable" && f.path == "hello.sh")
        );
        assert!(out.findings.iter().any(|f| f.rule == "script/other-os"
            && f.path == "hello.cmd"
            && f.severity == Severity::Warning));
        make_exec(&sh);
        let after = check(dir.path(), Tier::Author).unwrap();
        assert!(
            !after
                .findings
                .iter()
                .any(|f| f.rule == "script/not-executable")
        );
        let report = after.scripts.unwrap();
        assert_eq!(report.commands.len(), 1);
        assert_eq!(report.commands[0].file, "hello.sh");
        assert_eq!(report.other_os_count, 1);
    }

    #[cfg(windows)]
    {
        assert!(out.findings.iter().any(|f| f.rule == "script/other-os"
            && f.path == "hello.sh"
            && f.severity == Severity::Warning));
        let report = out.scripts.unwrap();
        assert_eq!(report.commands.len(), 1);
        assert_eq!(report.commands[0].file, "hello.cmd");
        assert_eq!(report.other_os_count, 1);
    }
}

#[test]
fn walk_caps_sort_order_and_links() {
    let dir = Scratch::new("check", "walk_caps");
    write(&dir.path().join("b.txt"), "12345");
    write(&dir.path().join("a.txt"), "123");
    write(&dir.path().join(".git/HEAD"), "ref: refs/heads/main\n");

    let list = walk_with_caps(dir.path(), WalkCaps::default()).unwrap();
    let rels: Vec<&str> = list.iter().map(|e| e.relative.as_str()).collect();
    assert_eq!(rels, vec!["a.txt", "b.txt"]);

    // Exceed file cap.
    assert_eq!(
        walk_with_caps(
            dir.path(),
            WalkCaps {
                max_files: 1,
                max_bytes: 1024
            }
        ),
        Err(WalkError::TooLarge)
    );
    // Exceed byte cap.
    assert_eq!(
        walk_with_caps(
            dir.path(),
            WalkCaps {
                max_files: 10,
                max_bytes: 4
            }
        ),
        Err(WalkError::TooLarge)
    );
    let too_large = check_with_caps(
        dir.path(),
        Tier::Install,
        WalkCaps {
            max_files: 1,
            max_bytes: 1024,
        },
    )
    .unwrap();
    assert!(
        too_large
            .findings
            .iter()
            .any(|f| f.rule == "folder/too-large")
    );
}

#[cfg(unix)]
#[test]
fn walk_refuses_link_outside_and_dangling() {
    use std::os::unix::fs::symlink;
    let outer = Scratch::new("check", "walk_outer");
    write(&outer.path().join("secret.txt"), "hi");

    let dir = Scratch::new("check", "walk_outside");
    symlink(outer.path().join("secret.txt"), dir.path().join("escape")).unwrap();
    assert_eq!(
        walk_with_caps(dir.path(), WalkCaps::default()),
        Err(WalkError::LinkOutside {
            path: "escape".to_owned()
        })
    );

    let dang = Scratch::new("check", "walk_dangling");
    symlink(dang.path().join("nope"), dang.path().join("broken")).unwrap();
    assert_eq!(
        walk_with_caps(dang.path(), WalkCaps::default()),
        Err(WalkError::LinkDangling {
            path: "broken".to_owned()
        })
    );
}

#[test]
fn slug_rules_and_fallback() {
    assert_eq!(script_folder_slug("My Scripts!"), "my-scripts");
    assert_eq!(script_folder_slug("___---!!!"), "scripts");
    assert_eq!(script_folder_slug("a".repeat(50).as_str()).len(), 32);
    assert_eq!(script_folder_slug("Hello  World_2026"), "hello-world-2026");
}

#[test]
fn sdk_and_ts_helpers() {
    let dir = Scratch::new("check", "sdk_ts");
    write(&dir.path().join("flash/index.d.ts"), "old");
    let expected = [("index.d.ts", "new"), ("helpers.mts", "code")];
    let stale = check_sdk_copy(dir.path(), &expected);
    assert_eq!(stale.len(), 2);
    assert!(stale.iter().all(|f| f.rule == "sdk/stale"));

    let missing_imports = check_package_imports(dir.path());
    assert_eq!(missing_imports.len(), 1);
    assert_eq!(missing_imports[0].rule, "sdk/imports");

    write(
        &dir.path().join("package.json"),
        r##"{ "imports": { "#flash": "./flash/index.d.ts", "#flash/*": "./flash/*.mts" } }"##,
    );
    assert_eq!(check_package_imports(dir.path()), Vec::new());

    assert_eq!(find_typescript(dir.path()), TypeScriptFound::Missing);
    write(
        &dir.path().join("node_modules/typescript/package.json"),
        r#"{ "version": "5.7.9" }"#,
    );
    assert_eq!(
        find_typescript(dir.path()),
        TypeScriptFound::WrongVersion("5.7.9".to_owned())
    );
    write(
        &dir.path().join("node_modules/typescript/package.json"),
        r#"{ "version": "5.8.0" }"#,
    );
    assert!(matches!(
        find_typescript(dir.path()),
        TypeScriptFound::Ok(_)
    ));
    write(
        &dir.path().join("node_modules/typescript/package.json"),
        r#"{ "version": "6.0.0-beta.1" }"#,
    );
    assert!(matches!(
        find_typescript(dir.path()),
        TypeScriptFound::Ok(_)
    ));
    assert!(crate::is_supported_typescript_version("7.0.2"));
    assert!(!crate::is_supported_typescript_version("5.7.0"));
    assert!(!crate::is_supported_typescript_version("not-a-version"));

    let tsc_out = "main.ts(12,5): error TS2322: Type 'number' is not assignable to type 'string'.\n  More detail.\n";
    let parsed = parse_tsc_output(tsc_out, Some(2));
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].rule, "ts/TS2322");
    assert_eq!(parsed[0].path, "main.ts");
    assert_eq!(parsed[0].line, 12);
    assert_eq!(parsed[0].col, 5);
    assert!(parsed[0].message.contains("More detail."));
}

#[test]
fn manifest_commands_rule_checks_shape() {
    let dir = Scratch::new("check", "manifest_commands_ok");
    write(&dir.path().join("main.ts"), "export {};\n");
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts",
  "commands": [
    { "id": "search", "title": "Search" }
  ]
}"#,
    );
    let out = check(dir.path(), Tier::Author).unwrap();
    assert_eq!(out.error_count(), 0, "{:?}", out.findings);

    let bad_dir = Scratch::new("check", "manifest_commands_bad");
    write(&bad_dir.path().join("main.ts"), "export {};\n");
    write(
        &bad_dir.path().join("plugin.json"),
        r#"{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts",
  "commands": [
    { "id": "BAD ID!", "title": "Bad" }
  ]
}"#,
    );
    let bad_out = check(bad_dir.path(), Tier::Author).unwrap();
    assert!(
        bad_out
            .findings
            .iter()
            .any(|f| f.rule == "manifest/commands"),
        "{:?}",
        bad_out.findings
    );
}
