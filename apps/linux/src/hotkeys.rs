//! Global hotkey management for Linux.
//!
//! On Hyprland, binds are registered at runtime over the control socket (`eval hl.bind(...)`
//! on 0.57+ Lua configs, `keyword bind` on classic configs) without editing `~/.config`.
//! Before binding, `j/binds` is inspected so user-configured binds are never taken.
//! Outside Hyprland, attempts `org.freedesktop.portal.GlobalShortcuts` via D-Bus; if
//! unavailable, Settings instructs the user to bind `flash-linux toggle`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flash_core::Core;
use gtk4::gio::{self, prelude::*};
use gtk4::glib;

use crate::hyprland::{self, DispatchSyntax, HyprBind};
use crate::settings::toml_frag;

const MOD_SHIFT: u32 = 1;
const MOD_CTRL: u32 = 4;
const MOD_ALT: u32 = 8;
const MOD_SUPER: u32 = 64;

const PORTAL_BUS_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SHORTCUTS_IFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const PORTAL_CALL_TIMEOUT_MS: i32 = 1500;
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

pub const PORTAL_UNAVAILABLE_MSG: &str = "This desktop has no global hotkey support. Bind `flash-linux toggle` in your desktop settings.";

/// Describes the live global hotkey backend status for Settings pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyStatus {
    Idle,
    Hyprland { bound: usize, conflicts: usize },
    PortalActive,
    PortalUnavailable,
}

static LIVE_STATUS: OnceLock<Mutex<HotkeyStatus>> = OnceLock::new();
static LIVE_CONFLICTS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
static LIVE_DATA_DIR: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn status_cell() -> &'static Mutex<HotkeyStatus> {
    LIVE_STATUS.get_or_init(|| Mutex::new(HotkeyStatus::Idle))
}

fn conflicts_cell() -> &'static Mutex<HashMap<String, String>> {
    LIVE_CONFLICTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn data_dir_cell() -> &'static Mutex<Option<PathBuf>> {
    LIVE_DATA_DIR.get_or_init(|| Mutex::new(None))
}

pub fn current_status() -> HotkeyStatus {
    status_cell()
        .lock()
        .map(|s| s.clone())
        .unwrap_or(HotkeyStatus::Idle)
}

pub fn current_conflicts() -> HashMap<String, String> {
    conflicts_cell()
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default()
}

pub fn conflict_for(item_key: &str) -> Option<String> {
    conflicts_cell()
        .lock()
        .ok()
        .and_then(|m| m.get(item_key).cloned())
}

fn set_status(st: HotkeyStatus) {
    if let Ok(mut guard) = status_cell().lock() {
        *guard = st;
    }
}

fn set_conflicts(map: HashMap<String, String>) {
    if let Ok(mut guard) = conflicts_cell().lock() {
        *guard = map;
    }
}

/// Checks whether `combo` conflicts with a non-Flash bind in the live Hyprland session.
pub fn check_live_conflict(combo: &str) -> Option<String> {
    let spec = canonical_to_hyprland(combo).ok()?;
    let binds = hyprland::query_binds().ok()?;
    let data_dir = data_dir_cell().lock().ok().and_then(|d| d.clone());
    let own_prefix = data_dir
        .as_deref()
        .map(instance_desc_prefix)
        .unwrap_or_else(|| "flash-hotkey:".to_owned());
    find_user_conflict(&binds, &spec, &own_prefix)
        .map(|_| "Already bound in Hyprland config.".to_owned())
}

/// Short stable prefix identifying binds created by Flash for `data_dir`.
pub fn instance_desc_prefix(data_dir: &Path) -> String {
    let hash = data_dir_hash(data_dir);
    format!("flash-hotkey:{hash:08x}:")
}

/// Short stable prefix identifying key-release binds created by Flash for hold-to-talk.
pub fn instance_release_desc_prefix(data_dir: &Path) -> String {
    let hash = data_dir_hash(data_dir);
    format!("flash-hotkey-rel:{hash:08x}:")
}

fn data_dir_hash(data_dir: &Path) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for b in data_dir.to_string_lossy().as_bytes() {
        hash ^= u32::from(*b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Canonical Hyprland representation of a `flash_core::hotkey::canonical` combo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyprKeySpec {
    pub canonical: String,
    pub modmask: u32,
    pub key: String,
    pub lua_key: String,
    pub classic_mods: String,
}

/// Converts a core canonical combo into strictly validated Hyprland bind parameters.
pub fn canonical_to_hyprland(combo: &str) -> Result<HyprKeySpec, String> {
    let canonical =
        flash_core::hotkey::canonical(combo).map_err(|e| format!("invalid hotkey combo: {e}"))?;
    let (mods_part, code) = canonical
        .rsplit_once('+')
        .unwrap_or(("", canonical.as_str()));
    let key = w3c_code_to_xkb(code)
        .ok_or_else(|| format!("unsupported key for Hyprland bind: {code}"))?;

    let mut modmask = 0u32;
    let mut lua_parts = Vec::with_capacity(5);
    let mut classic_parts = Vec::with_capacity(4);
    if !mods_part.is_empty() {
        for m in mods_part.split('+') {
            match m {
                "ctrl" => {
                    modmask |= MOD_CTRL;
                    lua_parts.push("CTRL");
                    classic_parts.push("CTRL");
                }
                "alt" => {
                    modmask |= MOD_ALT;
                    lua_parts.push("ALT");
                    classic_parts.push("ALT");
                }
                "shift" => {
                    modmask |= MOD_SHIFT;
                    lua_parts.push("SHIFT");
                    classic_parts.push("SHIFT");
                }
                "cmd" => {
                    modmask |= MOD_SUPER;
                    lua_parts.push("SUPER");
                    classic_parts.push("SUPER");
                }
                other => return Err(format!("unknown modifier: {other}")),
            }
        }
    }
    lua_parts.push(key);
    let lua_key = lua_parts.join(" + ");
    let classic_mods = classic_parts.join(" ");

    if !hyprland::is_valid_lua_bind_key(&lua_key) {
        return Err("invalid generated Hyprland bind key".to_owned());
    }
    Ok(HyprKeySpec {
        canonical,
        modmask,
        key: key.to_owned(),
        lua_key,
        classic_mods,
    })
}

fn w3c_code_to_xkb(code: &str) -> Option<&'static str> {
    if let Some(letter) = code.strip_prefix("Key")
        && letter.len() == 1
        && letter.as_bytes()[0].is_ascii_uppercase()
    {
        return Some(letter_to_static(letter.as_bytes()[0]));
    }
    if let Some(digit) = code.strip_prefix("Digit")
        && digit.len() == 1
        && digit.as_bytes()[0].is_ascii_digit()
    {
        return Some(digit_to_static(digit.as_bytes()[0]));
    }
    if let Some(num) = code.strip_prefix("Numpad")
        && num.len() == 1
        && num.as_bytes()[0].is_ascii_digit()
    {
        return Some(numpad_to_static(num.as_bytes()[0]));
    }
    match code {
        "Space" => Some("space"),
        "Enter" => Some("Return"),
        "Tab" => Some("Tab"),
        "Escape" => Some("Escape"),
        "Backspace" => Some("BackSpace"),
        "Delete" => Some("Delete"),
        "Insert" => Some("Insert"),
        "Home" => Some("Home"),
        "End" => Some("End"),
        "PageUp" => Some("Prior"),
        "PageDown" => Some("Next"),
        "ArrowUp" => Some("up"),
        "ArrowDown" => Some("down"),
        "ArrowLeft" => Some("left"),
        "ArrowRight" => Some("right"),
        "Minus" => Some("minus"),
        "Equal" => Some("equal"),
        "BracketLeft" => Some("bracketleft"),
        "BracketRight" => Some("bracketright"),
        "Backslash" => Some("backslash"),
        "Semicolon" => Some("semicolon"),
        "Quote" => Some("apostrophe"),
        "Backquote" => Some("grave"),
        "Comma" => Some("comma"),
        "Period" => Some("period"),
        "Slash" => Some("slash"),
        "IntlBackslash" => Some("less"),
        "PrintScreen" => Some("Print"),
        "NumpadAdd" => Some("KP_Add"),
        "NumpadSubtract" => Some("KP_Subtract"),
        "NumpadMultiply" => Some("KP_Multiply"),
        "NumpadDivide" => Some("KP_Divide"),
        "NumpadDecimal" => Some("KP_Decimal"),
        "NumpadEnter" => Some("KP_Enter"),
        "F1" => Some("F1"),
        "F2" => Some("F2"),
        "F3" => Some("F3"),
        "F4" => Some("F4"),
        "F5" => Some("F5"),
        "F6" => Some("F6"),
        "F7" => Some("F7"),
        "F8" => Some("F8"),
        "F9" => Some("F9"),
        "F10" => Some("F10"),
        "F11" => Some("F11"),
        "F12" => Some("F12"),
        "F13" => Some("F13"),
        "F14" => Some("F14"),
        "F15" => Some("F15"),
        "F16" => Some("F16"),
        "F17" => Some("F17"),
        "F18" => Some("F18"),
        "F19" => Some("F19"),
        "F20" => Some("F20"),
        "F21" => Some("F21"),
        "F22" => Some("F22"),
        "F23" => Some("F23"),
        "F24" => Some("F24"),
        _ => None,
    }
}

fn letter_to_static(b: u8) -> &'static str {
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ];
    LETTERS[(b - b'A') as usize]
}

fn digit_to_static(b: u8) -> &'static str {
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    DIGITS[(b - b'0') as usize]
}

fn numpad_to_static(b: u8) -> &'static str {
    const NP: [&str; 10] = [
        "KP_0", "KP_1", "KP_2", "KP_3", "KP_4", "KP_5", "KP_6", "KP_7", "KP_8", "KP_9",
    ];
    NP[(b - b'0') as usize]
}

/// Returns `Some(reason)` when a non-Flash bind in `binds` already claims `spec`.
pub fn find_user_conflict(
    binds: &[HyprBind],
    spec: &HyprKeySpec,
    own_prefix: &str,
) -> Option<String> {
    for b in binds {
        if !b.submap.is_empty() || b.mouse || b.release || b.keycode != 0 {
            continue;
        }
        if b.description.starts_with(own_prefix) {
            continue;
        }
        if b.modmask == spec.modmask && b.key.eq_ignore_ascii_case(&spec.key) {
            return Some(format!("Used by Hyprland bind ({})", spec.lua_key));
        }
    }
    None
}

/// Parses a `flash-hotkey:<hash>:<lua_key>` or `flash-hotkey-rel:<hash>:<lua_key>` description.
fn owned_bind_parts(bind: &HyprBind, own_prefix: &str) -> Option<(String, String, String)> {
    let lua_key = bind.description.strip_prefix(own_prefix).or_else(|| {
        own_prefix.strip_prefix("flash-hotkey:").and_then(|rest| {
            bind.description
                .strip_prefix(&format!("flash-hotkey-rel:{rest}"))
        })
    })?;
    if !hyprland::is_valid_lua_bind_key(lua_key) {
        return None;
    }
    let mut parts: Vec<&str> = lua_key.split(" + ").collect();
    let key = parts.pop()?;
    let classic_mods = parts.join(" ");
    Some((classic_mods, key.to_owned(), lua_key.to_owned()))
}

fn validate_safe_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.len() > 512
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b':'))
    {
        return Err("path contains unsupported characters for Hyprland bind".to_owned());
    }
    Ok(())
}

/// Formats the exec command invoked when Hyprland triggers a bound hotkey.
pub fn format_exec_command(
    exe: &Path,
    data_dir: &Path,
    default_dir: Option<&Path>,
    canonical_combo: &str,
) -> Result<String, String> {
    format_exec_verb(exe, data_dir, default_dir, "hotkey", canonical_combo)
}

/// Formats the exec command invoked when Hyprland triggers a bound hold-to-talk key release.
pub fn format_release_exec_command(
    exe: &Path,
    data_dir: &Path,
    default_dir: Option<&Path>,
    canonical_combo: &str,
) -> Result<String, String> {
    format_exec_verb(
        exe,
        data_dir,
        default_dir,
        "hotkey-release",
        canonical_combo,
    )
}

fn format_exec_verb(
    exe: &Path,
    data_dir: &Path,
    default_dir: Option<&Path>,
    verb: &str,
    canonical_combo: &str,
) -> Result<String, String> {
    let exe_str = exe.to_string_lossy();
    validate_safe_path(&exe_str)?;
    let combo = flash_core::hotkey::canonical(canonical_combo)
        .map_err(|e| format!("invalid hotkey combo: {e}"))?;
    let cmd = if default_dir.is_some_and(|d| d == data_dir) {
        format!("{exe_str} {verb} {combo}")
    } else {
        let dir_str = data_dir.to_string_lossy();
        validate_safe_path(&dir_str)?;
        format!("{exe_str} --data-dir {dir_str} {verb} {combo}")
    };
    if !hyprland::is_valid_exec_command(&cmd) {
        return Err("generated hotkey command failed safety check".to_owned());
    }
    Ok(cmd)
}

enum WorkerMsg {
    Sync { force_rebind: bool },
    Stop(mpsc::Sender<()>),
}

/// Thread-safe handle owned by `PanelApp` for managing global hotkeys.
#[derive(Clone)]
pub struct HotkeyHandle {
    tx: Option<mpsc::Sender<WorkerMsg>>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
    stopped: Arc<Mutex<bool>>,
}

impl HotkeyHandle {
    pub fn disabled() -> Self {
        Self {
            tx: None,
            worker: Arc::new(Mutex::new(None)),
            stopped: Arc::new(Mutex::new(true)),
        }
    }

    pub fn start(data_dir: PathBuf, default_dir: PathBuf, core: Arc<Core>) -> Self {
        if let Ok(mut d) = data_dir_cell().lock() {
            *d = Some(data_dir.clone());
        }
        if hyprland::socket_path().is_none() {
            start_portal_fallback(core);
            return Self::disabled();
        }
        let (tx, rx) = mpsc::channel();
        let tx_init = tx.clone();
        let spawned = thread::Builder::new()
            .name("flash-hotkeys".to_owned())
            .spawn(move || {
                run_hyprland_worker(rx, data_dir, default_dir, core);
            });
        match spawned {
            Ok(handle) => {
                let _ = tx_init.send(WorkerMsg::Sync { force_rebind: true });
                Self {
                    tx: Some(tx),
                    worker: Arc::new(Mutex::new(Some(handle))),
                    stopped: Arc::new(Mutex::new(false)),
                }
            }
            Err(e) => {
                eprintln!("flash-linux: failed to start hotkey thread: {e}");
                set_status(HotkeyStatus::PortalUnavailable);
                Self::disabled()
            }
        }
    }

    /// Requests a diff sync of launcher + item hotkeys on the worker thread.
    pub fn sync(&self) {
        if let Some(ref tx) = self.tx {
            let _ = tx.send(WorkerMsg::Sync {
                force_rebind: false,
            });
        }
    }

    /// Requests a full unbind + rebind (e.g. after `configreloaded` or compositor restart).
    pub fn rebind_all(&self) {
        if let Some(ref tx) = self.tx {
            let _ = tx.send(WorkerMsg::Sync { force_rebind: true });
        }
    }

    /// Synchronously unbinds every Flash-owned Hyprland bind and stops the worker (bounded wait).
    pub fn stop_sync(&self) {
        {
            let mut flag = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
            if *flag {
                return;
            }
            *flag = true;
        }
        if let Some(ref tx) = self.tx {
            let (done_tx, done_rx) = mpsc::channel();
            if tx.send(WorkerMsg::Stop(done_tx)).is_ok() {
                let _ = done_rx.recv_timeout(STOP_TIMEOUT);
            }
        }
        if let Ok(mut guard) = self.worker.lock()
            && let Some(h) = guard.take()
        {
            let _ = h.join();
        }
    }
}

fn collect_desired_hotkeys(
    core: &Core,
) -> (BTreeMap<String, HyprKeySpec>, BTreeMap<String, HyprKeySpec>) {
    let mut desired = BTreeMap::new();
    let mut desired_release = BTreeMap::new();
    let hold_mode = core
        .setting_get("dictation.hotkey_mode")
        .ok()
        .and_then(|raw| toml_frag::decode_string(&raw))
        .is_some_and(|m| m.eq_ignore_ascii_case("hold"));
    if let Ok(raw) = core.setting_get("commands.launcher_hotkey")
        && let Some(combo) = toml_frag::decode_string(&raw)
        && !combo.trim().is_empty()
        && let Ok(spec) = canonical_to_hyprland(&combo)
    {
        desired.insert("commands.launcher_hotkey".to_owned(), spec);
    }
    if let Ok(list) = core.hotkeys() {
        for (combo, item_key) in list {
            if let Ok(spec) = canonical_to_hyprland(&combo) {
                if hold_mode
                    && matches!(
                        item_key.as_str(),
                        "commands:dictation.dictate" | "commands:dictation.to_note"
                    )
                {
                    desired_release.insert(item_key.clone(), spec.clone());
                }
                desired.insert(item_key, spec);
            }
        }
    }
    (desired, desired_release)
}

fn unbind_all_owned(sock: &Path, syntax: DispatchSyntax, own_prefix: &str) {
    let Ok(binds) = hyprland::query_binds_on_socket(sock) else {
        return;
    };
    let mut seen = std::collections::HashSet::new();
    for bind in &binds {
        if let Some((classic_mods, key, lua_key)) = owned_bind_parts(bind, own_prefix)
            && seen.insert(lua_key.clone())
        {
            let _ = hyprland::unbind_on_socket(sock, syntax, &lua_key, &classic_mods, &key);
        }
    }
}

fn float_own_windows(sock: &Path, syntax: DispatchSyntax) {
    if let Err(err) = hyprland::float_own_windows(sock, syntax) {
        eprintln!("flash-linux: windows stay tiled: {err}");
    }
}

fn run_hyprland_worker(
    rx: mpsc::Receiver<WorkerMsg>,
    data_dir: PathBuf,
    default_dir: PathBuf,
    core: Arc<Core>,
) {
    let own_prefix = instance_desc_prefix(&data_dir);
    let own_rel_prefix = instance_release_desc_prefix(&data_dir);
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("flash-linux: could not determine binary path for hotkeys: {e}");
            set_status(HotkeyStatus::PortalUnavailable);
            return;
        }
    };
    let mut bound: BTreeMap<String, HyprKeySpec> = BTreeMap::new();
    let mut bound_release: BTreeMap<String, HyprKeySpec> = BTreeMap::new();

    // Clean any leftover binds from a prior crash before binding anything new.
    if let Some(sock) = hyprland::socket_path()
        && let Ok(syntax) = hyprland::refresh_dispatch_syntax(&sock)
    {
        unbind_all_owned(&sock, syntax, &own_prefix);
        float_own_windows(&sock, syntax);
    }

    while let Ok(msg) = rx.recv() {
        match msg {
            WorkerMsg::Stop(done) => {
                if let Some(sock) = hyprland::socket_path()
                    && let Ok(syntax) = hyprland::refresh_dispatch_syntax(&sock)
                {
                    unbind_all_owned(&sock, syntax, &own_prefix);
                    for spec in bound.values() {
                        let _ = hyprland::unbind_on_socket(
                            &sock,
                            syntax,
                            &spec.lua_key,
                            &spec.classic_mods,
                            &spec.key,
                        );
                    }
                }
                bound.clear();
                bound_release.clear();
                set_conflicts(HashMap::new());
                set_status(HotkeyStatus::Idle);
                let _ = done.send(());
                break;
            }
            WorkerMsg::Sync { force_rebind } => {
                let Some(sock) = hyprland::socket_path() else {
                    set_status(HotkeyStatus::PortalUnavailable);
                    continue;
                };
                let Ok(syntax) = hyprland::refresh_dispatch_syntax(&sock) else {
                    continue;
                };
                let (desired, desired_release) = collect_desired_hotkeys(&core);

                if force_rebind {
                    unbind_all_owned(&sock, syntax, &own_prefix);
                    float_own_windows(&sock, syntax);
                    bound.clear();
                    bound_release.clear();
                } else {
                    let removed: Vec<String> = bound
                        .iter()
                        .filter(|(k, old)| {
                            desired.get(*k) != Some(*old)
                                || bound_release.get(*k) != desired_release.get(*k)
                        })
                        .map(|(k, _)| k.clone())
                        .collect();
                    for key in removed {
                        bound_release.remove(&key);
                        if let Some(old) = bound.remove(&key) {
                            let _ = hyprland::unbind_on_socket(
                                &sock,
                                syntax,
                                &old.lua_key,
                                &old.classic_mods,
                                &old.key,
                            );
                        }
                    }
                }

                let live_binds = hyprland::query_binds_on_socket(&sock).unwrap_or_default();
                let mut conflicts = HashMap::new();
                for (item_key, spec) in &desired {
                    if let Some(reason) = find_user_conflict(&live_binds, spec, &own_prefix) {
                        conflicts.insert(item_key.clone(), reason);
                        continue;
                    }
                    if bound.get(item_key) == Some(spec) {
                        continue;
                    }
                    let desc = format!("{own_prefix}{}", spec.lua_key);
                    let Ok(cmd) =
                        format_exec_command(&exe, &data_dir, Some(&default_dir), &spec.canonical)
                    else {
                        conflicts.insert(
                            item_key.clone(),
                            "Binary or data path cannot be safely bound.".to_owned(),
                        );
                        continue;
                    };
                    if let Err(err) = hyprland::bind_on_socket(
                        &sock,
                        syntax,
                        &spec.lua_key,
                        &spec.classic_mods,
                        &spec.key,
                        &cmd,
                        &desc,
                    ) {
                        eprintln!("flash-linux: hotkey bind failed: {err}");
                        conflicts.insert(item_key.clone(), err);
                    } else {
                        bound.insert(item_key.clone(), spec.clone());
                        if let Some(rel_spec) = desired_release.get(item_key)
                            && let Ok(rel_cmd) = format_release_exec_command(
                                &exe,
                                &data_dir,
                                Some(&default_dir),
                                &rel_spec.canonical,
                            )
                        {
                            let rel_desc = format!("{own_rel_prefix}{}", rel_spec.lua_key);
                            if let Err(err) = hyprland::bind_release_on_socket(
                                &sock,
                                syntax,
                                &rel_spec.lua_key,
                                &rel_spec.classic_mods,
                                &rel_spec.key,
                                &rel_cmd,
                                &rel_desc,
                            ) {
                                eprintln!("flash-linux: hotkey release bind failed: {err}");
                            } else {
                                bound_release.insert(item_key.clone(), rel_spec.clone());
                            }
                        }
                    }
                }
                let conflict_count = conflicts.len();
                set_conflicts(conflicts);
                set_status(HotkeyStatus::Hyprland {
                    bound: bound.len(),
                    conflicts: conflict_count,
                });
            }
        }
    }
}

/// Attempts `org.freedesktop.portal.GlobalShortcuts` when Hyprland is not running.
fn start_portal_fallback(core: Arc<Core>) {
    let proxy = gio::DBusProxy::for_bus_sync(
        gio::BusType::Session,
        gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES,
        None,
        PORTAL_BUS_NAME,
        PORTAL_OBJECT_PATH,
        PORTAL_SHORTCUTS_IFACE,
        gio::Cancellable::NONE,
    );
    let Ok(proxy) = proxy else {
        set_status(HotkeyStatus::PortalUnavailable);
        return;
    };
    let handle_token = format!("flash_sc_{}", std::process::id());
    let session_token = format!("flash_sess_{}", std::process::id());
    let opts = glib::VariantDict::new(None);
    opts.insert("handle_token", &handle_token);
    opts.insert("session_handle_token", &session_token);
    let created = proxy.call_sync(
        "CreateSession",
        Some(&glib::Variant::tuple_from_iter([opts.end()])),
        gio::DBusCallFlags::NONE,
        PORTAL_CALL_TIMEOUT_MS,
        gio::Cancellable::NONE,
    );
    if created.is_err() {
        set_status(HotkeyStatus::PortalUnavailable);
        return;
    }

    proxy.connect_local("g-signal", false, move |values| {
        let name = values.get(2).and_then(|v| v.get::<String>().ok());
        if name.as_deref() != Some("Activated") {
            return None;
        }
        let params = values.get(3).and_then(|v| v.get::<glib::Variant>().ok())?;
        if params.n_children() < 2 {
            return None;
        }
        let sc_id = params.child_value(1).get::<String>()?;
        let core_c = Arc::clone(&core);
        crate::panel::with_app_state(move |st| {
            if sc_id == "toggle" {
                let _ = st.toggle(None);
            } else if let Ok(action) = core_c.hotkey_fired(&sc_id) {
                st.execute_external_action(action);
            }
        });
        None
    });

    set_status(HotkeyStatus::PortalActive);
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    #[test]
    fn converts_canonical_combos_to_hyprland_specs() {
        let s = canonical_to_hyprland("ctrl+alt+shift+cmd+F12").unwrap();
        assert_eq!(s.modmask, MOD_CTRL | MOD_ALT | MOD_SHIFT | MOD_SUPER);
        assert_eq!(s.key, "F12");
        assert_eq!(s.lua_key, "CTRL + ALT + SHIFT + SUPER + F12");
        assert_eq!(s.classic_mods, "CTRL ALT SHIFT SUPER");

        let s2 = canonical_to_hyprland("alt+Space").unwrap();
        assert_eq!(s2.modmask, MOD_ALT);
        assert_eq!(s2.key, "space");
        assert_eq!(s2.lua_key, "ALT + space");

        assert!(canonical_to_hyprland("bad+combo").is_err());
    }

    #[test]
    fn detects_user_bind_conflicts_but_ignores_own_prefix() {
        let own = "flash-hotkey:deadbeef:";
        let binds = vec![
            HyprBind {
                modmask: MOD_ALT,
                key: "Space".to_owned(),
                keycode: 0,
                submap: String::new(),
                mouse: false,
                release: false,
                description: String::new(),
            },
            HyprBind {
                modmask: MOD_CTRL | MOD_ALT | MOD_SHIFT | MOD_SUPER,
                key: "F12".to_owned(),
                keycode: 0,
                submap: String::new(),
                mouse: false,
                release: false,
                description: format!("{own}CTRL + ALT + SHIFT + SUPER + F12"),
            },
        ];
        let alt_space = canonical_to_hyprland("alt+Space").unwrap();
        assert!(find_user_conflict(&binds, &alt_space, own).is_some());
        let f12 = canonical_to_hyprland("ctrl+alt+shift+cmd+F12").unwrap();
        assert!(find_user_conflict(&binds, &f12, own).is_none());
    }

    #[test]
    fn rejects_unsafe_paths_and_lua_breakouts() {
        assert!(
            format_exec_command(
                Path::new("/tmp/bad\"path/flash-linux"),
                Path::new("/tmp/data"),
                None,
                "alt+Space",
            )
            .is_err()
        );
        assert!(
            hyprland::format_bind(
                DispatchSyntax::Lua,
                "ALT + space\");os.execute('x')--",
                "ALT",
                "space",
                "/usr/bin/flash-linux toggle",
                "flash-hotkey:12345678:ALT + space",
            )
            .is_err()
        );
    }

    #[test]
    fn cleans_owned_binds_over_mock_socket_without_touching_others() {
        let dir = std::env::temp_dir().join(format!("flash-hk-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join(".socket.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let own = "flash-hotkey:01020304:";
        let binds_json = serde_json::json!([
            { "modmask": 64, "key": "Q", "keycode": 0, "submap": "", "mouse": false, "release": false, "description": "" },
            { "modmask": 77, "key": "F12", "keycode": 0, "submap": "", "mouse": false, "release": false, "description": format!("{own}CTRL + ALT + SHIFT + SUPER + F12") }
        ])
        .to_string();

        let server = thread::spawn(move || {
            use std::io::{Read, Write};
            let mut cmds = Vec::new();
            for reply in [binds_json.as_str(), "ok"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 512];
                let n = stream.read(&mut buf).unwrap();
                cmds.push(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = stream.write_all(reply.as_bytes());
            }
            cmds
        });

        unbind_all_owned(&sock, DispatchSyntax::Lua, own);
        let cmds = server.join().unwrap();
        assert_eq!(cmds[0], "j/binds");
        assert_eq!(
            cmds[1],
            "eval hl.unbind(\"CTRL + ALT + SHIFT + SUPER + F12\")"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
