//! End-to-end M2.1 & M2.2 tests: at-rest encryption, zero-plaintext disk verification,
//! retention pruning (keeping pinned clips), per-app auto-tagging, tag filtering, and
//! `Copy Formatted JSON`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::intelligence::MS_PER_DAY;
use super::super::test_support::{PNG, T0, id_of, temp_dir, text_item};
use super::super::{ClipItem, ClipKind};
use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::core::Core;
use crate::search::SearchRequest;
use crate::test_support::block::Block;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::config;
use crate::test_support::wait::EVENT_WAIT;

#[derive(Default)]
struct MemoryHost {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
}

impl HostServices for MemoryHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key) {
            Some(bytes) => SecretReadResult::Found(bytes.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Ok(String::new())
    }
}

fn start_with_host(
    dir: &Path,
    clock: &Arc<CoreClock>,
    host: Arc<dyn HostServices>,
) -> (Core, std::sync::mpsc::Receiver<Got>) {
    let (events, rx) = channel_sink();
    let mut cfg = config(dir, Some(events), clock);
    cfg.host_services = Some(host);
    cfg.clip_actions = true;
    cfg.clip_tools = true;
    let core = Core::new(cfg).unwrap();
    (core, rx)
}

fn bytes_contain(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn collect_disk_bytes(dir: &Path) -> Vec<u8> {
    let db_path = dir.join("db/flash.db");
    assert!(
        db_path.is_file(),
        "expected flash.db at {}",
        db_path.display()
    );
    let mut out = Vec::new();
    for rel in ["db/flash.db", "db/flash.db-wal"] {
        if let Ok(b) = std::fs::read(dir.join(rel)) {
            out.extend_from_slice(&b);
        }
    }
    for sub in ["images", "rich"] {
        if let Ok(entries) = std::fs::read_dir(dir.join(sub)) {
            for entry in entries.flatten() {
                if let Ok(b) = std::fs::read(entry.path()) {
                    out.extend_from_slice(&b);
                }
            }
        }
    }
    out
}

fn search_clip_block(
    core: &Core,
    rx: &std::sync::mpsc::Receiver<Got>,
    text: &str,
    tag: &str,
) -> Block {
    let qno = core
        .search(&SearchRequest {
            text,
            scope: Scope::Clipboard,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag,
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left).unwrap() {
            Got::Results {
                query_no,
                block_no,
                rows,
                ..
            } if query_no == qno => {
                return Block {
                    query_no,
                    block_no,
                    rows,
                };
            }
            _ => {}
        }
    }
}

fn search_clip_titles(
    core: &Core,
    rx: &std::sync::mpsc::Receiver<Got>,
    text: &str,
    tag: &str,
) -> Vec<String> {
    search_clip_block(core, rx, text, tag)
        .rows
        .into_iter()
        .map(|r| r.title)
        .collect()
}

#[test]
fn encryption_leaves_zero_plaintext_on_disk_and_survives_restart_and_toggle() {
    let dir = temp_dir("m2-encrypt-roundtrip");
    let clock = Arc::new(CoreClock::fixed(T0));
    let host: Arc<dyn HostServices> = Arc::new(MemoryHost::default());

    let secret_text = "ultra-confidential-token-987654321";
    let secret_html = b"<p>secret-html-markup-xyz</p>";
    let secret_app = "com.example.SecretApp";
    let text_id = id_of(secret_text);

    // 1. Capture plaintext first, then toggle encrypt_at_rest ON (tests in-place migration + VACUUM).
    {
        let (core, _rx) = start_with_host(&dir, &clock, Arc::clone(&host));
        core.clipboard_changed(&ClipItem {
            kind: ClipKind::Text,
            text: secret_text,
            html: secret_html,
            rtf: &[],
            png: &[],
            paths: &[],
            source_app: secret_app,
        })
        .unwrap();
        core.clipboard_changed(&ClipItem {
            kind: ClipKind::Image,
            text: "",
            html: &[],
            rtf: &[],
            png: PNG,
            paths: &[],
            source_app: secret_app,
        })
        .unwrap();
        core.flush(Duration::from_secs(5)).unwrap();

        core.setting_set("clipboard_history.encrypt_at_rest", "true")
            .unwrap();
        core.flush(Duration::from_secs(5)).unwrap();

        // Capture one more secret AFTER encryption is already enabled.
        let secret_two = "second-encrypted-capture-abcdef";
        core.clipboard_changed(&text_item(secret_two)).unwrap();
        core.flush(Duration::from_secs(5)).unwrap();

        // Verify clip_get transparently decrypts text, source_app, and side files.
        let got = core.clip_get(&text_id).unwrap();
        assert_eq!(got.text, secret_text);
        assert_eq!(got.source_app, secret_app);
        let html_bytes = std::fs::read(got.html_path.expect("decrypted html path")).unwrap();
        assert_eq!(html_bytes, secret_html);
    }

    // 2. Inspect raw bytes of flash.db, WAL, images/*, and rich/* on disk: ZERO plaintext!
    let disk = collect_disk_bytes(&dir);
    assert!(
        !bytes_contain(&disk, secret_text.as_bytes()),
        "plaintext clip leaked to disk!"
    );
    assert!(
        !bytes_contain(&disk, b"second-encrypted-capture-abcdef"),
        "post-toggle plaintext clip leaked to disk!"
    );
    assert!(
        !bytes_contain(&disk, secret_html),
        "plaintext HTML side file leaked to disk!"
    );
    assert!(
        !bytes_contain(&disk, secret_app.as_bytes()),
        "plaintext source_app leaked to disk!"
    );
    assert!(
        !bytes_contain(&disk, PNG),
        "plaintext PNG side file leaked to disk!"
    );

    // 3. Restart core with the same keychain host: encrypted rows load into RAM mirror & decrypt.
    {
        let (core, rx) = start_with_host(&dir, &clock, Arc::clone(&host));
        let titles = search_clip_titles(&core, &rx, "confidential", "");
        assert_eq!(titles, vec![secret_text.to_owned()]);
        let got = core.clip_get(&text_id).unwrap();
        assert_eq!(got.text, secret_text);

        // 4. Toggle encryption OFF: in-place decryption restores plaintext + FTS5.
        core.setting_set("clipboard_history.encrypt_at_rest", "false")
            .unwrap();
        core.flush(Duration::from_secs(5)).unwrap();
    }

    let disk_after_decrypt = collect_disk_bytes(&dir);
    assert!(bytes_contain(&disk_after_decrypt, secret_text.as_bytes()));
    assert!(bytes_contain(&disk_after_decrypt, secret_html));
    assert!(bytes_contain(&disk_after_decrypt, PNG));
}

#[test]
fn retention_prunes_old_unpinned_clips_but_preserves_pinned_and_fresh() {
    let dir = temp_dir("m2-retention");
    let clock = Arc::new(CoreClock::fixed(T0));
    let host: Arc<dyn HostServices> = Arc::new(MemoryHost::default());
    let (core, rx) = start_with_host(&dir, &clock, host);

    let old_unpinned = "old unpinned clip";
    let old_pinned = "old pinned clip";
    let fresh = "fresh clip";
    let old_pinned_id = id_of(old_pinned);

    // Capture two clips at T0, pin one of them.
    core.clipboard_changed(&text_item(old_unpinned)).unwrap();
    clock.set_fake(T0 + 1_000);
    core.clipboard_changed(&text_item(old_pinned)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    core.clip_set_pinned(&old_pinned_id, true).unwrap();

    // Advance clock 40 days, capture a fresh clip, then lower retention_days to 30.
    clock.set_fake(T0 + 40 * MS_PER_DAY);
    core.clipboard_changed(&text_item(fresh)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    core.setting_set("clipboard_history.retention_days", "30")
        .unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    let titles = search_clip_titles(&core, &rx, "", "");
    assert!(
        titles.contains(&old_pinned.to_owned()),
        "pinned clip must survive"
    );
    assert!(
        titles.contains(&fresh.to_owned()),
        "fresh clip must survive"
    );
    assert!(
        !titles.contains(&old_unpinned.to_owned()),
        "expired unpinned clip must be pruned"
    );
}

#[test]
fn auto_tags_filter_clips_and_copy_formatted_json_formats_valid_json() {
    let dir = temp_dir("m2-tags-and-json");
    let clock = Arc::new(CoreClock::fixed(T0));
    let host: Arc<dyn HostServices> = Arc::new(MemoryHost::default());
    let (core, rx) = start_with_host(&dir, &clock, host);

    core.setting_set(
        "clipboard_history.app_tags",
        r#"{ "com.microsoft.VSCode" = "code, dev" }"#,
    )
    .unwrap();

    let raw_json = r#"{"b":2,"a":[1,true]}"#;
    let plain = "just a regular sentence";

    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: raw_json,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "com.microsoft.VSCode",
    })
    .unwrap();
    clock.set_fake(T0 + 1_000);
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: plain,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "com.apple.Safari",
    })
    .unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    // Tag filtering returns only tagged clips.
    assert_eq!(
        search_clip_titles(&core, &rx, "", "code"),
        vec![raw_json.to_owned()]
    );
    assert_eq!(
        search_clip_titles(&core, &rx, "", "dev"),
        vec![raw_json.to_owned()]
    );
    assert_eq!(
        search_clip_titles(&core, &rx, "", "json"),
        vec![raw_json.to_owned()]
    );
    assert_eq!(
        search_clip_titles(&core, &rx, "", "nonexistent"),
        Vec::<String>::new()
    );

    // Browse both clips and check row_actions + Pick::Action5 activation on each row.
    let block = search_clip_block(&core, &rx, "", "");
    let json_row = u32::try_from(
        block
            .rows
            .iter()
            .position(|r| r.title == raw_json)
            .expect("json row present"),
    )
    .unwrap();
    let plain_row = u32::try_from(
        block
            .rows
            .iter()
            .position(|r| r.title == plain)
            .expect("plain row present"),
    )
    .unwrap();

    let json_actions = core
        .row_actions(block.query_no, block.block_no, json_row)
        .unwrap();
    assert!(
        json_actions
            .iter()
            .any(|a| a.title == "Copy Formatted JSON" && a.pick == Pick::Action5)
    );
    let plain_actions = core
        .row_actions(block.query_no, block.block_no, plain_row)
        .unwrap();
    assert!(
        !plain_actions
            .iter()
            .any(|a| a.title == "Copy Formatted JSON")
    );

    // Activating Pick::Action5 returns pretty-printed JSON.
    let action = core
        .activate(block.query_no, block.block_no, json_row, Pick::Action5)
        .unwrap();
    match action {
        Action::CopyText(formatted) => {
            assert!(formatted.contains('\n'), "expected indented JSON");
            assert!(formatted.contains("\"b\": 2"));
        }
        other => panic!("expected Action::CopyText, got {other:?}"),
    }
}
