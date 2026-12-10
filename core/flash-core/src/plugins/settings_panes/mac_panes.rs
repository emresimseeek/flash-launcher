//! Static table of macOS System Settings panes (`ExtensionKit` UI extensions).
//!
//! Entries are append-only so slot indices and item keys stay stable across updates.

use super::SettingsPane;

macro_rules! mac_pane {
    ($id:literal, $title:literal, $alts:expr) => {
        SettingsPane {
            id: $id,
            title: $title,
            subtitle: "",
            alt_names: $alts,
            url: concat!("x-apple.systempreferences:", $id),
        }
    };
}

/// Every System Settings pane listed on macOS. Append-only.
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(
        dead_code,
        reason = "the macOS pane table is read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_PANES: &[SettingsPane] = &[
    // Account
    mac_pane!(
        "com.apple.systempreferences.AppleIDSettings",
        "Apple Account",
        &["Apple ID", "iCloud"]
    ),
    mac_pane!("com.apple.Family-Settings.extension", "Family", &[]),
    // Network & power
    mac_pane!("com.apple.wifi-settings-extension", "Wi-Fi", &[]),
    mac_pane!("com.apple.BluetoothSettings", "Bluetooth", &[]),
    mac_pane!(
        "com.apple.Network-Settings.extension",
        "Network",
        &["ethernet", "dns", "proxy"]
    ),
    mac_pane!(
        "com.apple.NetworkExtensionSettingsUI.NESettingsUIExtension",
        "VPN",
        &[]
    ),
    mac_pane!(
        "com.apple.Battery-Settings.extension",
        "Battery",
        &["Energy Saver", "Power"]
    ),
    // System
    mac_pane!(
        "com.apple.systempreferences.GeneralSettings",
        "General",
        &[]
    ),
    mac_pane!(
        "com.apple.Wallpaper-Settings.extension",
        "Wallpaper",
        &["Desktop Picture", "Background"]
    ),
    mac_pane!(
        "com.apple.Accessibility-Settings.extension",
        "Accessibility",
        &["VoiceOver"]
    ),
    mac_pane!(
        "com.apple.Appearance-Settings.extension",
        "Appearance",
        &["Dark Mode", "Light Mode", "Accent Color"]
    ),
    mac_pane!(
        "com.apple.ControlCenter-Settings.extension",
        "Control Center",
        &["Menu Bar"]
    ),
    mac_pane!(
        "com.apple.Desktop-Settings.extension",
        "Desktop & Dock",
        &["Dock", "Mission Control", "Hot Corners", "Stage Manager"]
    ),
    mac_pane!(
        "com.apple.Displays-Settings.extension",
        "Displays",
        &["Resolution", "Night Shift", "True Tone"]
    ),
    mac_pane!(
        "com.apple.Siri-Settings.extension",
        "Siri",
        &["Apple Intelligence"]
    ),
    mac_pane!("com.apple.Spotlight-Settings.extension", "Spotlight", &[]),
    // Alerts
    mac_pane!(
        "com.apple.Notifications-Settings.extension",
        "Notifications",
        &["Alerts"]
    ),
    mac_pane!("com.apple.Sound-Settings.extension", "Sound", &[]),
    mac_pane!(
        "com.apple.Focus-Settings.extension",
        "Focus",
        &["Do Not Disturb"]
    ),
    mac_pane!(
        "com.apple.Screen-Time-Settings.extension",
        "Screen Time",
        &[]
    ),
    // Security
    mac_pane!(
        "com.apple.Lock-Screen-Settings.extension",
        "Lock Screen",
        &[]
    ),
    mac_pane!(
        "com.apple.settings.PrivacySecurity.extension",
        "Privacy & Security",
        &["Security & Privacy", "Firewall", "FileVault"]
    ),
    mac_pane!(
        "com.apple.Touch-ID-Settings.extension",
        "Touch ID & Password",
        &["Password", "Fingerprint"]
    ),
    mac_pane!(
        "com.apple.Users-Groups-Settings.extension",
        "Users & Groups",
        &["Accounts"]
    ),
    // Accounts
    mac_pane!(
        "com.apple.Internet-Accounts-Settings.extension",
        "Internet Accounts",
        &["Mail Accounts"]
    ),
    mac_pane!(
        "com.apple.Game-Center-Settings.extension",
        "Game Center",
        &[]
    ),
    mac_pane!(
        "com.apple.WalletSettingsExtension",
        "Wallet & Apple Pay",
        &["Apple Pay"]
    ),
    // Devices
    mac_pane!("com.apple.HeadphoneSettings", "Headphones", &["AirPods"]),
    mac_pane!(
        "com.apple.Keyboard-Settings.extension",
        "Keyboard",
        &["Input Sources", "Dictation", "Shortcuts"]
    ),
    mac_pane!("com.apple.Mouse-Settings.extension", "Mouse", &[]),
    mac_pane!(
        "com.apple.Trackpad-Settings.extension",
        "Trackpad",
        &["Gestures"]
    ),
    mac_pane!(
        "com.apple.Game-Controller-Settings.extension",
        "Game Controllers",
        &["Gamepad"]
    ),
    mac_pane!("com.apple.CD-DVD-Settings.extension", "CDs & DVDs", &[]),
    mac_pane!(
        "com.apple.Print-Scan-Settings.extension",
        "Printers & Scanners",
        &["Printing", "Fax"]
    ),
    // General's pages
    mac_pane!(
        "com.apple.SystemProfiler.AboutExtension",
        "About",
        &["About This Mac", "System Information"]
    ),
    mac_pane!(
        "com.apple.Software-Update-Settings.extension",
        "Software Update",
        &["macOS Update"]
    ),
    mac_pane!("com.apple.settings.Storage", "Storage", &[]),
    mac_pane!(
        "com.apple.Coverage-Settings.extension",
        "AppleCare & Warranty",
        &["Warranty"]
    ),
    mac_pane!(
        "com.apple.AirDrop-Handoff-Settings.extension",
        "AirDrop & Handoff",
        &["AirDrop", "Handoff", "AirPlay"]
    ),
    mac_pane!(
        "com.apple.LoginItems-Settings.extension",
        "Login Items & Extensions",
        &["Startup Items", "Extensions"]
    ),
    mac_pane!(
        "com.apple.Localization-Settings.extension",
        "Language & Region",
        &["Locale", "Language"]
    ),
    mac_pane!(
        "com.apple.Date-Time-Settings.extension",
        "Date & Time",
        &["Time Zone", "Clock"]
    ),
    mac_pane!(
        "com.apple.Sharing-Settings.extension",
        "Sharing",
        &["File Sharing", "Screen Sharing", "Remote Login"]
    ),
    mac_pane!(
        "com.apple.Time-Machine-Settings.extension",
        "Time Machine",
        &["Backup"]
    ),
    mac_pane!(
        "com.apple.Transfer-Reset-Settings.extension",
        "Transfer or Reset",
        &["Erase All Content", "Migration"]
    ),
    mac_pane!(
        "com.apple.Startup-Disk-Settings.extension",
        "Startup Disk",
        &["Boot Disk"]
    ),
    mac_pane!(
        "com.apple.Profiles-Settings.extension",
        "Device Management",
        &["Profiles", "MDM"]
    ),
    mac_pane!(
        "com.apple.SecurityImprovements-Settings.extension",
        "Background Security Improvements",
        &[]
    ),
];
