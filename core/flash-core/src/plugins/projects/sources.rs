//! Static editor source tables for macOS and Windows.
//!
//! Both tables are compiled on every OS so unit tests can verify both. The Windows table ships
//! empty until Windows app records carry an executable path in `reveal_path`.

/// Editor family determining how a source's state file is read and opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceFamily {
    /// VS Code, VS Code Insiders, Cursor, Windsurf / Devin.
    VsCode,
    /// Zed and Zed Preview.
    Zed {
        /// Database channel subfolder under `Zed/db/` (`0-stable` or `0-preview`).
        channel: &'static str,
    },
    /// `JetBrains` `IntelliJ` Platform IDEs.
    JetBrains {
        /// File name under `options/` (`recentProjects.xml` or `recentSolutions.xml`).
        recent_file: &'static str,
    },
    /// Xcode (recent paths supplied by the Mac app).
    Xcode,
}

/// How the app launches a project in its editor (`OPEN_IN_APP` mode prefix).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpenMode {
    /// Open paths as documents (`NSWorkspace.open(_:withApplicationAt:...)` on macOS).
    Documents,
    /// Launch with paths as command-line arguments (`open -na ... --args` on macOS).
    Arguments,
}

impl OpenMode {
    /// Wire string used in `Action::OpenInApp`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            OpenMode::Documents => "documents",
            OpenMode::Arguments => "arguments",
        }
    }
}

impl SourceFamily {
    /// Open mode for this editor family.
    #[must_use]
    pub const fn open_mode(self) -> OpenMode {
        match self {
            SourceFamily::VsCode | SourceFamily::Zed { .. } | SourceFamily::Xcode => {
                OpenMode::Documents
            }
            SourceFamily::JetBrains { .. } => OpenMode::Arguments,
        }
    }
}

/// One supported editor source entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceSpec {
    /// Stable table index used in privacy-safe logs.
    pub index: usize,
    /// Application identifier matched against `AppRecord.stable_id`.
    pub app_id: &'static str,
    /// Editor family.
    pub family: SourceFamily,
}

/// macOS bundle identifier for Obsidian.
pub const MACOS_OBSIDIAN_APP_ID: &str = "md.obsidian";

/// Linux `.desktop` identifiers for Obsidian.
#[cfg(target_os = "linux")]
pub const LINUX_OBSIDIAN_APP_IDS: &[&str] = &["obsidian.desktop", "md.obsidian.Obsidian.desktop"];

/// Supported editor sources on macOS, in merge tie-break order.
pub const MACOS_SOURCES: &[SourceSpec] = &[
    SourceSpec {
        index: 0,
        app_id: "com.microsoft.VSCode",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 1,
        app_id: "com.microsoft.VSCodeInsiders",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 2,
        app_id: "com.todesktop.230313mzl4w4u92",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 3,
        app_id: "com.exafunction.windsurf",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 4,
        app_id: "com.exafunction.windsurfNext",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 5,
        app_id: "dev.zed.Zed",
        family: SourceFamily::Zed {
            channel: "0-stable",
        },
    },
    SourceSpec {
        index: 6,
        app_id: "dev.zed.Zed-Preview",
        family: SourceFamily::Zed {
            channel: "0-preview",
        },
    },
    SourceSpec {
        index: 7,
        app_id: "com.jetbrains.intellij",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 8,
        app_id: "com.jetbrains.intellij.ce",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 9,
        app_id: "com.jetbrains.intellij-EAP",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 10,
        app_id: "com.jetbrains.pycharm",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 11,
        app_id: "com.jetbrains.pycharm.ce",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 12,
        app_id: "com.jetbrains.WebStorm",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 13,
        app_id: "com.jetbrains.goland",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 14,
        app_id: "com.jetbrains.CLion",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 15,
        app_id: "com.jetbrains.CLion-EAP",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 16,
        app_id: "com.jetbrains.rider",
        family: SourceFamily::JetBrains {
            recent_file: "recentSolutions.xml",
        },
    },
    SourceSpec {
        index: 17,
        app_id: "com.jetbrains.rustrover",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 18,
        app_id: "com.jetbrains.PhpStorm",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 19,
        app_id: "com.jetbrains.rubymine",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 20,
        app_id: "com.jetbrains.datagrip",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 21,
        app_id: "com.apple.dt.Xcode",
        family: SourceFamily::Xcode,
    },
];

/// Supported editor sources on Linux (XDG `.desktop` identifiers).
pub const LINUX_SOURCES: &[SourceSpec] = &[
    SourceSpec {
        index: 0,
        app_id: "code.desktop",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 1,
        app_id: "visual-studio-code.desktop",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 2,
        app_id: "codium.desktop",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 3,
        app_id: "vscodium.desktop",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 4,
        app_id: "cursor.desktop",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 5,
        app_id: "windsurf.desktop",
        family: SourceFamily::VsCode,
    },
    SourceSpec {
        index: 6,
        app_id: "dev.zed.Zed.desktop",
        family: SourceFamily::Zed {
            channel: "0-stable",
        },
    },
    SourceSpec {
        index: 7,
        app_id: "jetbrains-idea.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 8,
        app_id: "jetbrains-pycharm.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 9,
        app_id: "jetbrains-webstorm.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 10,
        app_id: "jetbrains-clion.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 11,
        app_id: "jetbrains-rustrover.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 12,
        app_id: "jetbrains-goland.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 13,
        app_id: "jetbrains-rider.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentSolutions.xml",
        },
    },
    SourceSpec {
        index: 14,
        app_id: "jetbrains-phpstorm.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 15,
        app_id: "jetbrains-rubymine.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
    SourceSpec {
        index: 16,
        app_id: "jetbrains-datagrip.desktop",
        family: SourceFamily::JetBrains {
            recent_file: "recentProjects.xml",
        },
    },
];

/// Supported editor sources on Windows (empty until Windows app records supply executable paths).
pub const WINDOWS_SOURCES: &[SourceSpec] = &[];

/// The active source table for the target OS.
#[cfg(target_os = "macos")]
pub const ACTIVE_SOURCES: &[SourceSpec] = MACOS_SOURCES;

/// The active source table for the target OS.
#[cfg(target_os = "linux")]
pub const ACTIVE_SOURCES: &[SourceSpec] = LINUX_SOURCES;

/// The active source table for the target OS.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub const ACTIVE_SOURCES: &[SourceSpec] = WINDOWS_SOURCES;

/// Looks up a source specification by app identifier in `table`.
#[must_use]
pub fn find_source(table: &[SourceSpec], app_id: &str) -> Option<SourceSpec> {
    if app_id.contains(':') {
        return None;
    }
    table.iter().copied().find(|spec| spec.app_id == app_id)
}

#[cfg(test)]
mod tests {
    use super::{MACOS_SOURCES, SourceFamily, WINDOWS_SOURCES, find_source};

    #[test]
    fn the_windows_table_is_empty() {
        assert_eq!(WINDOWS_SOURCES.len(), 0);
    }

    #[test]
    fn jetbrains_apps_are_found_by_the_fixed_list() {
        let expected = [
            "com.jetbrains.intellij",
            "com.jetbrains.intellij.ce",
            "com.jetbrains.intellij-EAP",
            "com.jetbrains.pycharm",
            "com.jetbrains.pycharm.ce",
            "com.jetbrains.WebStorm",
            "com.jetbrains.goland",
            "com.jetbrains.CLion",
            "com.jetbrains.CLion-EAP",
            "com.jetbrains.rider",
            "com.jetbrains.rustrover",
            "com.jetbrains.PhpStorm",
            "com.jetbrains.rubymine",
            "com.jetbrains.datagrip",
        ];
        for id in expected {
            let spec = find_source(MACOS_SOURCES, id).expect(id);
            assert!(
                matches!(spec.family, SourceFamily::JetBrains { .. }),
                "{id}"
            );
        }
        assert!(find_source(MACOS_SOURCES, "com.jetbrains.toolbox").is_none());
        assert!(find_source(MACOS_SOURCES, "com.jetbrains.gateway").is_none());
        assert!(find_source(MACOS_SOURCES, "com.jetbrains.unknown").is_none());
    }

    #[test]
    fn an_app_id_with_a_colon_is_skipped() {
        assert!(find_source(MACOS_SOURCES, "com.microsoft.VSCode:extra").is_none());
    }

    #[test]
    fn table_indices_are_sequential() {
        for (i, spec) in MACOS_SOURCES.iter().enumerate() {
            assert_eq!(spec.index, i);
            assert!(!spec.app_id.contains(':'));
        }
    }
}
