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

fn studio_cmd(core: &Core, payload: &JsonValue) -> JsonValue {
    serde_json::from_str(&core.studio_command_json(&payload.to_string()).unwrap()).unwrap()
}

fn start_widgets_core(name: &str) -> Core {
    let dir = temp_dir(name);
    let (events, _rx) = channel_sink();
    let host = Arc::new(MemoryHost::default());
    let mut cfg = config(&dir, Some(events), &Arc::new(CoreClock::fixed(T0)));
    cfg.host_services = Some(Arc::clone(&host) as Arc<dyn HostServices>);
    cfg.notes = true;
    cfg.now_playing = true;
    Core::new(cfg).unwrap()
}

#[test]
fn widgets_layout_size_config_and_plugin_summaries_end_to_end() {
    let core = start_widgets_core("studio_widgets_layout");

    // Zero index shift: ai_routing stays at 178, widgets_layout appends cleanly at 188.
    assert_eq!(
        core.setting_descriptor(178).unwrap().0,
        "ai_routing.quick_provider"
    );
    assert_eq!(
        core.setting_descriptor(188).unwrap().0,
        "widgets_layout.layout"
    );

    let enabled = studio_cmd(
        &core,
        &json!({ "op": "widgets_set_enabled", "enabled": true }),
    );
    assert_eq!(enabled["layout"], json!("strip"));
    assert_eq!(enabled["shortcut_display"], json!("on_modifier"));
    assert_eq!(enabled["row_count"], json!(1));

    // widgets_set_layout syncs [widgets_layout] and legacy [widgets].compact / show_shortcuts.
    let grid = studio_cmd(
        &core,
        &json!({ "op": "widgets_set_layout", "layout": "grid", "shortcut_display": "off" }),
    );
    assert_eq!(grid["layout"], json!("grid"));
    assert_eq!(grid["compact"], json!(false));
    assert_eq!(grid["shortcut_display"], json!("off"));
    assert_eq!(grid["show_shortcuts"], json!(false));
    assert_eq!(core.setting_get("widgets.compact").unwrap(), "false");
    assert_eq!(core.setting_get("widgets.show_shortcuts").unwrap(), "false");

    // All new built-ins + real active plugin summary ("calculator").
    let ordered = studio_cmd(
        &core,
        &json!({
            "op": "widgets_set_order",
            "order": [
                "now_playing", "weather", "system_monitor", "focus_timer",
                "world_clock", "pinned_notes", "clipboard_quick", "ai_sessions"
            ],
            "plugin_slots": ["calculator"]
        }),
    );
    let cards = ordered["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 9);
    let calc_card = cards
        .iter()
        .find(|c| c["id"] == "plugin:calculator")
        .unwrap();
    assert_eq!(calc_card["title"], json!("Calculator"));
    assert_eq!(calc_card["status_kind"], json!("live"));
    assert_eq!(calc_card["payload"]["installed"], json!(true));

    // widgets_set_size & widgets_set_config persist and update snapshot immediately.
    let sized = studio_cmd(
        &core,
        &json!({ "op": "widgets_set_size", "id": "weather", "size": "wide" }),
    );
    let wx = sized["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "weather")
        .unwrap();
    assert_eq!(
        (wx["size"].as_str(), wx["col_span"].as_u64()),
        (Some("wide"), Some(12))
    );

    let configured = studio_cmd(
        &core,
        &json!({
            "op": "widgets_set_config",
            "id": "weather",
            "config": { "city": "Istanbul", "unit": "f" }
        }),
    );
    let wx_cfg = configured["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "weather")
        .unwrap();
    assert_eq!(wx_cfg["title"], json!("Istanbul"));
    assert_eq!(wx_cfg["payload"]["unit"], json!("f"));
}

#[test]
fn widgets_now_playing_cache_and_toggle_task_end_to_end() {
    let core = start_widgets_core("studio_widgets_live");
    let _ = studio_cmd(
        &core,
        &json!({ "op": "widgets_set_enabled", "enabled": true }),
    );

    // Now Playing widget stays populated after exiting the Now Playing scope.
    core.set_now_playing(vec![crate::plugins::now_playing::NowPlayingRecord {
        token: "spotify".to_owned(),
        title: "Starlight".to_owned(),
        artist: "Muse".to_owned(),
        album: "Black Holes".to_owned(),
        app_name: "Spotify".to_owned(),
        icon_key: "com.spotify.client".to_owned(),
        flags: crate::abi::TRACK_FLAG_PLAYING,
    }])
    .unwrap();
    core.set_now_playing(Vec::new()).unwrap();
    let after_exit = studio_cmd(&core, &json!({ "op": "widgets_snapshot" }));
    let np = after_exit["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "now_playing")
        .unwrap();
    assert_eq!(np["title"], json!("Starlight"));
    assert_eq!(np["subtitle"], json!("Muse"));
    assert_eq!(np["payload"]["album"], json!("Black Holes"));
    assert_eq!(np["badge"], json!("Playing"));

    // Notes & Tasks widget + inline widgets_toggle_task op.
    let saved_task = core
        .tasks_save(crate::notes::TaskSaveInput {
            id: "",
            title: "Ship Wave 1A",
            notes: "",
            priority: crate::notes::TaskPriority::High,
            due_date: "2026-12-20",
            completed: false,
        })
        .unwrap();
    let toggled = studio_cmd(
        &core,
        &json!({ "op": "widgets_toggle_task", "task_id": saved_task.id }),
    );
    assert_eq!(toggled["ok"], json!(true));
    assert_eq!(toggled["completed"], json!(true));
    let notes_card = toggled["widgets"]["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "pinned_notes")
        .unwrap();
    assert_eq!(notes_card["payload"]["open_task_count"], json!(0));
}
