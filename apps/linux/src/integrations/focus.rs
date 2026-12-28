//! Flash Focus controller on Hyprland (mirrors `apps/mac/Flash/Sources/FlashKit/Focus/`).
//!
//! The core owns session state, categories, and Block/Allow rules. This controller runs a 1-second
//! GLib timer ONLY while a session is active (zero idle cost otherwise) and gently asks blocked
//! windows to close via `hypr_windows::close_window` (never `SIGKILL`). Closed apps are recorded
//! via `push_terminated` and relaunched gently when the session ends if enabled.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use flash_core::Core;
use gtk4::glib;

use crate::desktop;
use crate::hypr_windows;

const TICK_INTERVAL: Duration = Duration::from_secs(1);

/// Decoded snapshot of `Core::focus_state_json()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FocusSnapshot {
    pub status: String,
    pub category_name: String,
    pub countdown_text: String,
    pub mode: String,
    pub snooze_minutes: Vec<i64>,
    pub restore_apps: Vec<FocusRestoreApp>,
}

impl FocusSnapshot {
    pub fn is_running(&self) -> bool {
        matches!(self.status.as_str(), "active" | "paused" | "snoozed")
    }

    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    #[cfg(test)]
    pub fn summary_line(&self) -> Option<String> {
        if !self.is_running() {
            return None;
        }
        let name = if self.category_name.is_empty() {
            "Focus"
        } else {
            &self.category_name
        };
        Some(match self.status.as_str() {
            "paused" => format!(
                "Focus Paused \u{00B7} {name} \u{00B7} {}",
                self.countdown_text
            ),
            "snoozed" => format!("Focus Snoozed \u{00B7} {}", self.countdown_text),
            _ => format!("Focus \u{00B7} {name} \u{00B7} {}", self.countdown_text),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusRestoreApp {
    pub app_id: String,
    pub launch_path: String,
    pub name: String,
}

/// Manages Flash Focus state sync, timer heartbeat, and gentle Hyprland enforcement.
pub struct FocusController {
    core: Arc<Core>,
    state: Rc<RefCell<FocusSnapshot>>,
    closed: Rc<RefCell<Vec<FocusRestoreApp>>>,
    ticker: Rc<RefCell<Option<glib::SourceId>>>,
    desktop_lookup: Rc<RefCell<Vec<desktop::DesktopEntry>>>,
}

impl FocusController {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            state: Rc::new(RefCell::new(FocusSnapshot::default())),
            closed: Rc::new(RefCell::new(Vec::new())),
            ticker: Rc::new(RefCell::new(None)),
            desktop_lookup: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn set_desktop_entries(&self, entries: Vec<desktop::DesktopEntry>) {
        *self.desktop_lookup.borrow_mut() = entries;
    }

    pub fn adopt_persisted(&self) {
        if let Ok(raw) = self.core.focus_state_json()
            && let Some(snap) = parse_session_state(&raw)
        {
            self.apply(snap, Vec::new());
        }
    }

    pub fn toggle(&self) -> Result<(), String> {
        let reply = self.send(r#"{"op":"toggle"}"#)?;
        if let Some((snap, restore)) = parse_transition(&reply) {
            self.apply(snap, restore);
        }
        Ok(())
    }

    pub fn pause_or_resume(&self) -> Result<(), String> {
        let op = match self.state.borrow().status.as_str() {
            "paused" | "snoozed" => "resume",
            "active" => "pause",
            _ => return Ok(()),
        };
        let reply = self.send(&format!(r#"{{"op":"{op}"}}"#))?;
        if let Some(snap) = parse_session_state(&reply) {
            self.apply(snap, Vec::new());
        }
        Ok(())
    }

    pub fn snooze(&self, minutes: i64) -> Result<(), String> {
        if !self.state.borrow().is_running() {
            return Ok(());
        }
        let cmd = serde_json::json!({ "op": "snooze", "minutes": minutes });
        let reply = self.send(&cmd.to_string())?;
        if let Some(snap) = parse_session_state(&reply) {
            self.apply(snap, Vec::new());
        }
        crate::panel::show_status_from_worker(format!("Focus snoozed for {minutes} min."));
        Ok(())
    }

    pub fn extend(&self, minutes: i64) -> Result<(), String> {
        if !self.state.borrow().is_running() {
            return Ok(());
        }
        let cmd = serde_json::json!({ "op": "edit", "add_minutes": minutes });
        let reply = self.send(&cmd.to_string())?;
        if let Some(snap) = parse_session_state(&reply) {
            self.apply(snap, Vec::new());
        }
        Ok(())
    }

    pub fn complete(&self) -> Result<(), String> {
        let reply = self.send(r#"{"op":"complete"}"#)?;
        if let Some((snap, restore)) = parse_transition(&reply) {
            self.apply(snap, restore);
        }
        Ok(())
    }

    pub fn tick(&self) {
        if let Ok(reply) = self.send(r#"{"op":"tick"}"#)
            && let Some((snap, restore)) = parse_transition(&reply)
        {
            self.apply(snap, restore);
        }
    }

    pub fn core_changed(&self) {
        self.adopt_persisted();
    }

    /// Gently enforces the active Focus session against the current Hyprland window list.
    pub fn enforce_open_windows(&self) {
        if !self.state.borrow().is_active() {
            return;
        }
        let core = Arc::clone(&self.core);
        let entries = self.desktop_lookup.borrow().clone();
        crate::panel::spawn_worker("flash-focus-enforce", move || {
            let clients = hypr_windows::query_clients();
            let mut closed_now: Vec<FocusRestoreApp> = Vec::new();
            for c in clients {
                if !c.mapped {
                    continue;
                }
                let app_id = if !c.class.is_empty() {
                    &c.class
                } else {
                    &c.initial_class
                };
                if app_id.is_empty() || app_id.eq_ignore_ascii_case("app.flashlauncher.flash") {
                    continue;
                }
                let req = serde_json::json!({ "op": "should_block", "app_id": app_id });
                let Ok(reply) = core.focus_command_json(&req.to_string()) else {
                    continue;
                };
                let blocked = serde_json::from_str::<serde_json::Value>(&reply)
                    .ok()
                    .and_then(|v| v.get("blocked")?.as_bool())
                    .unwrap_or(false);
                if !blocked {
                    continue;
                }
                // Politely ask the window to close (equivalent to macOS `terminate()`).
                if hypr_windows::close_window(&c.address).is_ok() {
                    let (launch_path, name) = find_desktop_match(&entries, app_id);
                    let rec = FocusRestoreApp {
                        app_id: app_id.to_owned(),
                        launch_path,
                        name,
                    };
                    let push = serde_json::json!({
                        "op": "push_terminated",
                        "app_id": rec.app_id,
                        "launch_path": rec.launch_path,
                        "name": rec.name,
                    });
                    let _ = core.focus_command_json(&push.to_string());
                    closed_now.push(rec);
                }
            }
            if !closed_now.is_empty() {
                let count = closed_now.len();
                glib::MainContext::default().invoke(move || {
                    crate::panel::with_app_state(move |st| {
                        let mut guard = st.integrations.focus.closed.borrow_mut();
                        for rec in closed_now {
                            if !guard
                                .iter()
                                .any(|e| e.app_id.eq_ignore_ascii_case(&rec.app_id))
                            {
                                guard.push(rec);
                            }
                        }
                        drop(guard);
                        st.set_status(&format!("Focus closed {count} blocked window(s)."));
                    });
                });
            }
        });
    }

    pub fn shutdown(&self) {
        if let Some(id) = self.ticker.borrow_mut().take() {
            id.remove();
        }
    }

    fn apply(&self, next: FocusSnapshot, restore: Vec<FocusRestoreApp>) {
        let prev = self.state.borrow().clone();
        *self.state.borrow_mut() = next.clone();

        if !prev.is_running() && next.is_running() {
            self.closed.borrow_mut().clear();
            let name = if next.category_name.is_empty() {
                "Focus"
            } else {
                &next.category_name
            };
            crate::panel::show_status_from_worker(format!("Focus started: {name}."));
            if next.is_active() {
                self.enforce_open_windows();
            }
        } else if prev.is_running() && !next.is_running() {
            let mut to_reopen = restore;
            let restore_pref = self
                .core
                .setting_get("focus.restore_terminated_apps")
                .ok()
                .and_then(|s| crate::settings::toml_frag::decode_bool(&s))
                .unwrap_or(true);
            if to_reopen.is_empty() && restore_pref {
                to_reopen = self.closed.borrow().clone();
            }
            self.closed.borrow_mut().clear();
            let reopened = if restore_pref {
                relaunch_apps(&to_reopen)
            } else {
                0
            };
            let msg = if reopened > 0 {
                format!("Focus complete \u{00B7} reopened {reopened} app(s).")
            } else {
                "Focus complete.".to_owned()
            };
            crate::panel::show_status_from_worker(msg);
        } else if prev.status != "active" && next.is_active() {
            self.enforce_open_windows();
        }

        if next.is_running() {
            let mut guard = self.closed.borrow_mut();
            for rec in &next.restore_apps {
                if !guard
                    .iter()
                    .any(|e| e.app_id.eq_ignore_ascii_case(&rec.app_id))
                {
                    guard.push(rec.clone());
                }
            }
        }
        self.sync_ticker(next.is_running());
    }

    fn sync_ticker(&self, running: bool) {
        if running {
            if self.ticker.borrow().is_none() {
                let id = glib::timeout_add_local(TICK_INTERVAL, || {
                    crate::panel::with_app_state(|st| {
                        st.integrations.focus.tick();
                    });
                    glib::ControlFlow::Continue
                });
                *self.ticker.borrow_mut() = Some(id);
            }
        } else if let Some(id) = self.ticker.borrow_mut().take() {
            id.remove();
        }
    }

    fn send(&self, json: &str) -> Result<String, String> {
        self.core
            .focus_command_json(json)
            .map_err(|e| format!("Focus command failed: {e}"))
    }
}

fn find_desktop_match(entries: &[desktop::DesktopEntry], app_id: &str) -> (String, String) {
    let lower = app_id.to_ascii_lowercase();
    for e in entries {
        let stem = e
            .desktop_id
            .strip_suffix(".desktop")
            .unwrap_or(&e.desktop_id)
            .to_ascii_lowercase();
        let wm = e.startup_wm_class.to_ascii_lowercase();
        if wm == lower || stem == lower || stem.rsplit('.').next() == Some(lower.as_str()) {
            return (e.path.to_string_lossy().into_owned(), e.name.clone());
        }
    }
    (String::new(), app_id.to_owned())
}

fn relaunch_apps(apps: &[FocusRestoreApp]) -> usize {
    let mut count = 0usize;
    for app in apps {
        if !app.launch_path.is_empty()
            && desktop::launch_desktop_file(std::path::Path::new(&app.launch_path)).is_ok()
        {
            count += 1;
        }
    }
    count
}

pub fn parse_session_state(raw: &str) -> Option<FocusSnapshot> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    parse_snapshot_value(&val)
}

pub fn parse_transition(raw: &str) -> Option<(FocusSnapshot, Vec<FocusRestoreApp>)> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let state_val = val.get("state")?;
    let snap = parse_snapshot_value(state_val)?;
    let restore = parse_restore_list(val.get("restore_apps"));
    Some((snap, restore))
}

fn parse_snapshot_value(val: &serde_json::Value) -> Option<FocusSnapshot> {
    let status = val
        .get("status")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("idle")
        .to_owned();
    let category_name = val
        .get("category_name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let countdown_text = val
        .get("countdown_text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let mode = val
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("block")
        .to_owned();
    let snooze_minutes = val
        .get("snooze_policy")
        .and_then(|v| v.get("offered_minutes"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_i64).collect())
        .unwrap_or_else(|| vec![5]);
    let restore_apps = parse_restore_list(val.get("restore_apps"));
    Some(FocusSnapshot {
        status,
        category_name,
        countdown_text,
        mode,
        snooze_minutes,
        restore_apps,
    })
}

fn parse_restore_list(val: Option<&serde_json::Value>) -> Vec<FocusRestoreApp> {
    let Some(arr) = val.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let app_id = item.get("app_id")?.as_str()?.to_owned();
            let launch_path = item
                .get("launch_path")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&app_id)
                .to_owned();
            Some(FocusRestoreApp {
                app_id,
                launch_path,
                name,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_focus_state_and_transition_payloads() {
        let raw = r#"{
            "state": {
                "status": "active",
                "category_name": "Deep Work",
                "countdown_text": "24:59",
                "mode": "block",
                "restore_apps": [{"app_id": "discord", "launch_path": "/usr/share/applications/discord.desktop", "name": "Discord"}]
            },
            "restore_apps": [{"app_id": "slack", "launch_path": "", "name": "Slack"}]
        }"#;
        let (snap, restore) = parse_transition(raw).unwrap();
        assert!(snap.is_active());
        assert_eq!(snap.category_name, "Deep Work");
        assert_eq!(snap.restore_apps.len(), 1);
        assert_eq!(restore.len(), 1);
        assert_eq!(restore[0].app_id, "slack");
        assert_eq!(
            snap.summary_line().as_deref(),
            Some("Focus \u{00B7} Deep Work \u{00B7} 24:59")
        );
    }
}
