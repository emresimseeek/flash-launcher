//! End-to-end Core tests for Milestone M7 (`studio_state_json` and `studio_command_json`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value as JsonValue, json};

use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::core::Core;
use crate::test_support::events::channel_sink;
use crate::test_support::start::{T0, config, temp_dir};

#[derive(Default)]
struct MemoryHost {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
}

impl HostServices for MemoryHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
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

fn start_core(name: &str) -> (Core, std::path::PathBuf, Arc<MemoryHost>) {
    let dir = temp_dir(name);
    let (events, _rx) = channel_sink();
    let host = Arc::new(MemoryHost::default());
    let mut cfg = config(&dir, Some(events), &Arc::new(CoreClock::fixed(T0)));
    cfg.host_services = Some(Arc::clone(&host) as Arc<dyn HostServices>);
    let core = Core::new(cfg).unwrap();
    (core, dir, host)
}

#[test]
fn studio_theme_widgets_byo_sync_and_e2ee_end_to_end() {
    let (core, dir, _host) = start_core("studio_m7_e2e");

    // 1. Default state: widgets disabled, zero cards, no active custom theme, E2EE disabled.
    let state: JsonValue = serde_json::from_str(&core.studio_state_json().unwrap()).unwrap();
    assert_eq!(state["widgets"]["enabled"], json!(false));
    assert_eq!(state["widgets"]["cards"], json!([]));
    assert_eq!(state["themes"]["active_theme_id"], json!(""));
    assert_eq!(state["cloud_e2ee"]["enabled"], json!(false));

    // 2. Theme Studio: save, activate, export, delete, re-import.
    let theme_doc = json!({
        "format": "flash-theme",
        "version": 1,
        "id": "catppuccin_ember",
        "name": "Catppuccin Ember",
        "author": "Flash",
        "appearance": "dark",
        "glass": { "opacity": 0.78, "tint_alpha": 0.12, "blur_style": "regular" },
        "palette": {
            "surface": "#111319",
            "surface_elevated": "#1B1E28",
            "border": "#333A4C",
            "text_primary": "#F4F6FA",
            "text_secondary": "#B6BFD2",
            "accent": "#FF5E3A"
        }
    });
    let saved: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(&json!({ "op": "theme_save", "theme": theme_doc }).to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(saved["theme"]["id"], json!("catppuccin_ember"));
    assert_eq!(saved["contrast"]["passes_aa"], json!(true));

    let act: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(
                &json!({ "op": "theme_activate", "id": "catppuccin_ember" }).to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(act["active_theme_id"], json!("catppuccin_ember"));
    assert_eq!(act["resolved"]["roles_rgb"].as_object().unwrap().len(), 31);

    // 3. Opt-in Root Widgets: enable and verify live cards populate.
    let enabled_widgets: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(
                &json!({ "op": "widgets_set_enabled", "enabled": true }).to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(enabled_widgets["enabled"], json!(true));
    assert_eq!(enabled_widgets["cards"].as_array().unwrap().len(), 5);

    // 4. BYO-Folder Sync: configure external folder and sync once.
    let sync_dir = dir.parent().unwrap().join("studio_m7_e2e_byo_folder");
    std::fs::create_dir_all(&sync_dir).unwrap();
    let _ = core
        .studio_command_json(
            &json!({
                "op": "byo_sync_set_folder",
                "folder": sync_dir.to_string_lossy(),
                "enabled": true
            })
            .to_string(),
        )
        .unwrap();
    let synced: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(&json!({ "op": "byo_sync_now" }).to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(synced["ok"], json!(true));
    assert!(sync_dir.join("flash-sync-v1.json").exists());

    // 5. Cloud Sync E2EE: enable -> export recovery key -> disable & delete key -> unlock via recovery key.
    let e2ee_on: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(&json!({ "op": "e2ee_enable" }).to_string())
            .unwrap(),
    )
    .unwrap();
    let rk = e2ee_on["recovery_key"].as_str().unwrap().to_owned();
    let fp = e2ee_on["key_fingerprint"].as_str().unwrap().to_owned();
    assert!(rk.starts_with("FLSH-"));
    assert_eq!(fp.len(), 8);

    // State snapshot MUST NEVER expose the recovery key!
    let state_after = core.studio_state_json().unwrap();
    assert!(
        !state_after.contains(&rk),
        "studio_state_json must never leak recovery_key"
    );

    let _ = core
        .studio_command_json(&json!({ "op": "e2ee_disable", "delete_key": true }).to_string())
        .unwrap();
    let unlocked: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(
                &json!({ "op": "e2ee_unlock_with_recovery_key", "recovery_key": rk }).to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(unlocked["enabled"], json!(true));
    assert_eq!(unlocked["key_fingerprint"], json!(fp));
}

fn byo_sync_now(core: &Core) -> JsonValue {
    serde_json::from_str(
        &core
            .studio_command_json(&json!({ "op": "byo_sync_now" }).to_string())
            .unwrap(),
    )
    .unwrap()
}

fn save_ai_cmd(core: &Core, id: &str, title: &str, prompt: &str) {
    core.ai_command_json(
        &json!({
            "op": "command_save",
            "id": id,
            "title": title,
            "prompt": prompt
        })
        .to_string(),
    )
    .unwrap();
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end two-device BYO-Folder sync and conflict restore test"
)]
fn byo_folder_sync_applies_snippets_quicklinks_and_restores_conflicts() {
    let clock_a = Arc::new(CoreClock::fixed(T0));
    let clock_b = Arc::new(CoreClock::fixed(T0));

    let dir_a = temp_dir("studio_byo_dev_a");
    let (ev_a, _rx_a) = channel_sink();
    let core_a = Core::new(config(&dir_a, Some(ev_a), &clock_a)).unwrap();

    let dir_b = temp_dir("studio_byo_dev_b");
    let (ev_b, _rx_b) = channel_sink();
    let core_b = Core::new(config(&dir_b, Some(ev_b), &clock_b)).unwrap();

    let sync_dir = dir_a.parent().unwrap().join("studio_byo_two_dev_shared");
    let _ = std::fs::remove_dir_all(&sync_dir);
    std::fs::create_dir_all(&sync_dir).unwrap();

    let set_folder = json!({
        "op": "byo_sync_set_folder",
        "folder": sync_dir.to_string_lossy(),
        "enabled": true
    })
    .to_string();
    core_a.studio_command_json(&set_folder).unwrap();
    core_b.studio_command_json(&set_folder).unwrap();

    // Device A creates a snippet, a quicklink, and a custom AI command, then syncs.
    let s_id_a = core_a
        .snippet_add("Greeting", ";hi", "Hello from Device A")
        .unwrap();
    let q_id_a = core_a
        .quicklink_add("Docs", "https://docs.example.com/a/{argument}")
        .unwrap();
    save_ai_cmd(&core_a, "cmd-summarize", "Summarize A", "Summarize in 3");

    let push_a = byo_sync_now(&core_a);
    assert_eq!(push_a["ok"], json!(true));
    assert!(push_a["pushed"].as_u64().unwrap() >= 3);

    // Device B pulls all items cleanly.
    let pull_b = byo_sync_now(&core_b);
    assert_eq!(pull_b["ok"], json!(true));
    assert!(pull_b["pulled"].as_u64().unwrap() >= 3);

    let b_snips = core_b.snippets.as_ref().unwrap().sync_rows();
    assert_eq!(b_snips.len(), 1);
    assert_eq!(b_snips[0].text, "Hello from Device A");
    let s_id_b = b_snips[0].id;

    let b_links = core_b.quicklinks.as_ref().unwrap().sync_rows();
    assert_eq!(b_links.len(), 1);
    assert_eq!(
        b_links[0].url_template,
        "https://docs.example.com/a/{argument}"
    );
    let q_id_b = b_links[0].id;
    assert_eq!(core_b.ai.custom_commands_snapshot()[0].title, "Summarize A");

    // Device B edits pulled snippet & quicklink; Device A pulls in-place without duplicates.
    clock_b.set_fake(T0 + 10_000);
    core_b
        .snippet_update(s_id_b, "Greeting", ";hi", "Hello updated by Device B")
        .unwrap();
    core_b
        .quicklink_update(q_id_b, "Docs", "https://docs.example.com/b/{argument}")
        .unwrap();
    byo_sync_now(&core_b);

    clock_a.set_fake(T0 + 15_000);
    byo_sync_now(&core_a);
    let a_snips = core_a.snippets.as_ref().unwrap().sync_rows();
    assert_eq!(a_snips.len(), 1, "no duplicate snippets after round-trip");
    assert_eq!(a_snips[0].text, "Hello updated by Device B");
    let a_links = core_a.quicklinks.as_ref().unwrap().sync_rows();
    assert_eq!(a_links.len(), 1, "no duplicate quicklinks after round-trip");
    assert_eq!(
        a_links[0].url_template,
        "https://docs.example.com/b/{argument}"
    );

    // Concurrent edits on both devices create conflicts for snippet, quicklink, and ai_command.
    clock_a.set_fake(T0 + 25_000);
    core_a
        .snippet_update(s_id_a, "Greeting", ";hi", "Device A concurrent version")
        .unwrap();
    core_a
        .quicklink_update(
            q_id_a,
            "Docs",
            "https://docs.example.com/a-conflict/{argument}",
        )
        .unwrap();
    save_ai_cmd(&core_a, "cmd-summarize", "Summarize A conflict", "From A");
    byo_sync_now(&core_a);

    clock_b.set_fake(T0 + 50_000);
    core_b
        .snippet_update(s_id_b, "Greeting", ";hi", "Device B winning version")
        .unwrap();
    core_b
        .quicklink_update(q_id_b, "Docs", "https://docs.example.com/b-win/{argument}")
        .unwrap();
    save_ai_cmd(&core_b, "cmd-summarize", "Summarize B win", "From B");
    let sync_b_conflict = byo_sync_now(&core_b);
    assert_eq!(sync_b_conflict["conflicts_created"], json!(3));

    // Restore each conflict on Device B and confirm snippet, quicklink, and ai_command revert to A.
    let conflicts_reply: JsonValue = serde_json::from_str(
        &core_b
            .studio_command_json(&json!({ "op": "byo_sync_conflicts" }).to_string())
            .unwrap(),
    )
    .unwrap();
    let conflicts = conflicts_reply["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 3);
    for rec in conflicts {
        let cid = rec["conflict_id"].as_str().unwrap();
        let cmd = json!({
            "op": "byo_sync_resolve_conflict",
            "conflict_id": cid,
            "action": "restore"
        })
        .to_string();
        let res: JsonValue =
            serde_json::from_str(&core_b.studio_command_json(&cmd).unwrap()).unwrap();
        assert_eq!(res["ok"], json!(true));
    }

    assert_eq!(
        core_b.snippets.as_ref().unwrap().sync_rows()[0].text,
        "Device A concurrent version"
    );
    assert_eq!(
        core_b.quicklinks.as_ref().unwrap().sync_rows()[0].url_template,
        "https://docs.example.com/a-conflict/{argument}"
    );
    assert_eq!(
        core_b.ai.custom_commands_snapshot()[0].title,
        "Summarize A conflict"
    );
    let _ = std::fs::remove_dir_all(&sync_dir);
}

#[test]
fn encrypted_backup_rejects_oversized_file_before_reading() {
    let (core, dir, _host) = start_core("studio_backup_oversized");
    let big_path = dir.join("oversized.flashbackup");
    let file = std::fs::File::create(&big_path).unwrap();
    file.set_len((crate::encrypted_backup::MAX_ENCRYPTED_BACKUP_BYTES as u64) + 1)
        .unwrap();
    drop(file);

    let err = core
        .studio_command_json(
            &json!({
                "op": "backup_preview",
                "path": big_path.to_string_lossy(),
                "passphrase": "correct-horse-battery-staple"
            })
            .to_string(),
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("maximum size"),
        "expected maximum size error, got: {err}"
    );
}
