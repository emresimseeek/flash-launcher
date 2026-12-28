//! Shared utility helpers for desktop tool windows: program lookup, atomic JSON storage,
//! layer-shell window construction, and bounded subprocess output reading.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use gtk4::gdk;
use gtk4::prelude::*;
use gtk4::{Application, Window};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const MAX_CONFIG_BYTES: u64 = 256 * 1024;
const CMD_TIMEOUT_POLL: Duration = Duration::from_millis(20);

/// Finds an executable named `bin` on `PATH` without spawning a shell.
pub fn find_program(bin: &str) -> Option<PathBuf> {
    if bin.is_empty() || bin.contains('/') {
        return None;
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() && is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// One-sentence error message naming the missing external package.
pub fn missing_program_message(feature: &str, package: &str) -> String {
    format!("{feature} requires {package}, which is not installed.")
}

/// Loads a bounded JSON file under `data_dir/filename`, returning `None` if missing or invalid.
pub fn load_json(data_dir: &Path, filename: &str) -> Option<serde_json::Value> {
    let path = data_dir.join(filename);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Writes JSON atomically to `data_dir/filename` using a sibling temp file.
pub fn save_json(data_dir: &Path, filename: &str, value: &serde_json::Value) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("create data dir failed: {e}"))?;
    let target = data_dir.join(filename);
    let tmp = data_dir.join(format!(".{filename}.tmp.{}", std::process::id()));
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|e| format!("serialize config failed: {e}"))?;
    fs::write(&tmp, &bytes).map_err(|e| format!("write temp config failed: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("commit config failed: {e}")
    })
}

/// Tells the user when a tool could not keep its settings; the running tool goes on with them.
/// The status line belongs to the launcher, whose state may be borrowed by the caller, so the
/// message waits for the next idle turn.
pub fn report_save(result: Result<(), String>) {
    if let Err(err) = result {
        gtk4::glib::idle_add_local_once(move || {
            crate::panel::with_app_state(move |st| {
                st.set_status(&format!("Tool settings were not saved: {err}"));
            });
        });
    }
}

/// Runs `cmd` with stdin closed and bounded timeout and stdout byte cap.
pub fn run_command_bounded(
    cmd: &mut Command,
    timeout: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("command failed to start: {e}"))?;
    wait_child_bounded(&mut child, timeout, max_bytes)
}

fn wait_child_bounded(
    child: &mut Child,
    timeout: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("command stdout unavailable".to_owned());
    };
    let reader = std::thread::Builder::new()
        .name("flash-cmd-read".to_owned())
        .spawn(move || {
            let mut out = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let remaining = max_bytes.saturating_sub(out.len());
                        if remaining == 0 {
                            break;
                        }
                        out.extend_from_slice(&buf[..n.min(remaining)]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            out
        })
        .map_err(|e| format!("reader thread failed: {e}"))?;

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err("command timed out".to_owned());
            }
            Ok(None) => std::thread::sleep(CMD_TIMEOUT_POLL),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(format!("wait failed: {e}"));
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    if status.success() {
        Ok(out)
    } else {
        Err(format!("command exited with status {status}"))
    }
}

/// Checks whether a process matching `exact_comm` is currently running under `/proc`.
pub fn is_process_running(exact_comm: &str) -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(entry.path().join("comm"))
            && comm.trim() == exact_comm
        {
            return true;
        }
    }
    false
}

/// Builds a frameless floating tool window styled with `flash-tool-window`.
pub fn build_tool_window(app: &Application, title: &str, width: i32, height: i32) -> Window {
    Window::builder()
        .application(app)
        .title(title)
        .decorated(false)
        .resizable(false)
        .default_width(width)
        .default_height(height)
        .css_classes(["flash-tool-window"])
        .build()
}

/// Configures a layer-shell window anchored to all four edges of `monitor` for overlays.
pub fn configure_fullscreen_layer(
    window: &Window,
    namespace: &str,
    monitor: Option<&gdk::Monitor>,
    layer: Layer,
    keyboard: KeyboardMode,
) {
    window.set_resizable(true);
    window.init_layer_shell();
    window.set_layer(layer);
    window.set_namespace(Some(namespace));
    window.set_keyboard_mode(keyboard);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_exclusive_zone(-1);
    if let Some(m) = monitor {
        window.set_monitor(Some(m));
        let geom = m.geometry();
        if geom.width() > 0 && geom.height() > 0 {
            window.set_default_size(geom.width(), geom.height());
        }
    }
}

/// Makes a mapped GTK4 window click-through by setting an empty Wayland input region.
pub fn make_click_through(window: &Window) {
    let apply = |w: &Window| {
        if let Some(surface) = w.surface() {
            let empty = gtk4::cairo::Region::create();
            surface.set_input_region(Some(&empty));
        }
    };
    apply(window);
    window.connect_map(apply);
}

/// Copies plain text to the default clipboard without logging its contents.
pub fn copy_to_clipboard(text: &str) {
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

/// Formats byte counts matching `FileShelfModel.formatBytes` / `VideoToolsModel`.
pub fn format_bytes(bytes: u64) -> String {
    // FileShelfMetrics.kiloLimit / megaLimit / gigaLimit / byteUnit (1024).
    const K: u64 = 1024;
    const M: u64 = 1_048_576;
    const G: u64 = 1_073_741_824;
    if bytes < K {
        format!("{bytes} B")
    } else if bytes < M {
        format!("{:.1} KB", bytes as f64 / K as f64)
    } else if bytes < G {
        format!("{:.1} MB", bytes as f64 / M as f64)
    } else {
        format!("{:.1} GB", bytes as f64 / G as f64)
    }
}
