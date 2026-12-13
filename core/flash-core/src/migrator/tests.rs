//! Hermetic unit and integration tests for the 30-Second Full Migrator.

use std::fs::{self, File};
use std::io::Write as _;
use std::sync::Arc;

use flash_plugin_protocol::base64::encode as b64_encode;
use flash_testkit::Scratch;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use serde_json::{Value as JsonValue, json};

use crate::abi::Pick;
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::migrator::MAX_MIGRATOR_FILE_BYTES;
use crate::migrator::formats::normalize_hotkey;
use crate::migrator::inflate::{crc32_ieee, gunzip, inflate_raw};
use crate::plugins::windows::{
    LAYOUT_OTHERS_LEAVE, WindowLayoutDraft, WindowLayoutDraftWindow, WindowRect, WindowScreen,
};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::search;

fn migrator_core(dir: &std::path::Path) -> (Core, std::sync::mpsc::Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        clock: Some(Arc::new(CoreClock::fixed(1_734_000_000_000))),
        events: Some(sink),
        windows: true,
        window_layouts: true,
        text_records: true,
        host_tools: true,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn call_json(core: &Core, req: &JsonValue) -> JsonValue {
    let raw = core.migrator_command_json(&req.to_string()).unwrap();
    serde_json::from_str(&raw).unwrap()
}

fn seed_conflicting_state(core: &Core) {
    core.snippet_add("Work Signature", ";sig", "Old body")
        .unwrap();
    core.quicklink_add("Rust Docs", "https://old.example.com/{query}")
        .unwrap();
    core.alias_add("commands:system.sleep", "lk").unwrap();
    core.hotkey_set("commands:system.sleep", "shift+cmd+KeyL")
        .unwrap();
    core.window_layout_save(&WindowLayoutDraft {
        layout_id: 0,
        name: "Coding Desk".to_owned(),
        others: LAYOUT_OTHERS_LEAVE,
        screens: vec![WindowScreen {
            frame: WindowRect {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 1000.0,
            },
            visible: WindowRect {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 1000.0,
            },
            scale: 1.0,
        }],
        windows: vec![WindowLayoutDraftWindow {
            app: "com.old.App".to_owned(),
            frame: WindowRect {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 1000.0,
            },
        }],
    })
    .unwrap();
}

fn conflict_archive_json() -> String {
    json!({
        "snippets": [{ "name": "Work Signature", "keyword": ";sig", "text": "New body" }],
        "quicklinks": [{ "name": "Rust Docs", "link": "https://docs.rs/{query}" }],
        "aliases": { "commands:system.lock": ["lk"] },
        "hotkeys": { "commands:system.lock": "Cmd+Shift+L" },
        "window_layouts": [{
            "name": "Coding Desk",
            "entries": [{ "app": "com.new.App", "display": 0, "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 }]
        }]
    })
    .to_string()
}

fn sample_full_archive() -> JsonValue {
    json!({
        "snippets": [
            { "name": "Work Signature", "keyword": ";sig", "text": "Best regards,\nTeam", "tags": ["work"] },
            { "name": "Standup", "keyword": ";stand", "text": "Yesterday / Today / Blockers" }
        ],
        "quicklinks": [
            { "name": "Rust Docs", "link": "https://docs.rs/{query}", "tags": ["dev"] },
            { "name": "Issue Tracker", "link": "https://issues.example.com/search?q={query}", "preferExistingTab": true }
        ],
        "aliases": {
            "commands:system.lock": ["lk"],
            "clipboard-history": ["cb"]
        },
        "hotkeys": {
            "commands:system.lock": "Cmd+Shift+L",
            "commands:clipboard.history": "Ctrl+Alt+C"
        },
        "windowLayouts": [
            {
                "name": "Coding Desk",
                "others": "leave",
                "entries": [
                    { "app": "com.example.Editor", "display": 0, "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 },
                    { "app": "com.example.Terminal", "display": 0, "x": 0.5, "y": 0.0, "width": 0.5, "height": 1.0 }
                ]
            }
        ]
    })
}

fn build_stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in files {
        let local_offset = u32::try_from(out.len()).unwrap();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).unwrap();
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).unwrap();

        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0x0800_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&0x0800_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u32.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(files.len()).unwrap();
    out.extend_from_slice(&central);

    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

fn build_gzip_stored(payload: &[u8]) -> Vec<u8> {
    assert!(u16::try_from(payload.len()).is_ok());
    let mut gz = vec![0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF];
    gz.push(0x01);
    let len = u16::try_from(payload.len()).unwrap();
    let nlen = !len;
    gz.extend_from_slice(&len.to_le_bytes());
    gz.extend_from_slice(&nlen.to_le_bytes());
    gz.extend_from_slice(payload);
    let crc = crc32_ieee(payload);
    let isize_val = u32::try_from(payload.len()).unwrap();
    gz.extend_from_slice(&crc.to_le_bytes());
    gz.extend_from_slice(&isize_val.to_le_bytes());
    gz
}

#[test]
fn formats_op_lists_neutral_formats() {
    let dir = Scratch::new("migrator", "formats");
    let (core, _rx) = migrator_core(dir.path());
    let resp = call_json(&core, &json!({"op": "formats"}));
    assert_eq!(resp["ok"], true);
    assert_eq!(resp["max_file_bytes"], MAX_MIGRATOR_FILE_BYTES);
    let formats = resp["formats"].as_array().unwrap();
    assert!(formats.len() >= 5);
    let ids: Vec<&str> = formats.iter().map(|f| f["id"].as_str().unwrap()).collect();
    for expected in [
        "auto",
        "launcher_archive",
        "alfred_snippets",
        "quicklinks_json",
        "snippets_csv",
        "flash_export",
    ] {
        assert!(ids.contains(&expected), "missing format {expected}");
    }
}

#[test]
fn full_five_category_preview_and_apply() {
    let dir = Scratch::new("migrator", "full-apply");
    let (core, rx) = migrator_core(dir.path());
    let payload = sample_full_archive().to_string();

    let preview = call_json(
        &core,
        &json!({
            "op": "preview",
            "format": "auto",
            "content": payload,
            "conflict_policy": "skip"
        }),
    );
    assert_eq!(preview["ok"], true);
    assert_eq!(preview["detected_format"], "launcher_archive");
    assert_eq!(preview["needs_passphrase"], false);
    assert_eq!(preview["counts"]["snippets"], 2);
    assert_eq!(preview["counts"]["quicklinks"], 2);
    assert_eq!(preview["counts"]["aliases"], 2);
    assert_eq!(preview["counts"]["hotkeys"], 2);
    assert_eq!(preview["counts"]["window_layouts"], 1);
    assert_eq!(preview["conflicts"].as_array().unwrap().len(), 0);
    assert!(preview["sample_items"].as_array().unwrap().len() >= 5);

    assert_eq!(core.snippets().unwrap().len(), 0);
    assert_eq!(core.quicklinks().unwrap().len(), 0);
    assert_eq!(core.aliases().unwrap().len(), 0);
    assert_eq!(core.hotkeys().unwrap().len(), 0);
    assert_eq!(core.window_layouts().unwrap().len(), 0);

    while rx.try_recv().is_ok() {}

    let applied = call_json(
        &core,
        &json!({
            "op": "apply",
            "format": "auto",
            "content": payload,
            "conflict_policy": "skip"
        }),
    );
    assert_eq!(applied["ok"], true);
    assert_eq!(applied["imported"]["snippets"], 2);
    assert_eq!(applied["imported"]["quicklinks"], 2);
    assert_eq!(applied["imported"]["aliases"], 2);
    assert_eq!(applied["imported"]["hotkeys"], 2);
    assert_eq!(applied["imported"]["window_layouts"], 1);
    assert_eq!(applied["skipped"]["snippets"], 0);

    assert_eq!(core.snippets().unwrap().len(), 2);
    let quicklinks = core.quicklinks().unwrap();
    assert_eq!(quicklinks.len(), 2);
    assert!(quicklinks.iter().any(|q| q.prefer_existing_tab));
    assert_eq!(core.aliases().unwrap().len(), 2);
    let hotkeys = core.hotkeys().unwrap();
    assert_eq!(hotkeys.len(), 2);
    assert!(
        hotkeys
            .iter()
            .any(|(combo, key)| combo == "shift+cmd+KeyL" && key == "commands:system.lock")
    );
    assert!(
        hotkeys
            .iter()
            .any(|(combo, key)| combo == "ctrl+alt+KeyC" && key == "commands:clipboard.history")
    );
    let layouts = core.window_layouts().unwrap();
    assert_eq!(layouts.len(), 1);
    assert_eq!(layouts[0].name, "Coding Desk");
    assert_eq!(layouts[0].entries.len(), 2);

    let mut saw_stale = false;
    let mut saw_settings = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline && (!saw_stale || !saw_settings) {
        if let Ok(ev) = rx.recv_timeout(std::time::Duration::from_millis(50)) {
            match ev {
                Got::Stale => saw_stale = true,
                Got::Settings(_) => saw_settings = true,
                _ => {}
            }
        }
    }
    assert!(saw_stale, "expected ResultsStale after migrator apply");
    assert!(
        saw_settings,
        "expected SettingsChanged after migrator apply"
    );
}

#[test]
fn conflict_policies_skip_and_keep_both() {
    let dir = Scratch::new("migrator", "conflicts-skip-both");
    let (core, _rx) = migrator_core(dir.path());
    seed_conflicting_state(&core);
    let archive = conflict_archive_json();

    let preview_skip = call_json(
        &core,
        &json!({ "op": "preview", "content": archive, "conflict_policy": "skip" }),
    );
    assert_eq!(preview_skip["conflicts"].as_array().unwrap().len(), 5);
    let apply_skip = call_json(
        &core,
        &json!({ "op": "apply", "content": archive, "conflict_policy": "skip" }),
    );
    assert_eq!(apply_skip["skipped"]["snippets"], 1);
    assert_eq!(apply_skip["skipped"]["quicklinks"], 1);
    assert_eq!(apply_skip["skipped"]["aliases"], 1);
    assert_eq!(apply_skip["skipped"]["hotkeys"], 1);
    assert_eq!(apply_skip["skipped"]["window_layouts"], 1);
    assert_eq!(core.snippets().unwrap()[0].text, "Old body");
    assert_eq!(
        core.quicklinks().unwrap()[0].url_template,
        "https://old.example.com/{query}"
    );

    let apply_both = call_json(
        &core,
        &json!({ "op": "apply", "content": archive, "conflict_policy": "keep_both" }),
    );
    assert_eq!(apply_both["imported"]["snippets"], 1);
    assert_eq!(apply_both["imported"]["quicklinks"], 1);
    assert_eq!(apply_both["imported"]["aliases"], 1);
    assert_eq!(apply_both["skipped"]["hotkeys"], 1);
    assert_eq!(apply_both["imported"]["window_layouts"], 1);
    assert_eq!(core.snippets().unwrap().len(), 2);
    assert!(
        core.snippets()
            .unwrap()
            .iter()
            .any(|s| s.name == "Work Signature (Imported)")
    );
    assert_eq!(core.quicklinks().unwrap().len(), 2);
    assert!(
        core.quicklinks()
            .unwrap()
            .iter()
            .any(|q| q.name == "Rust Docs (Imported)")
    );
    assert!(
        core.aliases()
            .unwrap()
            .iter()
            .any(|(a, k)| a == "lk2" && k == "commands:system.lock")
    );
    assert_eq!(core.window_layouts().unwrap().len(), 2);
}

#[test]
fn conflict_policy_overwrite_replaces_all_five_categories() {
    let dir = Scratch::new("migrator", "overwrite");
    let (core, _rx) = migrator_core(dir.path());
    seed_conflicting_state(&core);
    let archive = conflict_archive_json();

    let apply_over = call_json(
        &core,
        &json!({ "op": "apply", "content": archive, "conflict_policy": "overwrite" }),
    );
    assert_eq!(apply_over["overwritten"]["snippets"], 1);
    assert_eq!(apply_over["overwritten"]["quicklinks"], 1);
    assert_eq!(apply_over["overwritten"]["aliases"], 1);
    assert_eq!(apply_over["overwritten"]["hotkeys"], 1);
    assert_eq!(apply_over["overwritten"]["window_layouts"], 1);

    assert_eq!(core.snippets().unwrap().len(), 1);
    assert_eq!(core.snippets().unwrap()[0].text, "New body");
    assert_eq!(
        core.quicklinks().unwrap()[0].url_template,
        "https://docs.rs/{query}"
    );
    assert_eq!(
        core.aliases().unwrap(),
        vec![("lk".to_owned(), "commands:system.lock".to_owned())]
    );
    assert_eq!(
        core.hotkeys().unwrap(),
        vec![(
            "shift+cmd+KeyL".to_owned(),
            "commands:system.lock".to_owned()
        )]
    );
    assert_eq!(
        core.window_layouts().unwrap()[0].entries[0].app,
        "com.new.App"
    );
}

#[test]
fn selective_include_filters_categories() {
    let dir = Scratch::new("migrator", "selective");
    let (core, _rx) = migrator_core(dir.path());
    let payload = sample_full_archive().to_string();

    let applied = call_json(
        &core,
        &json!({
            "op": "apply",
            "content": payload,
            "include": {
                "snippets": true,
                "quicklinks": false,
                "aliases": false,
                "hotkeys": false,
                "window_layouts": true
            }
        }),
    );
    assert_eq!(applied["imported"]["snippets"], 2);
    assert_eq!(applied["imported"]["quicklinks"], 0);
    assert_eq!(applied["imported"]["aliases"], 0);
    assert_eq!(applied["imported"]["hotkeys"], 0);
    assert_eq!(applied["imported"]["window_layouts"], 1);
    assert_eq!(core.snippets().unwrap().len(), 2);
    assert_eq!(core.quicklinks().unwrap().len(), 0);
    assert_eq!(core.aliases().unwrap().len(), 0);
    assert_eq!(core.hotkeys().unwrap().len(), 0);
    assert_eq!(core.window_layouts().unwrap().len(), 1);
}

#[test]
fn csv_snippets_and_quicklinks_import() {
    let dir = Scratch::new("migrator", "csv");
    let (core, _rx) = migrator_core(dir.path());

    let snippets_csv = "keyword,text,name,tags\n;hi,\"Hello, world!\",Greeting,general;work\n;bye,See you soon,Farewell,\n";
    let res1 = call_json(
        &core,
        &json!({ "op": "apply", "format": "snippets_csv", "content": snippets_csv }),
    );
    assert_eq!(res1["detected_format"], "snippets_csv");
    assert_eq!(res1["imported"]["snippets"], 2);
    assert_eq!(core.snippets().unwrap().len(), 2);

    let quicklinks_csv = "name,url,tags\nSearch,https://example.com/?q={query},web\n";
    let res2 = call_json(
        &core,
        &json!({ "op": "apply", "format": "auto", "content": quicklinks_csv }),
    );
    assert_eq!(res2["detected_format"], "snippets_csv");
    assert_eq!(res2["imported"]["quicklinks"], 1);
    assert_eq!(core.quicklinks().unwrap().len(), 1);
}

#[test]
fn zip_archive_and_zip_slip_guard_plus_gzip_support() {
    let dir = Scratch::new("migrator", "archives");
    let (core, _rx) = migrator_core(dir.path());

    let snippet_json =
        br#"{"alfredsnippet":{"name":"Thanks","keyword":";thx","snippet":"Thank you!"}}"#;
    let zip_bytes = build_stored_zip(&[
        ("collection/thanks.json", snippet_json),
        (
            "../../evil.json",
            br#"{"alfredsnippet":{"name":"Evil","keyword":";ev","snippet":"bad"}}"#,
        ),
    ]);
    let zip_path = dir.path().join("snippets.zip");
    fs::write(&zip_path, &zip_bytes).unwrap();

    let preview = call_json(
        &core,
        &json!({ "op": "preview", "path": zip_path.to_str().unwrap() }),
    );
    assert_eq!(preview["detected_format"], "alfred_snippets");
    assert_eq!(preview["counts"]["snippets"], 1);
    assert!(
        preview["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("unsafe path"))
    );

    let raw_json = sample_full_archive().to_string();
    let gz_bytes = build_gzip_stored(raw_json.as_bytes());
    let gz_b64 = b64_encode(&gz_bytes);
    let gz_preview = call_json(&core, &json!({ "op": "preview", "content_base64": gz_b64 }));
    assert_eq!(gz_preview["detected_format"], "launcher_archive");
    assert_eq!(gz_preview["counts"]["snippets"], 2);
    assert_eq!(gz_preview["counts"]["window_layouts"], 1);
}

#[test]
fn encrypted_archive_requires_and_accepts_passphrase() {
    let dir = Scratch::new("migrator", "encrypted");
    let (core, _rx) = migrator_core(dir.path());

    let salt = [42_u8; 16];
    let nonce_bytes = [7_u8; 12];
    let passphrase = "correct-horse-battery-staple";
    let mut key_bytes = [0_u8; 32];
    pbkdf2::derive(
        PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(2_000).unwrap(),
        &salt,
        passphrase.as_bytes(),
        &mut key_bytes,
    );
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key_bytes).unwrap());
    let mut ct = sample_full_archive().to_string().into_bytes();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::empty(),
        &mut ct,
    )
    .unwrap();

    let envelope = json!({
        "encrypted": true,
        "cipher": "aes-256-gcm",
        "iterations": 2000,
        "salt": b64_encode(&salt),
        "nonce": b64_encode(&nonce_bytes),
        "ciphertext": b64_encode(&ct)
    })
    .to_string();

    let preview_locked = call_json(&core, &json!({ "op": "preview", "content": envelope }));
    assert_eq!(preview_locked["needs_passphrase"], true);

    let err = core
        .migrator_command_json(
            &json!({ "op": "preview", "content": envelope, "passphrase": "wrong" }).to_string(),
        )
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    let preview_ok = call_json(
        &core,
        &json!({ "op": "preview", "content": envelope, "passphrase": passphrase }),
    );
    assert_eq!(preview_ok["needs_passphrase"], false);
    assert_eq!(preview_ok["counts"]["snippets"], 2);
}

#[test]
fn size_cap_precheck_rejects_oversized_file_before_read() {
    let dir = Scratch::new("migrator", "size-cap");
    let (core, _rx) = migrator_core(dir.path());
    let big_path = dir.path().join("oversized.json");
    let file = File::create(&big_path).unwrap();
    file.set_len((MAX_MIGRATOR_FILE_BYTES as u64) + 1).unwrap();

    let err = core
        .migrator_command_json(
            &json!({ "op": "preview", "path": big_path.to_str().unwrap() }).to_string(),
        )
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn malformed_entries_produce_warnings_without_crashing() {
    let dir = Scratch::new("migrator", "malformed");
    let (core, _rx) = migrator_core(dir.path());
    let bad_archive = json!({
        "snippets": [
            { "name": "Bad Keyword", "keyword": "has space", "text": "Still valid body" },
            { "name": "", "text": "No name" }
        ],
        "quicklinks": [
            { "name": "Empty URL", "link": "" },
            { "name": "Invalid URL", "link": "not a url with spaces" }
        ],
        "aliases": {
            "nonexistent:cmd": ["nope"],
            "commands:system.lock": ["bad alias with spaces"]
        },
        "hotkeys": {
            "commands:system.lock": "not+a+real+key",
            "commands:system.sleep": "alt+Space"
        },
        "windowLayouts": [
            { "name": "", "entries": [] }
        ]
    })
    .to_string();

    let preview = call_json(&core, &json!({ "op": "preview", "content": bad_archive }));
    assert_eq!(preview["ok"], true);
    assert_eq!(preview["counts"]["snippets"], 1);
    assert_eq!(preview["counts"]["quicklinks"], 0);
    assert_eq!(preview["counts"]["aliases"], 0);
    assert_eq!(preview["counts"]["hotkeys"], 0);
    assert_eq!(preview["counts"]["window_layouts"], 0);
    let warnings = preview["warnings"].as_array().unwrap();
    assert!(warnings.len() >= 6, "expected warnings, got: {warnings:?}");
}

#[test]
fn flash_export_backup_extracts_snippets_quicklinks_aliases_and_hotkeys() {
    let dir = Scratch::new("migrator", "flash-export");
    let (core, _rx) = migrator_core(dir.path());

    let flash_backup = json!({
        "format": "flash-backup",
        "version": 1,
        "os": "macos",
        "app_version": "0.3.0",
        "created_ms": 1_734_000_000_000_i64,
        "config_toml": "[commands]\naliases = { \"commands:system.lock\" = [\"lk\"] }\nhotkeys = { \"commands:system.lock\" = \"shift+cmd+KeyL\" }\n",
        "snippets": [{ "id": 1, "name": "Greeting", "keyword": ";hi", "text": "Hello", "tags": [] }],
        "quicklinks": [{ "id": 1, "name": "Docs", "link": "https://example.com/{query}", "openWith": "", "tags": [] }],
        "quicklink_seeds": []
    })
    .to_string();

    let applied = call_json(
        &core,
        &json!({ "op": "apply", "format": "auto", "content": flash_backup }),
    );
    assert_eq!(applied["detected_format"], "flash_export");
    assert_eq!(applied["imported"]["snippets"], 1);
    assert_eq!(applied["imported"]["quicklinks"], 1);
    assert_eq!(applied["imported"]["aliases"], 1);
    assert_eq!(applied["imported"]["hotkeys"], 1);
}

#[test]
fn hotkey_normalization_and_deflate_fixed_huffman() {
    assert_eq!(normalize_hotkey("Cmd+Shift+L").unwrap(), "shift+cmd+KeyL");
    assert_eq!(normalize_hotkey("⌘⌥1").unwrap(), "alt+cmd+Digit1");
    assert_eq!(
        normalize_hotkey("Ctrl+Option+Space").unwrap(),
        "ctrl+alt+Space"
    );
    assert_eq!(normalize_hotkey("F12").unwrap(), "F12");
    assert!(normalize_hotkey("bogus+KeyZ").is_err());

    let fixed_hello: &[u8] = &[0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00];
    assert_eq!(inflate_raw(fixed_hello, 1024).unwrap(), b"hello");

    let gz = build_gzip_stored(b"flash-migrator");
    assert_eq!(gunzip(&gz, 1024).unwrap(), b"flash-migrator");
    assert!(gunzip(&gz, 4).is_err());
}

#[test]
fn migrator_open_command_activates_flash_command() {
    let dir = Scratch::new("migrator", "command");
    let (core, rx) = migrator_core(dir.path());
    let (block, titles) = search(&core, &rx, "Migrate from Another Launcher");
    let idx = titles
        .iter()
        .position(|t| t == "Migrate from Another Launcher")
        .expect("migrator.open command should appear in search");
    let action = core
        .activate(
            block.query_no,
            block.block_no,
            u32::try_from(idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(action, Action::FlashCommand("migrator_open".to_owned()));
}

#[test]
fn file_io_from_disk_roundtrips_without_error() {
    let dir = Scratch::new("migrator", "disk-file");
    let (core, _rx) = migrator_core(dir.path());
    let file_path = dir.path().join("export.json");
    let mut f = File::create(&file_path).unwrap();
    f.write_all(sample_full_archive().to_string().as_bytes())
        .unwrap();
    drop(f);

    let applied = call_json(
        &core,
        &json!({ "op": "apply", "path": file_path.to_str().unwrap() }),
    );
    assert_eq!(applied["ok"], true);
    assert_eq!(applied["imported"]["snippets"], 2);
}
