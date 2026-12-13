//! Built-in command definitions for Milestone M7 (Theme Studio, Opt-In Widgets,
//! Scheduled Encrypted Backups, BYO-Folder Sync, and Cloud Sync E2EE).

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

pub(super) const STUDIO_THEME_STUDIO: Command = grouped(
    "studio.theme_studio",
    "Theme Studio",
    &[
        "Custom Theme Editor",
        "Create Flash Theme",
        "Import Export Theme",
        ".flashtheme",
    ],
    CommandAction::Flash("studio_themes"),
    "Open Theme Studio",
    CommandGroup::HostTools,
);

pub(super) const STUDIO_WIDGETS: Command = grouped(
    "studio.widgets",
    "Root Search Widgets",
    &[
        "Configure Widgets",
        "Toggle Root Widgets",
        "Launcher Widgets",
    ],
    CommandAction::Flash("studio_widgets"),
    "Open Widgets Settings",
    CommandGroup::HostTools,
);

pub(super) const STUDIO_BACKUP_NOW: Command = grouped(
    "studio.backup_now",
    "Encrypted Snapshot Now",
    &[
        "Create .flashbackup",
        "FlashBackup Now",
        "Encrypted Archive",
    ],
    CommandAction::Flash("studio_backup_now"),
    RUN_COMMAND,
    CommandGroup::HostTools,
);

pub(super) const STUDIO_BYO_SYNC_NOW: Command = grouped(
    "studio.byo_sync_now",
    "Sync Local Folder Now",
    &["BYO Folder Sync", "Sync Folder", "Local Folder Sync"],
    CommandAction::Flash("studio_byo_sync_now"),
    RUN_COMMAND,
    CommandGroup::HostTools,
);

pub(super) const STUDIO_E2EE_SETTINGS: Command = grouped(
    "studio.e2ee_settings",
    "Cloud Sync Encryption",
    &[
        "End to End Encryption",
        "Sync Recovery Key",
        "E2EE Cloud Sync",
    ],
    CommandAction::Flash("studio_e2ee_settings"),
    "Open Encryption Settings",
    CommandGroup::HostTools,
);
