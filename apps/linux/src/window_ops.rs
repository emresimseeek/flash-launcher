//! Hyprland window placement, custom command execution, and saved layout capture/apply backed
//! by `Core::window_place` and `Core::window_layout_*`.
//!
//! Tiling behavior decision: Hyprland tiles windows by default, so a placement request for a
//! concrete rectangle cannot be honored while tiled. Flash floats a tiled window, records its
//! address in a bounded in-memory set (64 entries, matching core memory), and applies the
//! computed rectangle. Running `restore` puts a window that Flash floated back into tiling;
//! for a window that was already floating, `restore` moves it back to the core's saved frame.

use std::collections::{HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};

use flash_core::Core;
use flash_core::plugins::windows::{
    LAYOUT_OTHERS_LEAVE, PLACEMENT_FLAG_NO_OTHER_SCREEN, PLACEMENT_FLAG_NOTHING_TO_RESTORE,
    PLACEMENT_FLAG_UNCHANGED, PlaceTarget, WindowLayoutDraft, WindowLayoutDraftWindow,
    WindowPlaceRequest, WindowRect, WindowScreen,
};

use crate::desktop;
use crate::hypr_windows::{self, HyprClient};
use crate::hyprland::{self, MonitorGeometry};

const MAX_TILED_TRACK: usize = 64;

/// Suggested Linux `ctrl+alt+*` hotkeys matching macOS `SuggestedWindowHotKeys.swift`
/// (Super is omitted on Linux because Hyprland configs heavily bind Super).
pub const SUGGESTED_HOTKEYS: &[(&str, &str)] = &[
    ("windows:left_half", "ctrl+alt+ArrowLeft"),
    ("windows:right_half", "ctrl+alt+ArrowRight"),
    ("windows:top_half", "ctrl+alt+ArrowUp"),
    ("windows:bottom_half", "ctrl+alt+ArrowDown"),
    ("windows:top_left_quarter", "ctrl+alt+KeyU"),
    ("windows:top_right_quarter", "ctrl+alt+KeyI"),
    ("windows:bottom_left_quarter", "ctrl+alt+KeyJ"),
    ("windows:bottom_right_quarter", "ctrl+alt+KeyK"),
    ("windows:first_third", "ctrl+alt+KeyD"),
    ("windows:center_third", "ctrl+alt+KeyF"),
    ("windows:last_third", "ctrl+alt+KeyG"),
    ("windows:first_two_thirds", "ctrl+alt+KeyE"),
    ("windows:last_two_thirds", "ctrl+alt+KeyT"),
    ("windows:maximize", "ctrl+alt+Enter"),
    ("windows:center", "ctrl+alt+KeyC"),
    ("windows:next_display", "ctrl+alt+shift+ArrowRight"),
    ("windows:previous_display", "ctrl+alt+shift+ArrowLeft"),
    ("windows:restore", "ctrl+alt+Backspace"),
];

#[derive(Default)]
struct TiledTracker {
    order: VecDeque<String>,
    set: HashSet<String>,
}

impl TiledTracker {
    fn mark_floated(&mut self, addr: &str) {
        let key = addr.to_ascii_lowercase();
        if self.set.contains(&key) {
            return;
        }
        while self.order.len() >= MAX_TILED_TRACK {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        self.set.insert(key.clone());
        self.order.push_back(key);
    }

    fn take_was_tiled(&mut self, addr: &str) -> bool {
        let key = addr.to_ascii_lowercase();
        if self.set.remove(&key) {
            self.order.retain(|x| x != &key);
            true
        } else {
            false
        }
    }
}

static TILED_TRACKER: OnceLock<Mutex<TiledTracker>> = OnceLock::new();

fn tracker() -> &'static Mutex<TiledTracker> {
    TILED_TRACKER.get_or_init(|| Mutex::new(TiledTracker::default()))
}

/// Converts Hyprland monitor geometries into core `WindowScreen` entries with usable areas
/// excluding reserved bar/dock insets.
pub fn screens_from_monitors(monitors: &[MonitorGeometry]) -> Vec<WindowScreen> {
    let mut out = Vec::with_capacity(monitors.len());
    for m in monitors {
        let scale = f64::from(m.scale.max(1));
        let full_w = f64::from(m.width.max(1)) / scale;
        let full_h = f64::from(m.height.max(1)) / scale;
        let [rl, rt, rr, rb] = m.reserved;
        let res_l = f64::from(rl.max(0));
        let res_t = f64::from(rt.max(0));
        let res_r = f64::from(rr.max(0));
        let res_b = f64::from(rb.max(0));
        let vis_w = (full_w - res_l - res_r).max(1.0);
        let vis_h = (full_h - res_t - res_b).max(1.0);
        let screen = WindowScreen {
            frame: WindowRect {
                x: f64::from(m.x),
                y: f64::from(m.y),
                width: full_w,
                height: full_h,
            },
            visible: WindowRect {
                x: f64::from(m.x) + res_l,
                y: f64::from(m.y) + res_t,
                width: vis_w,
                height: vis_h,
            },
            scale,
        };
        if screen.is_valid() {
            out.push(screen);
        }
    }
    out
}

pub fn window_token_from_address(address: &str) -> u64 {
    let hex = address
        .strip_prefix("0x")
        .or_else(|| address.strip_prefix("0X"))
        .unwrap_or(address);
    u64::from_str_radix(hex, 16).unwrap_or(0)
}

fn client_rect(c: &HyprClient) -> WindowRect {
    WindowRect {
        x: f64::from(c.x),
        y: f64::from(c.y),
        width: f64::from(c.width.max(1)),
        height: f64::from(c.height.max(1)),
    }
}

/// Places `target_address` (or the active window when `None`) using `Core::window_place`.
/// Returns `Ok(None)` on success or `Ok(Some(status_note))` for benign outcomes.
pub fn place_window(
    core: &Core,
    command_id: &str,
    target_address: Option<&str>,
) -> Result<Option<String>, String> {
    let monitors = hyprland::query_monitors();
    let screens = screens_from_monitors(&monitors);
    if screens.is_empty() {
        return Err("No monitors available.".to_owned());
    }
    let addr = match target_address {
        Some(a) if hyprland::is_valid_window_address(a) => a.to_ascii_lowercase(),
        _ => hyprland::query_active_window()
            .map(|w| w.address.to_ascii_lowercase())
            .ok_or_else(|| "No active window to move.".to_owned())?,
    };
    let clients = hypr_windows::query_clients();
    let client = clients
        .iter()
        .find(|c| c.address.eq_ignore_ascii_case(&addr))
        .ok_or_else(|| "Target window is no longer open.".to_owned())?;

    let token = window_token_from_address(&addr);
    let current = client_rect(client);
    let req = WindowPlaceRequest {
        screens: &screens,
        window: current,
        window_token: token,
        target: PlaceTarget::Command(command_id),
    };

    if command_id == "restore" {
        let was_tiled = tracker()
            .lock()
            .map(|mut t| t.take_was_tiled(&addr))
            .unwrap_or(false);
        let placement = core.window_place(&req).ok();
        if was_tiled {
            if client.fullscreen != 0 {
                let _ = hypr_windows::toggle_fullscreen_mode(&addr, client.fullscreen == 1);
            }
            hypr_windows::set_floating(&addr, false)?;
            return Ok(None);
        }
        let Some(p) = placement else {
            return Ok(Some("Nothing to restore.".to_owned()));
        };
        if p.flags & PLACEMENT_FLAG_NOTHING_TO_RESTORE != 0 {
            return Ok(Some("Nothing to restore.".to_owned()));
        }
        if p.flags & PLACEMENT_FLAG_UNCHANGED != 0 {
            return Ok(None);
        }
        apply_frame(&addr, client, p.frame)?;
        return Ok(None);
    }

    let placement = core
        .window_place(&req)
        .map_err(|e| format!("Window placement failed: {e}"))?;
    if placement.flags & PLACEMENT_FLAG_NO_OTHER_SCREEN != 0 {
        return Ok(Some("There is no other display.".to_owned()));
    }
    if placement.flags & PLACEMENT_FLAG_UNCHANGED != 0 {
        return Ok(None);
    }

    if !client.floating
        && let Ok(mut t) = tracker().lock()
    {
        t.mark_floated(&addr);
    }
    apply_frame(&addr, client, placement.frame)?;
    Ok(None)
}

fn apply_frame(addr: &str, client: &HyprClient, frame: WindowRect) -> Result<(), String> {
    if client.fullscreen != 0 {
        let _ = hypr_windows::toggle_fullscreen_mode(addr, client.fullscreen == 1);
    }
    if !client.floating {
        hypr_windows::set_floating(addr, true)?;
    }
    let w = frame.width.round().max(1.0) as i32;
    let h = frame.height.round().max(1.0) as i32;
    let x = frame.x.round() as i32;
    let y = frame.y.round() as i32;
    hypr_windows::resize_window_exact(addr, w, h)?;
    hypr_windows::move_window_exact(addr, x, y)?;
    Ok(())
}

/// Captures mapped non-special Hyprland windows and saves them as a named layout.
/// Returns `(layout_id, dropped_count)`.
pub fn save_current_layout(
    core: &Core,
    name: &str,
    replacing_id: i64,
) -> Result<(i64, u32), String> {
    let monitors = hyprland::query_monitors();
    let screens = screens_from_monitors(&monitors);
    if screens.is_empty() {
        return Err("No monitors available.".to_owned());
    }
    let clients = hypr_windows::query_clients();
    let windows: Vec<WindowLayoutDraftWindow> = clients
        .into_iter()
        .filter(|c| c.mapped && !c.workspace_name.starts_with("special:"))
        .filter(|c| !c.class.is_empty() || !c.initial_class.is_empty())
        .take(64)
        .map(|c| {
            let app = if !c.class.is_empty() {
                c.class.clone()
            } else {
                c.initial_class.clone()
            };
            WindowLayoutDraftWindow {
                app,
                frame: client_rect(&c),
            }
        })
        .collect();
    if windows.is_empty() {
        return Err("No open windows to save.".to_owned());
    }
    let draft = WindowLayoutDraft {
        layout_id: replacing_id,
        name: name.to_owned(),
        others: LAYOUT_OTHERS_LEAVE,
        screens,
        windows,
    };
    core.window_layout_save(&draft).map_err(|e| e.to_string())
}

/// Applies saved window layout `layout_id` across currently open Hyprland windows.
pub fn apply_layout(core: &Core, layout_id: i64) -> Result<Option<String>, String> {
    let layouts = core.window_layouts().map_err(|e| e.to_string())?;
    let layout = layouts
        .into_iter()
        .find(|l| l.id == layout_id)
        .ok_or_else(|| "Layout not found.".to_owned())?;
    let monitors = hyprland::query_monitors();
    let screens = screens_from_monitors(&monitors);
    if screens.is_empty() {
        return Err("No monitors available.".to_owned());
    }
    let clients = hypr_windows::query_clients();
    let mut used = HashSet::new();
    let mut placed = 0usize;
    let mut launched = 0usize;

    for (idx, entry) in layout.entries.iter().enumerate() {
        let wanted = entry.app.to_ascii_lowercase();
        let matched = clients.iter().find(|c| {
            c.mapped
                && !used.contains(&c.address)
                && (c.class.eq_ignore_ascii_case(&wanted)
                    || c.initial_class.eq_ignore_ascii_case(&wanted))
        });
        let Some(client) = matched else {
            if entry.opens_app
                && let Some(desk) = desktop::scan_applications().into_iter().find(|d| {
                    let stem = d
                        .desktop_id
                        .strip_suffix(".desktop")
                        .unwrap_or(&d.desktop_id);
                    stem.eq_ignore_ascii_case(&wanted)
                        || stem
                            .rsplit('.')
                            .next()
                            .is_some_and(|t| t.eq_ignore_ascii_case(&wanted))
                })
                && desktop::launch_desktop_file(&desk.path).is_ok()
            {
                launched += 1;
            }
            continue;
        };
        used.insert(client.address.clone());
        let req = WindowPlaceRequest {
            screens: &screens,
            window: client_rect(client),
            window_token: window_token_from_address(&client.address),
            target: PlaceTarget::LayoutEntry {
                layout_id,
                entry: idx as u32,
            },
        };
        let p = core
            .window_place(&req)
            .map_err(|e| format!("Layout placement failed: {e}"))?;
        if !client.floating
            && let Ok(mut t) = tracker().lock()
        {
            t.mark_floated(&client.address);
        }
        apply_frame(&client.address, client, p.frame)?;
        placed += 1;
    }

    if launched > 0 {
        Ok(Some(format!(
            "Placed {placed} window(s), launched {launched}."
        )))
    } else {
        Ok(None)
    }
}

/// Applies suggested `ctrl+alt+*` hotkeys for unbound built-in window commands, skipping
/// existing Flash hotkeys and live Hyprland binds.
pub fn apply_suggested_hotkeys(core: &Core) -> String {
    let existing: HashSet<String> = core
        .hotkeys()
        .unwrap_or_default()
        .into_iter()
        .map(|(_, k)| k)
        .collect();
    let mut bound = 0usize;
    let mut skipped_conflict = 0usize;
    let mut skipped_existing = 0usize;

    for &(item_key, combo) in SUGGESTED_HOTKEYS {
        if existing.contains(item_key) {
            skipped_existing += 1;
            continue;
        }
        if crate::hotkeys::check_live_conflict(combo).is_some() {
            skipped_conflict += 1;
            continue;
        }
        if core.hotkey_set(item_key, combo).is_ok() {
            bound += 1;
        } else {
            skipped_conflict += 1;
        }
    }

    let mut parts = Vec::new();
    if bound > 0 {
        parts.push(format!("Bound {bound}"));
    }
    if skipped_conflict > 0 {
        parts.push(format!("Skipped {skipped_conflict} conflicting"));
    }
    if parts.is_empty() && skipped_existing > 0 {
        "All suggested hotkeys are already set.".to_owned()
    } else if parts.is_empty() {
        "No hotkeys bound.".to_owned()
    } else {
        parts.join(". ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_usable_screens_excluding_reserved_bars() {
        let monitors = vec![
            MonitorGeometry {
                id: 0,
                name: "HDMI-A-1".to_owned(),
                x: 0,
                y: 360,
                width: 1920,
                height: 1080,
                scale: 1,
                reserved: [0, 28, 0, 55],
                focused: false,
            },
            MonitorGeometry {
                id: 1,
                name: "DP-1".to_owned(),
                x: 1920,
                y: 0,
                width: 2560,
                height: 1440,
                scale: 2,
                reserved: [10, 28, 0, 40],
                focused: true,
            },
        ];
        let screens = screens_from_monitors(&monitors);
        assert_eq!(screens.len(), 2);
        assert_eq!(screens[0].visible.y, 388.0);
        assert_eq!(screens[0].visible.height, 997.0);
        assert_eq!(screens[1].frame.width, 1280.0);
        assert_eq!(screens[1].visible.x, 1930.0);
        assert_eq!(screens[1].visible.width, 1270.0);
    }

    #[test]
    fn tracks_tiled_windows_with_bounded_capacity() {
        let mut tr = TiledTracker::default();
        tr.mark_floated("0xAbC");
        assert!(tr.take_was_tiled("0xabc"));
        assert!(!tr.take_was_tiled("0xabc"));
        for i in 0..70u64 {
            tr.mark_floated(&format!("0x{i:x}"));
        }
        assert_eq!(tr.order.len(), MAX_TILED_TRACK);
        assert!(!tr.take_was_tiled("0x0"));
        assert!(tr.take_was_tiled("0x45"));
    }
}
