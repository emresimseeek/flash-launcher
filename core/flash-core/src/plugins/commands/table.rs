//! Shared built-in command helpers and platform table selection.

#[cfg(any(not(target_os = "windows"), test))]
pub(crate) use super::table_mac::MAC_COMMANDS;
#[cfg(any(target_os = "windows", test))]
pub(crate) use super::table_win::WINDOWS_COMMANDS;

use super::{Command, CommandAction, CommandGroup, Generator, SequenceStep, WHATS_NEW};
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

pub(super) const fn front_aware(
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

pub(super) const CLIPBOARD_HISTORY: Command = command(
    "clipboard.history",
    "Clipboard History",
    &[],
    CommandAction::ShowList("clipboard"),
    "Open Clipboard History",
);

pub(super) const SEARCH_FILES: Command = command(
    "files.search",
    "Search Files",
    &["Find Files"],
    CommandAction::ShowList("files"),
    "Search Files",
);

pub(super) const SLEEP: Command = command(
    "system.sleep",
    "Sleep",
    &[],
    CommandAction::System("sleep"),
    RUN_COMMAND,
);
pub(super) const RESTART: Command = command(
    "system.restart",
    "Restart",
    &[],
    CommandAction::System("restart"),
    RUN_COMMAND,
);
pub(super) const SHUT_DOWN: Command = command(
    "system.shut_down",
    "Shut Down",
    &[],
    CommandAction::System("shut_down"),
    RUN_COMMAND,
);
pub(super) const SCREEN_SAVER: Command = command(
    "system.screen_saver",
    "Start Screen Saver",
    &[],
    CommandAction::System("screen_saver"),
    RUN_COMMAND,
);
pub(super) const EJECT_ALL: Command = command(
    "system.eject_all",
    "Eject All Disks",
    &[],
    CommandAction::System("eject_all"),
    RUN_COMMAND,
);
pub(super) const WHATS_NEW_COMMAND: Command = Command {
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
pub(super) const QUIT: Command = command(
    "flash.quit",
    "Quit Flash",
    &[],
    CommandAction::Flash("quit"),
    "Quit Flash",
);
pub(super) const RELOAD_APPS: Command = command(
    "flash.reload_apps",
    "Reload Apps",
    &[],
    CommandAction::Flash("reload_apps"),
    "Reload Apps",
);
pub(super) const VOLUME_UP: Command = grouped(
    "system.volume_up",
    "Volume Up",
    &["Turn Volume Up"],
    CommandAction::System("volume_up"),
    RUN_COMMAND,
    CommandGroup::Media,
);
pub(super) const VOLUME_DOWN: Command = grouped(
    "system.volume_down",
    "Volume Down",
    &["Turn Volume Down"],
    CommandAction::System("volume_down"),
    RUN_COMMAND,
    CommandGroup::Media,
);
pub(super) const TOGGLE_MUTE: Command = grouped(
    "system.toggle_mute",
    "Toggle Mute",
    &["Mute", "Unmute"],
    CommandAction::System("toggle_mute"),
    RUN_COMMAND,
    CommandGroup::Media,
);
pub(super) const PLAY_PAUSE: Command = grouped(
    "system.play_pause",
    "Play/Pause",
    &["Play", "Pause"],
    CommandAction::System("play_pause"),
    RUN_COMMAND,
    CommandGroup::Media,
);
pub(super) const NEXT_TRACK: Command = grouped(
    "system.next_track",
    "Next Track",
    &[],
    CommandAction::System("next_track"),
    RUN_COMMAND,
    CommandGroup::Media,
);
pub(super) const PREVIOUS_TRACK: Command = grouped(
    "system.previous_track",
    "Previous Track",
    &[],
    CommandAction::System("previous_track"),
    RUN_COMMAND,
    CommandGroup::Media,
);
pub(super) const SHOW_DESKTOP: Command = grouped(
    "system.show_desktop",
    "Show Desktop",
    &[],
    CommandAction::System("show_desktop"),
    RUN_COMMAND,
    CommandGroup::Apps,
);
pub(super) const KILL_PROCESS: Command = grouped(
    "processes.kill",
    "Kill Process",
    &["Kill Port", "Force Quit Process", "End Process", "Port"],
    CommandAction::ShowList("processes"),
    "Search Processes",
    CommandGroup::Processes,
);
pub(super) const SWITCH_AUDIO_OUTPUT: Command = grouped(
    "audio.output",
    "Switch Audio Output",
    &["Audio Output", "Sound Output", "Speakers", "Output Device"],
    CommandAction::ShowList("audio_output"),
    "Choose Output",
    CommandGroup::AudioDevices,
);
pub(super) const SWITCH_AUDIO_INPUT: Command = grouped(
    "audio.input",
    "Switch Audio Input",
    &["Audio Input", "Microphone", "Input Device"],
    CommandAction::ShowList("audio_input"),
    "Choose Input",
    CommandGroup::AudioDevices,
);
pub(super) const SHOW_TIMERS: Command = grouped(
    "timers.show",
    "Timers",
    &["Show Timers", "Running Timers", "Start Timer"],
    CommandAction::ShowList("timers"),
    "Show Timers",
    CommandGroup::Timers,
);
pub(super) const SELECTED_TEXT: Command = grouped(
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
pub(super) const GENERATE_UUID: Command = grouped(
    "dev.uuid",
    "Generate UUID",
    &["UUID", "GUID", "UUID v4"],
    CommandAction::Generate(Generator::UuidV4),
    "Copy UUID",
    CommandGroup::DevTools,
);
pub(super) const GENERATE_UUID_V7: Command = grouped(
    "dev.uuid_v7",
    "Generate UUID v7",
    &["UUIDv7", "Time-Ordered UUID"],
    CommandAction::Generate(Generator::UuidV7),
    "Copy UUID",
    CommandGroup::DevTools,
);
pub(super) const PICK_COLOR: Command = grouped(
    "color.pick",
    "Pick Color",
    &["Color Picker", "Colour Picker", "Eyedropper"],
    CommandAction::PickColor,
    "Pick Color",
    CommandGroup::ColorPicker,
);
pub(super) const SWITCH_WINDOWS: Command = grouped(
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
pub(super) const SEARCH_MENU_ITEMS: Command = grouped(
    "navigation.menu_items",
    "Search Menu Items",
    &["Menu Items", "Menu Bar Items", "Menus", "Search Menus"],
    CommandAction::ShowList("menu_items"),
    "Search Menu Items",
    CommandGroup::MenuItems,
);
pub(super) const CALCULATOR_HISTORY: Command = grouped(
    "calculator.history",
    "Calculator History",
    &["Calculation History", "Calc History"],
    CommandAction::ShowList("calculator"),
    "Open Calculator History",
    CommandGroup::CalcHistory,
);
pub(super) const SEARCH_PROJECTS: Command = grouped(
    "projects.search",
    "Search Projects",
    &["Recent Projects", "Open Project"],
    CommandAction::ShowList("projects"),
    "Search Projects",
    CommandGroup::Projects,
);
pub(super) const SEARCH_OBSIDIAN: Command = grouped(
    "obsidian.search",
    "Search Obsidian Notes",
    &["Obsidian", "Obsidian Notes", "Vaults"],
    CommandAction::ShowList("obsidian"),
    "Search Notes",
    CommandGroup::Obsidian,
);
pub(super) const RUN_SHELL_COMMAND: Command = grouped(
    "shell.run",
    "Run Shell Command",
    &["Shell", "Terminal Command", "Execute Command"],
    CommandAction::SetQuery("> "),
    "Run Shell Command",
    CommandGroup::Shell,
);
pub(super) const SEARCH_SNIPPETS: Command = grouped(
    "snippets.search",
    "Search Snippets",
    &["Snippets"],
    CommandAction::ShowList("snippets"),
    "Search Snippets",
    CommandGroup::TextRecords,
);
pub(super) const SEARCH_QUICKLINKS: Command = grouped(
    "quicklinks.search",
    "Search Quicklinks",
    &["Quicklinks"],
    CommandAction::ShowList("quicklinks"),
    "Search Quicklinks",
    CommandGroup::TextRecords,
);
pub(super) const PASTE_SEQUENTIALLY: Command = grouped(
    "clipboard.paste_sequentially",
    "Paste Sequentially",
    &["Paste Next Clip", "Paste Stack"],
    CommandAction::PasteSequence(SequenceStep::Next),
    "Paste Next Clip",
    CommandGroup::ClipTools,
);
pub(super) const RESET_PASTE_SEQUENCE: Command = grouped(
    "clipboard.reset_paste_sequence",
    "Reset Paste Sequence",
    &[],
    CommandAction::PasteSequence(SequenceStep::Reset),
    RUN_COMMAND,
    CommandGroup::ClipTools,
);
pub(super) const CREATE_QR_CODE: Command = grouped(
    "text.qr_code",
    "Create QR Code",
    &["QR Code", "QR"],
    CommandAction::ShowQrCode,
    "Show QR Code",
    CommandGroup::QrCodes,
);
pub(super) const SYSTEM_MONITOR: Command = grouped(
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

// Rows are only ever appended: a slot number is where frecency and aliases find an item inside
// one view, and the stable ids are item keys users have written into config.toml.
pub(crate) const MAC_COUNT: usize = 173;
pub(crate) const WINDOWS_COUNT: usize = 173;
#[cfg(not(target_os = "windows"))]
pub(crate) const COUNT: usize = MAC_COUNT;
#[cfg(target_os = "windows")]
pub(crate) const COUNT: usize = WINDOWS_COUNT;

#[cfg(not(target_os = "windows"))]
pub(super) static COMMANDS: &[Command; COUNT] = &MAC_COMMANDS;
#[cfg(target_os = "windows")]
pub(super) static COMMANDS: &[Command; COUNT] = &WINDOWS_COMMANDS;
