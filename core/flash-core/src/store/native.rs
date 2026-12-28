//! Built-in native integrations listed in the in-app Store.
//!
//! Each entry wraps an existing optional feature's boolean switch (`install = enable`). Its
//! description is quoted straight from that feature's settings schema so Settings and Store never
//! drift.

use crate::abi::StoreLineKind;
use crate::calendar::CALENDAR_SCHEMA;
use crate::image_text::TEXT_IN_IMAGES_SCHEMA;
use crate::lists_plugin::StoreDetailLine;
use crate::plugins::browsers::BROWSERS_SCHEMA;
use crate::plugins::obsidian::OBSIDIAN_SCHEMA;
use crate::plugins::packages::PACKAGES_SCHEMA;
use crate::plugins::passwords::{BITWARDEN_SCHEMA, ONEPASSWORD_SCHEMA};
use crate::plugins::personal::app_notes::APP_NOTES_SCHEMA;
use crate::plugins::personal::contacts::CONTACTS_SCHEMA;
use crate::plugins::personal::reminders::REMINDERS_SCHEMA;
use crate::plugins::projects::PROJECTS_SCHEMA;
use crate::settings::{SettingsSnapshot, Value};

/// Operating system filter for a native store entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeOs {
    Macos,
    Windows,
    Both,
}

impl NativeOs {
    /// Returns true when this entry applies to `os` (`"macos"`, `"windows"`, or `"linux"`).
    #[must_use]
    pub fn matches(self, os: &str) -> bool {
        match self {
            Self::Macos => os == "macos",
            Self::Windows => os == "windows",
            Self::Both => os == "macos" || os == "windows" || os == "linux",
        }
    }
}

/// Which feature opt-in bit on `CoreConfig` a native entry requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFeatureBit {
    Integrations,
    Packages,
    OnePassword,
    Bitwarden,
    Browsers,
    TextInImages,
    Contacts,
    Calendar,
    Reminders,
    AppNotes,
}

/// Flags describing which native feature bits the hosting app enabled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "compile-time feature availability table for built-in native integrations"
)]
pub struct NativeFeatures {
    pub integrations: bool,
    pub packages: bool,
    pub onepassword: bool,
    pub bitwarden: bool,
    pub browsers: bool,
    pub text_in_images: bool,
    pub contacts: bool,
    pub calendar: bool,
    pub reminders: bool,
    pub app_notes: bool,
}

impl NativeFeatures {
    /// Returns true if the hosting app opted into `bit`.
    #[must_use]
    pub const fn has(self, bit: NativeFeatureBit) -> bool {
        match bit {
            NativeFeatureBit::Integrations => self.integrations,
            NativeFeatureBit::Packages => self.packages,
            NativeFeatureBit::OnePassword => self.onepassword,
            NativeFeatureBit::Bitwarden => self.bitwarden,
            NativeFeatureBit::Browsers => self.browsers,
            NativeFeatureBit::TextInImages => self.text_in_images,
            NativeFeatureBit::Contacts => self.contacts,
            NativeFeatureBit::Calendar => self.calendar,
            NativeFeatureBit::Reminders => self.reminders,
            NativeFeatureBit::AppNotes => self.app_notes,
        }
    }
}

/// One native integration row in the Store.
#[derive(Debug, Clone, Copy)]
pub struct NativeEntry {
    /// Stable identifier (`native.<name>`), never colliding with `author/plugin` ids.
    pub id: &'static str,
    /// Display title.
    pub title: &'static str,
    /// Target OS filter.
    pub os: NativeOs,
    /// App opt-in bit required to list and toggle this entry.
    pub feature: NativeFeatureBit,
    /// Settings section name (e.g. `"translate"`).
    pub section: &'static str,
    /// Settings key name (e.g. `"enabled"`).
    pub key: &'static str,
    /// Full setting path (`"section.key"`).
    pub setting_path: &'static str,
    /// Settings page identifier opened by "Open Settings".
    pub settings_page: &'static str,
    /// One-line description, quoted from the feature's own schema.
    pub description: &'static str,
    /// Additional detail paragraphs shown in the Store detail view.
    pub paragraphs: &'static [&'static str],
    /// Local data read by this native integration.
    pub reads: &'static [&'static str],
    /// External tools or permissions needed.
    pub needs: &'static [&'static str],
    /// Whether this integration works completely offline.
    pub works_offline: bool,
}

impl NativeEntry {
    /// Returns true when the entry's switch is currently enabled in `settings`.
    #[must_use]
    pub fn is_installed(&self, settings: &SettingsSnapshot) -> bool {
        matches!(
            settings.section(self.section).and_then(|t| t.get(self.key)),
            Some(Value::Boolean(true))
        )
    }

    /// Icon key understood by the Mac and Windows apps (`storeicon:native.<name>`).
    #[must_use]
    pub fn icon_key(&self) -> String {
        format!("storeicon:{}", self.id)
    }

    /// Builds the typed detail lines for this native entry.
    #[must_use]
    pub fn detail_lines(&self) -> Vec<StoreDetailLine> {
        let mut lines = vec![
            StoreDetailLine {
                kind: StoreLineKind::Title,
                flags: 0,
                text: self.title.to_owned(),
            },
            StoreDetailLine {
                kind: StoreLineKind::Byline,
                flags: 0,
                text: "Built into Flash".to_owned(),
            },
            StoreDetailLine {
                kind: StoreLineKind::Paragraph,
                flags: 0,
                text: self.description.to_owned(),
            },
        ];
        for paragraph in self.paragraphs {
            lines.push(StoreDetailLine {
                kind: StoreLineKind::Paragraph,
                flags: 0,
                text: (*paragraph).to_owned(),
            });
        }
        if !self.reads.is_empty() {
            lines.push(StoreDetailLine {
                kind: StoreLineKind::Heading,
                flags: 0,
                text: "Reads".to_owned(),
            });
            for item in self.reads {
                lines.push(StoreDetailLine {
                    kind: StoreLineKind::Item,
                    flags: 0,
                    text: (*item).to_owned(),
                });
            }
        }
        if !self.needs.is_empty() {
            lines.push(StoreDetailLine {
                kind: StoreLineKind::Heading,
                flags: 0,
                text: "Needs".to_owned(),
            });
            for item in self.needs {
                lines.push(StoreDetailLine {
                    kind: StoreLineKind::Item,
                    flags: 0,
                    text: (*item).to_owned(),
                });
            }
        }
        if self.works_offline {
            lines.push(StoreDetailLine {
                kind: StoreLineKind::Note,
                flags: 0,
                text: "Works offline".to_owned(),
            });
        }
        lines
    }
}

/// Complete table of built-in native store entries.
pub static NATIVE_ENTRIES: &[NativeEntry] = &[
    NativeEntry {
        id: "native.projects",
        title: "Editor Projects",
        os: NativeOs::Both,
        feature: NativeFeatureBit::Integrations,
        section: "projects",
        key: "enabled",
        setting_path: "projects.enabled",
        settings_page: "integrations",
        description: PROJECTS_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Jump straight into recent workspaces from VS Code, Cursor, Zed, JetBrains IDEs, and Xcode.",
        ],
        reads: &["Recent project lists of installed code editors"],
        needs: &["One or more supported editors installed"],
        works_offline: true,
    },
    NativeEntry {
        id: "native.obsidian",
        title: "Obsidian",
        os: NativeOs::Both,
        feature: NativeFeatureBit::Integrations,
        section: "obsidian",
        key: "enabled",
        setting_path: "obsidian.enabled",
        settings_page: "integrations",
        description: OBSIDIAN_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search local Obsidian vaults, open daily notes, and create new markdown notes from the launcher.",
        ],
        reads: &["Local Obsidian vault folders and markdown notes"],
        needs: &["Obsidian installed with at least one local vault"],
        works_offline: true,
    },
    NativeEntry {
        id: "native.homebrew",
        title: "Homebrew",
        os: NativeOs::Macos,
        feature: NativeFeatureBit::Packages,
        section: "packages",
        key: "enabled",
        setting_path: "packages.enabled",
        settings_page: "integrations",
        description: PACKAGES_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search formulae and casks, inspect outdated packages, and install or upgrade from Flash.",
        ],
        reads: &["Installed Homebrew formulae and casks"],
        needs: &["Homebrew installed on this Mac"],
        works_offline: false,
    },
    NativeEntry {
        id: "native.winget",
        title: "winget",
        os: NativeOs::Windows,
        feature: NativeFeatureBit::Packages,
        section: "packages",
        key: "enabled",
        setting_path: "packages.enabled",
        settings_page: "integrations",
        description: PACKAGES_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search Windows Package Manager catalogs, check upgrades, and install packages from Flash.",
        ],
        reads: &["Installed winget packages"],
        needs: &["Windows Package Manager (winget) installed"],
        works_offline: false,
    },
    NativeEntry {
        id: "native.onepassword",
        title: "1Password",
        os: NativeOs::Both,
        feature: NativeFeatureBit::OnePassword,
        section: "onepassword",
        key: "enabled",
        setting_path: "onepassword.enabled",
        settings_page: "passwords",
        description: ONEPASSWORD_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search logins and copy passwords or one-time codes as concealed clipboard entries that clear automatically.",
        ],
        reads: &["Vault item metadata from the 1Password CLI"],
        needs: &["1Password app and command-line tool (op) with CLI integration enabled"],
        works_offline: false,
    },
    NativeEntry {
        id: "native.bitwarden",
        title: "Bitwarden",
        os: NativeOs::Both,
        feature: NativeFeatureBit::Bitwarden,
        section: "bitwarden",
        key: "enabled",
        setting_path: "bitwarden.enabled",
        settings_page: "passwords",
        description: BITWARDEN_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Unlock your Bitwarden vault in Flash, search logins, and copy concealed passwords or one-time codes.",
        ],
        reads: &["Vault item metadata from the Bitwarden CLI"],
        needs: &["Bitwarden CLI (bw), signed in once with bw login"],
        works_offline: false,
    },
    NativeEntry {
        id: "native.browsers",
        title: "Browsers",
        os: NativeOs::Both,
        feature: NativeFeatureBit::Browsers,
        section: "browsers",
        key: "enabled",
        setting_path: "browsers.enabled",
        settings_page: "integrations",
        description: BROWSERS_SCHEMA.settings[0].doc,
        paragraphs: &[if cfg!(target_os = "linux") {
            "Search recent history and bookmarks across Chrome, Chromium, Edge, Brave, Vivaldi, Arc, Firefox, and Zen without a browser extension."
        } else {
            "Search recent history and bookmarks across Chrome, Chromium, Edge, Brave, Vivaldi, Arc, Firefox, Zen, and Safari without a browser extension."
        }],
        reads: &["Reads your browsers' history and bookmark files"],
        needs: if cfg!(target_os = "macos") {
            &["Safari needs Full Disk Access"]
        } else {
            &[]
        },
        works_offline: true,
    },
    NativeEntry {
        id: "native.text_in_images",
        title: "Text in Images",
        os: NativeOs::Both,
        feature: NativeFeatureBit::TextInImages,
        section: "text_in_images",
        key: "enabled",
        setting_path: "text_in_images.enabled",
        settings_page: "clipboard",
        description: TEXT_IN_IMAGES_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Find copied images in Clipboard History and screenshots in Search Screenshots by the text inside them, and copy that text from any matching row.",
        ],
        reads: &["Copied images and screenshots"],
        needs: if cfg!(target_os = "macos") {
            &["Reads images on this Mac only; nothing is sent anywhere"]
        } else {
            &["Reads images on this device only; nothing is sent anywhere"]
        },
        works_offline: true,
    },
    NativeEntry {
        id: "native.contacts",
        title: "Contacts",
        os: NativeOs::Macos,
        feature: NativeFeatureBit::Contacts,
        section: "contacts",
        key: "enabled",
        setting_path: "contacts.enabled",
        settings_page: "integrations",
        description: CONTACTS_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search your Contacts by name, company, nickname, email address, or phone number, then copy or start an email, call, or FaceTime call.",
        ],
        reads: &["Reads names, email addresses and phone numbers while Search Contacts is open"],
        needs: &["Asks macOS for access to your contacts the first time you search them"],
        works_offline: true,
    },
    NativeEntry {
        id: "native.calendar",
        title: "Calendar",
        os: NativeOs::Both,
        feature: NativeFeatureBit::Calendar,
        section: "calendar",
        key: "enabled",
        setting_path: "calendar.enabled",
        settings_page: "calendar",
        description: CALENDAR_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Connect Google Calendar or iCloud directly in Flash without granting OS calendar permissions, see Up Next in the launcher and menu bar, and open the Day & Week Calendar window.",
        ],
        reads: &["Reads the calendars of the accounts you connect"],
        needs: &["Needs a Google or iCloud account"],
        works_offline: false,
    },
    NativeEntry {
        id: "native.reminders",
        title: "Reminders",
        os: NativeOs::Macos,
        feature: NativeFeatureBit::Reminders,
        section: "reminders",
        key: "enabled",
        setting_path: "reminders.enabled",
        settings_page: "integrations",
        description: REMINDERS_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search your open Reminders by title or list, complete or reopen items, and quickly add new reminders to your default list.",
        ],
        reads: &[
            "Reads your open reminders while Search Reminders is open, and completes or adds reminders when you choose",
        ],
        needs: &["Asks macOS for access to your reminders the first time you use them"],
        works_offline: true,
    },
    NativeEntry {
        id: "native.apple_notes",
        title: "Apple Notes",
        os: NativeOs::Macos,
        feature: NativeFeatureBit::AppNotes,
        section: "app_notes",
        key: "enabled",
        setting_path: "app_notes.enabled",
        settings_page: "integrations",
        description: APP_NOTES_SCHEMA.settings[0].doc,
        paragraphs: &[
            "Search your Apple Notes by title or folder, newest first, and quickly create new notes in your default folder.",
        ],
        reads: &[
            "Reads note titles and folders while Search Apple Notes is open, and creates or opens notes when you choose",
        ],
        needs: &[
            "Asks macOS to let Flash control Notes the first time you search it",
            "Starts Notes in the background when you search your notes",
        ],
        works_offline: true,
    },
];

/// Returns the current target OS name in store wire spelling (`"macos"`, `"windows"`, or
/// `"linux"`).
#[must_use]
pub const fn current_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

/// Lists all native entries eligible for `os` and `features`.
#[must_use]
pub fn listed_native_entries(os: &str, features: NativeFeatures) -> Vec<&'static NativeEntry> {
    NATIVE_ENTRIES
        .iter()
        .filter(|entry| entry.os.matches(os) && features.has(entry.feature))
        .collect()
}

/// Finds a listed native entry by id (e.g. `"native.translate"`).
#[must_use]
pub fn find_listed_native(
    id: &str,
    os: &str,
    features: NativeFeatures,
) -> Option<&'static NativeEntry> {
    NATIVE_ENTRIES
        .iter()
        .find(|entry| entry.id == id && entry.os.matches(os) && features.has(entry.feature))
}
