//! Hyprland open-window tracking (`j/clients` + socket2 events, zero polling) and window
//! dispatchers (`focus`, `close`, `fullscreen`, `maximize`, `float`, `move`, `resize`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use flash_core::Core;
use flash_core::abi::{
    OPEN_WINDOW_FLAG_CAN_CLOSE, OPEN_WINDOW_FLAG_CAN_FULL_SCREEN, OPEN_WINDOW_FLAG_CAN_MAXIMIZE,
    OPEN_WINDOW_FLAG_FULL_SCREEN,
};
use flash_core::plugins::open_windows::OpenWindowRecord;

use crate::desktop;
use crate::hyprland::{self, DispatchSyntax};

/// One mapped window returned by Hyprland's `j/clients`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyprClient {
    pub address: String,
    pub title: String,
    pub class: String,
    pub initial_class: String,
    pub workspace_id: i64,
    pub workspace_name: String,
    pub monitor: i64,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub floating: bool,
    /// `0` = normal, `1` = maximized, `2` = fullscreen, `3` = maximized+fullscreen.
    pub fullscreen: i64,
    pub mapped: bool,
    pub hidden: bool,
    pub focus_history_id: i64,
    pub pid: i32,
}

/// Queries `j/clients` from the live Hyprland socket.
pub fn query_clients() -> Vec<HyprClient> {
    let Some(sock) = hyprland::socket_path() else {
        return Vec::new();
    };
    query_clients_on_socket(&sock).unwrap_or_default()
}

pub fn query_clients_on_socket(sock: &Path) -> Result<Vec<HyprClient>, String> {
    let resp = hyprland::send_request(sock, "j/clients")?;
    Ok(parse_clients(resp.as_bytes()))
}

pub fn parse_clients(json_bytes: &[u8]) -> Vec<HyprClient> {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(json_bytes) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let Some(address) = item.get("address").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let address = address.trim();
        if !hyprland::is_valid_window_address(address) {
            continue;
        }
        let class = item
            .get("class")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let initial_class = item
            .get("initialClass")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let title = item
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let workspace = item.get("workspace");
        let workspace_id = workspace
            .and_then(|w| w.get("id"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let workspace_name = workspace
            .and_then(|w| w.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let at = item.get("at").and_then(serde_json::Value::as_array);
        let (x, y) = match at {
            Some(a) if a.len() >= 2 => (
                a[0].as_i64().unwrap_or(0) as i32,
                a[1].as_i64().unwrap_or(0) as i32,
            ),
            _ => (0, 0),
        };
        let size = item.get("size").and_then(serde_json::Value::as_array);
        let (width, height) = match size {
            Some(s) if s.len() >= 2 => (
                s[0].as_i64().unwrap_or(0) as i32,
                s[1].as_i64().unwrap_or(0) as i32,
            ),
            _ => (0, 0),
        };
        out.push(HyprClient {
            address: address.to_ascii_lowercase(),
            title,
            class,
            initial_class,
            workspace_id,
            workspace_name,
            monitor: item
                .get("monitor")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(-1),
            x,
            y,
            width,
            height,
            floating: item
                .get("floating")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            fullscreen: item
                .get("fullscreen")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            mapped: item
                .get("mapped")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            hidden: item
                .get("hidden")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            focus_history_id: item
                .get("focusHistoryID")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(i64::MAX),
            pid: item
                .get("pid")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0) as i32,
        });
    }
    out
}

/// Builds a lowercased class/desktop-id lookup mapping to `(Display Name, "xdg:<icon>")`.
pub fn build_app_lookup(entries: &[desktop::DesktopEntry]) -> HashMap<String, (String, String)> {
    let mut map = HashMap::with_capacity(entries.len() * 2);
    for e in entries {
        let icon_key = if e.icon.is_empty() {
            String::new()
        } else {
            format!("xdg:{}", e.icon)
        };
        let stem = e
            .desktop_id
            .strip_suffix(".desktop")
            .unwrap_or(&e.desktop_id)
            .to_ascii_lowercase();
        let pair = (e.name.clone(), icon_key);
        map.entry(stem.clone()).or_insert_with(|| pair.clone());
        if let Some(last) = stem.rsplit('.').next()
            && last != stem
        {
            map.entry(last.to_owned()).or_insert_with(|| pair.clone());
        }
        map.entry(e.name.to_ascii_lowercase()).or_insert(pair);
    }
    map
}

/// Converts Hyprland clients to core [`OpenWindowRecord`] entries ordered by MRU focus history.
pub fn clients_to_records(
    clients: &[HyprClient],
    app_lookup: &HashMap<String, (String, String)>,
) -> Vec<OpenWindowRecord> {
    let mut filtered: Vec<&HyprClient> = clients
        .iter()
        .filter(|c| c.mapped && hyprland::is_valid_window_address(&c.address))
        .filter(|c| !c.class.is_empty() || !c.initial_class.is_empty())
        .collect();
    filtered.sort_by_key(|c| c.focus_history_id);

    let mut out = Vec::with_capacity(filtered.len());
    for c in filtered {
        let key_class = if !c.class.is_empty() {
            &c.class
        } else {
            &c.initial_class
        };
        let lower = key_class.to_ascii_lowercase();
        let (app_name, icon_key) = app_lookup
            .get(&lower)
            .or_else(|| {
                lower
                    .rsplit('.')
                    .next()
                    .and_then(|tail| app_lookup.get(tail))
            })
            .cloned()
            .unwrap_or_else(|| (key_class.clone(), String::new()));

        let mut flags = OPEN_WINDOW_FLAG_CAN_CLOSE
            | OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
            | OPEN_WINDOW_FLAG_CAN_MAXIMIZE;
        if c.fullscreen == 2 || c.fullscreen == 3 {
            flags |= OPEN_WINDOW_FLAG_FULL_SCREEN;
        }
        out.push(OpenWindowRecord {
            token: c.address.to_ascii_lowercase(),
            title: c.title.clone(),
            app_name,
            icon_key,
            flags,
        });
    }
    out
}

fn dispatch_checked(cmd: &str) -> Result<(), String> {
    let sock =
        hyprland::socket_path().ok_or_else(|| "Hyprland socket is unavailable".to_owned())?;
    let resp = hyprland::send_request(&sock, cmd)?;
    if resp.trim() == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland dispatch rejected: {}", resp.trim()))
    }
}

fn live_syntax() -> Result<DispatchSyntax, String> {
    let sock =
        hyprland::socket_path().ok_or_else(|| "Hyprland socket is unavailable".to_owned())?;
    hyprland::refresh_dispatch_syntax(&sock)
}

pub fn format_focus_window(syntax: DispatchSyntax, address: &str) -> Result<String, String> {
    if !hyprland::is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    Ok(match syntax {
        DispatchSyntax::Lua => {
            format!("dispatch hl.dsp.focus({{ window = \"address:{address}\" }})")
        }
        DispatchSyntax::Classic => format!("dispatch focuswindow address:{address}"),
    })
}

pub fn format_close_window(syntax: DispatchSyntax, address: &str) -> Result<String, String> {
    if !hyprland::is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    Ok(match syntax {
        DispatchSyntax::Lua => {
            format!("dispatch hl.dsp.window.close({{ window = \"address:{address}\" }})")
        }
        DispatchSyntax::Classic => format!("dispatch closewindow address:{address}"),
    })
}

pub fn format_fullscreen_window(
    syntax: DispatchSyntax,
    address: &str,
    maximized: bool,
) -> Result<String, String> {
    if !hyprland::is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    let mode_lua = if maximized { "maximized" } else { "fullscreen" };
    let mode_classic = if maximized { 1 } else { 0 };
    Ok(match syntax {
        DispatchSyntax::Lua => format!(
            "dispatch hl.dsp.window.fullscreen({{ window = \"address:{address}\", mode = \"{mode_lua}\", action = \"toggle\" }})"
        ),
        DispatchSyntax::Classic => {
            // Classic fullscreenstate/focus: focuswindow then fullscreen mode.
            format!("dispatch focuswindow address:{address};dispatch fullscreen {mode_classic}")
        }
    })
}

pub fn format_set_floating(
    syntax: DispatchSyntax,
    address: &str,
    floating: bool,
) -> Result<String, String> {
    if !hyprland::is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    let action_lua = if floating { "enable" } else { "disable" };
    let classic_cmd = if floating { "setfloating" } else { "settiled" };
    Ok(match syntax {
        DispatchSyntax::Lua => format!(
            "dispatch hl.dsp.window.float({{ window = \"address:{address}\", action = \"{action_lua}\" }})"
        ),
        DispatchSyntax::Classic => format!("dispatch {classic_cmd} address:{address}"),
    })
}

pub fn format_move_window_exact(
    syntax: DispatchSyntax,
    address: &str,
    x: i32,
    y: i32,
) -> Result<String, String> {
    if !hyprland::is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    Ok(match syntax {
        DispatchSyntax::Lua => format!(
            "dispatch hl.dsp.window.move({{ window = \"address:{address}\", x = {x}, y = {y}, relative = false }})"
        ),
        DispatchSyntax::Classic => {
            format!("dispatch movewindowpixel exact {x} {y},address:{address}")
        }
    })
}

pub fn format_resize_window_exact(
    syntax: DispatchSyntax,
    address: &str,
    width: i32,
    height: i32,
) -> Result<String, String> {
    if !hyprland::is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    let w = width.max(1);
    let h = height.max(1);
    Ok(match syntax {
        DispatchSyntax::Lua => format!(
            "dispatch hl.dsp.window.resize({{ window = \"address:{address}\", x = {w}, y = {h}, relative = false }})"
        ),
        DispatchSyntax::Classic => {
            format!("dispatch resizewindowpixel exact {w} {h},address:{address}")
        }
    })
}

pub fn focus_window(address: &str) -> Result<(), String> {
    let syntax = live_syntax()?;
    let cmd = format_focus_window(syntax, address)?;
    dispatch_checked(&cmd)
}

pub fn close_window(address: &str) -> Result<(), String> {
    let syntax = live_syntax()?;
    let cmd = format_close_window(syntax, address)?;
    dispatch_checked(&cmd)
}

pub fn toggle_fullscreen(address: &str) -> Result<(), String> {
    toggle_fullscreen_mode(address, false)
}

pub fn toggle_maximize(address: &str) -> Result<(), String> {
    toggle_fullscreen_mode(address, true)
}

pub fn toggle_fullscreen_mode(address: &str, maximized: bool) -> Result<(), String> {
    let syntax = live_syntax()?;
    let cmd = format_fullscreen_window(syntax, address, maximized)?;
    dispatch_checked(&cmd)
}

pub fn set_floating(address: &str, floating: bool) -> Result<(), String> {
    let syntax = live_syntax()?;
    let cmd = format_set_floating(syntax, address, floating)?;
    dispatch_checked(&cmd)
}

pub fn move_window_exact(address: &str, x: i32, y: i32) -> Result<(), String> {
    let syntax = live_syntax()?;
    let cmd = format_move_window_exact(syntax, address, x, y)?;
    dispatch_checked(&cmd)
}

pub fn resize_window_exact(address: &str, width: i32, height: i32) -> Result<(), String> {
    let syntax = live_syntax()?;
    let cmd = format_resize_window_exact(syntax, address, width, height)?;
    dispatch_checked(&cmd)
}

struct SyncState {
    dirty: bool,
    stop: bool,
}

/// Coalescing background worker that updates `Core::set_open_windows` on socket2 events (no polling).
#[derive(Clone)]
pub struct WindowSyncHandle {
    shared: Arc<(Mutex<SyncState>, Condvar)>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
    app_lookup: Arc<Mutex<HashMap<String, (String, String)>>>,
}

impl WindowSyncHandle {
    pub fn disabled() -> Self {
        Self {
            shared: Arc::new((
                Mutex::new(SyncState {
                    dirty: false,
                    stop: true,
                }),
                Condvar::new(),
            )),
            worker: Arc::new(Mutex::new(None)),
            app_lookup: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn start(core: Arc<Core>, initial_entries: &[desktop::DesktopEntry]) -> Self {
        if hyprland::socket_path().is_none() {
            return Self::disabled();
        }
        let lookup = build_app_lookup(initial_entries);
        let shared = Arc::new((
            Mutex::new(SyncState {
                dirty: true,
                stop: false,
            }),
            Condvar::new(),
        ));
        let app_lookup = Arc::new(Mutex::new(lookup));

        let shared_bg = Arc::clone(&shared);
        let lookup_bg = Arc::clone(&app_lookup);
        let handle = thread::Builder::new()
            .name("flash-windows-sync".to_owned())
            .spawn(move || {
                let (lock, cv) = &*shared_bg;
                loop {
                    let should_stop = {
                        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                        while !st.dirty && !st.stop {
                            st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        }
                        if st.stop {
                            true
                        } else {
                            st.dirty = false;
                            false
                        }
                    };
                    if should_stop {
                        break;
                    }
                    let clients = query_clients();
                    let map = lookup_bg.lock().map(|m| m.clone()).unwrap_or_default();
                    let records = clients_to_records(&clients, &map);
                    if let Err(err) = core.set_open_windows(records) {
                        crate::panel::report_core_error("set_open_windows", &err);
                    }
                }
            })
            .inspect_err(|err| eprintln!("flash-linux: could not start window sync: {err}"))
            .ok();

        Self {
            shared,
            worker: Arc::new(Mutex::new(handle)),
            app_lookup,
        }
    }

    pub fn sync(&self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock()
            && !st.stop
        {
            st.dirty = true;
            cv.notify_one();
        }
    }

    pub fn refresh_apps(&self, entries: &[desktop::DesktopEntry]) {
        if let Ok(mut m) = self.app_lookup.lock() {
            *m = build_app_lookup(entries);
        }
        self.sync();
    }

    pub fn stop(&self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.stop = true;
            cv.notify_all();
        }
        if let Ok(mut guard) = self.worker.lock()
            && let Some(h) = guard.take()
        {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clients_orders_by_mru_and_formats_lua_dispatch() {
        let raw = r#"[
            {"address":"0x55a1","title":"Editor","class":"Code","initialClass":"Code","workspace":{"id":2,"name":"2"},"monitor":0,"at":[0,28],"size":[960,1000],"floating":false,"fullscreen":0,"mapped":true,"hidden":false,"focusHistoryID":2},
            {"address":"0x55a2","title":"Shell","class":"kitty","initialClass":"kitty","workspace":{"id":1,"name":"1"},"monitor":1,"at":[0,0],"size":[800,600],"floating":true,"fullscreen":2,"mapped":true,"hidden":false,"focusHistoryID":0},
            {"address":"0x55a3","title":"Unmapped","class":"ghost","initialClass":"ghost","workspace":{"id":1,"name":"1"},"monitor":0,"at":[0,0],"size":[100,100],"floating":false,"fullscreen":0,"mapped":false,"hidden":false,"focusHistoryID":1}
        ]"#;
        let clients = parse_clients(raw.as_bytes());
        assert_eq!(clients.len(), 3);
        let mut lookup = HashMap::new();
        lookup.insert(
            "code".to_owned(),
            ("VS Code".to_owned(), "xdg:vscode".to_owned()),
        );
        let recs = clients_to_records(&clients, &lookup);
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].token, "0x55a2");
        assert_ne!(recs[0].flags & OPEN_WINDOW_FLAG_FULL_SCREEN, 0);
        assert_eq!(recs[1].token, "0x55a1");
        assert_eq!(recs[1].app_name, "VS Code");
        assert_eq!(recs[1].icon_key, "xdg:vscode");
        assert_ne!(recs[1].flags & OPEN_WINDOW_FLAG_CAN_MAXIMIZE, 0);

        assert_eq!(
            format_focus_window(DispatchSyntax::Lua, "0x55a1").unwrap(),
            r#"dispatch hl.dsp.focus({ window = "address:0x55a1" })"#
        );
        assert_eq!(
            format_close_window(DispatchSyntax::Lua, "0x55a1").unwrap(),
            r#"dispatch hl.dsp.window.close({ window = "address:0x55a1" })"#
        );
        assert_eq!(
            format_fullscreen_window(DispatchSyntax::Lua, "0x55a1", true).unwrap(),
            r#"dispatch hl.dsp.window.fullscreen({ window = "address:0x55a1", mode = "maximized", action = "toggle" })"#
        );
        assert!(format_focus_window(DispatchSyntax::Lua, "bad\")").is_err());
    }
}
