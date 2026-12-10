//! Frontmost-application registry and RAM-only kind holder.
//!
//! The app reports the frontmost application's OS identifier once per show and clears it on hide.
//! The core looks the identifier up once in the OS registry table and stores only the mapped
//! [`FrontAppKind`] in an atomic; the identifier bytes are never retained, logged, written to disk,
//! or included in errors.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::abi::MAX_APP_STRING_BYTES;
use crate::error::Error;

/// Broad family of a recognized frontmost application, used to gate app-aware commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrontAppFamily {
    /// OS file manager (Finder on macOS, File Explorer on Windows).
    FileManager,
    /// Web browser (Safari and Google Chrome on macOS).
    Browser,
}

/// What frontmost-application family a command requires in order to be listed by search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrontNeed {
    /// Listed regardless of which application is in front.
    Any,
    /// Listed only when the OS file manager is in front.
    FileManager,
    /// Listed only when a supported web browser is in front.
    Browser,
}

impl FrontNeed {
    /// Whether `kind` satisfies this command's front-app requirement.
    #[must_use]
    pub const fn matches(self, kind: FrontAppKind) -> bool {
        match self {
            FrontNeed::Any => true,
            FrontNeed::FileManager => matches!(kind.family(), Some(FrontAppFamily::FileManager)),
            FrontNeed::Browser => matches!(kind.family(), Some(FrontAppFamily::Browser)),
        }
    }

    /// The required family, or `None` for [`FrontNeed::Any`].
    #[must_use]
    pub const fn family(self) -> Option<FrontAppFamily> {
        match self {
            FrontNeed::Any => None,
            FrontNeed::FileManager => Some(FrontAppFamily::FileManager),
            FrontNeed::Browser => Some(FrontAppFamily::Browser),
        }
    }
}

/// Recognized frontmost application kind held in RAM.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrontAppKind {
    /// No recognized app is in front (or the panel is hidden).
    None = 0,
    /// macOS Finder.
    Finder = 1,
    /// Windows File Explorer.
    Explorer = 2,
    /// macOS Safari.
    Safari = 3,
    /// Chromium-based browser (Google Chrome on macOS; Chrome, Edge, Brave, Vivaldi on Windows).
    Chromium = 4,
    /// Mozilla Firefox on Windows.
    Firefox = 5,
}

impl FrontAppKind {
    /// Converts a stored atomic value back to a [`FrontAppKind`].
    #[must_use]
    const fn from_u32(value: u32) -> FrontAppKind {
        match value {
            1 => FrontAppKind::Finder,
            2 => FrontAppKind::Explorer,
            3 => FrontAppKind::Safari,
            4 => FrontAppKind::Chromium,
            5 => FrontAppKind::Firefox,
            _ => FrontAppKind::None,
        }
    }

    /// The family this kind belongs to, or `None` for [`FrontAppKind::None`].
    #[must_use]
    pub const fn family(self) -> Option<FrontAppFamily> {
        match self {
            FrontAppKind::None => None,
            FrontAppKind::Finder | FrontAppKind::Explorer => Some(FrontAppFamily::FileManager),
            FrontAppKind::Safari | FrontAppKind::Chromium | FrontAppKind::Firefox => {
                Some(FrontAppFamily::Browser)
            }
        }
    }

    /// Flash's own route constant sent in `Action::OpenAppObjects`; never an app name or id.
    #[must_use]
    pub const fn route(self) -> &'static str {
        match self {
            FrontAppKind::None => "",
            FrontAppKind::Finder => "finder",
            FrontAppKind::Explorer => "explorer",
            FrontAppKind::Safari => "safari",
            FrontAppKind::Chromium => "chromium",
            FrontAppKind::Firefox => "firefox",
        }
    }
}

/// One static registry row mapping an OS app identifier to a [`FrontAppKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RegistryRow {
    /// Bundle identifier on macOS; AUMID or executable file name on Windows.
    pub(crate) app_id: &'static str,
    /// Mapped kind.
    pub(crate) kind: FrontAppKind,
}

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS table is only read on macOS and by the registry tests"
    )
)]
pub(crate) const MAC_REGISTRY: [RegistryRow; 3] = [
    RegistryRow {
        app_id: "com.apple.finder",
        kind: FrontAppKind::Finder,
    },
    RegistryRow {
        app_id: "com.apple.Safari",
        kind: FrontAppKind::Safari,
    },
    RegistryRow {
        app_id: "com.google.Chrome",
        kind: FrontAppKind::Chromium,
    },
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows table is only read on Windows and by the registry tests"
    )
)]
pub(crate) const WINDOWS_REGISTRY: [RegistryRow; 6] = [
    RegistryRow {
        app_id: "explorer.exe",
        kind: FrontAppKind::Explorer,
    },
    RegistryRow {
        app_id: "chrome.exe",
        kind: FrontAppKind::Chromium,
    },
    RegistryRow {
        app_id: "msedge.exe",
        kind: FrontAppKind::Chromium,
    },
    RegistryRow {
        app_id: "brave.exe",
        kind: FrontAppKind::Chromium,
    },
    RegistryRow {
        app_id: "vivaldi.exe",
        kind: FrontAppKind::Chromium,
    },
    RegistryRow {
        app_id: "firefox.exe",
        kind: FrontAppKind::Firefox,
    },
];

#[cfg(not(target_os = "windows"))]
const ACTIVE_REGISTRY: &[RegistryRow] = &MAC_REGISTRY;
#[cfg(target_os = "windows")]
const ACTIVE_REGISTRY: &[RegistryRow] = &WINDOWS_REGISTRY;

/// Looks up `app_id` in `table` using ASCII case-insensitive comparison.
#[must_use]
pub(crate) fn lookup_in(table: &[RegistryRow], app_id: &str) -> FrontAppKind {
    if app_id.is_empty() {
        return FrontAppKind::None;
    }
    for row in table {
        if row.app_id.eq_ignore_ascii_case(app_id) {
            return row.kind;
        }
    }
    FrontAppKind::None
}

/// RAM-only holder for the mapped frontmost application kind.
#[derive(Debug, Default)]
pub struct FrontApp {
    kind: AtomicU32,
}

impl FrontApp {
    /// Creates a holder initialized to [`FrontAppKind::None`].
    #[must_use]
    pub const fn new() -> FrontApp {
        FrontApp {
            kind: AtomicU32::new(FrontAppKind::None as u32),
        }
    }

    /// Returns the currently held [`FrontAppKind`]. One relaxed atomic load; never allocates.
    #[must_use]
    pub fn get(&self) -> FrontAppKind {
        FrontAppKind::from_u32(self.kind.load(Ordering::Relaxed))
    }

    /// Validates `app_id`, maps it through this OS's registry, and stores only the resulting kind.
    /// An empty string clears to [`FrontAppKind::None`]. Invalid input leaves the held kind intact.
    ///
    /// # Errors
    /// Returns [`Error::InvalidArgument`] when `app_id` exceeds `MAX_APP_STRING_BYTES` or contains
    /// a NUL byte. The error never echoes `app_id`.
    pub fn set_id(&self, app_id: &str) -> Result<(), Error> {
        if app_id.len() > MAX_APP_STRING_BYTES || app_id.as_bytes().contains(&0) {
            return Err(Error::InvalidArgument {
                what: "front_app_id",
            });
        }
        let mapped = lookup_in(ACTIVE_REGISTRY, app_id);
        self.kind.store(mapped as u32, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{
        ACTIVE_REGISTRY, FrontApp, FrontAppFamily, FrontAppKind, MAC_REGISTRY, WINDOWS_REGISTRY,
        lookup_in,
    };
    use crate::abi::MAX_APP_STRING_BYTES;
    use crate::error::Error;

    #[test]
    fn every_registry_row_has_a_route_and_a_family() {
        for table in [&MAC_REGISTRY[..], &WINDOWS_REGISTRY[..]] {
            let mut seen = HashSet::new();
            for row in table {
                assert_ne!(row.kind, FrontAppKind::None);
                assert!(row.kind.family().is_some());
                assert_ne!(row.kind.route(), "");
                assert!(
                    seen.insert(row.app_id.to_ascii_lowercase()),
                    "duplicate id in registry table"
                );
            }
        }
    }

    #[test]
    fn ids_match_without_case() {
        assert_eq!(
            lookup_in(&MAC_REGISTRY, "COM.APPLE.FINDER"),
            FrontAppKind::Finder
        );
        assert_eq!(
            lookup_in(&MAC_REGISTRY, "Com.Apple.Finder"),
            FrontAppKind::Finder
        );
        assert_eq!(
            lookup_in(&MAC_REGISTRY, "com.apple.safari"),
            FrontAppKind::Safari
        );
        assert_eq!(
            lookup_in(&MAC_REGISTRY, "COM.GOOGLE.CHROME"),
            FrontAppKind::Chromium
        );
        assert_eq!(FrontAppKind::Safari.family(), Some(FrontAppFamily::Browser));
        assert_eq!(FrontAppKind::Safari.route(), "safari");
        assert_eq!(
            FrontAppKind::Chromium.family(),
            Some(FrontAppFamily::Browser)
        );
        assert_eq!(FrontAppKind::Chromium.route(), "chromium");
        assert_eq!(
            lookup_in(&WINDOWS_REGISTRY, "EXPLORER.EXE"),
            FrontAppKind::Explorer
        );
    }

    #[test]
    fn an_unknown_id_is_none() {
        assert_eq!(
            lookup_in(&MAC_REGISTRY, "com.apple.TextEdit"),
            FrontAppKind::None
        );
        assert_eq!(
            lookup_in(&WINDOWS_REGISTRY, "notepad.exe"),
            FrontAppKind::None
        );
    }

    #[test]
    fn the_empty_id_clears() {
        let holder = FrontApp::new();
        let known = ACTIVE_REGISTRY[0];
        holder.set_id(known.app_id).unwrap();
        assert_eq!(holder.get(), known.kind);
        holder.set_id("").unwrap();
        assert_eq!(holder.get(), FrontAppKind::None);
    }

    #[test]
    fn a_bad_id_keeps_the_held_kind() {
        let holder = FrontApp::new();
        let known = ACTIVE_REGISTRY[0];
        holder.set_id(known.app_id).unwrap();
        assert_eq!(holder.get(), known.kind);

        let too_long = "a".repeat(MAX_APP_STRING_BYTES + 1);
        assert!(matches!(
            holder.set_id(&too_long),
            Err(Error::InvalidArgument { .. })
        ));
        assert_eq!(holder.get(), known.kind);

        assert!(matches!(
            holder.set_id("com.apple.finder\0extra"),
            Err(Error::InvalidArgument { .. })
        ));
        assert_eq!(holder.get(), known.kind);
    }

    #[test]
    fn the_windows_table_names_explorer() {
        assert_eq!(
            lookup_in(&WINDOWS_REGISTRY, "explorer.exe"),
            FrontAppKind::Explorer
        );
        assert_eq!(
            FrontAppKind::Explorer.family(),
            Some(FrontAppFamily::FileManager)
        );
        assert_eq!(FrontAppKind::Explorer.route(), "explorer");
    }

    #[test]
    fn windows_browser_rows_have_a_route() {
        for (exe, expected_kind, expected_route) in [
            ("chrome.exe", FrontAppKind::Chromium, "chromium"),
            ("MSEDGE.EXE", FrontAppKind::Chromium, "chromium"),
            ("brave.exe", FrontAppKind::Chromium, "chromium"),
            ("vivaldi.exe", FrontAppKind::Chromium, "chromium"),
            ("firefox.exe", FrontAppKind::Firefox, "firefox"),
        ] {
            let kind = lookup_in(&WINDOWS_REGISTRY, exe);
            assert_eq!(kind, expected_kind, "{exe}");
            assert_eq!(kind.family(), Some(FrontAppFamily::Browser));
            assert_eq!(kind.route(), expected_route);
        }
        assert_eq!(FrontAppKind::from_u32(5), FrontAppKind::Firefox);
    }
}
