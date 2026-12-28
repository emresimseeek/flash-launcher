//! Game Mode Guard (zero polling, driven by `hypr_events::HyprEvent::WindowsChanged`).
//! While a non-excluded fullscreen window is focused on Hyprland, Flash global hotkeys step aside
//! so games receive every key chord cleanly.

use std::cell::{Cell, RefCell};
use std::path::Path;

use crate::hypr_windows;
use crate::hyprland;
use crate::tools::helpers::{load_json, save_json};

const CONFIG_FILE: &str = "game-mode.json";
const MAX_EXCLUDED: usize = 64;

#[derive(Debug, Clone, Default)]
pub struct GameModeConfig {
    /// Off at first: terminals and editors run fullscreen on tiling desktops, so holding back
    /// hotkeys there has to be the user's own choice.
    pub enabled: bool,
    pub excluded: Vec<String>,
}

pub fn normalize_excluded(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let trimmed = part.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && !out.contains(&trimmed) && out.len() < MAX_EXCLUDED {
            out.push(trimmed);
        }
    }
    out
}

pub fn load_config(data_dir: &Path) -> GameModeConfig {
    let Some(v) = load_json(data_dir, CONFIG_FILE) else {
        return GameModeConfig::default();
    };
    let enabled = v
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let excluded = v
        .get("excluded")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .take(MAX_EXCLUDED)
                .collect()
        })
        .unwrap_or_default();
    GameModeConfig { enabled, excluded }
}

pub fn save_config(data_dir: &Path, cfg: &GameModeConfig) -> Result<(), String> {
    save_json(
        data_dir,
        CONFIG_FILE,
        &serde_json::json!({
            "enabled": cfg.enabled,
            "excluded": cfg.excluded,
        }),
    )
}

pub struct GameModeGuard {
    cfg: RefCell<GameModeConfig>,
    active: Cell<bool>,
}

impl Default for GameModeGuard {
    fn default() -> Self {
        Self {
            cfg: RefCell::new(GameModeConfig::default()),
            active: Cell::new(false),
        }
    }
}

impl GameModeGuard {
    pub fn load(&self, data_dir: &Path) {
        *self.cfg.borrow_mut() = load_config(data_dir);
    }

    pub fn is_active(&self) -> bool {
        self.cfg.borrow().enabled && self.active.get()
    }

    pub fn toggle(&self, data_dir: &Path) -> bool {
        let next = {
            let mut cfg = self.cfg.borrow_mut();
            cfg.enabled = !cfg.enabled;
            crate::tools::helpers::report_save(save_config(data_dir, &cfg));
            cfg.enabled
        };
        if !next {
            self.active.set(false);
        } else {
            self.refresh();
        }
        next
    }

    pub fn set_enabled(&self, data_dir: &Path, enabled: bool) {
        {
            let mut cfg = self.cfg.borrow_mut();
            cfg.enabled = enabled;
            crate::tools::helpers::report_save(save_config(data_dir, &cfg));
        }
        if !enabled {
            self.active.set(false);
        } else {
            self.refresh();
        }
    }

    pub fn set_excluded_text(&self, data_dir: &Path, text: &str) {
        {
            let mut cfg = self.cfg.borrow_mut();
            cfg.excluded = normalize_excluded(text);
            crate::tools::helpers::report_save(save_config(data_dir, &cfg));
        }
        self.refresh();
    }

    /// Evaluates whether the active window is a non-excluded fullscreen window off the GTK thread.
    pub fn set_active_flag(&self, active: bool) {
        self.active.set(self.cfg.borrow().enabled && active);
    }

    /// Re-evaluates whether the currently focused window is a non-excluded fullscreen window.
    pub fn refresh(&self) {
        let cfg = self.cfg.borrow();
        let fs = probe_fullscreen_game(&cfg);
        self.active.set(fs);
    }
}

/// Checks Hyprland sockets for a non-excluded fullscreen window (safe on worker threads).
pub fn probe_fullscreen_game(cfg: &GameModeConfig) -> bool {
    if !cfg.enabled {
        return false;
    }
    let Some(active) = hyprland::query_active_window() else {
        return false;
    };
    let cls = active.class.to_ascii_lowercase();
    if cfg.excluded.iter().any(|e| e == &cls) {
        return false;
    }
    let clients = hypr_windows::query_clients();
    clients
        .iter()
        .find(|c| c.address.eq_ignore_ascii_case(&active.address))
        .is_some_and(|c| c.fullscreen == 2 || c.fullscreen == 3)
}
