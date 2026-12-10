//! Tests for protocol 1.2 check rules and `flash/env.d.ts` generation.

#![expect(
    clippy::unwrap_used,
    reason = "integration test fails loudly on fixture setup or check errors"
)]

use std::fs;
use std::path::Path;

use flash_plugin_check::{Tier, check_env_dts, check_for_os, generate_env_dts};
use flash_plugin_protocol::manifest::{Manifest, Runtime, Setting, SettingKind};
use flash_plugin_protocol::message::Os;
use flash_testkit::Scratch;
use serde_json::json;

fn write(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, body).unwrap();
}

#[test]
fn platforms_and_other_os_judged_for_both_oses_on_every_machine() {
    let dir = Scratch::new("check", "platforms-os");
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/mac-only",
  "name": "Mac Only",
  "version": "1.0.0",
  "api": "1.0",
  "platforms": ["macos"],
  "runtime": "node",
  "main": "main.ts"
}"#,
    );
    write(&dir.path().join("main.ts"), "export default {};\n");

    let mac = check_for_os(dir.path(), Tier::Install, Some(Os::Macos)).unwrap();
    assert_eq!(mac.error_count(), 0);

    let win = check_for_os(dir.path(), Tier::Install, Some(Os::Windows)).unwrap();
    assert_eq!(win.error_count(), 1);
    assert_eq!(win.findings[0].rule, "manifest/other-os");
    assert_eq!(
        win.findings[0].message,
        "This plugin is made for macOS only."
    );

    let author_no_os = check_for_os(dir.path(), Tier::Author, None).unwrap();
    assert_eq!(author_no_os.error_count(), 0);
}

#[test]
fn setting_rules_report_exact_rule_ids() {
    let dir = Scratch::new("check", "v12-rules");
    write(
        &dir.path().join("plugin.json"),
        r#"{
  "id": "you/old-api",
  "name": "Old API",
  "version": "1.0.0",
  "api": "1.0",
  "platforms": ["macos"],
  "runtime": "node",
  "main": "main.ts",
  "settings": [
    { "key": "tok", "type": "secret", "title": "Token", "default": "bad" },
    { "key": "flag", "type": "toggle", "title": "Flag", "required": true, "default": true, "placeholder": "nope" }
  ]
}"#,
    );
    write(&dir.path().join("main.ts"), "export default {};\n");

    let out = check_for_os(dir.path(), Tier::Author, None).unwrap();
    let rules: Vec<&str> = out.findings.iter().map(|f| f.rule.as_str()).collect();
    assert!(rules.contains(&"manifest/secret-default"), "{rules:?}");
    assert!(rules.contains(&"manifest/required-default"), "{rules:?}");
    assert!(rules.contains(&"manifest/placeholder"), "{rules:?}");
}

#[test]
fn env_dts_generation_is_golden_and_stale_check_detects_drift() {
    let manifest = Manifest {
        id: "you/demo".to_owned(),
        name: "Demo".to_owned(),
        version: "1.0.0".to_owned(),
        description: String::new(),
        author: String::new(),
        api: "1.0".to_owned(),
        platforms: None,
        keyword: None,
        icon: None,
        runtime: Some(Runtime::Node),
        main: Some("main.ts".to_owned()),
        exec: None,
        permissions: None,
        menu_bar: None,
        oauth: None,
        instant: false,
        window: None,
        commands: Vec::new(),
        settings: vec![
            Setting {
                key: "org".to_owned(),
                kind: SettingKind::Text,
                title: "Org".to_owned(),
                default: None,
                choices: None,
                required: false,
                description: None,
                placeholder: None,
            },
            Setting {
                key: "token".to_owned(),
                kind: SettingKind::Secret,
                title: "Token".to_owned(),
                default: None,
                choices: None,
                required: true,
                description: None,
                placeholder: None,
            },
            Setting {
                key: "results".to_owned(),
                kind: SettingKind::Choice,
                title: "Results".to_owned(),
                default: Some(json!("25")),
                choices: Some(vec!["10".to_owned(), "25".to_owned(), "50".to_owned()]),
                required: false,
                description: None,
                placeholder: None,
            },
            Setting {
                key: "max-items".to_owned(),
                kind: SettingKind::Number,
                title: "Max".to_owned(),
                default: None,
                choices: None,
                required: false,
                description: None,
                placeholder: None,
            },
            Setting {
                key: "show_archived".to_owned(),
                kind: SettingKind::Toggle,
                title: "Archived".to_owned(),
                default: None,
                choices: None,
                required: false,
                description: None,
                placeholder: None,
            },
        ],
    };

    let dts = generate_env_dts(&manifest);
    assert_eq!(dts, generate_env_dts(&manifest));
    assert_eq!(
        dts,
        concat!(
            "// Written by `flash sdk` from plugin.json. Do not edit; run `flash sdk` again after changing settings.\n",
            "export interface PluginSettings {\n",
            "  readonly org?: string;\n",
            "  readonly token: string;\n",
            "  readonly results: \"10\" | \"25\" | \"50\";\n",
            "  readonly \"max-items\"?: number;\n",
            "  readonly show_archived?: boolean;\n",
            "}\n",
        )
    );

    let dir = Scratch::new("check", "env-dts-stale");
    write(&dir.path().join("flash/env.d.ts"), &dts);
    assert!(check_env_dts(dir.path(), &manifest).is_none());

    write(&dir.path().join("flash/env.d.ts"), "// outdated\n");
    let finding = check_env_dts(dir.path(), &manifest).unwrap();
    assert_eq!(finding.rule, "sdk/env-stale");
}
