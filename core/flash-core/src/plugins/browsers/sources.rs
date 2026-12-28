//! Supported browser source tables for macOS and Windows.
//!
//! Both tables are compiled on every OS so cross-OS tests verify invariants across both.

use std::path::{Path, PathBuf};

/// Storage engine family for a browser source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserFamily {
    /// Chromium-based browsers (`History` SQLite, `Bookmarks` JSON, `Local State` JSON).
    Chromium,
    /// Gecko-based browsers (`profiles.ini`, `places.sqlite`).
    Firefox,
    /// Apple Safari (`History.db` SQLite; bookmarks supplied by the macOS app).
    Safari,
}

/// Root directory kind under which a browser stores its user data folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseDir {
    /// macOS `~/Library/Application Support`.
    MacAppSupport,
    /// macOS `~/Library` (used by `Safari`).
    MacLibrary,
    /// Windows `%LOCALAPPDATA%` (or `<home>\AppData\Local` under fallback/test override).
    WinLocalAppData,
    /// Windows `%APPDATA%` (or `<home>\AppData\Roaming` under fallback/test override).
    WinRoamingAppData,
    /// Linux `$XDG_CONFIG_HOME` (or `<home>/.config` under fallback/test override).
    LinuxConfig,
    /// Linux `<home>` (used by `~/.mozilla`, `~/.zen`, `~/.librewolf`, and Flatpak `~/.var/app`).
    LinuxHome,
}

/// Static description of one supported browser source.
#[derive(Debug, Clone, Copy)]
pub struct BrowserSource {
    /// Stable Flash source identifier (used in item keys and timing logs).
    pub id: &'static str,
    /// Display name shown in row subtitles and matched as a search key.
    pub name: &'static str,
    /// Storage family.
    pub family: BrowserFamily,
    /// Base directory kind.
    pub base_dir: BaseDir,
    /// Relative path segments under `base_dir` to the browser's user data folder.
    pub rel_segments: &'static [&'static str],
    /// App identifier used to locate the browser in the installed apps view when opening a row.
    /// Empty when no verified app id is available (rows fall back to the default browser).
    pub app_id: &'static str,
}

/// macOS browser sources.
pub const MAC_SOURCES: &[BrowserSource] = &[
    BrowserSource {
        id: "chrome",
        name: "Chrome",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Google", "Chrome"],
        app_id: "com.google.Chrome",
    },
    BrowserSource {
        id: "chrome_beta",
        name: "Chrome Beta",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Google", "Chrome Beta"],
        app_id: "com.google.Chrome.beta",
    },
    BrowserSource {
        id: "chromium",
        name: "Chromium",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Chromium"],
        app_id: "org.chromium.Chromium",
    },
    BrowserSource {
        id: "edge",
        name: "Edge",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Microsoft Edge"],
        app_id: "com.microsoft.edgemac",
    },
    BrowserSource {
        id: "brave",
        name: "Brave",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["BraveSoftware", "Brave-Browser"],
        app_id: "com.brave.Browser",
    },
    BrowserSource {
        id: "vivaldi",
        name: "Vivaldi",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Vivaldi"],
        app_id: "com.vivaldi.Vivaldi",
    },
    BrowserSource {
        id: "arc",
        name: "Arc",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Arc", "User Data"],
        app_id: "company.thebrowser.Browser",
    },
    BrowserSource {
        id: "firefox",
        name: "Firefox",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["Firefox"],
        app_id: "org.mozilla.firefox",
    },
    BrowserSource {
        id: "zen",
        name: "Zen",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::MacAppSupport,
        rel_segments: &["zen"],
        app_id: "app.zen-browser.zen",
    },
    BrowserSource {
        id: "safari",
        name: "Safari",
        family: BrowserFamily::Safari,
        base_dir: BaseDir::MacLibrary,
        rel_segments: &["Safari"],
        app_id: "com.apple.Safari",
    },
];

/// Windows browser sources.
pub const WINDOWS_SOURCES: &[BrowserSource] = &[
    BrowserSource {
        id: "chrome",
        name: "Chrome",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::WinLocalAppData,
        rel_segments: &["Google", "Chrome", "User Data"],
        app_id: "",
    },
    BrowserSource {
        id: "chrome_beta",
        name: "Chrome Beta",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::WinLocalAppData,
        rel_segments: &["Google", "Chrome Beta", "User Data"],
        app_id: "",
    },
    BrowserSource {
        id: "chrome_canary",
        name: "Chrome Canary",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::WinLocalAppData,
        rel_segments: &["Google", "Chrome SxS", "User Data"],
        app_id: "",
    },
    BrowserSource {
        id: "chromium",
        name: "Chromium",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::WinLocalAppData,
        rel_segments: &["Chromium", "User Data"],
        app_id: "",
    },
    BrowserSource {
        id: "firefox",
        name: "Firefox",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::WinRoamingAppData,
        rel_segments: &["Mozilla", "Firefox"],
        app_id: "",
    },
];

/// Linux browser sources (native and Flatpak profiles).
pub const LINUX_SOURCES: &[BrowserSource] = &[
    BrowserSource {
        id: "chrome",
        name: "Chrome",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxConfig,
        rel_segments: &["google-chrome"],
        app_id: "google-chrome.desktop",
    },
    BrowserSource {
        id: "chrome_beta",
        name: "Chrome Beta",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxConfig,
        rel_segments: &["google-chrome-beta"],
        app_id: "google-chrome-beta.desktop",
    },
    BrowserSource {
        id: "chromium",
        name: "Chromium",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxConfig,
        rel_segments: &["chromium"],
        app_id: "chromium.desktop",
    },
    BrowserSource {
        id: "brave",
        name: "Brave",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxConfig,
        rel_segments: &["BraveSoftware", "Brave-Browser"],
        app_id: "brave-browser.desktop",
    },
    BrowserSource {
        id: "edge",
        name: "Edge",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxConfig,
        rel_segments: &["microsoft-edge"],
        app_id: "microsoft-edge.desktop",
    },
    BrowserSource {
        id: "vivaldi",
        name: "Vivaldi",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxConfig,
        rel_segments: &["vivaldi"],
        app_id: "vivaldi-stable.desktop",
    },
    BrowserSource {
        id: "firefox",
        name: "Firefox",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".mozilla", "firefox"],
        app_id: "firefox.desktop",
    },
    BrowserSource {
        id: "zen",
        name: "Zen",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".zen"],
        app_id: "zen.desktop",
    },
    BrowserSource {
        id: "librewolf",
        name: "LibreWolf",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".librewolf"],
        app_id: "librewolf.desktop",
    },
    BrowserSource {
        id: "chrome_flatpak",
        name: "Chrome (Flatpak)",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[
            ".var",
            "app",
            "com.google.Chrome",
            "config",
            "google-chrome",
        ],
        app_id: "com.google.Chrome.desktop",
    },
    BrowserSource {
        id: "chromium_flatpak",
        name: "Chromium (Flatpak)",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".var", "app", "org.chromium.Chromium", "config", "chromium"],
        app_id: "org.chromium.Chromium.desktop",
    },
    BrowserSource {
        id: "brave_flatpak",
        name: "Brave (Flatpak)",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[
            ".var",
            "app",
            "com.brave.Browser",
            "config",
            "BraveSoftware",
            "Brave-Browser",
        ],
        app_id: "com.brave.Browser.desktop",
    },
    BrowserSource {
        id: "edge_flatpak",
        name: "Edge (Flatpak)",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[
            ".var",
            "app",
            "com.microsoft.Edge",
            "config",
            "microsoft-edge",
        ],
        app_id: "com.microsoft.Edge.desktop",
    },
    BrowserSource {
        id: "vivaldi_flatpak",
        name: "Vivaldi (Flatpak)",
        family: BrowserFamily::Chromium,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".var", "app", "com.vivaldi.Vivaldi", "config", "vivaldi"],
        app_id: "com.vivaldi.Vivaldi.desktop",
    },
    BrowserSource {
        id: "firefox_flatpak",
        name: "Firefox (Flatpak)",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".var", "app", "org.mozilla.firefox", ".mozilla", "firefox"],
        app_id: "org.mozilla.firefox.desktop",
    },
    BrowserSource {
        id: "zen_flatpak",
        name: "Zen (Flatpak)",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".var", "app", "app.zen_browser.zen", ".zen"],
        app_id: "app.zen_browser.zen.desktop",
    },
    BrowserSource {
        id: "librewolf_flatpak",
        name: "LibreWolf (Flatpak)",
        family: BrowserFamily::Firefox,
        base_dir: BaseDir::LinuxHome,
        rel_segments: &[".var", "app", "io.gitlab.librewolf-community", ".librewolf"],
        app_id: "io.gitlab.librewolf-community.desktop",
    },
];

/// Browser sources active on the current OS.
#[cfg(target_os = "macos")]
pub const ACTIVE_SOURCES: &[BrowserSource] = MAC_SOURCES;

/// Browser sources active on the current OS.
#[cfg(target_os = "linux")]
pub const ACTIVE_SOURCES: &[BrowserSource] = LINUX_SOURCES;

/// Browser sources active on the current OS.
#[cfg(all(not(target_os = "macos"), not(target_os = "linux")))]
pub const ACTIVE_SOURCES: &[BrowserSource] = WINDOWS_SOURCES;

/// Resolves the data folder for `source` given the effective home directory.
///
/// When `is_override` is true (test `home_dir` or integration-home hook), OS environment
/// overrides (`LOCALAPPDATA`, `APPDATA`, `XDG_CONFIG_HOME`) are bypassed so tests stay inside
/// `home`.
#[must_use]
pub fn resolve_data_dir(source: &BrowserSource, home: &Path, is_override: bool) -> PathBuf {
    let mut base = match source.base_dir {
        BaseDir::MacAppSupport => home.join("Library").join("Application Support"),
        BaseDir::MacLibrary => home.join("Library"),
        BaseDir::WinLocalAppData => {
            if is_override {
                home.join("AppData").join("Local")
            } else {
                std::env::var_os("LOCALAPPDATA")
                    .filter(|v| !v.is_empty())
                    .map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
            }
        }
        BaseDir::WinRoamingAppData => {
            if is_override {
                home.join("AppData").join("Roaming")
            } else {
                std::env::var_os("APPDATA")
                    .filter(|v| !v.is_empty())
                    .map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from)
            }
        }
        BaseDir::LinuxConfig => {
            if is_override {
                home.join(".config")
            } else {
                std::env::var_os("XDG_CONFIG_HOME")
                    .filter(|v| !v.is_empty())
                    .map_or_else(|| home.join(".config"), PathBuf::from)
            }
        }
        BaseDir::LinuxHome => home.to_path_buf(),
    };
    for seg in source.rel_segments {
        base.push(seg);
    }
    base
}

/// Finds a browser source in [`ACTIVE_SOURCES`] by its Flash source id.
#[must_use]
pub fn find_source(id: &str) -> Option<&'static BrowserSource> {
    ACTIVE_SOURCES.iter().find(|s| s.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_sources_resolve_native_and_flatpak_under_override_home() {
        let home = Path::new("/tmp/fake-home");
        for (id, expected) in [
            ("chrome", "/tmp/fake-home/.config/google-chrome"),
            ("chromium", "/tmp/fake-home/.config/chromium"),
            (
                "brave",
                "/tmp/fake-home/.config/BraveSoftware/Brave-Browser",
            ),
            ("edge", "/tmp/fake-home/.config/microsoft-edge"),
            ("vivaldi", "/tmp/fake-home/.config/vivaldi"),
            ("firefox", "/tmp/fake-home/.mozilla/firefox"),
            ("zen", "/tmp/fake-home/.zen"),
            ("librewolf", "/tmp/fake-home/.librewolf"),
            (
                "chrome_flatpak",
                "/tmp/fake-home/.var/app/com.google.Chrome/config/google-chrome",
            ),
            (
                "firefox_flatpak",
                "/tmp/fake-home/.var/app/org.mozilla.firefox/.mozilla/firefox",
            ),
            (
                "librewolf_flatpak",
                "/tmp/fake-home/.var/app/io.gitlab.librewolf-community/.librewolf",
            ),
        ] {
            let src = LINUX_SOURCES
                .iter()
                .find(|s| s.id == id)
                .expect("source present");
            assert_eq!(resolve_data_dir(src, home, true), PathBuf::from(expected));
        }
    }
}
