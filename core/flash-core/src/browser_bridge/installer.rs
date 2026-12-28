//! Browser detection and Native Messaging host manifest installation (`app.flashlauncher.browser`).
//!
//! Writes a small OS launcher script inside `<data_dir>/browser/` (`flash-browser-host.sh` on
//! Unix, `flash-browser-host.cmd` on Windows) and browser-specific Native Messaging manifests.
//! Accepts an explicit `home_dir` so hermetic tests never touch the developer's live home folder.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Native Messaging host identifier shared across Chromium & Mozilla manifests.
pub const NATIVE_HOST_ID: &str = "app.flashlauncher.browser";
/// Legacy Gecko extension ID for Native Messaging manifests.
pub const FIREFOX_EXTENSION_ID: &str = "browser@flashlauncher.app";
/// Default published Chromium extension ID (users loading unpacked can also pass a custom ID).
pub const DEFAULT_CHROMIUM_EXTENSION_ID: &str = "flashlauncherbrowserextension000";

/// Supported browser family for Native Messaging manifest format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserFamily {
    /// Chromium-based browsers (`allowed_origins`).
    Chromium,
    /// Mozilla Gecko-based browsers (`allowed_extensions`).
    Mozilla,
}

/// Static descriptor for a supported desktop browser.
#[derive(Debug, Clone, Copy)]
pub struct BrowserTarget {
    /// Stable lowercase identifier (`chrome`, `arc`, `brave`, `edge`, `chromium`, `firefox`, `zen`).
    pub id: &'static str,
    /// Human-readable display name.
    pub name: &'static str,
    /// Manifest format family.
    pub family: BrowserFamily,
    /// macOS path relative to `$HOME/Library/Application Support`.
    pub mac_support_rel: &'static str,
    /// Linux path relative to `$HOME/.config` (or `$HOME` for `.mozilla`).
    pub linux_rel: &'static str,
    /// Windows HKCU registry subkey under `Software\`.
    pub win_reg_subkey: &'static str,
}

/// All desktop browsers supported by Flash's Native Messaging installer.
pub const SUPPORTED_BROWSERS: &[BrowserTarget] = &[
    BrowserTarget {
        id: "chrome",
        name: "Google Chrome",
        family: BrowserFamily::Chromium,
        mac_support_rel: "Google/Chrome",
        linux_rel: ".config/google-chrome",
        win_reg_subkey: r"Google\Chrome\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "arc",
        name: "Arc",
        family: BrowserFamily::Chromium,
        mac_support_rel: "Arc/User Data",
        linux_rel: ".config/arc",
        win_reg_subkey: r"TheBrowserCompany\Arc\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "brave",
        name: "Brave",
        family: BrowserFamily::Chromium,
        mac_support_rel: "BraveSoftware/Brave-Browser",
        linux_rel: ".config/BraveSoftware/Brave-Browser",
        win_reg_subkey: r"BraveSoftware\Brave-Browser\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "edge",
        name: "Microsoft Edge",
        family: BrowserFamily::Chromium,
        mac_support_rel: "Microsoft Edge",
        linux_rel: ".config/microsoft-edge",
        win_reg_subkey: r"Microsoft\Edge\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "chromium",
        name: "Chromium",
        family: BrowserFamily::Chromium,
        mac_support_rel: "Chromium",
        linux_rel: ".config/chromium",
        win_reg_subkey: r"Chromium\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "vivaldi",
        name: "Vivaldi",
        family: BrowserFamily::Chromium,
        mac_support_rel: "Vivaldi",
        linux_rel: ".config/vivaldi",
        win_reg_subkey: r"Vivaldi\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "firefox",
        name: "Firefox",
        family: BrowserFamily::Mozilla,
        mac_support_rel: "Mozilla",
        linux_rel: ".mozilla",
        win_reg_subkey: r"Mozilla\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "zen",
        name: "Zen Browser",
        family: BrowserFamily::Mozilla,
        mac_support_rel: "Zen",
        linux_rel: ".zen",
        win_reg_subkey: r"Zen\NativeMessagingHosts",
    },
    BrowserTarget {
        id: "librewolf",
        name: "LibreWolf",
        family: BrowserFamily::Mozilla,
        mac_support_rel: "LibreWolf",
        linux_rel: ".librewolf",
        win_reg_subkey: r"LibreWolf\NativeMessagingHosts",
    },
];

#[cfg(target_os = "linux")]
const LINUX_FLATPAK_BROWSERS: &[BrowserTarget] = &[
    BrowserTarget {
        id: "chrome_flatpak",
        name: "Google Chrome (Flatpak)",
        family: BrowserFamily::Chromium,
        mac_support_rel: "",
        linux_rel: ".var/app/com.google.Chrome/config/google-chrome",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "chromium_flatpak",
        name: "Chromium (Flatpak)",
        family: BrowserFamily::Chromium,
        mac_support_rel: "",
        linux_rel: ".var/app/org.chromium.Chromium/config/chromium",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "brave_flatpak",
        name: "Brave (Flatpak)",
        family: BrowserFamily::Chromium,
        mac_support_rel: "",
        linux_rel: ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "edge_flatpak",
        name: "Microsoft Edge (Flatpak)",
        family: BrowserFamily::Chromium,
        mac_support_rel: "",
        linux_rel: ".var/app/com.microsoft.Edge/config/microsoft-edge",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "vivaldi_flatpak",
        name: "Vivaldi (Flatpak)",
        family: BrowserFamily::Chromium,
        mac_support_rel: "",
        linux_rel: ".var/app/com.vivaldi.Vivaldi/config/vivaldi",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "firefox_flatpak",
        name: "Firefox (Flatpak)",
        family: BrowserFamily::Mozilla,
        mac_support_rel: "",
        linux_rel: ".var/app/org.mozilla.firefox/.mozilla",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "zen_flatpak",
        name: "Zen Browser (Flatpak)",
        family: BrowserFamily::Mozilla,
        mac_support_rel: "",
        linux_rel: ".var/app/app.zen_browser.zen/.zen",
        win_reg_subkey: "",
    },
    BrowserTarget {
        id: "librewolf_flatpak",
        name: "LibreWolf (Flatpak)",
        family: BrowserFamily::Mozilla,
        mac_support_rel: "",
        linux_rel: ".var/app/io.gitlab.librewolf-community/.librewolf",
        win_reg_subkey: "",
    },
];

fn active_browser_targets() -> Vec<&'static BrowserTarget> {
    let mut out: Vec<&'static BrowserTarget> = SUPPORTED_BROWSERS.iter().collect();
    #[cfg(target_os = "linux")]
    out.extend(LINUX_FLATPAK_BROWSERS.iter());
    out
}

/// Detection & installation status of one desktop browser.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedBrowser {
    /// Stable browser id (`chrome`, `arc`, `brave`, `edge`, `chromium`, `firefox`, `zen`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// `"chromium"` or `"mozilla"`.
    pub family: BrowserFamily,
    /// True if the browser's profile/config root exists on disk.
    pub detected: bool,
    /// True if Flash's Native Messaging host manifest is currently installed for this browser.
    pub installed: bool,
}

/// Result of installing Native Messaging host manifests.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    /// Browser IDs whose manifests were written successfully.
    pub installed: Vec<String>,
    /// Browser IDs that could not be installed with short non-sensitive reasons.
    pub failed: Vec<InstallFailure>,
    /// File name of the written launcher script (never leaks full user paths in logs).
    pub launcher_name: String,
}

/// One browser install failure entry.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallFailure {
    /// Browser ID.
    pub browser: String,
    /// Short reason.
    pub reason: String,
}

/// Options controlling host manifest installation.
#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// Explicit list of browser IDs to install (empty = all detected browsers).
    pub browsers: Vec<String>,
    /// Optional extra Chromium extension IDs (32 lowercase a-p chars or `chrome-extension://...`).
    pub chromium_extension_ids: Vec<String>,
    /// Optional explicit path to the `flash` CLI executable.
    pub flash_bin_path: Option<PathBuf>,
    /// Whether to invoke `reg.exe` on Windows (set `false` in hermetic tests).
    pub register_windows_registry: bool,
}

/// Returns the path of the OS launcher script inside `<data_dir>/browser/`.
#[must_use]
pub fn launcher_path(data_dir: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "flash-browser-host.cmd"
    } else {
        "flash-browser-host.sh"
    };
    data_dir.join("browser").join(name)
}

/// Returns `true` when the Flash browser host launcher script has been installed into `data_dir`.
#[must_use]
pub fn has_installed_launcher(data_dir: &Path) -> bool {
    launcher_path(data_dir).is_file()
}

fn browser_root_dir(home_dir: &Path, target: &BrowserTarget) -> PathBuf {
    if cfg!(target_os = "macos") {
        home_dir
            .join("Library")
            .join("Application Support")
            .join(target.mac_support_rel)
    } else if cfg!(windows) {
        // On Windows, per-user browser profiles live under `%LOCALAPPDATA%` / `%APPDATA%`,
        // but we also check `home_dir/AppData/Local` and `home_dir/AppData/Roaming` for hermeticity.
        match target.id {
            "chrome" => home_dir
                .join("AppData")
                .join("Local")
                .join("Google")
                .join("Chrome"),
            "arc" => home_dir
                .join("AppData")
                .join("Local")
                .join("Packages")
                .join("TheBrowserCompany.Arc"),
            "brave" => home_dir
                .join("AppData")
                .join("Local")
                .join("BraveSoftware")
                .join("Brave-Browser"),
            "edge" => home_dir
                .join("AppData")
                .join("Local")
                .join("Microsoft")
                .join("Edge"),
            "chromium" => home_dir.join("AppData").join("Local").join("Chromium"),
            "firefox" => home_dir.join("AppData").join("Roaming").join("Mozilla"),
            "zen" => home_dir.join("AppData").join("Roaming").join("zen"),
            _ => home_dir.join(target.id),
        }
    } else {
        home_dir.join(target.linux_rel)
    }
}

/// Computes the manifest file path for `target`.
#[must_use]
pub fn manifest_path(data_dir: &Path, home_dir: &Path, target: &BrowserTarget) -> PathBuf {
    let file_name = format!("{NATIVE_HOST_ID}.json");
    if cfg!(windows) {
        let family = match target.family {
            BrowserFamily::Chromium => "chromium",
            BrowserFamily::Mozilla => "mozilla",
        };
        data_dir
            .join("browser")
            .join("manifests")
            .join(family)
            .join(target.id)
            .join(file_name)
    } else if cfg!(target_os = "macos") {
        browser_root_dir(home_dir, target)
            .join("NativeMessagingHosts")
            .join(file_name)
    } else {
        let dir_name = match target.family {
            BrowserFamily::Chromium => "NativeMessagingHosts",
            BrowserFamily::Mozilla => "native-messaging-hosts",
        };
        browser_root_dir(home_dir, target)
            .join(dir_name)
            .join(file_name)
    }
}

/// Detects installed desktop browsers and whether Flash's Native Messaging host is installed.
#[must_use]
pub fn detect_browsers(data_dir: &Path, home_dir: Option<&Path>) -> Vec<DetectedBrowser> {
    let Some(home) = home_dir else {
        return Vec::new();
    };
    active_browser_targets()
        .into_iter()
        .map(|target| {
            let root = browser_root_dir(home, target);
            let mpath = manifest_path(data_dir, home, target);
            let installed = mpath.is_file();
            let detected = root.is_dir() || installed;
            DetectedBrowser {
                id: target.id.to_owned(),
                name: target.name.to_owned(),
                family: target.family,
                detected,
                installed,
            }
        })
        .collect()
}

/// Resolves the `flash` CLI binary path from explicit override, sibling of `box_helper`,
/// or current executable's bundle `Contents/Helpers/flash` / `helpers/flash.exe`.
#[must_use]
pub fn resolve_flash_cli_binary(
    explicit: Option<&Path>,
    box_helper: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = explicit
        && !path.as_os_str().is_empty()
    {
        return Some(path.to_path_buf());
    }
    let bin_name = if cfg!(windows) { "flash.exe" } else { "flash" };
    if let Some(box_path) = box_helper
        && let Some(parent) = box_path.parent()
    {
        let sibling = parent.join(bin_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let direct = dir.join(bin_name);
        if direct.is_file() {
            return Some(direct);
        }
        // macOS app bundle: Flash.app/Contents/MacOS/Flash -> ../Helpers/flash
        if let Some(contents) = dir.parent() {
            let mac_helper = contents.join("Helpers").join(bin_name);
            if mac_helper.is_file() {
                return Some(mac_helper);
            }
            // Linux package layout: /usr/bin/flash-linux -> /usr/lib/flash/flash
            let linux_helper = contents.join("lib").join("flash").join(bin_name);
            if linux_helper.is_file() {
                return Some(linux_helper);
            }
        }
        // Windows MSIX layout: helpers\flash.exe
        let win_helper = dir.join("helpers").join(bin_name);
        if win_helper.is_file() {
            return Some(win_helper);
        }
    }
    None
}

/// Escapes a path for POSIX single-quoted strings (`'` -> `'\''`) with zero shell interpolation.
fn shell_single_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Builds the launcher script content for Unix or Windows with zero shell-interpolation hazards.
pub fn build_launcher_script(flash_bin: &Path, data_dir: &Path) -> Result<String, String> {
    let bin_str = flash_bin.to_string_lossy();
    let dir_str = data_dir.to_string_lossy();
    if bin_str.chars().any(char::is_control) || dir_str.chars().any(char::is_control) {
        return Err("path contains control characters".to_owned());
    }
    if cfg!(windows) {
        if bin_str.contains('"') || dir_str.contains('"') {
            return Err("Windows path contains quote character".to_owned());
        }
        Ok(format!(
            "@echo off\r\n\"{bin_str}\" browser-host --data-dir \"{dir_str}\" %*\r\n"
        ))
    } else {
        let q_bin = shell_single_quote(&bin_str);
        let q_dir = shell_single_quote(&dir_str);
        Ok(format!(
            "#!/bin/sh\nexec {q_bin} browser-host --data-dir {q_dir} \"$@\"\n"
        ))
    }
}

/// Builds the Native Messaging host manifest JSON for a browser family.
#[must_use]
pub fn build_manifest_json(
    family: BrowserFamily,
    launcher: &Path,
    extra_chromium_ids: &[String],
) -> String {
    let path_str = launcher.to_string_lossy().into_owned();
    let value = match family {
        BrowserFamily::Chromium => {
            let mut origins: Vec<String> = Vec::new();
            for raw in extra_chromium_ids {
                if let Some(origin) = normalize_chromium_origin(raw)
                    && !origins.contains(&origin)
                {
                    origins.push(origin);
                }
            }
            let default_origin = format!("chrome-extension://{DEFAULT_CHROMIUM_EXTENSION_ID}/");
            if !origins.contains(&default_origin) {
                origins.push(default_origin);
            }
            serde_json::json!({
                "name": NATIVE_HOST_ID,
                "description": "Flash Browser Extension Native Messaging Host",
                "path": path_str,
                "type": "stdio",
                "allowed_origins": origins,
            })
        }
        BrowserFamily::Mozilla => {
            serde_json::json!({
                "name": NATIVE_HOST_ID,
                "description": "Flash Browser Extension Native Messaging Host",
                "path": path_str,
                "type": "stdio",
                "allowed_extensions": [FIREFOX_EXTENSION_ID],
            })
        }
    };
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

fn normalize_chromium_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let id = trimmed
        .strip_prefix("chrome-extension://")
        .unwrap_or(trimmed)
        .trim_end_matches('/');
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return None;
    }
    Some(format!("chrome-extension://{id}/"))
}

fn write_file_atomic(path: &Path, bytes: &[u8], executable: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "cannot create manifest directory".to_owned())?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|_| "cannot write temporary file".to_owned())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = executable;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("cannot replace target file".to_owned());
    }
    Ok(())
}

/// Installs the launcher script and Native Messaging host manifests for selected or detected browsers.
pub fn install_host(
    data_dir: &Path,
    home_dir: Option<&Path>,
    box_helper: Option<&Path>,
    options: &InstallOptions,
) -> Result<InstallReport, String> {
    let Some(home) = home_dir else {
        return Err("home directory unavailable".to_owned());
    };
    let flash_bin = resolve_flash_cli_binary(options.flash_bin_path.as_deref(), box_helper)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                PathBuf::from("flash.exe")
            } else {
                PathBuf::from("flash")
            }
        });
    let launcher = launcher_path(data_dir);
    let script = build_launcher_script(&flash_bin, data_dir)?;
    write_file_atomic(&launcher, script.as_bytes(), true)?;

    let detected = detect_browsers(data_dir, Some(home));
    let all_targets = active_browser_targets();
    let requested: Vec<&BrowserTarget> = if options.browsers.is_empty() {
        all_targets
            .into_iter()
            .filter(|t| detected.iter().any(|d| d.id == t.id && d.detected))
            .collect()
    } else {
        options
            .browsers
            .iter()
            .filter_map(|id| {
                all_targets
                    .iter()
                    .copied()
                    .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
            })
            .collect()
    };

    let mut installed = Vec::new();
    let mut failed = Vec::new();

    for target in requested {
        let mpath = manifest_path(data_dir, home, target);
        let content =
            build_manifest_json(target.family, &launcher, &options.chromium_extension_ids);
        match write_file_atomic(&mpath, content.as_bytes(), false) {
            Ok(()) => {
                #[cfg(windows)]
                if options.register_windows_registry
                    && let Err(reason) = register_windows_hkcu(target, &mpath)
                {
                    failed.push(InstallFailure {
                        browser: target.id.to_owned(),
                        reason,
                    });
                    continue;
                }
                installed.push(target.id.to_owned());
            }
            Err(reason) => {
                failed.push(InstallFailure {
                    browser: target.id.to_owned(),
                    reason,
                });
            }
        }
    }

    let launcher_name = launcher
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(InstallReport {
        installed,
        failed,
        launcher_name,
    })
}

/// Removes installed Native Messaging host manifests for selected (or all) browsers.
#[must_use]
pub fn uninstall_host(
    data_dir: &Path,
    home_dir: Option<&Path>,
    browsers: &[String],
    unregister_windows_registry: bool,
) -> Vec<String> {
    let Some(home) = home_dir else {
        return Vec::new();
    };
    let all_targets = active_browser_targets();
    let targets: Vec<&BrowserTarget> = if browsers.is_empty() {
        all_targets
    } else {
        browsers
            .iter()
            .filter_map(|id| {
                all_targets
                    .iter()
                    .copied()
                    .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
            })
            .collect()
    };
    let mut removed = Vec::new();
    for target in targets {
        let mpath = manifest_path(data_dir, home, target);
        if mpath.is_file() && fs::remove_file(&mpath).is_ok() {
            removed.push(target.id.to_owned());
        }
        #[cfg(windows)]
        if unregister_windows_registry {
            let _ = unregister_windows_hkcu(target);
        }
    }
    #[cfg(not(windows))]
    let _ = unregister_windows_registry;

    // If no manifests remain anywhere, also clean up the launcher script so auto-start stays off.
    let any_left = detect_browsers(data_dir, Some(home))
        .into_iter()
        .any(|b| b.installed);
    if !any_left {
        let _ = fs::remove_file(launcher_path(data_dir));
    }
    removed
}

#[cfg(windows)]
fn register_windows_hkcu(target: &BrowserTarget, manifest: &Path) -> Result<(), String> {
    let key = format!(r"HKCU\Software\{}\{NATIVE_HOST_ID}", target.win_reg_subkey);
    let val = manifest.to_string_lossy().into_owned();
    let status = std::process::Command::new("reg.exe")
        .args(["add", &key, "/ve", "/t", "REG_SZ", "/d", &val, "/f"])
        .status()
        .map_err(|_| "reg.exe failed to run".to_owned())?;
    if status.success() {
        Ok(())
    } else {
        Err("reg.exe returned non-zero status".to_owned())
    }
}

#[cfg(windows)]
fn unregister_windows_hkcu(target: &BrowserTarget) -> Result<(), String> {
    let key = format!(r"HKCU\Software\{}\{NATIVE_HOST_ID}", target.win_reg_subkey);
    let status = std::process::Command::new("reg.exe")
        .args(["delete", &key, "/f"])
        .status()
        .map_err(|_| "reg.exe failed to run".to_owned())?;
    if status.success() {
        Ok(())
    } else {
        Err("reg.exe delete returned non-zero status".to_owned())
    }
}
