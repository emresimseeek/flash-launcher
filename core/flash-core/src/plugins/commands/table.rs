//! Static macOS and Windows built-in command tables.

use super::extra_defs::{
    COPY_LATEST_SCREENSHOT, NOW_PLAYING, PASTE_LATEST_SCREENSHOT, PLUGINS_CREATE,
    PUBLIC_IP_ADDRESS, SEARCH_BOOKMARKS, SEARCH_BROWSER_HISTORY, SEARCH_BROWSER_TABS,
    SEARCH_SCREENSHOTS, STORE_CHECK, STORE_PUBLISH, WEB_HISTORY,
};
use super::pack16_a_defs::{
    BROWSE_FOLDERS, DEV_TESTER, GIT_REPOS, LARGE_FILES, REGEX_TESTER, SSH_HOSTS,
};
use super::pack16_b_defs::{BATCH_RENAME, FILE_BUFFER};
use super::pack16_c_defs::{DOCKER_CONTAINERS, PASTE_STACK, PASTE_STACK_NEXT};
use super::pack16_d_defs::WORKSPACES;
use super::pack16_e_defs::{OTP_CODES, SHORTCUT_CHEATSHEET};
use super::pack16_f_defs::HYPER_KEY;
use super::pack16_g_defs::IMAGE_TOOLS;
use super::pack30_a_defs::{DESKTOP_TIDY, DUPLICATE_FINDER};
use super::pack30_b_defs::{FOLDER_TEMPLATES, PASSWORD_AUDIT};
use super::pack30_c_defs::{MARKDOWN_TOOLS, SUBNET_CALC};
use super::pack30_d_defs::{ENV_DIFF, HTTP_INSPECTOR};
use super::pack36_a_defs::{DISK_CACHE_HUNTER, FILE_HASH};
use super::pack36_b_defs::{FOLDER_RULES, LAN_DROP};
use super::pack36_c_defs::{ENV_MANAGER, HOSTS_PROFILES};
use super::pack36_d_defs::{ARCHIVE_INSPECTOR, STARTUP_SERVICES};
use super::pack36_e_defs::{APP_LEFTOVERS, CERT_INSPECTOR};
use super::pack36_f_defs::{DIR_COMPARE, GITIGNORE_GEN};
use super::personal_defs::{
    ADD_REMINDER, CALENDAR_CREATE, CALENDAR_JOIN_NEXT, CALENDAR_SCHEDULE, CALENDAR_WINDOW,
    CAPTURE_AREA, CAPTURE_COPY, CAPTURE_SCREEN, CAPTURE_TEXT, CAPTURE_WINDOW, CLEAN_KEYBOARD,
    CREATE_APP_NOTE_MAC, CREATE_APP_NOTE_WIN, CREATE_DAILY_NOTE, FLASH_NOTES, FLASH_TASKS,
    MANAGE_AUTO_QUITS, OPEN_FLOATING_NOTES, RECENT_FILES, SAVE_WINDOW_LAYOUT, SEARCH_APP_NOTES_MAC,
    SEARCH_APP_NOTES_WIN, SEARCH_CONTACTS, SEARCH_DOWNLOADS, SEARCH_EMOJI, SEARCH_REMINDERS,
};
use super::tools_defs::{
    TOOL_AMBIENT_NOISE, TOOL_AUDIO_MIXER, TOOL_AUTO_THEME, TOOL_BATTERY_HEALTH, TOOL_BLUETOOTH_HUD,
    TOOL_BREAK_CURTAIN, TOOL_CAMERA_MIRROR, TOOL_COLOR_LOUPE, TOOL_CURSOR_SPOTLIGHT,
    TOOL_DISPLAY_INSPECTOR, TOOL_FILE_LOCKSMITH, TOOL_FILE_SHELF, TOOL_FLOATING_TIMER,
    TOOL_FOCUS_DIM, TOOL_KEY_VISUALIZER, TOOL_MENUBAR_MONITOR_MAC, TOOL_MENUBAR_MONITOR_WIN,
    TOOL_MENUBAR_ORGANIZER_MAC, TOOL_MENUBAR_ORGANIZER_WIN, TOOL_MIC_MUTE, TOOL_MONITOR_BRIGHTNESS,
    TOOL_NIGHT_DIM, TOOL_PIN_OVERLAY, TOOL_QUICK_CHECKLIST, TOOL_READ_ALOUD, TOOL_SCREEN_DRAW,
    TOOL_SCREEN_RECORDER, TOOL_SCREEN_RULER, TOOL_SCROLL_STITCHER, TOOL_SNAP_ZONES,
    TOOL_TELEPROMPTER, TOOL_VIDEO_TOOLS, TOOL_VISUAL_SWITCHER, TOOL_VOICE_NOTE, TOOL_WORLD_CLOCK,
};
use super::{Command, CommandAction, CommandGroup, Generator, SETTINGS, SequenceStep, WHATS_NEW};
use crate::front_app::FrontNeed;

// One workspace version for every crate, so this names the version the app ships.
const WHATS_NEW_TITLE: &str = concat!("What's New in Flash ", env!("CARGO_PKG_VERSION"));

// Enter on a system command runs it; the footer says so in the same words for each of them.
pub(super) const RUN_COMMAND: &str = "Run Command";

// Emptying the bin deletes the files in it for good; the other system commands either change
// nothing kept or, like a restart, let every app save first.
pub(super) const EMPTY_TRASH: &str = "system.empty_trash";

pub(super) const fn command(
    stable_id: &'static str,
    title: &'static str,
    alt_names: &'static [&'static str],
    action: CommandAction,
    verb: &'static str,
) -> Command {
    grouped(
        stable_id,
        title,
        alt_names,
        action,
        verb,
        CommandGroup::Core,
    )
}

pub(super) const fn grouped(
    stable_id: &'static str,
    title: &'static str,
    alt_names: &'static [&'static str],
    action: CommandAction,
    verb: &'static str,
    group: CommandGroup,
) -> Command {
    Command {
        stable_id,
        title,
        list_title: title,
        alt_names,
        accessory: "",
        verb,
        action,
        group,
        needs: FrontNeed::Any,
    }
}

const fn front_aware(
    stable_id: &'static str,
    title: &'static str,
    alt_names: &'static [&'static str],
    action: CommandAction,
    verb: &'static str,
    group: CommandGroup,
    needs: FrontNeed,
) -> Command {
    Command {
        stable_id,
        title,
        list_title: title,
        alt_names,
        accessory: "",
        verb,
        action,
        group,
        needs,
    }
}

const CLIPBOARD_HISTORY: Command = command(
    "clipboard.history",
    "Clipboard History",
    &[],
    CommandAction::ShowList("clipboard"),
    "Open Clipboard History",
);

const SEARCH_FILES: Command = command(
    "files.search",
    "Search Files",
    &["Find Files"],
    CommandAction::ShowList("files"),
    "Search Files",
);

const SLEEP: Command = command(
    "system.sleep",
    "Sleep",
    &[],
    CommandAction::System("sleep"),
    RUN_COMMAND,
);
const RESTART: Command = command(
    "system.restart",
    "Restart",
    &[],
    CommandAction::System("restart"),
    RUN_COMMAND,
);
const SHUT_DOWN: Command = command(
    "system.shut_down",
    "Shut Down",
    &[],
    CommandAction::System("shut_down"),
    RUN_COMMAND,
);
const SCREEN_SAVER: Command = command(
    "system.screen_saver",
    "Start Screen Saver",
    &[],
    CommandAction::System("screen_saver"),
    RUN_COMMAND,
);
const EJECT_ALL: Command = command(
    "system.eject_all",
    "Eject All Disks",
    &[],
    CommandAction::System("eject_all"),
    RUN_COMMAND,
);
const WHATS_NEW_COMMAND: Command = Command {
    stable_id: WHATS_NEW,
    title: WHATS_NEW_TITLE,
    list_title: "What's New in Flash",
    alt_names: &[],
    accessory: "Release notes",
    verb: "Show Release Notes",
    action: CommandAction::Flash("whats_new"),
    group: CommandGroup::Core,
    needs: FrontNeed::Any,
};
const QUIT: Command = command(
    "flash.quit",
    "Quit Flash",
    &[],
    CommandAction::Flash("quit"),
    "Quit Flash",
);
const RELOAD_APPS: Command = command(
    "flash.reload_apps",
    "Reload Apps",
    &[],
    CommandAction::Flash("reload_apps"),
    "Reload Apps",
);
const VOLUME_UP: Command = grouped(
    "system.volume_up",
    "Volume Up",
    &["Turn Volume Up"],
    CommandAction::System("volume_up"),
    RUN_COMMAND,
    CommandGroup::Media,
);
const VOLUME_DOWN: Command = grouped(
    "system.volume_down",
    "Volume Down",
    &["Turn Volume Down"],
    CommandAction::System("volume_down"),
    RUN_COMMAND,
    CommandGroup::Media,
);
const TOGGLE_MUTE: Command = grouped(
    "system.toggle_mute",
    "Toggle Mute",
    &["Mute", "Unmute"],
    CommandAction::System("toggle_mute"),
    RUN_COMMAND,
    CommandGroup::Media,
);
const PLAY_PAUSE: Command = grouped(
    "system.play_pause",
    "Play/Pause",
    &["Play", "Pause"],
    CommandAction::System("play_pause"),
    RUN_COMMAND,
    CommandGroup::Media,
);
const NEXT_TRACK: Command = grouped(
    "system.next_track",
    "Next Track",
    &[],
    CommandAction::System("next_track"),
    RUN_COMMAND,
    CommandGroup::Media,
);
const PREVIOUS_TRACK: Command = grouped(
    "system.previous_track",
    "Previous Track",
    &[],
    CommandAction::System("previous_track"),
    RUN_COMMAND,
    CommandGroup::Media,
);
const SHOW_DESKTOP: Command = grouped(
    "system.show_desktop",
    "Show Desktop",
    &[],
    CommandAction::System("show_desktop"),
    RUN_COMMAND,
    CommandGroup::Apps,
);
const KILL_PROCESS: Command = grouped(
    "processes.kill",
    "Kill Process",
    &["Kill Port", "Force Quit Process", "End Process", "Port"],
    CommandAction::ShowList("processes"),
    "Search Processes",
    CommandGroup::Processes,
);
const SWITCH_AUDIO_OUTPUT: Command = grouped(
    "audio.output",
    "Switch Audio Output",
    &["Audio Output", "Sound Output", "Speakers", "Output Device"],
    CommandAction::ShowList("audio_output"),
    "Choose Output",
    CommandGroup::AudioDevices,
);
const SWITCH_AUDIO_INPUT: Command = grouped(
    "audio.input",
    "Switch Audio Input",
    &["Audio Input", "Microphone", "Input Device"],
    CommandAction::ShowList("audio_input"),
    "Choose Input",
    CommandGroup::AudioDevices,
);
const SHOW_TIMERS: Command = grouped(
    "timers.show",
    "Timers",
    &["Show Timers", "Running Timers", "Start Timer"],
    CommandAction::ShowList("timers"),
    "Show Timers",
    CommandGroup::Timers,
);
const SELECTED_TEXT: Command = grouped(
    "text.selection",
    "Selected Text",
    &[
        "Change Case",
        "Word Count",
        "Transform Text",
        "Text Actions",
        "Format JSON",
        "Base64",
        "URL Encode",
        "Decode JWT",
        "Hash",
        "SHA-256",
        "MD5",
    ],
    CommandAction::ShowList("text"),
    "Open Selected Text",
    CommandGroup::SelectedText,
);
const GENERATE_UUID: Command = grouped(
    "dev.uuid",
    "Generate UUID",
    &["UUID", "GUID", "UUID v4"],
    CommandAction::Generate(Generator::UuidV4),
    "Copy UUID",
    CommandGroup::DevTools,
);
const GENERATE_UUID_V7: Command = grouped(
    "dev.uuid_v7",
    "Generate UUID v7",
    &["UUIDv7", "Time-Ordered UUID"],
    CommandAction::Generate(Generator::UuidV7),
    "Copy UUID",
    CommandGroup::DevTools,
);
const PICK_COLOR: Command = grouped(
    "color.pick",
    "Pick Color",
    &["Color Picker", "Colour Picker", "Eyedropper"],
    CommandAction::PickColor,
    "Pick Color",
    CommandGroup::ColorPicker,
);
const SWITCH_WINDOWS: Command = grouped(
    "navigation.switch_windows",
    "Switch Windows",
    &[
        "Windows",
        "Window Switcher",
        "Switch Window",
        "Go to Window",
    ],
    CommandAction::ShowList("open_windows"),
    "Search Windows",
    CommandGroup::OpenWindows,
);
const SEARCH_MENU_ITEMS: Command = grouped(
    "navigation.menu_items",
    "Search Menu Items",
    &["Menu Items", "Menu Bar Items", "Menus", "Search Menus"],
    CommandAction::ShowList("menu_items"),
    "Search Menu Items",
    CommandGroup::MenuItems,
);
const CALCULATOR_HISTORY: Command = grouped(
    "calculator.history",
    "Calculator History",
    &["Calculation History", "Calc History"],
    CommandAction::ShowList("calculator"),
    "Open Calculator History",
    CommandGroup::CalcHistory,
);
const SEARCH_PROJECTS: Command = grouped(
    "projects.search",
    "Search Projects",
    &["Recent Projects", "Open Project"],
    CommandAction::ShowList("projects"),
    "Search Projects",
    CommandGroup::Projects,
);
const SEARCH_OBSIDIAN: Command = grouped(
    "obsidian.search",
    "Search Obsidian Notes",
    &["Obsidian", "Obsidian Notes", "Vaults"],
    CommandAction::ShowList("obsidian"),
    "Search Notes",
    CommandGroup::Obsidian,
);
const RUN_SHELL_COMMAND: Command = grouped(
    "shell.run",
    "Run Shell Command",
    &["Shell", "Terminal Command", "Execute Command"],
    CommandAction::SetQuery("> "),
    "Run Shell Command",
    CommandGroup::Shell,
);
const SEARCH_SNIPPETS: Command = grouped(
    "snippets.search",
    "Search Snippets",
    &["Snippets"],
    CommandAction::ShowList("snippets"),
    "Search Snippets",
    CommandGroup::TextRecords,
);
const SEARCH_QUICKLINKS: Command = grouped(
    "quicklinks.search",
    "Search Quicklinks",
    &["Quicklinks"],
    CommandAction::ShowList("quicklinks"),
    "Search Quicklinks",
    CommandGroup::TextRecords,
);
const PASTE_SEQUENTIALLY: Command = grouped(
    "clipboard.paste_sequentially",
    "Paste Sequentially",
    &["Paste Next Clip", "Paste Stack"],
    CommandAction::PasteSequence(SequenceStep::Next),
    "Paste Next Clip",
    CommandGroup::ClipTools,
);
const RESET_PASTE_SEQUENCE: Command = grouped(
    "clipboard.reset_paste_sequence",
    "Reset Paste Sequence",
    &[],
    CommandAction::PasteSequence(SequenceStep::Reset),
    RUN_COMMAND,
    CommandGroup::ClipTools,
);
const CREATE_QR_CODE: Command = grouped(
    "text.qr_code",
    "Create QR Code",
    &["QR Code", "QR"],
    CommandAction::ShowQrCode,
    "Show QR Code",
    CommandGroup::QrCodes,
);
const SYSTEM_MONITOR: Command = grouped(
    "system.monitor",
    "System Monitor",
    &[
        "System Stats",
        "Monitor",
        "CPU",
        "CPU Usage",
        "Memory",
        "RAM",
        "Disk Space",
        "Battery Level",
        "Network Speed",
    ],
    CommandAction::ShowList("monitor"),
    "Show System Monitor",
    CommandGroup::Monitor,
);
const IP_ADDRESS: Command = grouped(
    "network.ip",
    "IP Address",
    &["My IP", "Local IP", "IP", "Network Address"],
    CommandAction::ShowList("ip_addresses"),
    "Show IP Addresses",
    CommandGroup::IpAddresses,
);
const BLUETOOTH_DEVICES: Command = grouped(
    "bluetooth.devices",
    "Bluetooth Devices",
    &[
        "Bluetooth",
        "Connect Bluetooth",
        "Disconnect Bluetooth",
        "Bluetooth Headphones",
        "Headphones",
    ],
    CommandAction::ShowList("bluetooth"),
    "Show Bluetooth Devices",
    CommandGroup::Bluetooth,
);
const WIFI_NETWORKS: Command = grouped(
    "wifi.networks",
    "Wi-Fi",
    &["WiFi", "Wi-Fi Networks", "Wireless", "Join Network"],
    CommandAction::ShowList("wifi"),
    "Show Wi-Fi",
    CommandGroup::Wifi,
);
const TOGGLE_WIFI: Command = grouped(
    "wifi.toggle",
    "Toggle Wi-Fi",
    &["Turn Wi-Fi Off", "Turn Wi-Fi On", "Wi-Fi Off", "Wi-Fi On"],
    CommandAction::System("wifi_toggle"),
    RUN_COMMAND,
    CommandGroup::Wifi,
);
const TOGGLE_DARK_MODE: Command = grouped(
    "system.toggle_dark_mode",
    "Toggle Dark Mode",
    &["Dark Mode", "Light Mode", "Appearance"],
    CommandAction::System("toggle_dark_mode"),
    RUN_COMMAND,
    CommandGroup::DarkMode,
);
const STORE_OPEN: Command = grouped(
    "store.open",
    "Store",
    &["plugins", "plugin store", "install plugins"],
    CommandAction::ShowList("store"),
    "Open Store",
    CommandGroup::Store,
);
// Rows are only ever appended: a slot number is where frecency and aliases find an item inside
// one view, and the stable ids are item keys users have written into config.toml.
pub(crate) const MAC_COUNT: usize = 158;
pub(crate) const WINDOWS_COUNT: usize = 152;
#[cfg(not(target_os = "windows"))]
pub(crate) const COUNT: usize = MAC_COUNT;
#[cfg(target_os = "windows")]
pub(crate) const COUNT: usize = WINDOWS_COUNT;

// Titles follow each OS's own words. Both tables are always compiled so one test can hold them
// to the same ids and actions.
#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS table is only read on macOS and by the table tests"
    )
)]
pub(crate) static MAC_COMMANDS: [Command; MAC_COUNT] = [
    command(
        "system.lock",
        "Lock Screen",
        &[],
        CommandAction::System("lock"),
        RUN_COMMAND,
    ),
    SLEEP,
    command(
        EMPTY_TRASH,
        "Empty Trash",
        &[],
        CommandAction::System("empty_trash"),
        RUN_COMMAND,
    ),
    CLIPBOARD_HISTORY,
    RESTART,
    SHUT_DOWN,
    command(
        "system.log_out",
        "Log Out",
        &[],
        CommandAction::System("log_out"),
        RUN_COMMAND,
    ),
    SCREEN_SAVER,
    command(
        "system.sleep_displays",
        "Sleep Displays",
        &[],
        CommandAction::System("sleep_displays"),
        RUN_COMMAND,
    ),
    EJECT_ALL,
    command(
        SETTINGS,
        "Flash Settings",
        &["Preferences"],
        CommandAction::Flash("settings"),
        "Open Settings",
    ),
    WHATS_NEW_COMMAND,
    QUIT,
    RELOAD_APPS,
    SEARCH_FILES,
    VOLUME_UP,
    VOLUME_DOWN,
    TOGGLE_MUTE,
    PLAY_PAUSE,
    NEXT_TRACK,
    PREVIOUS_TRACK,
    grouped(
        "system.quit_all_apps",
        "Quit All Apps",
        &["Quit All Applications"],
        CommandAction::System("quit_all_apps"),
        RUN_COMMAND,
        CommandGroup::Apps,
    ),
    SHOW_DESKTOP,
    grouped(
        "system.unhide_all_apps",
        "Unhide All Apps",
        &["Show All Apps"],
        CommandAction::System("unhide_all_apps"),
        RUN_COMMAND,
        CommandGroup::Apps,
    ),
    grouped(
        "system.toggle_hidden_files",
        "Toggle Hidden Files",
        &["Show Hidden Files"],
        CommandAction::System("toggle_hidden_files"),
        RUN_COMMAND,
        CommandGroup::HiddenFiles,
    ),
    KILL_PROCESS,
    SWITCH_AUDIO_OUTPUT,
    SWITCH_AUDIO_INPUT,
    SHOW_TIMERS,
    SELECTED_TEXT,
    GENERATE_UUID,
    GENERATE_UUID_V7,
    PICK_COLOR,
    SWITCH_WINDOWS,
    SEARCH_MENU_ITEMS,
    CALCULATOR_HISTORY,
    SEARCH_PROJECTS,
    SEARCH_OBSIDIAN,
    RUN_SHELL_COMMAND,
    SEARCH_SNIPPETS,
    SEARCH_QUICKLINKS,
    PASTE_SEQUENTIALLY,
    RESET_PASTE_SEQUENCE,
    CREATE_QR_CODE,
    SYSTEM_MONITOR,
    IP_ADDRESS,
    BLUETOOTH_DEVICES,
    WIFI_NETWORKS,
    TOGGLE_WIFI,
    TOGGLE_DARK_MODE,
    STORE_OPEN,
    STORE_CHECK,
    STORE_PUBLISH,
    front_aware(
        "files.selection",
        "Finder Selection",
        &["Selected Files", "Selected Items", "Selection"],
        CommandAction::AppObjects("selection"),
        "Show Selection",
        CommandGroup::FileSelection,
        FrontNeed::FileManager,
    ),
    PUBLIC_IP_ADDRESS,
    PLUGINS_CREATE,
    front_aware(
        "browser.current_tab",
        "Current Tab",
        &[
            "Tab",
            "Page",
            "URL",
            "Copy URL",
            "Copy Link",
            "Markdown Link",
            "Reading List",
        ],
        CommandAction::AppObjects("tab"),
        "Show Tab",
        CommandGroup::FrontTab,
        FrontNeed::Browser,
    ),
    NOW_PLAYING,
    SEARCH_BROWSER_HISTORY,
    SEARCH_BOOKMARKS,
    WEB_HISTORY,
    SEARCH_BROWSER_TABS,
    SEARCH_SCREENSHOTS,
    PASTE_LATEST_SCREENSHOT,
    COPY_LATEST_SCREENSHOT,
    CAPTURE_AREA,
    CAPTURE_WINDOW,
    CAPTURE_SCREEN,
    CAPTURE_TEXT,
    SEARCH_CONTACTS,
    CALENDAR_SCHEDULE,
    CALENDAR_WINDOW,
    CALENDAR_JOIN_NEXT,
    SEARCH_REMINDERS,
    ADD_REMINDER,
    CALENDAR_CREATE,
    SEARCH_APP_NOTES_MAC,
    CREATE_APP_NOTE_MAC,
    SEARCH_EMOJI,
    SEARCH_DOWNLOADS,
    RECENT_FILES,
    CLEAN_KEYBOARD,
    FLASH_NOTES,
    OPEN_FLOATING_NOTES,
    FLASH_TASKS,
    BROWSE_FOLDERS,
    LARGE_FILES,
    GIT_REPOS,
    SSH_HOSTS,
    DEV_TESTER,
    REGEX_TESTER,
    FILE_BUFFER,
    BATCH_RENAME,
    DOCKER_CONTAINERS,
    PASTE_STACK,
    PASTE_STACK_NEXT,
    HYPER_KEY,
    WORKSPACES,
    SHORTCUT_CHEATSHEET,
    OTP_CODES,
    IMAGE_TOOLS,
    DISK_CACHE_HUNTER,
    FILE_HASH,
    FOLDER_RULES,
    LAN_DROP,
    HOSTS_PROFILES,
    ENV_MANAGER,
    DUPLICATE_FINDER,
    DESKTOP_TIDY,
    STARTUP_SERVICES,
    ARCHIVE_INSPECTOR,
    APP_LEFTOVERS,
    CERT_INSPECTOR,
    FOLDER_TEMPLATES,
    PASSWORD_AUDIT,
    DIR_COMPARE,
    GITIGNORE_GEN,
    MARKDOWN_TOOLS,
    SUBNET_CALC,
    ENV_DIFF,
    HTTP_INSPECTOR,
    TOOL_SCREEN_RECORDER,
    TOOL_SCREEN_RULER,
    TOOL_SCREEN_DRAW,
    TOOL_PIN_OVERLAY,
    TOOL_SCROLL_STITCHER,
    TOOL_CAMERA_MIRROR,
    TOOL_FILE_SHELF,
    TOOL_AUDIO_MIXER,
    TOOL_MONITOR_BRIGHTNESS,
    TOOL_NIGHT_DIM,
    TOOL_BLUETOOTH_HUD,
    TOOL_BATTERY_HEALTH,
    TOOL_VIDEO_TOOLS,
    TOOL_CURSOR_SPOTLIGHT,
    TOOL_KEY_VISUALIZER,
    TOOL_TELEPROMPTER,
    TOOL_AMBIENT_NOISE,
    TOOL_WORLD_CLOCK,
    TOOL_QUICK_CHECKLIST,
    TOOL_AUTO_THEME,
    TOOL_VISUAL_SWITCHER,
    TOOL_FILE_LOCKSMITH,
    TOOL_MENUBAR_ORGANIZER_MAC,
    TOOL_MENUBAR_MONITOR_MAC,
    TOOL_VOICE_NOTE,
    TOOL_READ_ALOUD,
    TOOL_SNAP_ZONES,
    TOOL_FOCUS_DIM,
    TOOL_BREAK_CURTAIN,
    TOOL_FLOATING_TIMER,
    TOOL_DISPLAY_INSPECTOR,
    TOOL_MIC_MUTE,
    TOOL_COLOR_LOUPE,
    CAPTURE_COPY,
    CREATE_DAILY_NOTE,
    SAVE_WINDOW_LAYOUT,
    MANAGE_AUTO_QUITS,
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows table is only read on Windows and by the table tests"
    )
)]
pub(crate) static WINDOWS_COMMANDS: [Command; WINDOWS_COUNT] = [
    command(
        "system.lock",
        "Lock",
        &[],
        CommandAction::System("lock"),
        RUN_COMMAND,
    ),
    SLEEP,
    command(
        EMPTY_TRASH,
        "Empty Recycle Bin",
        &["Empty Trash"],
        CommandAction::System("empty_trash"),
        RUN_COMMAND,
    ),
    CLIPBOARD_HISTORY,
    RESTART,
    SHUT_DOWN,
    command(
        "system.log_out",
        "Sign Out",
        &["Log Out"],
        CommandAction::System("log_out"),
        RUN_COMMAND,
    ),
    SCREEN_SAVER,
    command(
        "system.sleep_displays",
        "Turn Off Display",
        &["Sleep Displays"],
        CommandAction::System("sleep_displays"),
        RUN_COMMAND,
    ),
    EJECT_ALL,
    command(
        SETTINGS,
        "Flash Settings",
        &[],
        CommandAction::Flash("settings"),
        "Open Settings",
    ),
    WHATS_NEW_COMMAND,
    QUIT,
    RELOAD_APPS,
    SEARCH_FILES,
    VOLUME_UP,
    VOLUME_DOWN,
    TOGGLE_MUTE,
    PLAY_PAUSE,
    NEXT_TRACK,
    PREVIOUS_TRACK,
    grouped(
        "system.quit_all_apps",
        "Close All Apps",
        &["Quit All Applications"],
        CommandAction::System("quit_all_apps"),
        RUN_COMMAND,
        CommandGroup::Apps,
    ),
    SHOW_DESKTOP,
    grouped(
        "system.unhide_all_apps",
        "Restore All Windows",
        &["Show All Apps"],
        CommandAction::System("unhide_all_apps"),
        RUN_COMMAND,
        CommandGroup::Apps,
    ),
    grouped(
        "system.toggle_hidden_files",
        "Toggle Hidden Items",
        &["Show Hidden Files", "Toggle Hidden Files"],
        CommandAction::System("toggle_hidden_files"),
        RUN_COMMAND,
        CommandGroup::HiddenFiles,
    ),
    KILL_PROCESS,
    SWITCH_AUDIO_OUTPUT,
    SWITCH_AUDIO_INPUT,
    SHOW_TIMERS,
    SELECTED_TEXT,
    GENERATE_UUID,
    GENERATE_UUID_V7,
    PICK_COLOR,
    SWITCH_WINDOWS,
    SEARCH_MENU_ITEMS,
    CALCULATOR_HISTORY,
    SEARCH_PROJECTS,
    SEARCH_OBSIDIAN,
    RUN_SHELL_COMMAND,
    SEARCH_SNIPPETS,
    SEARCH_QUICKLINKS,
    PASTE_SEQUENTIALLY,
    RESET_PASTE_SEQUENCE,
    CREATE_QR_CODE,
    SYSTEM_MONITOR,
    IP_ADDRESS,
    BLUETOOTH_DEVICES,
    WIFI_NETWORKS,
    TOGGLE_WIFI,
    TOGGLE_DARK_MODE,
    STORE_OPEN,
    STORE_CHECK,
    STORE_PUBLISH,
    front_aware(
        "files.selection",
        "Explorer Selection",
        &["Selected Files", "Selected Items", "Selection"],
        CommandAction::AppObjects("selection"),
        "Show Selection",
        CommandGroup::FileSelection,
        FrontNeed::FileManager,
    ),
    PUBLIC_IP_ADDRESS,
    PLUGINS_CREATE,
    front_aware(
        "browser.current_tab",
        "Current Tab",
        &[
            "Tab",
            "Page",
            "URL",
            "Copy URL",
            "Copy Link",
            "Markdown Link",
            "Reading List",
        ],
        CommandAction::AppObjects("tab"),
        "Show Tab",
        CommandGroup::FrontTab,
        FrontNeed::Browser,
    ),
    NOW_PLAYING,
    SEARCH_BROWSER_HISTORY,
    SEARCH_BOOKMARKS,
    WEB_HISTORY,
    SEARCH_BROWSER_TABS,
    SEARCH_SCREENSHOTS,
    PASTE_LATEST_SCREENSHOT,
    COPY_LATEST_SCREENSHOT,
    CALENDAR_SCHEDULE,
    CALENDAR_WINDOW,
    CALENDAR_JOIN_NEXT,
    CALENDAR_CREATE,
    SEARCH_APP_NOTES_WIN,
    CREATE_APP_NOTE_WIN,
    SEARCH_EMOJI,
    SEARCH_DOWNLOADS,
    RECENT_FILES,
    CLEAN_KEYBOARD,
    FLASH_NOTES,
    OPEN_FLOATING_NOTES,
    FLASH_TASKS,
    BROWSE_FOLDERS,
    LARGE_FILES,
    GIT_REPOS,
    SSH_HOSTS,
    DEV_TESTER,
    REGEX_TESTER,
    FILE_BUFFER,
    BATCH_RENAME,
    DOCKER_CONTAINERS,
    PASTE_STACK,
    PASTE_STACK_NEXT,
    HYPER_KEY,
    WORKSPACES,
    SHORTCUT_CHEATSHEET,
    OTP_CODES,
    IMAGE_TOOLS,
    DISK_CACHE_HUNTER,
    FILE_HASH,
    FOLDER_RULES,
    LAN_DROP,
    HOSTS_PROFILES,
    ENV_MANAGER,
    DUPLICATE_FINDER,
    DESKTOP_TIDY,
    STARTUP_SERVICES,
    ARCHIVE_INSPECTOR,
    APP_LEFTOVERS,
    CERT_INSPECTOR,
    FOLDER_TEMPLATES,
    PASSWORD_AUDIT,
    DIR_COMPARE,
    GITIGNORE_GEN,
    MARKDOWN_TOOLS,
    SUBNET_CALC,
    ENV_DIFF,
    HTTP_INSPECTOR,
    TOOL_SCREEN_RECORDER,
    TOOL_SCREEN_RULER,
    TOOL_SCREEN_DRAW,
    TOOL_PIN_OVERLAY,
    TOOL_SCROLL_STITCHER,
    TOOL_CAMERA_MIRROR,
    TOOL_FILE_SHELF,
    TOOL_AUDIO_MIXER,
    TOOL_MONITOR_BRIGHTNESS,
    TOOL_NIGHT_DIM,
    TOOL_BLUETOOTH_HUD,
    TOOL_BATTERY_HEALTH,
    TOOL_VIDEO_TOOLS,
    TOOL_CURSOR_SPOTLIGHT,
    TOOL_KEY_VISUALIZER,
    TOOL_TELEPROMPTER,
    TOOL_AMBIENT_NOISE,
    TOOL_WORLD_CLOCK,
    TOOL_QUICK_CHECKLIST,
    TOOL_AUTO_THEME,
    TOOL_VISUAL_SWITCHER,
    TOOL_FILE_LOCKSMITH,
    TOOL_MENUBAR_ORGANIZER_WIN,
    TOOL_MENUBAR_MONITOR_WIN,
    TOOL_VOICE_NOTE,
    TOOL_READ_ALOUD,
    TOOL_SNAP_ZONES,
    TOOL_FOCUS_DIM,
    TOOL_BREAK_CURTAIN,
    TOOL_FLOATING_TIMER,
    TOOL_DISPLAY_INSPECTOR,
    TOOL_MIC_MUTE,
    TOOL_COLOR_LOUPE,
    CAPTURE_AREA,
    CAPTURE_COPY,
    CREATE_DAILY_NOTE,
    SAVE_WINDOW_LAYOUT,
    MANAGE_AUTO_QUITS,
];

#[cfg(not(target_os = "windows"))]
pub(super) static COMMANDS: &[Command; COUNT] = &MAC_COMMANDS;
#[cfg(target_os = "windows")]
pub(super) static COMMANDS: &[Command; COUNT] = &WINDOWS_COMMANDS;
