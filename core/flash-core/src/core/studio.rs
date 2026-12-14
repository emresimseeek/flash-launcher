//! Core-owned Milestone M7 Studio facade unifying Theme Studio, Opt-In Root Search Widgets,
//! Scheduled Encrypted Backups, BYO-Folder Sync, and Cloud Sync Client-Side E2EE.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value as JsonValue, json};

use crate::byo_sync::ByoFolderWatcher;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{
    ByoSyncSettings, SettingsSnapshot, SyncE2eeSettings, ThemeStudioSettings, WidgetsSettings,
};
use crate::sync::lock;
use crate::sync_engine::e2ee::{
    E2eeMasterKey, delete_master_key, load_master_key, store_master_key,
};
use crate::sync_engine::{SyncReason, SyncRequestKind};
use crate::themes::{ThemeDocument, ThemeStore};
use crate::widgets::{WidgetInputs, build_widgets_snapshot, route_widget_action};

use super::Core;

/// Core-owned state container for Theme Studio and Root Search Widgets.
pub struct StudioService {
    pub(super) themes: ThemeStore,
    pub(super) byo_watcher: Mutex<Option<ByoFolderWatcher>>,
    pub(super) shared: Mutex<Option<Arc<Shared>>>,
}

impl StudioService {
    /// Creates an idle `StudioService` with zero background threads started.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            themes: ThemeStore::new(data_dir),
            byo_watcher: Mutex::new(None),
            shared: Mutex::new(None),
        }
    }

    /// Attaches the search notice bus and applies initial Studio settings.
    pub(crate) fn attach(&self, shared: Arc<Shared>, _data_dir: &Path, snap: &SettingsSnapshot) {
        *lock(&self.shared) = Some(shared);
        self.reconcile_byo_watcher(&ByoSyncSettings::from_snapshot(snap));
    }

    /// Reacts to live changes in any Studio settings section.
    pub(crate) fn on_settings_changed(&self, _data_dir: &Path, snap: &SettingsSnapshot) {
        self.reconcile_byo_watcher(&ByoSyncSettings::from_snapshot(snap));
        self.emit_changed();
    }

    /// Stops any active watcher cleanly on Core shutdown.
    pub(crate) fn shutdown(&self) {
        if let Some(watcher) = lock(&self.byo_watcher).take() {
            watcher.stop();
        }
    }

    pub(super) fn emit_changed(&self) {
        if let Some(shared) = lock(&self.shared).as_ref() {
            shared.post(Notice::StudioChanged);
        }
    }

    /// BYO-Folder auto-watch is disabled; always stops any previously running watcher.
    fn reconcile_byo_watcher(&self, _cfg: &ByoSyncSettings) {
        let mut guard = lock(&self.byo_watcher);
        if let Some(prev) = guard.take() {
            prev.stop();
        }
    }
}

impl Core {
    /// Returns the redacted M7 Studio state snapshot (`themes`, `widgets`, `backup`, `byo_sync`,
    /// `cloud_e2ee`) as UTF-8 JSON. Never contains passphrases, recovery keys, or private bodies.
    pub fn studio_state_json(&self) -> Result<String, Error> {
        self.refuse_when_closing()?;
        let snap = self.settings.snapshot();
        let theme_cfg = ThemeStudioSettings::from_snapshot(&snap);
        let widgets_cfg = WidgetsSettings::from_snapshot(&snap);
        let e2ee_cfg = SyncE2eeSettings::from_snapshot(&snap);

        let themes = self.studio.themes.list().unwrap_or_default();
        let active_resolved = if theme_cfg.active_theme_id.is_empty() {
            None
        } else {
            themes
                .iter()
                .find(|t| t.id == theme_cfg.active_theme_id)
                .map(|t| t.resolved.clone())
        };

        let widgets_snap = self.build_widgets_snapshot_live(&widgets_cfg);
        let e2ee_status = self.build_e2ee_status_json(&e2ee_cfg);

        to_json(&json!({
            "themes": {
                "active_theme_id": theme_cfg.active_theme_id,
                "live_preview": theme_cfg.live_preview,
                "active_resolved": active_resolved,
                "themes": themes,
            },
            "widgets": widgets_snap,
            "backup": {
                "enabled": false,
                "schedule": "off",
                "directory": "",
                "resolved_directory": "",
                "keep_last_n": 7,
                "skip_on_battery": true,
                "on_battery": false,
                "has_saved_passphrase": false,
                "last_backup_ms": 0,
                "last_file_name": "",
                "last_status": "unavailable",
                "backup_count": 0,
            },
            "byo_sync": {
                "enabled": false,
                "folder": "",
                "auto_watch": false,
                "watching": false,
                "settings": false,
                "snippets": false,
                "quicklinks": false,
                "notes": false,
                "themes": false,
                "ai_commands": false,
                "device_id": "",
                "last_sync_ms": 0,
                "conflicts_count": 0,
            },
            "cloud_e2ee": e2ee_status,
        }))
    }

    /// Executes one JSON-encoded M7 Studio command (`{"op": "..."}`) and returns its UTF-8 JSON
    /// response.
    pub fn studio_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        let val: JsonValue = serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
            what: "studio command json",
        })?;
        let op = val
            .get("op")
            .and_then(JsonValue::as_str)
            .ok_or(Error::InvalidArgument {
                what: "studio command op",
            })?;

        match op {
            "theme_list" => self.op_theme_list(),
            "theme_get" => self.op_theme_get(&val),
            "theme_save" => self.op_theme_save(&val),
            "theme_delete" => self.op_theme_delete(&val),
            "theme_activate" => self.op_theme_activate(&val),
            "theme_preview" | "theme_preview_contrast" => op_theme_preview(&val),
            "theme_export" => self.op_theme_export(&val),
            "theme_import" => self.op_theme_import(&val),

            "widgets_snapshot" => self.op_widgets_snapshot(),
            "widgets_set_enabled" => self.op_widgets_set_enabled(&val),
            "widgets_set_order" => self.op_widgets_set_order(&val),
            "widgets_action" | "widget_action" => op_widgets_action(&val),

            "backup_set_passphrase"
            | "backup_clear_passphrase"
            | "backup_set_battery_state"
            | "backup_check_schedule"
            | "backup_now"
            | "backup_list"
            | "backup_preview"
            | "backup_restore"
            | "byo_sync_set_folder"
            | "byo_sync_now"
            | "byo_sync_conflicts"
            | "byo_sync_resolve_conflict" => to_json(&json!({
                "ok": false,
                "unavailable": true,
                "decision": "disabled",
                "backups": [],
                "conflicts": [],
            })),

            "e2ee_status" => {
                let cfg = SyncE2eeSettings::from_snapshot(&self.settings.snapshot());
                to_json(&self.build_e2ee_status_json(&cfg))
            }
            "e2ee_enable" | "sync_e2ee_setup" => self.op_e2ee_enable(),
            "e2ee_unlock_with_recovery_key" | "sync_e2ee_restore_key" => self.op_e2ee_unlock(&val),
            "e2ee_export_recovery_key" | "sync_e2ee_export_key" => self.op_e2ee_export_key(),
            "e2ee_disable" | "sync_e2ee_disable" => self.op_e2ee_disable(&val),

            _ => Err(Error::InvalidArgument {
                what: "unknown studio command op",
            }),
        }
    }

    pub(super) fn build_widgets_snapshot_live(
        &self,
        cfg: &WidgetsSettings,
    ) -> crate::widgets::WidgetsSnapshot {
        if !cfg.enabled {
            return build_widgets_snapshot(cfg, &WidgetInputs::default());
        }
        let now_s = self.clock.now_ms() / 1000;
        let cal_snap = self.calendar.snapshot();
        let track = self.now_playing.as_ref().and_then(|p| p.primary_track());
        let pinned_notes = self
            .personal
            .notes
            .as_ref()
            .and_then(|n| n.list_notes().ok())
            .map_or_default(|notes| notes.into_iter().filter(|n| n.pinned).collect::<Vec<_>>());
        let (ai_count, ai_latest) = self.ai.recent_chats_summary();
        let plugin_summaries: Vec<(String, String, String)> = Vec::new();
        let inputs = WidgetInputs {
            now_s,
            calendar: Some(&cal_snap),
            now_playing: track.as_ref(),
            focus: None,
            pinned_notes: &pinned_notes,
            ai_chats: (
                ai_count,
                ai_latest
                    .as_ref()
                    .map(|(id, title, model)| (id.as_str(), title.as_str(), model.as_str())),
            ),
            plugin_summaries: &plugin_summaries,
        };
        build_widgets_snapshot(cfg, &inputs)
    }

    fn op_theme_list(&self) -> Result<String, Error> {
        let cfg = ThemeStudioSettings::from_snapshot(&self.settings.snapshot());
        let themes = self.studio.themes.list()?;
        to_json(&json!({
            "active_theme_id": cfg.active_theme_id,
            "themes": themes,
        }))
    }

    fn op_theme_get(&self, val: &JsonValue) -> Result<String, Error> {
        let id = require_str(val, "id")?;
        let theme = self.studio.themes.get(id)?;
        to_json(&json!({ "theme": theme }))
    }

    fn op_theme_save(&self, val: &JsonValue) -> Result<String, Error> {
        let theme_val = val.get("theme").ok_or(Error::InvalidArgument {
            what: "missing theme payload",
        })?;
        let doc: ThemeDocument =
            serde_json::from_value(theme_val.clone()).map_err(|_| Error::InvalidArgument {
                what: "invalid theme document",
            })?;
        let preview = doc.preview()?;
        let saved = self.studio.themes.save(&doc)?;
        self.studio.emit_changed();
        to_json(&json!({
            "theme": saved,
            "contrast": preview.contrast,
        }))
    }

    fn op_theme_delete(&self, val: &JsonValue) -> Result<String, Error> {
        let id = require_str(val, "id")?;
        self.studio.themes.delete(id)?;
        let cfg = ThemeStudioSettings::from_snapshot(&self.settings.snapshot());
        let cleared_active = if cfg.active_theme_id == id {
            self.settings.set("theme_studio.active_theme_id", "\"\"")?;
            true
        } else {
            false
        };
        self.studio.emit_changed();
        to_json(&json!({
            "ok": true,
            "cleared_active": cleared_active,
        }))
    }

    fn op_theme_activate(&self, val: &JsonValue) -> Result<String, Error> {
        let id = val
            .get("id")
            .and_then(JsonValue::as_str)
            .unwrap_or_default()
            .trim();
        let resolved = if id.is_empty() {
            self.settings.set("theme_studio.active_theme_id", "\"\"")?;
            None
        } else {
            let summary = self.studio.themes.get(id)?;
            let frag = serde_json::to_string(&summary.id)
                .map_err(|_| Error::InvalidArgument { what: "theme id" })?;
            self.settings.set("theme_studio.active_theme_id", &frag)?;
            Some(summary.resolved)
        };
        self.studio.emit_changed();
        to_json(&json!({
            "active_theme_id": id,
            "resolved": resolved,
        }))
    }

    fn op_theme_export(&self, val: &JsonValue) -> Result<String, Error> {
        let id = require_str(val, "id")?;
        let exported = self.studio.themes.export(id)?;
        to_json(&exported)
    }

    fn op_theme_import(&self, val: &JsonValue) -> Result<String, Error> {
        let json_str = require_str(val, "json")?;
        let saved = self.studio.themes.import_json(json_str)?;
        let contrast = crate::themes::evaluate_contrast(&saved.resolved);
        self.studio.emit_changed();
        to_json(&json!({
            "theme": saved,
            "contrast": contrast,
        }))
    }

    fn op_widgets_snapshot(&self) -> Result<String, Error> {
        let cfg = WidgetsSettings::from_snapshot(&self.settings.snapshot());
        let snap = self.build_widgets_snapshot_live(&cfg);
        to_json(&snap)
    }

    fn op_widgets_set_enabled(&self, val: &JsonValue) -> Result<String, Error> {
        let enabled =
            val.get("enabled")
                .and_then(JsonValue::as_bool)
                .ok_or(Error::InvalidArgument {
                    what: "widgets enabled bool",
                })?;
        self.settings
            .set("widgets.enabled", if enabled { "true" } else { "false" })?;
        self.studio.emit_changed();
        self.op_widgets_snapshot()
    }

    fn op_widgets_set_order(&self, val: &JsonValue) -> Result<String, Error> {
        let order_arr =
            val.get("order")
                .and_then(JsonValue::as_array)
                .ok_or(Error::InvalidArgument {
                    what: "widgets order array",
                })?;
        let order_vec: Vec<String> = order_arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let frag = toml_string_array(&order_vec)?;
        self.settings.set("widgets.order", &frag)?;
        if let Some(slots_arr) = val.get("plugin_slots").and_then(JsonValue::as_array) {
            let slots_vec: Vec<String> = slots_arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            let slots_frag = toml_string_array(&slots_vec)?;
            self.settings.set("widgets.plugin_slots", &slots_frag)?;
        }
        self.studio.emit_changed();
        self.op_widgets_snapshot()
    }

    fn build_e2ee_status_json(&self, cfg: &SyncE2eeSettings) -> JsonValue {
        let origin = self.cloud_origin_canonical();
        let (sync_enabled, key_missing_error) = self.sync.as_ref().map_or((false, false), |s| {
            let snap = s.snapshot();
            (s.is_enabled(), snap.reason == SyncReason::E2eeKeyMissing)
        });
        // Never touch the OS keychain while E2EE and cloud sync are both unconfigured/off
        // (e.g. startup theme/widget snapshots in signed-out local-only mode).
        let has_local_key = if cfg.enabled
            || !cfg.key_fingerprint.is_empty()
            || sync_enabled
            || key_missing_error
        {
            self.host_services
                .as_ref()
                .and_then(|h| load_master_key(h, origin.as_deref()).ok().flatten())
                .is_some()
        } else {
            false
        };
        json!({
            "enabled": cfg.enabled,
            "has_local_key": has_local_key,
            "key_fingerprint": cfg.key_fingerprint,
            "sync_enabled": sync_enabled,
            "key_missing_error": key_missing_error,
        })
    }

    fn op_e2ee_enable(&self) -> Result<String, Error> {
        let host = self.host_services.as_ref().ok_or(Error::NotFound {
            what: "OS keychain host services",
        })?;
        let origin = self.cloud_origin_canonical();
        let key = if let Some(existing) = load_master_key(host, origin.as_deref())
            .map_err(crate::sync_engine::e2ee::E2eeError::into_core_error)?
        {
            existing
        } else {
            let fresh = E2eeMasterKey::generate()
                .map_err(crate::sync_engine::e2ee::E2eeError::into_core_error)?;
            store_master_key(host, origin.as_deref(), &fresh)?;
            fresh
        };
        let kid_frag = serde_json::to_string(key.kid()).map_err(|_| Error::Internal {
            message: "serializing e2ee fingerprint".to_owned(),
        })?;
        self.settings.set("sync_e2ee.key_fingerprint", &kid_frag)?;
        self.settings.set("sync_e2ee.enabled", "true")?;
        self.queue_e2ee_reencrypt_upgrade();
        let rk = key.to_recovery_key();
        self.studio.emit_changed();
        to_json(&json!({
            "enabled": true,
            "key_fingerprint": key.kid(),
            "recovery_key": rk.as_str(),
        }))
    }

    fn op_e2ee_unlock(&self, val: &JsonValue) -> Result<String, Error> {
        let host = self.host_services.as_ref().ok_or(Error::NotFound {
            what: "OS keychain host services",
        })?;
        let raw_rk = require_str(val, "recovery_key")?;
        let key = E2eeMasterKey::from_recovery_key(raw_rk)
            .map_err(crate::sync_engine::e2ee::E2eeError::into_core_error)?;
        let origin = self.cloud_origin_canonical();
        store_master_key(host, origin.as_deref(), &key)?;
        let kid_frag = serde_json::to_string(key.kid()).map_err(|_| Error::Internal {
            message: "serializing e2ee fingerprint".to_owned(),
        })?;
        self.settings.set("sync_e2ee.key_fingerprint", &kid_frag)?;
        self.settings.set("sync_e2ee.enabled", "true")?;
        if let Some(cloud) = &self.cloud {
            let _ = cloud.sync_request(SyncRequestKind::Now);
        }
        self.studio.emit_changed();
        to_json(&json!({
            "enabled": true,
            "has_local_key": true,
            "key_fingerprint": key.kid(),
        }))
    }

    fn op_e2ee_export_key(&self) -> Result<String, Error> {
        let host = self.host_services.as_ref().ok_or(Error::NotFound {
            what: "OS keychain host services",
        })?;
        let origin = self.cloud_origin_canonical();
        let key = load_master_key(host, origin.as_deref())
            .map_err(crate::sync_engine::e2ee::E2eeError::into_core_error)?
            .ok_or(Error::NotFound {
                what: "cloud sync encryption key",
            })?;
        let rk = key.to_recovery_key();
        to_json(&json!({
            "key_fingerprint": key.kid(),
            "recovery_key": rk.as_str(),
        }))
    }

    fn op_e2ee_disable(&self, val: &JsonValue) -> Result<String, Error> {
        let delete_key = val
            .get("delete_key")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        self.settings.set("sync_e2ee.enabled", "false")?;
        if delete_key && let Some(host) = self.host_services.as_ref() {
            let origin = self.cloud_origin_canonical();
            delete_master_key(host, origin.as_deref())?;
            self.settings.set("sync_e2ee.key_fingerprint", "\"\"")?;
        }
        self.studio.emit_changed();
        let cfg = SyncE2eeSettings::from_snapshot(&self.settings.snapshot());
        to_json(&self.build_e2ee_status_json(&cfg))
    }

    fn queue_e2ee_reencrypt_upgrade(&self) {
        let Ok(reader) = flash_store::open_reader(&super::db_dir(&self.data_dir)) else {
            return;
        };
        let Ok(known) = reader.load_sync_known() else {
            return;
        };
        let now_s = self.clock.now_ms() / 1000;
        let ops: Vec<flash_store::WriteOp> = known
            .into_iter()
            .filter(|k| k.size_bytes > 0)
            .map(|k| flash_store::WriteOp::SyncPendingMark {
                item_key: k.item_key,
                changed_at: now_s,
            })
            .collect();
        if !ops.is_empty() {
            let _ = self.commit(ops);
        }
        if let Some(cloud) = &self.cloud {
            let _ = cloud.sync_request(SyncRequestKind::Now);
        }
    }

    fn cloud_origin_canonical(&self) -> Option<String> {
        let (_, dev_origin, _) = self.settings.cloud_settings();
        let trimmed = dev_origin.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    }
}

fn op_theme_preview(val: &JsonValue) -> Result<String, Error> {
    let theme_val = val.get("theme").ok_or(Error::InvalidArgument {
        what: "missing theme payload",
    })?;
    let doc: ThemeDocument =
        serde_json::from_value(theme_val.clone()).map_err(|_| Error::InvalidArgument {
            what: "invalid theme document",
        })?;
    let preview = doc.preview()?;
    to_json(&preview)
}

fn op_widgets_action(val: &JsonValue) -> Result<String, Error> {
    let id = require_str(val, "id")?;
    let action_id = val.get("action_id").and_then(JsonValue::as_str);
    let action_target = val.get("action_target").and_then(JsonValue::as_str);
    let outcome = route_widget_action(id, action_id, action_target);
    to_json(&outcome)
}

pub(super) fn require_str<'a>(val: &'a JsonValue, field: &'static str) -> Result<&'a str, Error> {
    val.get(field)
        .and_then(JsonValue::as_str)
        .ok_or(Error::InvalidArgument { what: field })
}

pub(super) fn to_json<T: serde::Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|e| Error::Internal {
        message: format!("serializing studio json: {e}"),
    })
}

fn toml_string_array(items: &[String]) -> Result<String, Error> {
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        parts.push(
            serde_json::to_string(item).map_err(|_| Error::InvalidArgument {
                what: "invalid string list entry",
            })?,
        );
    }
    Ok(format!("[{}]", parts.join(", ")))
}
