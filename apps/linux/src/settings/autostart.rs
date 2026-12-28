//! Launch at login via XDG autostart (`$XDG_CONFIG_HOME/autostart/app.flashlauncher.flash.desktop`).
//!
//! Under uwsm on Hyprland, `wayland-session@hyprland.desktop.target` wants
//! `wayland-session-xdg-autostart@hyprland.desktop.target`, which binds to
//! `xdg-desktop-autostart.target` and runs entries generated from XDG autostart folders.
//! Using XDG autostart also works across other Linux desktops and respects `XDG_CONFIG_HOME`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const DESKTOP_ENTRY_NAME: &str = "app.flashlauncher.flash.desktop";

pub fn autostart_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("autostart")
}

pub fn entry_path() -> PathBuf {
    autostart_dir().join(DESKTOP_ENTRY_NAME)
}

pub fn is_enabled() -> bool {
    is_enabled_at(&entry_path())
}

pub fn is_enabled_at(path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("Hidden=")
            && val.trim().eq_ignore_ascii_case("true")
        {
            return false;
        }
        if let Some(val) = trimmed.strip_prefix("X-GNOME-Autostart-enabled=")
            && val.trim().eq_ignore_ascii_case("false")
        {
            return false;
        }
    }
    true
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let exe = env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "flash-linux".to_owned());
    set_enabled_at(&entry_path(), enabled, &exe)
}

pub fn set_enabled_at(path: &Path, enabled: bool, exec_path: &str) -> Result<(), String> {
    if !enabled {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Failed to remove {}: {e}", path.display())),
        }
    }
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid autostart path: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    let quoted_exec = quote_desktop_exec(exec_path);
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Flash\n\
         Comment=Keyboard launcher\n\
         Exec={quoted_exec} --background\n\
         Terminal=false\n\
         NoDisplay=true\n\
         X-GNOME-Autostart-enabled=true\n"
    );
    let tmp = path.with_extension("desktop.tmp");
    fs::write(&tmp, content).map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Failed to rename {}: {e}", path.display()))?;
    Ok(())
}

fn quote_desktop_exec(exe: &str) -> String {
    if exe.contains([' ', '\t', '"', '\\', '\'']) {
        let mut out = String::with_capacity(exe.len() + 2);
        out.push('"');
        for ch in exe.chars() {
            if matches!(ch, '"' | '\\' | '$' | '`') {
                out.push('\\');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        exe.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_reads_and_disables_autostart_file() {
        let dir = std::env::temp_dir().join(format!("flash-autostart-{}", std::process::id()));
        let path = dir.join(DESKTOP_ENTRY_NAME);
        let _ = fs::remove_dir_all(&dir);

        assert!(!is_enabled_at(&path));
        set_enabled_at(&path, true, "/opt/my apps/flash-linux").unwrap();
        assert!(is_enabled_at(&path));
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("Exec=\"/opt/my apps/flash-linux\" --background"));
        assert!(raw.contains("X-GNOME-Autostart-enabled=true"));

        set_enabled_at(&path, false, "/opt/my apps/flash-linux").unwrap();
        assert!(!is_enabled_at(&path));
        assert!(!path.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
