//! End-to-end Core tests for Theme Studio, Root Search Widgets, Cloud Sync E2EE, and
//! Bridge-v1-safe unavailable no-ops for legacy backup/BYO-Folder sync and Focus exports.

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
fn studio_theme_widgets_e2ee_and_safe_removed_ops_end_to_end() {
    let (core, _dir, _host) = start_core("studio_v031_e2e");

    // 1. Default state: widgets disabled, zero cards, no active custom theme, E2EE disabled,
    // backup & byo_sync idle stubs.
    let state: JsonValue = serde_json::from_str(&core.studio_state_json().unwrap()).unwrap();
    assert_eq!(state["widgets"]["enabled"], json!(false));
    assert_eq!(state["widgets"]["cards"], json!([]));
    assert_eq!(state["themes"]["active_theme_id"], json!(""));
    assert_eq!(state["cloud_e2ee"]["enabled"], json!(false));
    assert_eq!(state["backup"]["enabled"], json!(false));
    assert_eq!(state["backup"]["last_status"], json!("unavailable"));
    assert_eq!(state["byo_sync"]["enabled"], json!(false));
    assert_eq!(state["byo_sync"]["watching"], json!(false));

    // 2. Theme Studio: save & activate.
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

    // 3. Opt-in Root Widgets: enable and verify 4 live cards populate (no Focus widget).
    let enabled_widgets: JsonValue = serde_json::from_str(
        &core
            .studio_command_json(
                &json!({ "op": "widgets_set_enabled", "enabled": true }).to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(enabled_widgets["enabled"], json!(true));
    let cards = enabled_widgets["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 4);
    assert!(!cards.iter().any(|c| c["id"] == "focus"));

    // 4. Cloud Sync E2EE: enable -> export recovery key -> disable & delete key -> unlock via recovery key.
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

#[test]
fn removed_backup_byo_and_focus_ops_are_safe_bridge_v1_noops() {
    let (core, _dir, _host) = start_core("studio_v031_noops");

    for op in [
        "backup_now",
        "backup_check_schedule",
        "backup_list",
        "byo_sync_set_folder",
        "byo_sync_now",
        "byo_sync_conflicts",
    ] {
        let reply: JsonValue = serde_json::from_str(
            &core
                .studio_command_json(&json!({ "op": op }).to_string())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(reply["ok"], json!(false), "op {op} should report ok=false");
        assert_eq!(
            reply["unavailable"],
            json!(true),
            "op {op} should report unavailable=true"
        );
    }

    let focus_state: JsonValue = serde_json::from_str(&core.focus_state_json().unwrap()).unwrap();
    assert_eq!(focus_state["status"], json!("idle"));
    let focus_reply: JsonValue = serde_json::from_str(
        &core
            .focus_command_json(&json!({ "op": "start", "name": "Deep Work" }).to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(focus_reply["unavailable"], json!(true));
    assert_eq!(focus_reply["state"]["status"], json!("idle"));
}
