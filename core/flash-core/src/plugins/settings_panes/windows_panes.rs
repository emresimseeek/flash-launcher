//! Static table of Windows Settings pages (`ms-settings:` URIs).
//!
//! Entries are append-only so slot indices and item keys stay stable across updates.
//! Privacy pages carry a `" Privacy"` suffix with the bare page name as an alt name; titles that
//! appear in two sections carry their section heading as subtitle.

use super::SettingsPane;

macro_rules! win_pane {
    ($id:literal, $title:literal, $alts:expr) => {
        SettingsPane {
            id: $id,
            title: $title,
            subtitle: "",
            alt_names: $alts,
            url: concat!("ms-settings:", $id),
        }
    };
    ($id:literal, $title:literal, $subtitle:literal, $alts:expr) => {
        SettingsPane {
            id: $id,
            title: $title,
            subtitle: $subtitle,
            alt_names: $alts,
            url: concat!("ms-settings:", $id),
        }
    };
}

/// Every Windows Settings page listed by Flash. Append-only.
#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows pane table is read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_PANES: &[SettingsPane] = &[
    // Accounts
    win_pane!("workplace", "Access work or school", &[]),
    win_pane!("emailandaccounts", "Email & accounts", &[]),
    win_pane!("otherusers", "Family & other users", &[]),
    win_pane!("assignedaccess", "Set up a kiosk", &[]),
    win_pane!("signinoptions", "Sign-in options", &[]),
    win_pane!("sync", "Sync your settings", &[]),
    win_pane!("backup", "Windows Backup", &[]),
    win_pane!("yourinfo", "Your info", &[]),
    // Apps
    win_pane!("appsfeatures", "Apps & Features", &["Installed apps"]),
    win_pane!("appfeatures-app", "App features", &[]),
    win_pane!("appsforwebsites", "Apps for websites", &[]),
    win_pane!("defaultapps", "Default apps", &[]),
    win_pane!("optionalfeatures", "Manage optional features", &[]),
    win_pane!("maps", "Offline Maps", &[]),
    win_pane!("startupapps", "Startup apps", &[]),
    win_pane!("videoplayback", "Video playback", &[]),
    // Control Center / Cortana / Devices
    win_pane!("autoplay", "AutoPlay", &[]),
    win_pane!("bluetooth", "Bluetooth", &["connecteddevices"]),
    win_pane!("camera", "Camera settings", &[]),
    win_pane!("connecteddevices", "Connected Devices", &[]),
    win_pane!("devicestyping-hwkbdsuggestions", "Hardware keyboard", &[]),
    win_pane!("mousetouchpad", "Mouse & touchpad", &[]),
    win_pane!("pen", "Pen & Windows Ink", &[]),
    win_pane!("printers", "Printers & scanners", &[]),
    win_pane!("devices-touch", "Touch", &[]),
    win_pane!("devices-touchpad", "Touchpad", &[]),
    win_pane!("typing", "Typing", &[]),
    win_pane!("usb", "USB", &[]),
    win_pane!("wheel", "Wheel", &[]),
    win_pane!("mobile-devices", "Phone Link", &["Your phone"]),
    // Ease of Access
    win_pane!("easeofaccess-audio", "Audio", &[]),
    win_pane!("easeofaccess-closedcaptioning", "Closed captions", &[]),
    win_pane!("easeofaccess-colorfilter", "Color filters", &[]),
    win_pane!("easeofaccess-display", "Display", "Ease of access", &[]),
    win_pane!("easeofaccess-eyecontrol", "Eye control", &[]),
    win_pane!("easeofaccess-highcontrast", "High contrast", &[]),
    win_pane!("easeofaccess-keyboard", "Keyboard", &[]),
    win_pane!("easeofaccess-magnifier", "Magnifier", &[]),
    win_pane!("easeofaccess-mouse", "Mouse", &[]),
    win_pane!("easeofaccess-mousepointer", "Mouse pointer & touch", &[]),
    win_pane!("easeofaccess-narrator", "Narrator", &[]),
    win_pane!(
        "easeofaccess-speechrecognition",
        "Speech",
        "Ease of access",
        &[]
    ),
    win_pane!("easeofaccess-cursor", "Text cursor", &[]),
    win_pane!("easeofaccess-visualeffects", "Visual effects", &[]),
    // Extras
    win_pane!("extras", "Extras", &[]),
    // Gaming
    win_pane!("gaming-gamebar", "Game bar", &[]),
    win_pane!("gaming-gamedvr", "Game DVR", &[]),
    win_pane!("gaming-gamemode", "Game Mode", &[]),
    // Network & internet
    win_pane!("network-status", "Network & internet", &[]),
    win_pane!("network-advancedsettings", "Advanced network settings", &[]),
    win_pane!("network-airplanemode", "Airplane mode", &["proximity"]),
    win_pane!("network-cellular", "Cellular & SIM", &[]),
    win_pane!("network-dialup", "Dial-up", &[]),
    win_pane!("network-directaccess", "DirectAccess", &[]),
    win_pane!("network-ethernet", "Ethernet", &[]),
    win_pane!("network-wifisettings", "Manage known networks", &[]),
    win_pane!("network-mobilehotspot", "Mobile hotspot", &[]),
    win_pane!("network-proxy", "Proxy", &[]),
    win_pane!("network-vpn", "VPN", &[]),
    win_pane!("network-wifi", "Wi-Fi", &[]),
    win_pane!("network-wificalling", "Wi-Fi calling", &[]),
    // Personalization
    win_pane!("personalization", "Personalization", &[]),
    win_pane!("personalization-background", "Background", &["Wallpaper"]),
    win_pane!(
        "personalization-start-places",
        "Choose which folders appear on Start",
        &[]
    ),
    win_pane!("colors", "Colors", &["Dark Mode", "Accent Color"]),
    win_pane!("deviceusage", "Device usage", &[]),
    win_pane!("fonts", "Fonts", &[]),
    win_pane!("lockscreen", "Lock screen", &[]),
    win_pane!("personalization-lighting", "Dynamic Lighting", &[]),
    win_pane!("personalization-start", "Start", &[]),
    win_pane!("taskbar", "Taskbar", &[]),
    win_pane!("themes", "Themes", &[]),
    win_pane!("personalization-touchkeyboard", "Text input", &[]),
    // Privacy
    win_pane!("privacy", "Privacy & security", &["Privacy"]),
    win_pane!(
        "privacy-accountinfo",
        "Account info Privacy",
        &["Account info"]
    ),
    win_pane!(
        "privacy-activityhistory",
        "Activity history Privacy",
        &["Activity history"]
    ),
    win_pane!(
        "privacy-appdiagnostics",
        "App diagnostics Privacy",
        &["App diagnostics"]
    ),
    win_pane!(
        "privacy-automaticfiledownloads",
        "Automatic file downloads Privacy",
        &["Automatic file downloads"]
    ),
    win_pane!(
        "privacy-backgroundapps",
        "Background apps Privacy",
        &["Background apps"]
    ),
    win_pane!(
        "privacy-backgroundspatialperception",
        "Background spatial perception Privacy",
        &[]
    ),
    win_pane!("privacy-calendar", "Calendar Privacy", &[]),
    win_pane!(
        "privacy-callhistory",
        "Call history Privacy",
        &["Call history"]
    ),
    win_pane!("privacy-webcam", "Camera Privacy", &["Camera"]),
    win_pane!("privacy-contacts", "Contacts Privacy", &["Contacts"]),
    win_pane!("privacy-documents", "Documents Privacy", &["Documents"]),
    win_pane!(
        "privacy-downloadsfolder",
        "Downloads folder Privacy",
        &["Downloads folder"]
    ),
    win_pane!("privacy-email", "Email Privacy", &["Email"]),
    win_pane!(
        "privacy-eyetracker",
        "Eye tracker Privacy",
        &["Eye tracker"]
    ),
    win_pane!("privacy-feedback", "Diagnostics & feedback", &[]),
    win_pane!(
        "privacy-broadfilesystemaccess",
        "File system Privacy",
        &["File system"]
    ),
    win_pane!("privacy-general", "General Privacy", &[]),
    win_pane!("privacy-graphics", "Graphics Privacy", &["Graphics"]),
    win_pane!(
        "privacy-graphicscaptureprogrammatic",
        "Screenshot borders Privacy",
        &[]
    ),
    win_pane!(
        "privacy-graphicscapturewithoutborder",
        "Screenshots and apps Privacy",
        &[]
    ),
    win_pane!(
        "privacy-holographic-environment",
        "Holographic environment Privacy",
        &[]
    ),
    win_pane!(
        "privacy-speechtyping",
        "Inking & typing personalization",
        &[]
    ),
    win_pane!("privacy-location", "Location Privacy", &["Location"]),
    win_pane!("privacy-messaging", "Messaging Privacy", &["Messaging"]),
    win_pane!("privacy-microphone", "Microphone Privacy", &[]),
    win_pane!("privacy-motion", "Motion Privacy", &["Motion"]),
    win_pane!(
        "privacy-musiclibrary",
        "Music library Privacy",
        &["Music library"]
    ),
    win_pane!("privacy-notifications", "Notifications Privacy", &[]),
    win_pane!("privacy-customdevices", "Other devices Privacy", &[]),
    win_pane!(
        "privacy-phonecalls",
        "Phone calls Privacy",
        &["Phone calls"]
    ),
    win_pane!("privacy-pictures", "Pictures Privacy", &["Pictures"]),
    win_pane!("privacy-radios", "Radios Privacy", &["Radios"]),
    win_pane!("privacy-speech", "Speech Privacy", &[]),
    win_pane!("privacy-tasks", "Tasks Privacy", &[]),
    win_pane!("privacy-videos", "Videos Privacy", &["Videos"]),
    win_pane!(
        "privacy-voiceactivation",
        "Voice activation Privacy",
        &["Voice activation"]
    ),
    // Search
    win_pane!("search", "Search permissions", &[]),
    win_pane!(
        "cortana-windowssearch",
        "Searching Windows",
        &["search-moredetails"]
    ),
    // System
    win_pane!("about", "About", &[]),
    win_pane!("powersleep", "Power & battery", &["Power"]),
    win_pane!("batterysaver", "Battery saver", &[]),
    win_pane!("clipboard", "Clipboard settings", &[]),
    win_pane!("display", "Display", "System", &["Resolution"]),
    win_pane!("display-advanced", "Advanced display", &[]),
    win_pane!("display-advancedgraphics", "Graphics settings", &[]),
    win_pane!("nightlight", "Night light", &[]),
    win_pane!("multitasking", "Multitasking", &[]),
    win_pane!(
        "notifications",
        "Notifications & actions",
        &["Notifications"]
    ),
    win_pane!("project", "Projecting to this PC", &[]),
    win_pane!("remotedesktop", "Remote Desktop", &[]),
    win_pane!("crossdevice", "Nearby sharing", &[]),
    win_pane!("sound", "Sound", &[]),
    win_pane!("sound-devices", "Manage sound devices", &[]),
    win_pane!("apps-volume", "Volume mixer", &[]),
    win_pane!("storagesense", "Storage", &[]),
    win_pane!("savelocations", "Storage locations", &[]),
    win_pane!("disksandvolumes", "Disks & volumes", &[]),
    win_pane!("storagepolicies", "Storage Sense", &[]),
    win_pane!("storagerecommendations", "Cleanup recommendations", &[]),
    win_pane!("tabletmode", "Tablet", &[]),
    win_pane!("energyrecommendations", "Energy recommendations", &[]),
    // Time & language
    win_pane!("dateandtime", "Date & time", &["Clock", "Time Zone"]),
    win_pane!(
        "regionlanguage",
        "Language & region",
        &["Language", "Locale"]
    ),
    win_pane!("regionformatting", "Region", &[]),
    win_pane!("speech", "Speech", "Time and language", &[]),
    // Update & security
    win_pane!("activation", "Activation", &[]),
    win_pane!("developers", "For developers", &["Developer Mode"]),
    win_pane!("findmydevice", "Find My Device", &[]),
    win_pane!("recovery", "Recovery", &[]),
    win_pane!("troubleshoot", "Troubleshoot", &[]),
    win_pane!("windowsdefender", "Windows Security", &["Defender"]),
    win_pane!("windowsupdate", "Windows Update", &["Update"]),
    win_pane!("windowsupdate-action", "Check for updates", &[]),
    win_pane!("windowsupdate-activehours", "Active hours", &[]),
    win_pane!("windowsupdate-history", "Update history", &[]),
    win_pane!("windowsupdate-options", "Advanced update options", &[]),
    win_pane!("windowsupdate-optionalupdates", "Optional updates", &[]),
    win_pane!("windowsupdate-restartoptions", "Restart options", &[]),
    win_pane!("delivery-optimization", "Delivery Optimization", &[]),
];
