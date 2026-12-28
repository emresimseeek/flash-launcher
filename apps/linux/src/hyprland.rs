//! Direct Unix-socket IPC client for Hyprland (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`).
//! Supports both Hyprland 0.57+ Lua dispatch (`hl.dsp.send_shortcut(...)`) and classic `hyprland.conf`
//! dispatch (`sendshortcut ...`), chosen by querying `eval return type(hl)` rather than retrying.

use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const FLOAT_RULE: &str = r"eval hl.window_rule({ name = 'flash-windows', match = { class = '^app\\.flashlauncher\\.flash$' }, float = true, center = true })";
const SOCKET_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_ADDR_HEX_DIGITS: usize = 16;

/// Which `dispatch` syntax the running Hyprland instance expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchSyntax {
    /// Hyprland 0.57+ Lua config (`hl.dsp.send_shortcut({ ... })`).
    Lua,
    /// Classic `hyprland.conf` (`sendshortcut mods, key, window`).
    Classic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveWindow {
    pub address: String,
    pub class: String,
    pub monitor: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorGeometry {
    pub id: i64,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: i32,
    pub reserved: [i32; 4],
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyprClient {
    pub address: String,
    pub class: String,
    pub initial_class: String,
    pub pid: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPos {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyprBind {
    pub modmask: u32,
    pub key: String,
    pub keycode: i64,
    pub submap: String,
    pub mouse: bool,
    pub release: bool,
    pub description: String,
}

static CACHED_SYNTAX: OnceLock<DispatchSyntax> = OnceLock::new();

fn instance_dir() -> Option<PathBuf> {
    let runtime = env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    let sig = env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(runtime).join("hypr").join(sig))
}

fn find_newest_socket(filename: &str) -> Option<PathBuf> {
    let runtime = env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    let hypr_dir = PathBuf::from(runtime).join("hypr");
    let entries = std::fs::read_dir(hypr_dir).ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let candidate = entry.path().join(filename);
        if let Ok(meta) = std::fs::metadata(&candidate)
            && let Ok(modified) = meta.modified()
            && best.as_ref().is_none_or(|(t, _)| modified > *t)
        {
            best = Some((modified, candidate));
        }
    }
    best.map(|(_, p)| p)
}

/// Resolves the active Hyprland control socket path from the environment.
pub fn socket_path() -> Option<PathBuf> {
    let path = instance_dir()?.join(".socket.sock");
    if path.exists() {
        return Some(path);
    }
    find_newest_socket(".socket.sock")
}

/// Resolves the Hyprland event socket2 path from the environment.
pub fn socket2_path() -> Option<PathBuf> {
    Some(instance_dir()?.join(".socket2.sock"))
}

/// Resolves socket2, falling back to the newest instance directory after a compositor restart.
pub fn discover_socket2_path() -> Option<PathBuf> {
    if let Some(p) = socket2_path()
        && p.exists()
    {
        return Some(p);
    }
    find_newest_socket(".socket2.sock")
}

/// Probes `sock` syntax freshly (used after reconnect/config reload).
pub fn refresh_dispatch_syntax(sock: &Path) -> Result<DispatchSyntax, String> {
    detect_dispatch_syntax(sock)
}

/// Validates a Lua bind key string strictly (`[A-Za-z0-9_ +]`, non-empty, <= 64 bytes).
pub fn is_valid_lua_bind_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b' ' || b == b'+')
}

/// Validates a bind description tag strictly (`[A-Za-z0-9_: +.-]`, non-empty, <= 128 bytes).
pub fn is_valid_bind_description(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b' ' | b'+' | b'.' | b'-')
        })
}

/// Validates a shell command string passed to Hyprland `exec_cmd` / `exec` so nothing can break
/// out of Lua string literals or inject shell metacharacters.
pub fn is_valid_exec_command(cmd: &str) -> bool {
    !cmd.is_empty()
        && cmd.len() <= 1024
        && cmd.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b':' | b'+' | b' ')
        })
}

/// Formats a runtime bind command for `syntax` after strict validation.
pub fn format_bind(
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
    exec_cmd: &str,
    description: &str,
) -> Result<String, String> {
    format_bind_with_release(
        syntax,
        lua_key,
        classic_mods,
        key,
        exec_cmd,
        description,
        false,
    )
}

/// Formats a runtime key-release bind command (`{ release = true }` on Lua 0.57+, `bindr` on classic).
pub fn format_bind_release(
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
    exec_cmd: &str,
    description: &str,
) -> Result<String, String> {
    format_bind_with_release(
        syntax,
        lua_key,
        classic_mods,
        key,
        exec_cmd,
        description,
        true,
    )
}

fn format_bind_with_release(
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
    exec_cmd: &str,
    description: &str,
    release: bool,
) -> Result<String, String> {
    if !is_valid_lua_bind_key(lua_key)
        || !classic_mods
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b' ')
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || key.is_empty()
        || !is_valid_exec_command(exec_cmd)
        || !is_valid_bind_description(description)
    {
        return Err("invalid bind parameter".to_owned());
    }
    Ok(match (syntax, release) {
        (DispatchSyntax::Lua, false) => format!(
            "eval hl.bind(\"{lua_key}\", hl.dsp.exec_cmd(\"{exec_cmd}\"), {{ description = \"{description}\" }})"
        ),
        (DispatchSyntax::Lua, true) => format!(
            "eval hl.bind(\"{lua_key}\", hl.dsp.exec_cmd(\"{exec_cmd}\"), {{ release = true, description = \"{description}\" }})"
        ),
        (DispatchSyntax::Classic, false) => {
            format!("keyword bind {classic_mods}, {key}, exec, {exec_cmd}")
        }
        (DispatchSyntax::Classic, true) => {
            format!("keyword bindr {classic_mods}, {key}, exec, {exec_cmd}")
        }
    })
}

/// Formats a runtime unbind command for `syntax` after strict validation.
pub fn format_unbind(
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
) -> Result<String, String> {
    if !is_valid_lua_bind_key(lua_key)
        || !classic_mods
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b' ')
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || key.is_empty()
    {
        return Err("invalid unbind parameter".to_owned());
    }
    Ok(match syntax {
        DispatchSyntax::Lua => format!("eval hl.unbind(\"{lua_key}\")"),
        DispatchSyntax::Classic => format!("keyword unbind {classic_mods}, {key}"),
    })
}

pub fn bind_on_socket(
    sock: &Path,
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
    exec_cmd: &str,
    description: &str,
) -> Result<(), String> {
    let cmd = format_bind(syntax, lua_key, classic_mods, key, exec_cmd, description)?;
    let resp = send_request(sock, &cmd)?;
    if resp.trim() == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland bind rejected: {}", resp.trim()))
    }
}

pub fn bind_release_on_socket(
    sock: &Path,
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
    exec_cmd: &str,
    description: &str,
) -> Result<(), String> {
    let cmd = format_bind_release(syntax, lua_key, classic_mods, key, exec_cmd, description)?;
    let resp = send_request(sock, &cmd)?;
    if resp.trim() == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland release bind rejected: {}", resp.trim()))
    }
}

pub fn unbind_on_socket(
    sock: &Path,
    syntax: DispatchSyntax,
    lua_key: &str,
    classic_mods: &str,
    key: &str,
) -> Result<(), String> {
    let cmd = format_unbind(syntax, lua_key, classic_mods, key)?;
    let resp = send_request(sock, &cmd)?;
    if resp.trim() == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland unbind rejected: {}", resp.trim()))
    }
}

/// Queries `j/binds` over the Hyprland socket.
pub fn query_binds() -> Result<Vec<HyprBind>, String> {
    let sock = socket_path().ok_or_else(|| "Hyprland socket is unavailable".to_owned())?;
    query_binds_on_socket(&sock)
}

pub fn query_binds_on_socket(sock: &Path) -> Result<Vec<HyprBind>, String> {
    let resp = send_request(sock, "j/binds")?;
    Ok(parse_binds(resp.as_bytes()))
}

pub fn parse_binds(json_bytes: &[u8]) -> Vec<HyprBind> {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(json_bytes) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for b in list {
        let Some(key) = b.get("key").and_then(serde_json::Value::as_str) else {
            continue;
        };
        out.push(HyprBind {
            modmask: b
                .get("modmask")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as u32,
            key: key.to_owned(),
            keycode: b
                .get("keycode")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            submap: b
                .get("submap")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned(),
            mouse: b
                .get("mouse")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            release: b
                .get("release")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            description: b
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned(),
        });
    }
    out
}

/// Queries `j/cursorpos` over the Hyprland socket.
pub fn query_cursor_pos() -> Option<CursorPos> {
    let sock = socket_path()?;
    let resp = send_request(&sock, "j/cursorpos").ok()?;
    parse_cursor_pos(resp.as_bytes())
}

pub fn parse_cursor_pos(json_bytes: &[u8]) -> Option<CursorPos> {
    let val: serde_json::Value = serde_json::from_slice(json_bytes).ok()?;
    let x = val.get("x")?.as_i64()? as i32;
    let y = val.get("y")?.as_i64()? as i32;
    Some(CursorPos { x, y })
}

/// Sends one raw command to `sock` with strict read/write timeouts and bounded output size.
pub fn send_request(sock: &Path, command: &str) -> Result<String, String> {
    let mut stream =
        UnixStream::connect(sock).map_err(|e| format!("Hyprland socket connect failed: {e}"))?;
    stream
        .set_write_timeout(Some(SOCKET_TIMEOUT))
        .map_err(|e| format!("set write timeout: {e}"))?;
    stream
        .set_read_timeout(Some(SOCKET_TIMEOUT))
        .map_err(|e| format!("set read timeout: {e}"))?;
    stream
        .write_all(command.as_bytes())
        .map_err(|e| format!("Hyprland socket write failed: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("Hyprland socket flush failed: {e}"))?;

    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > MAX_RESPONSE_BYTES {
                    return Err("Hyprland socket response exceeded size limit".to_owned());
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Hyprland socket read failed: {e}")),
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Lets the windows of this app float at their own size, as a tile cuts off toolbars and settings
/// rows that need the width they were drawn for. The rule lives in the running compositor only and
/// a config reload drops it. Only the Lua config syntax is covered.
pub fn float_own_windows(sock: &Path, syntax: DispatchSyntax) -> Result<(), String> {
    if syntax != DispatchSyntax::Lua {
        return Ok(());
    }
    let resp = send_request(sock, FLOAT_RULE)?;
    if resp.trim() == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland refused the window rule: {}", resp.trim()))
    }
}

/// Validates a Hyprland window address strictly as `0x` followed by 1..=16 ASCII hex digits.
pub fn is_valid_window_address(addr: &str) -> bool {
    let Some(hex) = addr.strip_prefix("0x").or_else(|| addr.strip_prefix("0X")) else {
        return false;
    };
    !hex.is_empty()
        && hex.len() <= MAX_ADDR_HEX_DIGITS
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Probes `sock` with a read-only `eval return type(hl)` call to determine dispatch syntax.
pub fn detect_dispatch_syntax(sock: &Path) -> Result<DispatchSyntax, String> {
    let resp = send_request(sock, "eval return type(hl)")?;
    if resp.trim() == "ok" {
        Ok(DispatchSyntax::Lua)
    } else {
        Ok(DispatchSyntax::Classic)
    }
}

fn live_dispatch_syntax(sock: &Path) -> Result<DispatchSyntax, String> {
    if let Some(&syntax) = CACHED_SYNTAX.get() {
        return Ok(syntax);
    }
    let detected = detect_dispatch_syntax(sock)?;
    let _ = CACHED_SYNTAX.set(detected);
    Ok(detected)
}

/// Builds the `dispatch` request string for sending a shortcut to a validated window address.
pub fn format_send_shortcut(
    syntax: DispatchSyntax,
    mods: &str,
    key: &str,
    address: &str,
) -> Result<String, String> {
    if !is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    // Only allow simple ASCII modifier/key identifiers so nothing can break out of Lua strings.
    if !mods
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b' ')
        || mods.is_empty()
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || key.is_empty()
    {
        return Err("invalid shortcut modifier or key".to_owned());
    }
    Ok(match syntax {
        DispatchSyntax::Lua => format!(
            "dispatch hl.dsp.send_shortcut({{ mods = \"{mods}\", key = \"{key}\", window = \"address:{address}\" }})"
        ),
        DispatchSyntax::Classic => {
            format!("dispatch sendshortcut {mods}, {key}, address:{address}")
        }
    })
}

/// Sends a shortcut to `address` over `sock` using `syntax` and verifies the exact reply is `ok`.
pub fn send_shortcut_on_socket(
    sock: &Path,
    syntax: DispatchSyntax,
    mods: &str,
    key: &str,
    address: &str,
) -> Result<(), String> {
    let cmd = format_send_shortcut(syntax, mods, key, address)?;
    let resp = send_request(sock, &cmd)?;
    let trimmed = resp.trim();
    if trimmed == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland dispatch rejected: {trimmed}"))
    }
}

/// Sends a shortcut to `address` on the live Hyprland socket without retrying a second paste.
pub fn send_shortcut(mods: &str, key: &str, address: &str) -> Result<(), String> {
    let sock = socket_path().ok_or_else(|| "Hyprland socket is unavailable".to_owned())?;
    let syntax = live_dispatch_syntax(&sock)?;
    send_shortcut_on_socket(&sock, syntax, mods, key, address)
}

/// Builds the `dispatch` request string to close a validated Hyprland window address politely.
pub fn format_close_window(syntax: DispatchSyntax, address: &str) -> Result<String, String> {
    if !is_valid_window_address(address) {
        return Err("invalid Hyprland window address".to_owned());
    }
    Ok(match syntax {
        DispatchSyntax::Lua => {
            format!("dispatch hl.dsp.window.close({{ window = \"address:{address}\" }})")
        }
        DispatchSyntax::Classic => format!("dispatch closewindow address:{address}"),
    })
}

/// Requests a graceful close for the Hyprland window at `address`.
pub fn close_window(address: &str) -> Result<(), String> {
    let sock = socket_path().ok_or_else(|| "Hyprland socket is unavailable".to_owned())?;
    let syntax = live_dispatch_syntax(&sock)?;
    let cmd = format_close_window(syntax, address)?;
    let resp = send_request(&sock, &cmd)?;
    let trimmed = resp.trim();
    if trimmed == "ok" {
        Ok(())
    } else {
        Err(format!("Hyprland close rejected: {trimmed}"))
    }
}

/// Queries `j/clients` over the Hyprland socket.
pub fn query_clients() -> Vec<HyprClient> {
    let Some(sock) = socket_path() else {
        return Vec::new();
    };
    let Ok(resp) = send_request(&sock, "j/clients") else {
        return Vec::new();
    };
    parse_clients(resp.as_bytes())
}

/// Parses a `j/clients` JSON payload, keeping only entries with valid non-zero addresses.
pub fn parse_clients(json_bytes: &[u8]) -> Vec<HyprClient> {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(json_bytes) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for c in list {
        let Some(addr) = c.get("address").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let address = addr.trim();
        if !is_valid_window_address(address) || address.eq_ignore_ascii_case("0x0") {
            continue;
        }
        let class = c
            .get("class")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let initial_class = c
            .get("initialClass")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let pid = c
            .get("pid")
            .and_then(serde_json::Value::as_i64)
            .and_then(|p| i32::try_from(p).ok())
            .unwrap_or(0);
        out.push(HyprClient {
            address: address.to_owned(),
            class,
            initial_class,
            pid,
        });
    }
    out
}

/// Matches running Hyprland clients to a `.desktop` entry using `StartupWMClass`, desktop id
/// stem, or `Exec` basename (case-insensitive).
pub fn matching_clients_for_app(
    clients: &[HyprClient],
    desktop_id: &str,
    startup_wm_class: &str,
    exec_basename: Option<&str>,
) -> Vec<HyprClient> {
    let mut keys: Vec<String> = Vec::new();
    let wm = startup_wm_class.trim().to_ascii_lowercase();
    if !wm.is_empty() {
        keys.push(wm);
    }
    let stem = desktop_id
        .strip_suffix(".desktop")
        .unwrap_or(desktop_id)
        .trim()
        .to_ascii_lowercase();
    if !stem.is_empty() && !keys.contains(&stem) {
        keys.push(stem.clone());
    }
    if let Some(last) = stem.rsplit('.').next().filter(|s| s.len() >= 3) {
        let last_s = last.to_owned();
        if !keys.contains(&last_s) {
            keys.push(last_s);
        }
    }
    if let Some(bin) = exec_basename {
        let b = bin.trim().to_ascii_lowercase();
        if !b.is_empty() && !keys.contains(&b) {
            keys.push(b);
        }
    }
    clients
        .iter()
        .filter(|c| {
            let cls = c.class.to_ascii_lowercase();
            let init = c.initial_class.to_ascii_lowercase();
            keys.iter()
                .any(|k| (!cls.is_empty() && cls == *k) || (!init.is_empty() && init == *k))
        })
        .cloned()
        .collect()
}

/// Queries `j/activewindow` over the Hyprland socket.
pub fn query_active_window() -> Option<ActiveWindow> {
    let sock = socket_path()?;
    let resp = send_request(&sock, "j/activewindow").ok()?;
    parse_active_window(resp.as_bytes())
}

/// Parses a `j/activewindow` JSON payload, rejecting missing or `0x0` addresses.
pub fn parse_active_window(json_bytes: &[u8]) -> Option<ActiveWindow> {
    let val: serde_json::Value = serde_json::from_slice(json_bytes).ok()?;
    let address = val.get("address")?.as_str()?.trim();
    if !is_valid_window_address(address) || address.eq_ignore_ascii_case("0x0") {
        return None;
    }
    let class = val
        .get("class")
        .or_else(|| val.get("initialClass"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let monitor = val.get("monitor").and_then(serde_json::Value::as_i64);
    Some(ActiveWindow {
        address: address.to_owned(),
        class,
        monitor,
    })
}

/// Queries `j/monitors` over the Hyprland socket.
pub fn query_monitors() -> Vec<MonitorGeometry> {
    let Some(sock) = socket_path() else {
        return Vec::new();
    };
    let Ok(resp) = send_request(&sock, "j/monitors") else {
        return Vec::new();
    };
    parse_monitors(resp.as_bytes())
}

pub fn parse_monitors(json_bytes: &[u8]) -> Vec<MonitorGeometry> {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(json_bytes) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for m in list {
        let Some(name) = m.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let id = m
            .get("id")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        let x = m.get("x").and_then(serde_json::Value::as_i64).unwrap_or(0) as i32;
        let y = m.get("y").and_then(serde_json::Value::as_i64).unwrap_or(0) as i32;
        let width = m
            .get("width")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0) as i32;
        let height = m
            .get("height")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0) as i32;
        let scale = m
            .get("scale")
            .and_then(serde_json::Value::as_f64)
            .map(|s| s.round() as i32)
            .unwrap_or(1)
            .max(1);
        let focused = m
            .get("focused")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let reserved = m
            .get("reserved")
            .and_then(serde_json::Value::as_array)
            .filter(|a| a.len() == 4)
            .map(|a| {
                [
                    a[0].as_i64().unwrap_or(0) as i32,
                    a[1].as_i64().unwrap_or(0) as i32,
                    a[2].as_i64().unwrap_or(0) as i32,
                    a[3].as_i64().unwrap_or(0) as i32,
                ]
            })
            .unwrap_or([0, 0, 0, 0]);
        out.push(MonitorGeometry {
            id,
            name: name.to_owned(),
            x,
            y,
            width,
            height,
            scale,
            reserved,
            focused,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;
    use std::thread;

    use super::*;

    #[test]
    fn validates_window_addresses_strictly() {
        assert!(is_valid_window_address("0x55e5dbadb140"));
        assert!(is_valid_window_address("0xdead"));
        assert!(!is_valid_window_address("0x"));
        assert!(!is_valid_window_address("55e5"));
        assert!(!is_valid_window_address("0xdead\"})--"));
        assert!(!is_valid_window_address("0xzzzz"));
        assert!(!is_valid_window_address("0x0123456789abcdef0"));
    }

    #[test]
    fn formats_lua_and_classic_send_shortcut() {
        assert_eq!(
            format_send_shortcut(DispatchSyntax::Lua, "CTRL_SHIFT", "v", "0xabc123").unwrap(),
            r#"dispatch hl.dsp.send_shortcut({ mods = "CTRL_SHIFT", key = "v", window = "address:0xabc123" })"#
        );
        assert_eq!(
            format_send_shortcut(DispatchSyntax::Classic, "CTRL", "v", "0xabc123").unwrap(),
            "dispatch sendshortcut CTRL, v, address:0xabc123"
        );
        assert!(format_send_shortcut(DispatchSyntax::Lua, "CTRL", "v", "bad\")").is_err());
    }

    #[test]
    fn formats_close_window_and_matches_clients() {
        assert_eq!(
            format_close_window(DispatchSyntax::Lua, "0xabc123").unwrap(),
            r#"dispatch hl.dsp.window.close({ window = "address:0xabc123" })"#
        );
        assert_eq!(
            format_close_window(DispatchSyntax::Classic, "0xabc123").unwrap(),
            "dispatch closewindow address:0xabc123"
        );
        assert_eq!(
            format_bind_release(
                DispatchSyntax::Lua,
                "ALT + D",
                "ALT",
                "D",
                "/usr/bin/flash-linux hotkey-release alt+KeyD",
                "flash-hotkey-rel:12345678:ALT + D",
            )
            .unwrap(),
            r#"eval hl.bind("ALT + D", hl.dsp.exec_cmd("/usr/bin/flash-linux hotkey-release alt+KeyD"), { release = true, description = "flash-hotkey-rel:12345678:ALT + D" })"#
        );
        assert_eq!(
            format_bind_release(
                DispatchSyntax::Classic,
                "ALT + D",
                "ALT",
                "D",
                "/usr/bin/flash-linux hotkey-release alt+KeyD",
                "flash-hotkey-rel:12345678:ALT + D",
            )
            .unwrap(),
            "keyword bindr ALT, D, exec, /usr/bin/flash-linux hotkey-release alt+KeyD"
        );
        let clients = parse_clients(
            br#"[
                {"address":"0x1234","class":"org.gnome.Nautilus","initialClass":"nautilus","pid":4242},
                {"address":"0x0","class":"ignored","initialClass":"","pid":1}
            ]"#,
        );
        assert_eq!(clients.len(), 1);
        let matched =
            matching_clients_for_app(&clients, "org.gnome.Nautilus.desktop", "", Some("nautilus"));
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].pid, 4242);
    }

    #[test]
    fn detects_syntax_and_rejects_warning_replies_on_socket() {
        let dir = std::env::temp_dir().join(format!("flash-hypr-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join(".socket.sock");
        let listener = UnixListener::bind(&sock).unwrap();

        let server = thread::spawn(move || {
            for expected_reply in [
                "ok",
                "warning: =[C]:-1: send_shortcut: window not found",
                "ok",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(expected_reply.as_bytes());
            }
        });

        assert_eq!(detect_dispatch_syntax(&sock).unwrap(), DispatchSyntax::Lua);
        assert!(
            send_shortcut_on_socket(&sock, DispatchSyntax::Lua, "CTRL", "v", "0xdead")
                .unwrap_err()
                .contains("warning:")
        );
        assert!(send_shortcut_on_socket(&sock, DispatchSyntax::Lua, "CTRL", "v", "0xbeef").is_ok());
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
