//! Jewel-gradient icon tones and Lucide (ISC) symbol mappings ported from
//! `FlashIconPalette.swift`, `CommandSymbols.swift`, and `StoreMarketplaceModel.swift`.

use crate::block::kind;
use crate::icons::tile;
use gtk4::cairo::Context;

/// Vibrant vertical-gradient squircle tones matching `FlashIconTone` (`FlashIconPalette.swift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconTone {
    Coral,
    Indigo,
    Emerald,
    Amber,
    Violet,
    Sky,
    Azure,
    Rose,
    Teal,
    Gold,
    Slate,
    Magenta,
    Graphite,
}

impl IconTone {
    /// Exact `(top, bottom)` sRGB hex stops from `FlashIconTone.rgbStops`.
    pub const fn stops(self) -> (u32, u32) {
        match self {
            Self::Coral => (0xF0716C, 0xC8444C),
            Self::Indigo => (0x7382EE, 0x4A50BE),
            Self::Emerald => (0x4DC598, 0x1E8C66),
            Self::Amber => (0xF2AE52, 0xCB7230),
            Self::Violet => (0xA675EC, 0x6D44C2),
            Self::Sky => (0x5CBCEC, 0x237DBA),
            Self::Azure => (0x5F9DEE, 0x3067C4),
            Self::Rose => (0xEF7590, 0xC53F5E),
            Self::Teal => (0x4CC9B8, 0x198A7E),
            Self::Gold => (0xEFC052, 0xC5832A),
            Self::Slate => (0x6F747F, 0x434750),
            Self::Magenta => (0xE16BA6, 0xAF3672),
            Self::Graphite => (0x2C2C31, 0x1A1A1E),
        }
    }

    pub fn draw_tile(self, cr: &Context) {
        let (top, bottom) = self.stops();
        if self == Self::Graphite {
            tile(cr, top, bottom, 0.42, 0.08);
        } else {
            tile(cr, top, bottom, 0.34, 0.08);
        }
    }
}

/// Resolves the signature jewel tone for any icon key and row kind (`FlashIconPalette.swift`).
pub fn tone_for_row(icon_key: &str, row_kind: u16) -> IconTone {
    let key = icon_key.to_ascii_lowercase();
    if let Some(tone) = tone_for_icon_key(&key) {
        return tone;
    }
    tone_for_kind(row_kind)
}

pub fn tone_for_icon_key(key: &str) -> Option<IconTone> {
    if key.is_empty() {
        return None;
    }
    if key.starts_with("clipboard.") {
        return Some(IconTone::Indigo);
    }
    if key.starts_with("calendar.") {
        return Some(IconTone::Coral);
    }
    if key.starts_with("store.") || key.starts_with("storeicon:") || key.starts_with("plugin") {
        return Some(IconTone::Magenta);
    }
    match key {
        "flash.settings" => return Some(IconTone::Slate),
        "flash.whats_new" => return Some(IconTone::Magenta),
        "flash.update_ready" => return Some(IconTone::Emerald),
        "flash.reload_apps" => return Some(IconTone::Sky),
        "flash.quit" => return Some(IconTone::Rose),
        "system.monitor" | "tool.battery_health" => return Some(IconTone::Emerald),
        "tool.snap_zones" | "tool.visual_switcher" | "tool.flash_dock" => {
            return Some(IconTone::Violet);
        }
        "tool.screen_recorder" => return Some(IconTone::Rose),
        "tool.color_loupe" => return Some(IconTone::Rose),
        "tool.floating_timer" => return Some(IconTone::Rose),
        "tool.night_dim" => return Some(IconTone::Indigo),
        "tool.monitor_brightness" => return Some(IconTone::Amber),
        "tool.break_curtain" => return Some(IconTone::Teal),
        "tool.ambient_noise" => return Some(IconTone::Sky),
        "tool.flash_island" | "tool.flash_top_bar" => return Some(IconTone::Slate),
        "tool.space_quick_look" => return Some(IconTone::Azure),
        "tool.screen_ocr" => return Some(IconTone::Teal),
        "tool.game_mode_guard" => return Some(IconTone::Emerald),
        "hyper.key" | "apps.auto_quit" => return Some(IconTone::Slate),
        _ => {}
    }
    const PREFIX_TONES: &[(&str, IconTone)] = &[
        ("capture.", IconTone::Coral),
        ("screenshots.", IconTone::Coral),
        ("files.", IconTone::Azure),
        ("projects.", IconTone::Azure),
        ("obsidian.", IconTone::Violet),
        ("browsers.", IconTone::Sky),
        ("browser.", IconTone::Sky),
        ("web.", IconTone::Sky),
        ("timers.", IconTone::Rose),
        ("notes.", IconTone::Amber),
        ("app_notes.", IconTone::Amber),
        ("tasks.", IconTone::Gold),
        ("reminders.", IconTone::Gold),
        ("dev.", IconTone::Teal),
        ("devtools.", IconTone::Teal),
        ("dev_tester.", IconTone::Teal),
        ("shell.", IconTone::Teal),
        ("ssh.", IconTone::Teal),
        ("packages.", IconTone::Amber),
        ("security.", IconTone::Indigo),
        ("passwords.", IconTone::Indigo),
        ("otp.", IconTone::Indigo),
        ("network.", IconTone::Sky),
        ("net.", IconTone::Sky),
        ("ip.", IconTone::Sky),
        ("wifi.", IconTone::Sky),
        ("bluetooth.", IconTone::Sky),
        ("monitor.", IconTone::Emerald),
        ("system.", IconTone::Graphite),
        ("processes.", IconTone::Slate),
        ("navigation.", IconTone::Violet),
        ("workspaces.", IconTone::Violet),
        ("windows.", IconTone::Violet),
        ("media.", IconTone::Rose),
        ("audio.", IconTone::Rose),
        ("color.", IconTone::Rose),
        ("emoji.", IconTone::Gold),
        ("contacts.", IconTone::Azure),
        ("focus.", IconTone::Violet),
        ("dictation.", IconTone::Teal),
        ("studio.", IconTone::Violet),
        ("migrator.", IconTone::Emerald),
        ("text.", IconTone::Teal),
        ("tool.", IconTone::Teal),
        ("quicklinks.", IconTone::Sky),
        ("snippets.", IconTone::Emerald),
        ("calculator.", IconTone::Amber),
    ];
    for &(prefix, tone) in PREFIX_TONES {
        if key.starts_with(prefix) {
            return Some(tone);
        }
    }
    None
}

fn tone_for_kind(row_kind: u16) -> IconTone {
    match row_kind {
        kind::CLIP | kind::PASSWORD_ITEM => IconTone::Indigo,
        kind::PLUGIN | kind::PLUGIN_ITEM => IconTone::Magenta,
        kind::CALENDAR_EVENT => IconTone::Coral,
        kind::CALC | kind::PACKAGE | kind::NOTE | kind::APP_NOTE | kind::FLASH_NOTE => {
            IconTone::Amber
        }
        kind::SNIPPET | kind::SYSTEM_STAT | kind::PROCESS => IconTone::Emerald,
        kind::QUICKLINK
        | kind::WEB_PAGE
        | kind::TAB
        | kind::IP_ADDRESS
        | kind::SPEED_RESULT
        | kind::BLUETOOTH_DEVICE
        | kind::WIFI_NETWORK => IconTone::Sky,
        kind::FILE | kind::DIR | kind::FILE_SELECTION | kind::PROJECT | kind::CONTACT => {
            IconTone::Azure
        }
        kind::WINDOW | kind::MENU_ITEM | kind::APPLE_SHORTCUT | kind::BANG => IconTone::Violet,
        kind::TIMER | kind::SCREENSHOT | kind::TRACK | kind::AUDIO_DEVICE => IconTone::Rose,
        kind::EMOJI | kind::BOOKMARK | kind::REMINDER | kind::FLASH_TASK => IconTone::Gold,
        kind::GIT_REPO
        | kind::SSH_HOST
        | kind::DEV_TESTER
        | kind::SCRIPT
        | kind::TEXT_ACTION
        | kind::GENERATOR => IconTone::Teal,
        kind::SETTINGS_PANE => IconTone::Slate,
        _ => IconTone::Indigo,
    }
}

/// Resolves a brand-aligned `(IconTone, lucide_name)` for a Store item
/// (`FlashIconPalette.swift:127-161` and `StoreMarketplaceModel.swift:198-241`).
pub fn store_item_icon(
    icon_key: &str,
    item_id: &str,
    title: &str,
    is_notice: bool,
) -> (IconTone, &'static str) {
    let tone = if is_notice {
        IconTone::Coral
    } else {
        store_item_tone(icon_key, item_id, title)
    };
    let lucide = store_lucide_name(icon_key, item_id);
    (tone, lucide)
}

fn store_item_tone(icon_key: &str, item_id: &str, title: &str) -> IconTone {
    let combined = format!("{icon_key} {item_id} {title}").to_ascii_lowercase();
    if combined.contains("homebrew") || combined.contains("brew") || combined.contains("winget") {
        return IconTone::Amber;
    }
    if combined.contains("linear") {
        return IconTone::Indigo;
    }
    if combined.contains("github") {
        return IconTone::Slate;
    }
    if combined.contains("spotify") {
        return IconTone::Emerald;
    }
    if combined.contains("docker") {
        return IconTone::Sky;
    }
    if combined.contains("calendar") {
        return IconTone::Coral;
    }
    if combined.contains("project") {
        return IconTone::Azure;
    }
    if combined.contains("obsidian") {
        return IconTone::Violet;
    }
    if combined.contains("onepassword")
        || combined.contains("1password")
        || combined.contains("bitwarden")
    {
        return IconTone::Indigo;
    }
    if combined.contains("browser")
        || combined.contains("web-search")
        || combined.contains("web search")
    {
        return IconTone::Sky;
    }
    if combined.contains("text_in_images") || combined.contains("ocr") {
        return IconTone::Teal;
    }
    if combined.contains("contact") {
        return IconTone::Azure;
    }
    if combined.contains("reminder")
        || combined.contains("apple_notes")
        || combined.contains("notion")
    {
        return IconTone::Amber;
    }
    if combined.contains("color") || combined.contains("palette") {
        return IconTone::Rose;
    }
    if combined.contains("translate") {
        return IconTone::Azure;
    }
    if combined.contains("pdf") {
        return IconTone::Coral;
    }
    if combined.contains("speed") {
        return IconTone::Sky;
    }
    if combined.contains("symbol") {
        return IconTone::Violet;
    }
    if combined.contains("publish") {
        return IconTone::Magenta;
    }
    const ROTATING: &[IconTone] = &[
        IconTone::Indigo,
        IconTone::Coral,
        IconTone::Emerald,
        IconTone::Amber,
        IconTone::Violet,
        IconTone::Sky,
        IconTone::Rose,
        IconTone::Teal,
    ];
    let hash = item_id.chars().fold(0_usize, |acc, c| {
        acc.wrapping_mul(31).wrapping_add(c as usize)
    });
    ROTATING[hash % ROTATING.len()]
}

pub fn store_lucide_name(icon_key: &str, item_id: &str) -> &'static str {
    match icon_key {
        "storeicon:native.projects" => return "folder-git-2",
        "storeicon:native.obsidian" => return "file-text",
        "storeicon:native.homebrew" | "storeicon:native.winget" => return "package",
        "storeicon:native.onepassword" | "storeicon:native.bitwarden" => return "key",
        "storeicon:native.browsers" => return "globe",
        "storeicon:native.text_in_images" => return "scan-text",
        "storeicon:native.contacts" => return "user",
        "storeicon:native.calendar" => return "calendar",
        "storeicon:native.reminders" => return "circle",
        "storeicon:native.apple_notes" => return "file-text",
        "storeicon:warning" | "storeicon:finding" => return "triangle-alert",
        "storeicon:file" => return "file-text",
        "storeicon:publish" => return "upload",
        _ => {}
    }
    match item_id {
        "store:flash/color-palette" => return "palette",
        "store:flash/google-translate" => return "languages",
        "store:flash/notion" | "store:flash/pdf-tools" => return "file-text",
        "store:flash/speed-test" => return "gauge",
        "store:flash/symbols" => return "command",
        "store:flash/web-search" => return "globe",
        _ => {}
    }
    let lowered = format!("{icon_key} {item_id}").to_ascii_lowercase();
    if lowered.contains("homebrew") || lowered.contains("brew") || lowered.contains("winget") {
        "package"
    } else if lowered.contains("linear") {
        "layers"
    } else if lowered.contains("github") {
        "code"
    } else if lowered.contains("spotify") {
        "music"
    } else if lowered.contains("docker") {
        "box"
    } else if lowered.contains("calendar") {
        "calendar"
    } else if lowered.contains("project") {
        "folder-git-2"
    } else if lowered.contains("obsidian") {
        "file-text"
    } else if lowered.contains("onepassword") || lowered.contains("bitwarden") {
        "key"
    } else if lowered.contains("browser") {
        "globe"
    } else {
        "puzzle"
    }
}

/// Exact Lucide icon name for every core command id, row icon key, and store icon key.
/// Never falls back to `"search"` (only explicit search commands return `"search"`).
pub fn lucide_for_key(key: &str) -> Option<&'static str> {
    if key.starts_with("storeicon:") {
        return Some(store_lucide_name(key, ""));
    }
    exact_command_lucide(key)
        .or_else(|| row_icon_lucide(key))
        .or_else(|| namespace_lucide(key))
}

/// Returns a Lucide icon only for an exact built-in command id (no namespace fallback).
pub fn exact_command_lucide(key: &str) -> Option<&'static str> {
    let name = match key {
        // Core / Flash / System
        "flash.settings" => "settings",
        "flash.whats_new" => "sparkles",
        "flash.update_ready" => "arrow-down-circle",
        "flash.quit" => "square-x",
        "flash.reload_apps" => "refresh-cw",
        "system.lock" => "lock",
        "system.sleep" => "moon",
        "system.empty_trash" => "trash-2",
        "system.restart" => "refresh-cw",
        "system.shut_down" => "power",
        "system.log_out" => "arrow-up-from-line",
        "system.screen_saver" => "monitor-play",
        "system.sleep_displays" => "monitor",
        "system.eject_all" => "arrow-up-from-line",
        "system.volume_up" => "volume-2",
        "system.volume_down" => "volume-1",
        "system.toggle_mute" => "volume-x",
        "system.play_pause" => "play",
        "system.next_track" => "skip-forward",
        "system.previous_track" => "skip-back",
        "system.quit_all_apps" => "square-x",
        "system.show_desktop" => "app-window",
        "system.unhide_all_apps" => "layers",
        "system.toggle_hidden_files" => "eye",
        "system.toggle_dark_mode" => "moon",
        "system.monitor" => "activity",
        "system.clean_keyboard" => "keyboard",
        "system.startup_services" => "settings",
        "processes.kill" => "cpu",
        "apps.auto_quit" => "power",
        "hyper.key" => "keyboard",
        // Clipboard / Snippets / Quicklinks / Calculator
        "clipboard.history" => "copy",
        "clipboard.paste_stack" => "layers",
        "clipboard.paste_stack_next" => "copy",
        "clipboard.paste_sequentially" => "list-checks",
        "clipboard.reset_paste_sequence" => "undo-2",
        "snippets.search" => "type",
        "quicklinks.search" => "link",
        "calculator.history" => "hash",
        // Files & Screenshots & Capture
        "files.search" => "search",
        "files.browse" => "folder",
        "files.recent" => "clock",
        "files.downloads" => "arrow-down-circle",
        "files.selection" => "copy",
        "files.large" => "hard-drive",
        "files.buffer" => "inbox",
        "files.batch_rename" => "pencil",
        "files.image_tools" => "image",
        "files.disk_cache" => "hard-drive",
        "files.hash" => "shield-check",
        "files.folder_rules" => "folder-git-2",
        "files.duplicate_finder" => "copy",
        "files.desktop_tidy" => "sparkles",
        "files.archive_inspector" => "archive",
        "files.app_leftovers" => "folder",
        "files.folder_templates" => "folder-plus",
        "files.dir_compare" => "arrow-left-right",
        "screenshots.search" => "image",
        "screenshots.paste_latest" => "copy",
        "screenshots.copy_latest" => "copy",
        "capture.area" => "crop",
        "capture.copy" => "copy",
        "capture.window" => "app-window",
        "capture.screen" => "monitor",
        "capture.text" => "scan-text",
        // Store & Plugins
        "store.open" => "puzzle",
        "store.check" => "refresh-cw",
        "store.publish" => "upload",
        "plugins.create" => "plug",
        // Personal / Calendar / Notes / Tasks / Reminders / Contacts
        "calendar.schedule" | "calendar.window" => "calendar",
        "calendar.join_next" => "video",
        "calendar.create" => "plus-circle",
        "contacts.search" => "user",
        "reminders.search" => "list-checks",
        "reminders.add" => "plus-circle",
        "app_notes.search" | "notes.open" | "notes.window" => "file-text",
        "app_notes.create" | "notes.daily" => "pencil",
        "tasks.open" => "list-checks",
        "emoji.search" => "smile",
        "timers.show" => "timer",
        // Navigation & Windows
        "navigation.switch_windows" => "app-window",
        "navigation.menu_items" => "menu",
        "navigation.shortcut_cheatsheet" => "keyboard",
        "windows.save_layout" => "layout-grid",
        "workspaces.open" => "layout-grid",
        // Media / Audio / Radio / Network
        "media.now_playing" => "music",
        "audio.output" => "volume-2",
        "audio.input" => "mic",
        "bluetooth.devices" => "bluetooth",
        "wifi.networks" | "wifi.toggle" => "wifi",
        "network.ip" | "network.public_ip" | "network.hosts" | "net.subnet_calc" => "network",
        "network.lan_drop" => "radio",
        "net.http_inspector" => "arrow-left-right",
        // Browsers & Web
        "browser.current_tab" | "browsers.tabs" => "globe",
        "browsers.history" | "web.history" => "history",
        "browsers.bookmarks" => "bookmark",
        // Dev / Security / Shell / Text
        "shell.run" | "dev.ssh" | "dev.env_manager" => "terminal",
        "dev.uuid" | "dev.uuid_v7" => "hash",
        "dev.git_repos" | "projects.search" => "folder-git-2",
        "obsidian.search" => "file-text",
        "dev.tester" => "timer",
        "dev.regex" => "braces",
        "dev.docker" => "box",
        "dev.gitignore_gen" => "file-text",
        "dev.markdown_tools" => "table",
        "dev.env_diff" => "file-diff",
        "security.otp" | "security.cert_inspector" => "shield-check",
        "security.password_audit" => "key",
        "text.selection" => "type",
        "text.qr_code" => "qr-code",
        "color.pick" => "pipette",
        // Tools
        "tool.screen_recorder" => "video",
        "tool.screen_ruler" => "ruler",
        "tool.screen_draw" => "pencil",
        "tool.screen_ocr" => "scan-text",
        "tool.pin_overlay" => "pin",
        "tool.camera_mirror" => "video",
        "tool.file_shelf" => "inbox",
        "tool.audio_mixer" => "sliders-horizontal",
        "tool.monitor_brightness" => "sun",
        "tool.night_dim" => "moon",
        "tool.bluetooth_hud" => "headphones",
        "tool.battery_health" => "battery",
        "tool.video_tools" => "film",
        "tool.cursor_spotlight" => "target",
        "tool.key_visualizer" => "keyboard",
        "tool.teleprompter" => "file-text",
        "tool.ambient_noise" => "music",
        "tool.world_clock" => "clock",
        "tool.quick_checklist" => "list-checks",
        "tool.auto_theme" => "moon",
        "tool.visual_switcher" => "app-window",
        "tool.file_locksmith" => "lock",
        "tool.menubar_organizer" => "menu",
        "tool.menubar_monitor" => "cpu",
        "tool.voice_note" => "mic",
        "tool.read_aloud" => "volume-2",
        "tool.snap_zones" => "layout-grid",
        "tool.focus_dim" => "target",
        "tool.break_curtain" => "eye",
        "tool.floating_timer" => "timer",
        "tool.display_inspector" => "monitor",
        "tool.mic_mute" => "mic-off",
        "tool.color_loupe" => "pipette",
        "tool.game_mode_guard" => "activity",
        "tool.space_quick_look" => "eye",
        "tool.flash_dock" => "layout-grid",
        "tool.flash_island" => "sparkles",
        "tool.flash_top_bar" => "menu",
        // Dictation / Studio / Migrator
        "dictation.dictate" => "mic",
        "dictation.to_note" => "file-text",
        "dictation.history" => "history",
        "dictation.vocabulary" => "type",
        "studio.theme_studio" => "palette",
        "studio.widgets" => "layout-grid",
        "studio.e2ee_settings" => "key",
        "migrator.open" => "download",
        _ => return None,
    };
    Some(name)
}

fn row_icon_lucide(key: &str) -> Option<&'static str> {
    let name = match key {
        "projects.loading" | "obsidian.loading" | "browsers.loading" => "hourglass",
        "obsidian.daily" => "calendar",
        "obsidian.create" | "app_notes.create" | "notes.new" => "pencil",
        "obsidian.access" | "otp.account" | "passwords.bitwarden" => "shield-check",
        "browsers.tab" => "globe",
        "browsers.access" | "passwords.lock" | "app_notes.locked" => "lock",
        "browsers.allow" => "lock-open",
        "browsers.denied" => "lock",
        "audio.built_in" | "audio.display" => "monitor",
        "audio.usb" | "audio.virtual" | "audio.aggregate" | "audio.other" | "audio.unknown" => {
            "volume-2"
        }
        "audio.bluetooth" | "bluetooth.headphones" => "headphones",
        "audio.airplay" => "radio",
        "timers.timer" | "timers.focus" | "dev_tester.cron" => "timer",
        "timers.break" | "timers.keep_awake" => "coffee",
        "ssh.host" | "ip.address" => "network",
        "ip.router" => "radio",
        "dev_tester.regex" | "text.json" => "braces",
        "text.case" | "text.base64" => "type",
        "text.trim" => "scissors",
        "text.sort" => "arrow-up-down",
        "text.count" | "text.hash" | "devtools.random" => "hash",
        "text.url" => "link",
        "text.jwt"
        | "devtools.password"
        | "passwords.onepassword"
        | "passwords.item"
        | "otp.code" => "key",
        "passwords.status" => "triangle-alert",
        "devtools.coin" => "circle",
        "devtools.dice" => "dice-5",
        "left_half"
        | "right_half"
        | "top_half"
        | "bottom_half"
        | "top_left_quarter"
        | "top_right_quarter"
        | "bottom_left_quarter"
        | "bottom_right_quarter"
        | "first_third"
        | "center_third"
        | "last_third"
        | "first_two_thirds"
        | "last_two_thirds"
        | "maximize"
        | "center"
        | "custom" => "app-window",
        "next_display" | "previous_display" => "monitor",
        "restore" => "undo-2",
        "layout" => "layout-grid",
        "shell.status" => "terminal",
        "shell.history" => "history",
        "packages.search" | "packages.formula" => "package",
        "packages.upgrade_all" => "arrow-up-from-line",
        "packages.cask" => "app-window",
        "monitor.cpu" => "cpu",
        "monitor.memory" => "activity",
        "monitor.disk" => "hard-drive",
        "monitor.battery" => "battery",
        "monitor.battery.charging" => "battery-charging",
        "monitor.network" => "arrow-left-right",
        "bluetooth.speaker" => "volume-2",
        "bluetooth.keyboard" => "keyboard",
        "bluetooth.mouse" => "mouse",
        "bluetooth.gamepad" | "bluetooth.other" => "bluetooth",
        "bluetooth.phone" | "bluetooth.watch" => "smartphone",
        "bluetooth.computer" => "monitor",
        "wifi.power" => "power",
        "wifi.access" => "compass",
        "wifi.signal.1" | "wifi.signal.2" | "wifi.signal.3" => "wifi",
        "contacts.email" => "mail",
        "contacts.phone" => "phone",
        "calendar.meeting" => "video",
        "calendar.event" => "calendar",
        "reminders.open" | "tasks.open" => "circle",
        "reminders.completed" | "tasks.done" => "check-circle",
        "reminders.add" | "tasks.add" => "plus-circle",
        "app_notes.note" | "notes.note" => "file-text",
        "notes.pinned" => "pin",
        "tasks.window" => "app-window",
        _ => return None,
    };
    Some(name)
}

fn namespace_lucide(key: &str) -> Option<&'static str> {
    let ns = key.split('.').next()?;
    let name = match ns {
        "window" | "windows" | "navigation" => "app-window",
        "store" | "plugins" => "puzzle",
        "snippets" | "text" => "type",
        "quicklinks" => "link",
        "clipboard" => "copy",
        "calendar" => "calendar",
        "files" => "folder",
        "system" => "settings",
        "flash" => "sparkles",
        "timers" => "timer",
        "audio" => "volume-2",
        "network" | "net" => "network",
        "wifi" => "wifi",
        "bluetooth" => "bluetooth",
        "dev" | "devtools" | "dev_tester" | "shell" | "ssh" => "terminal",
        "tool" => "wrench",
        "capture" => "camera",
        "screenshots" => "image",
        "browsers" | "browser" | "web" => "globe",
        "security" | "passwords" | "otp" => "shield-check",
        "media" => "music",
        "notes" | "app_notes" => "file-text",
        "reminders" | "tasks" => "list-checks",
        "contacts" => "user",
        "processes" | "monitor" => "cpu",
        "emoji" => "smile",
        "calculator" => "hash",
        "focus" => "target",
        "dictation" => "mic",
        "studio" => "palette",
        "migrator" => "download",
        "packages" => "package",
        "workspaces" => "layout-grid",
        "projects" => "folder-git-2",
        "obsidian" => "file-text",
        "color" => "pipette",
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn extract_dotted_ids(src: &str, out: &mut BTreeSet<String>) {
        let bytes = src.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                let start = i + 1;
                i = start;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1;
                }
                if i < bytes.len() {
                    let s = &src[start..i];
                    if let Some((a, b)) = s.split_once('.')
                        && !a.is_empty()
                        && !b.is_empty()
                        && !b.contains('.')
                        && a.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
                        && b.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
                        && a.bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                        && b.bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                    {
                        out.insert(s.to_owned());
                    }
                }
            }
            i += 1;
        }
    }

    #[test]
    fn every_linux_command_id_has_non_magnifier_lucide_icon() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../core/flash-core/src/plugins/commands");
        let mut ids = BTreeSet::new();
        for entry in std::fs::read_dir(&dir).expect("read commands dir") {
            let entry = entry.expect("command entry");
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == "table.rs" || name == "table_mac.rs" || name.ends_with("_defs.rs") {
                let text = std::fs::read_to_string(entry.path()).expect("read command file");
                extract_dotted_ids(&text, &mut ids);
            }
        }
        assert!(
            ids.len() > 100,
            "expected full command list, got {}",
            ids.len()
        );
        for id in ids {
            let icon = exact_command_lucide(&id)
                .unwrap_or_else(|| panic!("missing exact Lucide mapping for command {id}"));
            assert!(
                crate::icons_machined::lucide_svg_source(icon).is_some(),
                "missing bundled Lucide SVG '{icon}' for command {id}"
            );
            if id != "files.search" {
                assert_ne!(
                    icon, "search",
                    "command {id} unexpectedly fell back to magnifier icon"
                );
            }
        }
    }

    #[test]
    fn native_store_keys_resolve_to_bundled_lucide_svgs() {
        let keys = [
            "storeicon:native.projects",
            "storeicon:native.obsidian",
            "storeicon:native.homebrew",
            "storeicon:native.winget",
            "storeicon:native.onepassword",
            "storeicon:native.bitwarden",
            "storeicon:native.browsers",
            "storeicon:native.text_in_images",
            "storeicon:native.contacts",
            "storeicon:native.calendar",
            "storeicon:native.reminders",
            "storeicon:native.apple_notes",
            "storeicon:warning",
            "storeicon:finding",
            "storeicon:file",
            "storeicon:publish",
            "storeicon:default",
        ];
        for key in keys {
            let (_, icon) = store_item_icon(key, "", "", false);
            assert_ne!(icon, "search", "store key {key} must not use magnifier");
            assert!(
                crate::icons_machined::lucide_svg_source(icon).is_some(),
                "missing bundled Lucide SVG '{icon}' for store key {key}"
            );
        }
    }
}
