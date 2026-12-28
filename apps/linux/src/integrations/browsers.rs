//! Browser integration helpers: Native Messaging host detection, explicit user-triggered
//! install/uninstall (`flash-cli browser-host`), and safe state decoding.

use std::path::{Path, PathBuf};

use flash_core::Core;

/// One browser row shown in Settings → Integrations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserHostRow {
    pub id: String,
    pub name: String,
    pub family: String,
    pub detected: bool,
    pub installed: bool,
}

/// Reads the current browser-bridge status and detected browser targets from `core`.
pub fn list_browsers(core: &Core) -> Result<(bool, Vec<BrowserHostRow>), String> {
    let raw = core
        .browser_state_json()
        .map_err(|e| format!("Could not read browser state: {e}"))?;
    parse_browser_state(&raw)
}

/// Parses `flash_core::Core::browser_state_json()` output into `(connected, browsers)`.
pub fn parse_browser_state(raw: &str) -> Result<(bool, Vec<BrowserHostRow>), String> {
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid browser state JSON: {e}"))?;
    let connected = val
        .get("connected")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let mut rows = Vec::new();
    if let Some(arr) = val.get("browsers").and_then(serde_json::Value::as_array) {
        for item in arr {
            let Some(id) = item.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(id);
            let family = item
                .get("family")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("chromium");
            let detected = item
                .get("detected")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let installed = item
                .get("installed")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            rows.push(BrowserHostRow {
                id: id.to_owned(),
                name: name.to_owned(),
                family: family.to_owned(),
                detected,
                installed,
            });
        }
    }
    Ok((connected, rows))
}

/// Finds `flash` or `flash-cli` beside the running binary, under `lib`/`../lib/flash`, or on `PATH`.
pub fn find_flash_cli() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        let canonical = std::fs::canonicalize(&exe).unwrap_or(exe);
        if let Some(found) = find_flash_cli_from_exe(&canonical) {
            return Some(found);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in ["flash", "flash-cli"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_flash_cli_from_exe(exe_path: &Path) -> Option<PathBuf> {
    let dir = exe_path.parent()?;
    let mut dirs = vec![dir.to_path_buf(), dir.join("lib")];
    if let Some(parent) = dir.parent() {
        dirs.push(parent.join("lib"));
        dirs.push(parent.join("lib").join("flash"));
    }
    for base in dirs {
        for name in ["flash", "flash-cli"] {
            let candidate = base.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Installs the Native Messaging host manifest for one browser id ONLY when pressed by the user.
pub fn install_native_host(core: &Core, browser_id: &str) -> Result<String, String> {
    let mut cmd = serde_json::json!({
        "op": "install_host",
        "browsers": [browser_id],
    });
    if let Some(bin) = find_flash_cli()
        && let Some(obj) = cmd.as_object_mut()
    {
        obj.insert(
            "flashBinPath".to_owned(),
            serde_json::Value::String(bin.to_string_lossy().into_owned()),
        );
    }
    let reply = core
        .browser_command_json(&cmd.to_string())
        .map_err(|e| format!("Could not install native host: {e}"))?;
    summarize_install_reply(&reply, browser_id)
}

/// Removes the Native Messaging host manifest for one browser id.
pub fn uninstall_native_host(core: &Core, browser_id: &str) -> Result<String, String> {
    let cmd = serde_json::json!({
        "op": "uninstall_host",
        "browsers": [browser_id],
    });
    let reply = core
        .browser_command_json(&cmd.to_string())
        .map_err(|e| format!("Could not remove native host: {e}"))?;
    let val: serde_json::Value = serde_json::from_str(&reply).unwrap_or(serde_json::Value::Null);
    let removed = val
        .get("removed")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    if removed > 0 {
        Ok(format!("Removed native host for {browser_id}."))
    } else {
        Ok(format!("No native host manifest found for {browser_id}."))
    }
}

fn summarize_install_reply(reply: &str, browser_id: &str) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(reply).map_err(|e| format!("Invalid install reply: {e}"))?;
    if let Some(failed) = val.get("failed").and_then(serde_json::Value::as_array)
        && let Some(first) = failed.first()
    {
        let reason = first
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown error");
        return Err(format!("Could not install for {browser_id}: {reason}"));
    }
    let ok = val
        .get("installed")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|a| !a.is_empty());
    if ok {
        Ok(format!("Installed native host for {browser_id}."))
    } else {
        Err(format!("Browser {browser_id} was not installed."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_browser_state_and_install_summary() {
        let raw = r#"{
            "connected": true,
            "browsers": [
                {"id": "firefox", "name": "Firefox", "family": "mozilla", "detected": true, "installed": false},
                {"id": "chrome_flatpak", "name": "Google Chrome (Flatpak)", "family": "chromium", "detected": true, "installed": true}
            ]
        }"#;
        let (connected, rows) = parse_browser_state(raw).unwrap();
        assert!(connected);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "firefox");
        assert!(rows[0].detected && !rows[0].installed);
        assert!(rows[1].installed);

        assert!(
            summarize_install_reply(r#"{"installed":["firefox"],"failed":[]}"#, "firefox").is_ok()
        );
        assert!(
            summarize_install_reply(
                r#"{"installed":[],"failed":[{"browser":"firefox","reason":"permission denied"}]}"#,
                "firefox"
            )
            .is_err()
        );
    }

    #[test]
    fn finds_flash_cli_beside_exe_and_in_lib_flash() {
        let base = std::env::temp_dir().join(format!("flash-cli-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin_dir = base.join("bin");
        let lib_dir = base.join("lib").join("flash");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::create_dir_all(&lib_dir).unwrap();
        let exe = bin_dir.join("flash-linux");
        std::fs::write(&exe, b"bin").unwrap();
        assert_eq!(find_flash_cli_from_exe(&exe), None);

        let lib_cli = lib_dir.join("flash");
        std::fs::write(&lib_cli, b"cli").unwrap();
        assert_eq!(find_flash_cli_from_exe(&exe), Some(lib_cli));

        let sibling_cli = bin_dir.join("flash-cli");
        std::fs::write(&sibling_cli, b"cli").unwrap();
        assert_eq!(find_flash_cli_from_exe(&exe), Some(sibling_cli));

        let _ = std::fs::remove_dir_all(&base);
    }
}
