//! Unit tests for plugin settings, secrets redaction, review/approve trust flow, and git installs.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use flash_plugin_host::{ChainGitDiscovery, RunStop};
use flash_plugin_protocol::manifest::{Manifest, Permissions, Runtime, Setting, SettingKind};
use flash_plugin_protocol::message::Os;
use flash_testkit::Scratch;
use serde_json::json;

use crate::abi::{
    PLUGIN_SETTING_FLAG_MISSING, PLUGIN_SETTING_FLAG_REQUIRED, PLUGIN_SETTING_FLAG_SECRET_PROVIDED,
    PLUGIN_SETTING_FLAG_STORED, PLUGIN_SETTING_FLAG_STORED_INVALID, PluginState, REVIEW_FLAG_ADDED,
    REVIEW_FLAG_CHANGED, REVIEW_FLAG_REMOVED, ReviewPart,
};
use crate::error::ErrorKind;
use crate::plugins::external::approval::{
    APPROVAL_FORMAT, ApprovalRecord, read_approval, write_approval,
};
use crate::plugins::external::config::{PluginsConfig, folder_key};
use crate::plugins::external::git::{
    GitFetchConfig, GitFetchOutcome, clone_argv, fetch_repository, is_flash_git_folder,
    is_valid_commit, ls_remote_argv, resolve_git, rev_parse_argv, swap_git_folder,
    validate_git_url,
};
use crate::plugins::external::installed::{EvalContext, build_entries};
use crate::plugins::external::review::{ReviewMode, review_folder};
use crate::plugins::external::secrets::SecretsStore;
use crate::plugins::external::settings::evaluate_plugin_settings;
use crate::plugins::external::test_support::{Call, fixture, path_str};
use crate::settings::{Table, Value as TomlValue};

fn write(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, body).unwrap();
}

fn sample_manifest() -> Manifest {
    Manifest {
        id: "you/demo".to_owned(),
        name: "Demo".to_owned(),
        version: "1.0.0".to_owned(),
        description: "Demo plugin".to_owned(),
        author: "You".to_owned(),
        api: "1.0".to_owned(),
        platforms: None,
        keyword: Some("dm".to_owned()),
        icon: None,
        runtime: Some(Runtime::Node),
        main: Some("main.mjs".to_owned()),
        exec: None,
        menu_bar: None,
        oauth: None,
        instant: false,
        window: None,
        commands: Vec::new(),
        permissions: Some(Permissions {
            network: vec!["api.example.com".to_owned()],
            local_network: None,
            system: Vec::new(),
            data: Vec::new(),
            files: vec!["~/Documents".to_owned()],
            input: Vec::new(),
            measure: false,
        }),
        settings: vec![
            Setting {
                key: "org".to_owned(),
                kind: SettingKind::Text,
                title: "Organisation".to_owned(),
                default: None,
                choices: None,
                required: true,
                description: Some("GitHub org".to_owned()),
                placeholder: Some("rust-lang".to_owned()),
            },
            Setting {
                key: "token".to_owned(),
                kind: SettingKind::Secret,
                title: "API Token".to_owned(),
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
        ],
    }
}

#[test]
fn settings_evaluation_handles_stored_invalid_secrets_and_debug_redaction() {
    let manifest = sample_manifest();
    let mut stored = Table::new();
    stored.insert("org".to_owned(), TomlValue::String("rust-lang".to_owned()));
    stored.insert(
        "token".to_owned(),
        TomlValue::String("plain-in-toml-must-be-ignored".to_owned()),
    );
    stored.insert("results".to_owned(), TomlValue::String("999".to_owned()));
    stored.insert("undeclared".to_owned(), TomlValue::Boolean(true));

    let mut secrets = SecretsStore::default();
    let eval_before = evaluate_plugin_settings(&manifest, Some(&stored), None, true);
    assert_eq!(eval_before.first_missing_title, None);
    assert_eq!(
        eval_before.records[0].flags,
        PLUGIN_SETTING_FLAG_REQUIRED | PLUGIN_SETTING_FLAG_STORED
    );
    assert_eq!(
        eval_before.records[1].flags,
        PLUGIN_SETTING_FLAG_REQUIRED | PLUGIN_SETTING_FLAG_STORED_INVALID
    );
    assert_eq!(eval_before.records[1].value, "");
    assert_eq!(
        eval_before.records[2].flags,
        PLUGIN_SETTING_FLAG_STORED_INVALID
    );
    assert_eq!(eval_before.records[2].value, "\"25\"");

    // Empty secret answer turns required secret MISSING.
    assert!(secrets.provide("you/demo", "token", None, &["token"]));
    let eval_empty = evaluate_plugin_settings(
        &manifest,
        Some(&stored),
        secrets.view("you/demo").as_ref(),
        true,
    );
    assert_eq!(eval_empty.first_missing_title.as_deref(), Some("API Token"));
    assert_ne!(eval_empty.records[1].flags & PLUGIN_SETTING_FLAG_MISSING, 0);

    // Providing a real secret clears MISSING, sets SECRET_PROVIDED, and redacts Debug.
    let secret_val = "ghp_super_secret_token_9999".to_owned();
    assert!(secrets.provide("you/demo", "token", Some(secret_val.clone()), &["token"]));
    let eval_ok = evaluate_plugin_settings(
        &manifest,
        Some(&stored),
        secrets.view("you/demo").as_ref(),
        true,
    );
    assert_eq!(eval_ok.first_missing_title, None);
    assert_ne!(
        eval_ok.records[1].flags & PLUGIN_SETTING_FLAG_SECRET_PROVIDED,
        0
    );
    assert_eq!(eval_ok.records[1].value, "");
    assert_eq!(eval_ok.effective.map.get("token"), Some(&json!(secret_val)));
    let dbg = format!("{:?} {:?}", eval_ok.effective, secrets);
    assert!(!dbg.contains("ghp_super_secret_token_9999"), "{dbg}");
    assert!(dbg.contains("***"), "{dbg}");
}

#[test]
fn other_os_state_judged_for_both_oses_on_every_machine() {
    let mut m = sample_manifest();
    m.platforms = Some(vec!["windows".to_owned()]);
    let mut manifests = std::collections::HashMap::new();
    let folder = if cfg!(windows) {
        r"C:\plugins\winonly"
    } else {
        "/plugins/winonly"
    };
    manifests.insert(
        crate::plugins::external::config::folder_key(folder),
        Ok(Arc::new(m)),
    );
    let config = PluginsConfig {
        local: vec![(folder.to_owned(), "blake3:0".to_owned())],
        ..PluginsConfig::default()
    };
    let stored = BTreeMap::new();
    let secrets = SecretsStore::default();
    let mac_eval = EvalContext {
        stored_settings: &stored,
        secrets: &secrets,
        secrets_enabled: false,
        data_root: None,
        os: Os::Macos,
        ..EvalContext::default()
    };
    let (entries_mac, _) = build_entries(
        &config,
        &manifests,
        &std::collections::HashMap::new(),
        &std::collections::HashSet::new(),
        &[],
        &mac_eval,
        |id, _| Arc::new(crate::plugins::external::rows::RowsSlot::new(id)),
    );
    assert_eq!(entries_mac[0].state, PluginState::OtherOs);
    assert_eq!(
        entries_mac[0].detail,
        "This plugin is made for Windows only."
    );
    assert!(!entries_mac[0].has_entry_row());
}

#[test]
fn review_diff_flags_added_removed_and_changed_rights() {
    let dir = Scratch::new("core-ext", "review-diff");
    let v1_json = r#"{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "dm",
  "runtime": "node",
  "main": "main.mjs",
  "permissions": { "network": ["a.example.com"], "files": ["~/old"] },
  "settings": [
    { "key": "org", "type": "text", "title": "Org", "required": false },
    { "key": "old", "type": "toggle", "title": "Old" }
  ]
}"#;
    let v2_json = r#"{
  "id": "you/demo",
  "name": "Demo",
  "version": "1.1.0",
  "api": "1.0",
  "keyword": "dm2",
  "runtime": "node",
  "main": "main.mjs",
  "permissions": { "network": ["a.example.com", "b.example.com"], "files": [] },
  "settings": [
    { "key": "org", "type": "text", "title": "Org", "required": true },
    { "key": "tok", "type": "secret", "title": "Token", "required": true }
  ]
}"#;
    write(&dir.path().join("plugin.json"), v2_json);
    write(
        &dir.path().join("main.mjs"),
        "export default { query() { return []; } };\n",
    );

    let prior = ApprovalRecord {
        format: APPROVAL_FORMAT,
        hash: "blake3:".to_owned() + &"0".repeat(64),
        kind: "local".to_owned(),
        manifest: v1_json.to_owned(),
        scripts: Vec::new(),
        source: None,
    };

    let outcome = review_folder(
        dir.path(),
        Os::Macos,
        Some(&prior),
        None,
        ReviewMode::ApproveChanges,
    )
    .unwrap();

    assert!(outcome.parts.iter().any(|p| p.part == ReviewPart::Keyword
        && p.flags == REVIEW_FLAG_CHANGED
        && p.text.contains("(changed)")));
    assert!(outcome.parts.iter().any(|p| p.part == ReviewPart::Network
        && p.flags == REVIEW_FLAG_ADDED
        && p.text == "b.example.com (added)"));
    assert!(outcome.parts.iter().any(|p| p.part == ReviewPart::Folder
        && p.flags == REVIEW_FLAG_REMOVED
        && p.text == "~/old (removed)"));
    assert!(outcome.parts.iter().any(|p| p.part == ReviewPart::Setting
        && p.flags == REVIEW_FLAG_CHANGED
        && p.text.contains("Org")));
    assert!(outcome.parts.iter().any(|p| p.part == ReviewPart::Setting
        && p.flags == REVIEW_FLAG_ADDED
        && p.text.contains("Token")));
    assert!(outcome.parts.iter().any(|p| p.part == ReviewPart::Setting
        && p.flags == REVIEW_FLAG_REMOVED
        && p.text.contains("Old")));

    // Approval record round-trip on disk.
    let data = Scratch::new("core-ext", "approval-rt");
    write_approval(data.path(), "you/demo", &outcome.approval_record).unwrap();
    let loaded = read_approval(data.path(), "you/demo").unwrap();
    assert_eq!(loaded, outcome.approval_record);
}

#[test]
fn review_emits_measure_part_and_added_removed_flags() {
    let dir = Scratch::new("core-ext", "review-measure");
    let with_measure = r#"{
  "id": "you/speed",
  "name": "Speed",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "sp",
  "runtime": "node",
  "main": "main.mjs",
  "permissions": { "network": ["speed.example"], "measure": true }
}"#;
    let without_measure = r#"{
  "id": "you/speed",
  "name": "Speed",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "sp",
  "runtime": "node",
  "main": "main.mjs",
  "permissions": { "network": ["speed.example"] }
}"#;
    write(&dir.path().join("plugin.json"), with_measure);
    write(&dir.path().join("main.mjs"), "export default {};\n");

    let initial = review_folder(dir.path(), Os::Windows, None, None, ReviewMode::Install).unwrap();
    let item = initial
        .parts
        .iter()
        .find(|p| p.part == ReviewPart::Measure)
        .unwrap();
    assert_eq!(item.label, "Measures");
    assert_eq!(item.text, "Your internet speed, using data on your plan");
    assert_eq!(item.flags, 0);

    let prior_without = ApprovalRecord {
        format: APPROVAL_FORMAT,
        hash: "blake3:".to_owned() + &"0".repeat(64),
        kind: "local".to_owned(),
        manifest: without_measure.to_owned(),
        scripts: Vec::new(),
        source: None,
    };
    let added = review_folder(
        dir.path(),
        Os::Windows,
        Some(&prior_without),
        None,
        ReviewMode::ApproveChanges,
    )
    .unwrap();
    let added_item = added
        .parts
        .iter()
        .find(|p| p.part == ReviewPart::Measure)
        .unwrap();
    assert_eq!(added_item.flags, REVIEW_FLAG_ADDED);
    assert!(added_item.text.contains("(added)"));

    write(&dir.path().join("plugin.json"), without_measure);
    let prior_with = ApprovalRecord {
        manifest: with_measure.to_owned(),
        ..prior_without
    };
    let removed = review_folder(
        dir.path(),
        Os::Windows,
        Some(&prior_with),
        None,
        ReviewMode::ApproveChanges,
    )
    .unwrap();
    let removed_item = removed
        .parts
        .iter()
        .find(|p| p.part == ReviewPart::Measure)
        .unwrap();
    assert_eq!(removed_item.flags, REVIEW_FLAG_REMOVED);
    assert!(removed_item.text.contains("(removed)"));
}

#[test]
fn review_emits_local_network_warnings_and_added_removed_flags() {
    let dir = Scratch::new("core-ext", "review-local-net");
    let with_local = r#"{
  "id": "you/ollama",
  "name": "Ollama",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "ol",
  "runtime": "node",
  "main": "main.mjs",
  "permissions": {
    "localNetwork": {
      "loopback": ["127.0.0.1:11434"],
      "lan": ["192.168.1.50:8123"]
    }
  }
}"#;
    let without_local = r#"{
  "id": "you/ollama",
  "name": "Ollama",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "ol",
  "runtime": "node",
  "main": "main.mjs"
}"#;
    write(&dir.path().join("plugin.json"), with_local);
    write(&dir.path().join("main.mjs"), "export default {};\n");

    let initial = review_folder(dir.path(), Os::Macos, None, None, ReviewMode::Install).unwrap();
    let lb = initial
        .parts
        .iter()
        .find(|p| p.label == "Local network (this device)")
        .unwrap();
    assert_eq!(lb.part, ReviewPart::Network);
    assert_eq!(lb.text, "127.0.0.1:11434");
    assert_eq!(lb.flags, crate::abi::REVIEW_FLAG_WARNING);

    let lan = initial
        .parts
        .iter()
        .find(|p| p.label == "Local network (LAN)")
        .unwrap();
    assert_eq!(lan.part, ReviewPart::Network);
    assert_eq!(lan.text, "192.168.1.50:8123");
    assert_eq!(lan.flags, crate::abi::REVIEW_FLAG_WARNING);

    let prior_without = ApprovalRecord {
        format: APPROVAL_FORMAT,
        hash: "blake3:".to_owned() + &"0".repeat(64),
        kind: "local".to_owned(),
        manifest: without_local.to_owned(),
        scripts: Vec::new(),
        source: None,
    };
    let added = review_folder(
        dir.path(),
        Os::Macos,
        Some(&prior_without),
        None,
        ReviewMode::ApproveChanges,
    )
    .unwrap();
    let added_lan = added
        .parts
        .iter()
        .find(|p| p.label == "Local network (LAN)")
        .unwrap();
    assert_eq!(
        added_lan.flags,
        crate::abi::REVIEW_FLAG_WARNING | REVIEW_FLAG_ADDED
    );
    assert!(added_lan.text.contains("(added)"));

    write(&dir.path().join("plugin.json"), without_local);
    let prior_with = ApprovalRecord {
        manifest: with_local.to_owned(),
        ..prior_without
    };
    let removed = review_folder(
        dir.path(),
        Os::Macos,
        Some(&prior_with),
        None,
        ReviewMode::ApproveChanges,
    )
    .unwrap();
    let removed_lb = removed
        .parts
        .iter()
        .find(|p| p.label == "Local network (this device)")
        .unwrap();
    assert_eq!(removed_lb.flags, REVIEW_FLAG_REMOVED);
    assert!(removed_lb.text.contains("(removed)"));
}

#[test]
fn git_url_rule_and_hardened_argv_are_pinned() {
    for good in [
        "https://github.com/owner/repo",
        "https://github.com/owner/repo.git",
        "https://example.com:8443/org/plugin",
        "https://127.0.0.1:8443/org/plugin",
        "https://[::1]:8443/org/plugin",
    ] {
        assert!(validate_git_url(good).is_ok(), "should pass: {good}");
    }
    let too_long = format!("https://example.com/{}", "a".repeat(2040));
    for bad in [
        "http://github.com/o/r",
        "ssh://git@github.com/o/r",
        "git@github.com:o/r",
        "git://github.com/o/r",
        "file:///tmp/r",
        "/tmp/r",
        "ext::sh -c x",
        "-uhack",
        "https://u:p@github.com/o/r",
        "https://github.com/o/r?a=1",
        "https://github.com/o/r#frag",
        "https://github.com/o/r with space",
        "https://github.com/o/r\r",
        "https://github.com/o/r\n",
        "https://github.com/o\\r",
        "https://ü.example.com/o/r",
        "https://github.com/",
        "https://github.com",
        &too_long,
    ] {
        assert!(validate_git_url(bad).is_err(), "should fail: {bad}");
    }

    let hooks = Path::new("/data/plugins/git/no-hooks");
    let staging = Path::new("/data/plugins/git/staging/0123456789abcdef");
    let args = clone_argv(hooks, "https://github.com/o/r", staging, false);
    let strings: Vec<String> = args
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        strings,
        vec![
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "submodule.recurse=false",
            "-c",
            "core.symlinks=false",
            "-c",
            "core.hooksPath=/data/plugins/git/no-hooks",
            "clone",
            "--depth",
            "1",
            "--no-tags",
            "--quiet",
            "--",
            "https://github.com/o/r",
            "/data/plugins/git/staging/0123456789abcdef",
        ]
    );

    let ls = ls_remote_argv("https://github.com/o/r", false);
    assert_eq!(
        ls.iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        vec![
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "ls-remote",
            "https://github.com/o/r",
            "HEAD",
        ]
    );

    let rev = rev_parse_argv(staging);
    assert_eq!(
        rev.iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        vec![
            "-C",
            "/data/plugins/git/staging/0123456789abcdef",
            "rev-parse",
            "--verify",
            "HEAD",
        ]
    );
}

#[test]
fn git_swap_rolls_back_previous_folder_on_rename_failure() {
    let dir = Scratch::new("core-ext", "git-rollback");
    let dest = dir.path().join("plugins").join("git").join("you_demo");
    let staging = dir
        .path()
        .join("plugins")
        .join("git")
        .join("staging")
        .join("abcd");
    write(&dest.join("marker.txt"), "old");
    write(&staging.join("marker.txt"), "new");

    let err = swap_git_folder(dir.path(), "you/demo", &staging, |from, to| {
        if from == staging {
            Err(std::io::Error::other("injected failure"))
        } else {
            fs::rename(from, to)
        }
    });
    assert!(err.is_err());
    assert_eq!(fs::read_to_string(dest.join("marker.txt")).unwrap(), "old");
}

#[test]
fn proc_git_clones_local_bare_repo_offline_and_flattens_symlinks() {
    let git_bin = resolve_git(&ChainGitDiscovery::default())
        .expect("git >= 2.12.0 must be installed on the gate machine");
    let scratch = Scratch::new("core-ext", "proc-git-clone");
    let work = scratch.path().join("work");
    let bare = scratch.path().join("bare.git");
    let data = scratch.path().join("data");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&data).unwrap();

    let null_dev = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let run_git = |cwd: &Path, args: &[&str]| {
        let out = Command::new(&git_bin)
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", null_dev)
            .env("GIT_CONFIG_SYSTEM", null_dev)
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };

    run_git(scratch.path(), &["init", "--bare", bare.to_str().unwrap()]);
    run_git(&work, &["init"]);
    write(
        &work.join("plugin.json"),
        r#"{"id":"you/gitdemo","name":"Git Demo","version":"1.0.0","api":"1.0","runtime":"node","main":"main.mjs"}"#,
    );
    write(
        &work.join("main.mjs"),
        "export default { query() { return []; } };\n",
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink("main.mjs", work.join("link.txt")).unwrap();
    run_git(&work, &["add", "."]);
    run_git(&work, &["commit", "-m", "initial"]);
    let head_commit = run_git(&work, &["rev-parse", "HEAD"]);
    assert!(is_valid_commit(&head_commit));
    run_git(
        &work,
        &["push", bare.to_str().unwrap(), "HEAD:refs/heads/main"],
    );
    run_git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"]);

    let url = format!("file://{}", bare.to_string_lossy().replace('\\', "/"));
    let stop = Arc::new(RunStop::new());
    let cfg = GitFetchConfig {
        extra_env: vec![
            (
                OsString::from("GIT_CONFIG_GLOBAL"),
                OsString::from(null_dev),
            ),
            (
                OsString::from("GIT_CONFIG_SYSTEM"),
                OsString::from(null_dev),
            ),
        ],
        allow_file_protocol: true,
        ..GitFetchConfig::default()
    };

    let outcome = fetch_repository(&data, &git_bin, &url, None, &stop, &cfg).unwrap();
    let GitFetchOutcome::Staged { folder, commit, .. } = outcome else {
        panic!("expected staged clone");
    };
    assert_eq!(commit, head_commit);
    assert!(folder.join("plugin.json").is_file());
    #[cfg(unix)]
    {
        let meta = fs::symlink_metadata(folder.join("link.txt")).unwrap();
        assert!(
            !meta.file_type().is_symlink(),
            "core.symlinks=false must write plain file"
        );
    }

    // Re-fetching with the same commit reports UpToDate without creating a second clone.
    let up_to_date =
        fetch_repository(&data, &git_bin, &url, Some(&head_commit), &stop, &cfg).unwrap();
    assert_eq!(up_to_date, GitFetchOutcome::UpToDate);
}

#[test]
fn evaluated_settings_debug_redacts_secret_values() {
    let manifest = sample_manifest();
    let mut secrets = SecretsStore::default();
    let secret = "top-secret-token-never-log-9911";
    secrets.provide("you/demo", "token", Some(secret.to_owned()), &["token"]);
    let view = secrets.view("you/demo");
    let eval = evaluate_plugin_settings(&manifest, None, view.as_ref(), true);
    let debug = format!("{eval:?}");
    assert!(
        !debug.contains(secret),
        "EvaluatedSettings Debug leaked secret value: {debug}"
    );
    assert!(
        debug.contains("[1 redacted: ***]"),
        "expected redaction marker in Debug output: {debug}"
    );
}

#[test]
fn is_flash_git_folder_rejects_traversal_and_reserved_dirs() {
    let data = Path::new("/tmp/flash-data");
    let git = data.join("plugins").join("git");
    assert!(is_flash_git_folder(data, &git.join("demo_echo")));
    assert!(!is_flash_git_folder(data, &git));
    assert!(!is_flash_git_folder(data, &git.join("staging")));
    assert!(!is_flash_git_folder(data, &git.join("no-hooks")));
    assert!(!is_flash_git_folder(
        data,
        &git.join("demo_echo").join("nested")
    ));
    assert!(!is_flash_git_folder(
        data,
        &git.join("demo_echo").join("..").join("other")
    ));
    assert!(!is_flash_git_folder(
        data,
        &git.join("..").join("data").join("demo_echo")
    ));
    assert!(!is_flash_git_folder(data, Path::new("/tmp/outside")));
}

#[test]
fn removing_running_git_plugin_deletes_git_folder_only_after_reap() {
    let f = fixture("git-reap-delete");
    let git_folder = f.data.path().join("plugins").join("git").join("me_gitrun");
    write(
        &git_folder.join("plugin.json"),
        r#"{"id":"me/gitrun","name":"Git Run","version":"1.0.0","api":"1.0","keyword":"gr","runtime":"node","main":"main.mjs"}"#,
    );
    write(
        &git_folder.join("main.mjs"),
        "export default { query() { return []; } };\n",
    );
    f.core.plugin_install(path_str(&git_folder)).unwrap();
    f.host
        .set_state("me/gitrun", flash_plugin_host::HostState::Ready, true);

    f.core.plugin_remove("me/gitrun").unwrap();
    assert!(
        git_folder.exists(),
        "git folder must not be deleted while plugin process is unreaped"
    );

    f.host.events().reaped("me/gitrun");
    assert!(
        !git_folder.exists(),
        "git folder must be deleted once plugin process is reaped"
    );
}

#[test]
fn git_swap_keeps_backup_until_commit_and_restores_on_rollback() {
    let dir = Scratch::new("core-ext", "git-commit-rollback");
    let dest = dir.path().join("plugins").join("git").join("you_demo");
    let backup = dir.path().join("plugins").join("git").join("you_demo.old");
    let staging_v2 = dir
        .path()
        .join("plugins")
        .join("git")
        .join("staging")
        .join("v2");
    write(&dest.join("marker.txt"), "v1");
    write(&staging_v2.join("marker.txt"), "v2");

    let swapped =
        swap_git_folder(dir.path(), "you/demo", &staging_v2, |a, b| fs::rename(a, b)).unwrap();
    assert!(backup.exists(), "backup must stay on disk until commit");
    assert_eq!(fs::read_to_string(dest.join("marker.txt")).unwrap(), "v2");

    swapped.rollback();
    assert!(!backup.exists(), "backup must be moved back on rollback");
    assert_eq!(fs::read_to_string(dest.join("marker.txt")).unwrap(), "v1");

    let staging_v3 = dir
        .path()
        .join("plugins")
        .join("git")
        .join("staging")
        .join("v3");
    write(&staging_v3.join("marker.txt"), "v3");
    let swapped =
        swap_git_folder(dir.path(), "you/demo", &staging_v3, |a, b| fs::rename(a, b)).unwrap();
    assert!(backup.exists());
    swapped.commit();
    assert!(!backup.exists(), "backup must be deleted on commit");
    assert_eq!(fs::read_to_string(dest.join("marker.txt")).unwrap(), "v3");
}

#[test]
fn plugin_settings_reloaded_only_notifies_changed_plugins() {
    let f = fixture("settings-reload-diff");
    let alpha_dir = f.data.path().join("plugins").join("local-alpha");
    let beta_dir = f.data.path().join("plugins").join("local-beta");
    write(
        &alpha_dir.join("plugin.json"),
        r#"{"id":"me/alpha","name":"Alpha","version":"1.0.0","api":"1.0","keyword":"al","runtime":"node","main":"main.mjs","settings":[{"key":"label","type":"text","title":"Label","default":"a"}]}"#,
    );
    write(
        &alpha_dir.join("main.mjs"),
        "export default { query() { return []; } };\n",
    );
    write(
        &beta_dir.join("plugin.json"),
        r#"{"id":"me/beta","name":"Beta","version":"1.0.0","api":"1.0","keyword":"be","runtime":"node","main":"main.mjs","settings":[{"key":"label","type":"text","title":"Label","default":"b"}]}"#,
    );
    write(
        &beta_dir.join("main.mjs"),
        "export default { query() { return []; } };\n",
    );

    f.core.plugin_install(path_str(&alpha_dir)).unwrap();
    f.core.plugin_install(path_str(&beta_dir)).unwrap();
    f.host.calls.lock().unwrap().clear();

    let cfg_path = f.data.path().join("config.toml");
    let mut text = fs::read_to_string(&cfg_path).unwrap();
    text.push_str("\n[plugin_settings.\"me/alpha\"]\nlabel = \"changed\"\n");
    fs::write(&cfg_path, text).unwrap();
    f.core.reload_settings();

    let calls = f.host.calls();
    assert!(
        calls
            .iter()
            .any(|c| *c == Call::SettingsChanged("me/alpha".to_owned())),
        "expected SettingsChanged for me/alpha: {calls:?}"
    );
    assert!(
        !calls
            .iter()
            .any(|c| *c == Call::SettingsChanged("me/beta".to_owned())),
        "unchanged plugin me/beta must not receive SettingsChanged: {calls:?}"
    );
}

#[test]
fn a_settings_reload_never_deadlocks_against_a_running_load() {
    // Enough rounds for the two lock windows to overlap many times on any machine.
    const ROUNDS: usize = 20_000;
    // Far beyond the rounds' own cost (well under a second); only a deadlock reaches it.
    const DEADLOCK_WAIT: Duration = Duration::from_secs(30);
    let f = fixture("settings-reload-vs-load");
    for (folder, id, keyword) in [
        ("local-alpha", "me/alpha", "al"),
        ("local-beta", "me/beta", "be"),
    ] {
        let dir = f.data.path().join("plugins").join(folder);
        write(
            &dir.join("plugin.json"),
            &format!(
                r#"{{"id":"{id}","name":"{folder}","version":"1.0.0","api":"1.0","keyword":"{keyword}","runtime":"node","main":"main.mjs","settings":[{{"key":"label","type":"text","title":"Label","default":"x"}}]}}"#
            ),
        );
        write(
            &dir.join("main.mjs"),
            "export default { query() { return []; } };\n",
        );
        f.core.plugin_install(path_str(&dir)).unwrap();
    }
    let ext = Arc::clone(f.core.test_external().unwrap());
    // Both lock paths only run for listed plugins with a readable manifest; without them the
    // rounds would take no lock and pass on the old order too.
    let view = ext.view();
    let listed: Vec<(String, String)> = view
        .entries()
        .iter()
        .map(|e| (e.id.clone(), e.folder.clone()))
        .collect();
    let manifests = ext.read.load();
    for id in ["me/alpha", "me/beta"] {
        let (_, folder) = listed
            .iter()
            .find(|(listed_id, _)| listed_id == id)
            .unwrap_or_else(|| panic!("{id} is not listed: {listed:?}"));
        assert!(
            matches!(manifests.get(&folder_key(folder)), Some(Ok(_))),
            "{id} has no readable manifest"
        );
    }
    let start = Arc::new(Barrier::new(2));
    let (done_tx, done_rx) = mpsc::channel();
    // The loader's side: `sync_host` records the effective settings while it holds the secrets.
    let loads = {
        let (ext, start, done_tx) = (Arc::clone(&ext), Arc::clone(&start), done_tx.clone());
        thread::spawn(move || {
            start.wait();
            for _ in 0..ROUNDS {
                let mut set = ext.set_state();
                ext.sync_host(&mut set);
            }
            let _ = done_tx.send(());
        })
    };
    // The watcher's side: a hand edit of `[plugin_settings]` compares against those records.
    let reloads = {
        let (ext, start) = (Arc::clone(&ext), Arc::clone(&start));
        thread::spawn(move || {
            start.wait();
            for _ in 0..ROUNDS {
                ext.plugin_settings_reloaded();
            }
            let _ = done_tx.send(());
        })
    };
    for _ in 0..2 {
        match done_rx.recv_timeout(DEADLOCK_WAIT) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => {
                // The stuck threads hold the core's locks, so its shutdown would hang too.
                std::mem::forget(f);
                panic!("a settings reload and a plugin load deadlocked");
            }
            // Both senders are gone without a send: a thread panicked; joining passes it on.
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    for side in [loads, reloads] {
        if let Err(panic) = side.join() {
            std::panic::resume_unwind(panic);
        }
    }
}

#[test]
fn git_fetch_maps_process_failure_to_io_and_bad_url_to_invalid_argument() {
    let git_bin = resolve_git(&ChainGitDiscovery::default())
        .expect("git >= 2.12.0 must be installed on the gate machine");
    let scratch = Scratch::new("core-ext", "git-err-kind");
    let stop = Arc::new(RunStop::new());

    let bad_url = fetch_repository(
        scratch.path(),
        &git_bin,
        "http://example.com/owner/repo",
        None,
        &stop,
        &GitFetchConfig::default(),
    )
    .unwrap_err();
    assert_eq!(bad_url.kind(), ErrorKind::InvalidArgument);

    let missing_repo = scratch.path().join("does-not-exist.git");
    let missing_url = format!(
        "file://{}",
        missing_repo.to_string_lossy().replace('\\', "/")
    );
    let cfg = GitFetchConfig {
        allow_file_protocol: true,
        ..GitFetchConfig::default()
    };
    let proc_err =
        fetch_repository(scratch.path(), &git_bin, &missing_url, None, &stop, &cfg).unwrap_err();
    assert_eq!(proc_err.kind(), ErrorKind::Io);
}
