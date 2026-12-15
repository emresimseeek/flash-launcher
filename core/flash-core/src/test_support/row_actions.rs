//! Golden-table builders, list-block readers and fixture for the row-actions tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use std::borrow::Cow;

use crate::abi::Pick;
use crate::clock::CoreClock;
use crate::core::Core;
use crate::plugins::commands::{self, Command, MAC_COMMANDS, MAC_COUNT, WINDOWS_COMMANDS};
use crate::plugins::{apps, files};
use crate::row_actions::{ActionSpec, ActionsOut, RowAction, RowActionKind as K, RowPlace};
use crate::test_support::block::u32_at;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::records::app;
use crate::test_support::start::{T0, config, temp_dir_in};

/// One entry as plain data: kind, pick, title, footer, `(key, modifiers)` and flags.
pub(crate) type E = (K, Pick, &'static str, &'static str, Option<(u32, u32)>, u32);
/// An entry without its words: kind, pick, `(key, modifiers)`, flags and whether it has footer
/// words.
pub(crate) type Shape = (K, Pick, Option<(u32, u32)>, u32, bool);

pub(crate) const P: Pick = Pick::Primary;
pub(crate) const A: Pick = Pick::Alternate;
pub(crate) const RET: Option<(u32, u32)> = Some((1, 0));
pub(crate) const CMD_RET: Option<(u32, u32)> = Some((1, 1));
pub(crate) const CMD_SHIFT_P: Option<(u32, u32)> = Some((80, 3));
pub(crate) const CMD_SHIFT_H: Option<(u32, u32)> = Some((72, 3));
pub(crate) const CMD_SHIFT_C: Option<(u32, u32)> = Some((67, 3));
pub(crate) const CMD_ALT_UP: Option<(u32, u32)> = Some((3, 5));
pub(crate) const CMD_ALT_DOWN: Option<(u32, u32)> = Some((4, 5));
pub(crate) const CMD_BACKSPACE: Option<(u32, u32)> = Some((2, 1));
pub(crate) const CMD_Y: Option<(u32, u32)> = Some((89, 1));

pub(crate) const PIN: E = (K::Pin, P, "Pin", "", CMD_SHIFT_P, 0);
pub(crate) const UNPIN: E = (K::Unpin, P, "Unpin", "", CMD_SHIFT_P, 0);
pub(crate) const HIDE: E = (
    K::HideSuggestion,
    P,
    "Remove from Suggestions",
    "",
    CMD_SHIFT_H,
    0,
);
pub(crate) const UP: E = (K::MoveUp, P, "Move Up", "", CMD_ALT_UP, 0);
pub(crate) const DOWN: E = (K::MoveDown, P, "Move Down", "", CMD_ALT_DOWN, 0);
pub(crate) const ALIAS: E = (K::AddAlias, P, "Add Alias\u{2026}", "", None, 0);
pub(crate) const HOTKEY: E = (K::SetHotkey, P, "Set Hotkey\u{2026}", "", None, 0);

pub(crate) const PLACES: [RowPlace; 5] = [
    RowPlace::Search,
    RowPlace::Flash,
    RowPlace::Pinned,
    RowPlace::Suggested,
    RowPlace::Commands,
];

/// Both systems' reveal entries with the words each one's file manager has.
pub(crate) const REVEALS: [(&str, &[ActionSpec], &str); 2] = [
    ("mac", &apps::MAC_REVEAL, "Show in Finder"),
    ("windows", &apps::WINDOWS_REVEAL, "Show in File Explorer"),
];

pub(crate) fn for_each_place(mut f: impl FnMut(RowPlace, bool, &str)) {
    for place in PLACES {
        for pinned in [false, true] {
            let at = format!("{place:?} pinned={pinned}");
            f(place, pinned, &at);
        }
    }
}

pub(crate) fn plain(list: &[RowAction]) -> Vec<E> {
    list.iter()
        .map(|a| {
            let Cow::Borrowed(title) = a.title else {
                panic!("expected static title in golden row-action table")
            };
            let Cow::Borrowed(footer) = a.footer else {
                panic!("expected static footer in golden row-action table")
            };
            (
                a.kind,
                a.pick,
                title,
                footer,
                a.shortcut.map(|s| (s.key.code(), s.mods)),
                a.flags,
            )
        })
        .collect()
}

pub(crate) fn raw_table(table: &[ActionSpec], place: RowPlace, pinned: bool) -> Vec<RowAction> {
    let mut out = ActionsOut::new(place, pinned);
    out.extend(table);
    out.finish()
}

pub(crate) fn raw_command(command: &Command, place: RowPlace, pinned: bool) -> Vec<RowAction> {
    let mut out = ActionsOut::new(place, pinned);
    commands::command_actions(command, place, &mut out);
    out.finish()
}

pub(crate) fn raw_files(
    table: &[RowAction; 4],
    is_dir: bool,
    place: RowPlace,
    pinned: bool,
) -> Vec<RowAction> {
    let mut out = ActionsOut::new(place, pinned);
    files::file_actions(table, is_dir, false, &mut out);
    out.finish()
}

pub(crate) fn raw_app(
    reveal: &[ActionSpec],
    has_file: bool,
    place: RowPlace,
    pinned: bool,
) -> Vec<RowAction> {
    let mut out = ActionsOut::new(place, pinned);
    let tables = apps::AppTables {
        reveal,
        after_reveal_extended: &[],
        after_common_extended: &[],
        file_extra: &[],
        show_info: &[],
        tail_extended: &[],
    };
    apps::app_actions(&tables, has_file, false, &mut out);
    out.finish()
}

pub(crate) fn of_table(table: &[ActionSpec], place: RowPlace, pinned: bool) -> Vec<E> {
    plain(&raw_table(table, place, pinned))
}

pub(crate) fn of_command(command: &Command, place: RowPlace, pinned: bool) -> Vec<E> {
    plain(&raw_command(command, place, pinned))
}

pub(crate) fn of_files(
    table: &[RowAction; 4],
    is_dir: bool,
    place: RowPlace,
    pinned: bool,
) -> Vec<E> {
    plain(&raw_files(table, is_dir, place, pinned))
}

pub(crate) fn of_app(
    reveal: &[ActionSpec],
    has_file: bool,
    place: RowPlace,
    pinned: bool,
) -> Vec<E> {
    plain(&raw_app(reveal, has_file, place, pinned))
}

pub(crate) fn command<'a>(table: &'a [Command], id: &str) -> &'a Command {
    table.iter().find(|c| c.stable_id == id).unwrap()
}

pub(crate) fn enter(words: &'static str) -> E {
    (K::Activate, P, words, words, RET, 0)
}

pub(crate) fn pin(pinned: bool) -> E {
    if pinned { UNPIN } else { PIN }
}

pub(crate) fn moves(place: RowPlace) -> Vec<E> {
    if place == RowPlace::Pinned {
        vec![UP, DOWN]
    } else {
        Vec::new()
    }
}

pub(crate) fn hide(place: RowPlace) -> Vec<E> {
    if place == RowPlace::Suggested {
        vec![HIDE]
    } else {
        Vec::new()
    }
}

/// An app row's list; `reveal` is `None` for an app without a file, which has nothing to show.
pub(crate) fn app_row(reveal: Option<&'static str>, place: RowPlace, pinned: bool) -> Vec<E> {
    let mut want = vec![enter("Open Application")];
    want.extend(reveal.map(|r| (K::Activate, A, r, r, CMD_RET, 0)));
    want.push(pin(pinned));
    want.extend(hide(place));
    want.extend([
        ALIAS,
        HOTKEY,
        (K::CopyName, P, "Copy Name", "", CMD_SHIFT_C, 0),
    ]);
    want.extend(moves(place));
    want
}

/// A command row's list; `flags` are its Run entry's.
pub(crate) fn command_row(verb: &'static str, flags: u32, place: RowPlace, pinned: bool) -> Vec<E> {
    let mut want = vec![(K::Activate, P, verb, verb, RET, flags), pin(pinned)];
    want.extend(hide(place));
    want.extend([ALIAS, HOTKEY]);
    want.extend(moves(place));
    want
}

const MAC_VERBS: [(&str, &str); MAC_COUNT] = [
    ("system.lock", "Run Command"),
    ("system.sleep", "Run Command"),
    ("system.empty_trash", "Run Command"),
    ("clipboard.history", "Open Clipboard History"),
    ("system.restart", "Run Command"),
    ("system.shut_down", "Run Command"),
    ("system.log_out", "Run Command"),
    ("system.screen_saver", "Run Command"),
    ("system.sleep_displays", "Run Command"),
    ("system.eject_all", "Run Command"),
    ("flash.settings", "Open Settings"),
    ("flash.whats_new", "Show Release Notes"),
    ("flash.quit", "Quit Flash"),
    ("flash.reload_apps", "Reload Apps"),
    ("files.search", "Search Files"),
    ("system.volume_up", "Run Command"),
    ("system.volume_down", "Run Command"),
    ("system.toggle_mute", "Run Command"),
    ("system.play_pause", "Run Command"),
    ("system.next_track", "Run Command"),
    ("system.previous_track", "Run Command"),
    ("system.quit_all_apps", "Run Command"),
    ("system.show_desktop", "Run Command"),
    ("system.unhide_all_apps", "Run Command"),
    ("system.toggle_hidden_files", "Run Command"),
    ("processes.kill", "Search Processes"),
    ("audio.output", "Choose Output"),
    ("audio.input", "Choose Input"),
    ("timers.show", "Show Timers"),
    ("text.selection", "Open Selected Text"),
    ("dev.uuid", "Copy UUID"),
    ("dev.uuid_v7", "Copy UUID"),
    ("color.pick", "Pick Color"),
    ("navigation.switch_windows", "Search Windows"),
    ("navigation.menu_items", "Search Menu Items"),
    ("calculator.history", "Open Calculator History"),
    ("projects.search", "Search Projects"),
    ("obsidian.search", "Search Notes"),
    ("shell.run", "Run Shell Command"),
    ("snippets.search", "Search Snippets"),
    ("quicklinks.search", "Search Quicklinks"),
    ("clipboard.paste_sequentially", "Paste Next Clip"),
    ("clipboard.reset_paste_sequence", "Run Command"),
    ("text.qr_code", "Show QR Code"),
    ("system.monitor", "Show System Monitor"),
    ("network.ip", "Show IP Addresses"),
    ("bluetooth.devices", "Show Bluetooth Devices"),
    ("wifi.networks", "Show Wi-Fi"),
    ("wifi.toggle", "Run Command"),
    ("system.toggle_dark_mode", "Run Command"),
    ("store.open", "Open Store"),
    ("store.check", "Run Command"),
    ("store.publish", "Run Command"),
    ("files.selection", "Show Selection"),
    ("network.public_ip", "Show Public IP Address"),
    ("plugins.create", "Run Command"),
    ("browser.current_tab", "Show Tab"),
    ("media.now_playing", "Show Now Playing"),
    ("browsers.history", "Search History"),
    ("browsers.bookmarks", "Search Bookmarks"),
    ("web.history", "Open Web History"),
    ("browsers.tabs", "Search Tabs"),
    ("screenshots.search", "Search Screenshots"),
    ("screenshots.paste_latest", "Paste Latest Screenshot"),
    ("screenshots.copy_latest", "Copy Latest Screenshot"),
    ("capture.area", "Capture Area"),
    ("capture.window", "Capture Window"),
    ("capture.screen", "Capture Screen"),
    ("capture.text", "Copy Text from Screen"),
    ("contacts.search", "Search Contacts"),
    ("calendar.schedule", "Open Schedule"),
    ("calendar.window", "Open Calendar"),
    ("calendar.join_next", "Join Meeting"),
    ("reminders.search", "Search Reminders"),
    ("reminders.add", "Add Reminder"),
    ("calendar.create", "Create Event"),
    ("app_notes.search", "Search Notes"),
    ("app_notes.create", "Create Note"),
    ("emoji.search", "Search Emoji"),
    ("files.downloads", "Search Downloads"),
    ("files.recent", "Open Recent Files"),
    ("system.clean_keyboard", "Lock Keyboard"),
    ("notes.open", "Open Flash Notes"),
    ("notes.window", "Open Floating Notes"),
    ("tasks.open", "Open Flash Tasks"),
    ("files.browse", "Browse Folders"),
    ("files.large", "Find Large Files"),
    ("dev.git_repos", "Search Git Repos"),
    ("dev.ssh", "Search SSH Hosts"),
    ("dev.tester", "Open Tester"),
    ("dev.regex", "Open Regex Tester"),
    ("files.buffer", "Open File Buffer"),
    ("files.batch_rename", "Open Batch Rename"),
    ("dev.docker", "Show Docker Containers"),
    ("clipboard.paste_stack", "Open Paste Stack"),
    ("clipboard.paste_stack_next", "Paste Next from Stack"),
    ("hyper.key", "Open Hyper Key"),
    ("workspaces.open", "Open Workspaces"),
    ("navigation.shortcut_cheatsheet", "Show App Shortcuts"),
    ("security.otp", "Open 2FA & OTP"),
    ("files.image_tools", "Open Image Tools"),
    ("files.disk_cache", "Scan Dev Caches"),
    ("files.hash", "Verify File Hash"),
    ("files.folder_rules", "Open Folder Rules"),
    ("network.lan_drop", "Open LAN Drop"),
    ("network.hosts", "Open Hosts Profiles"),
    ("dev.env_manager", "Open Env & PATH Inspector"),
    ("files.duplicate_finder", "Find Duplicate Files"),
    ("files.desktop_tidy", "Tidy Desktop"),
    ("system.startup_services", "Inspect Startup Services"),
    ("files.archive_inspector", "Inspect Archive"),
    ("files.app_leftovers", "Inspect App Leftovers"),
    ("security.cert_inspector", "Inspect Certificate"),
    ("files.folder_templates", "Scaffold Project Folder"),
    ("security.password_audit", "Audit Passphrase Strength"),
    ("files.dir_compare", "Compare Folders"),
    ("dev.gitignore_gen", "Generate Gitignore"),
    ("dev.markdown_tools", "Format Markdown"),
    ("net.subnet_calc", "Calculate Subnet"),
    ("dev.env_diff", "Validate Env Diff"),
    ("net.http_inspector", "Inspect HTTP Request"),
    ("tool.screen_recorder", "Open Tool"),
    ("tool.screen_ruler", "Open Tool"),
    ("tool.screen_draw", "Open Tool"),
    ("tool.pin_overlay", "Pin Image"),
    ("tool.scroll_stitcher", "Open Tool"),
    ("tool.camera_mirror", "Open Tool"),
    ("tool.file_shelf", "Open Tool"),
    ("tool.audio_mixer", "Open Tool"),
    ("tool.monitor_brightness", "Open Tool"),
    ("tool.night_dim", "Toggle"),
    ("tool.bluetooth_hud", "Open Tool"),
    ("tool.battery_health", "Open Tool"),
    ("tool.video_tools", "Open Tool"),
    ("tool.cursor_spotlight", "Toggle"),
    ("tool.key_visualizer", "Toggle"),
    ("tool.teleprompter", "Open Tool"),
    ("tool.ambient_noise", "Open Tool"),
    ("tool.world_clock", "Open Tool"),
    ("tool.quick_checklist", "Open Tool"),
    ("tool.auto_theme", "Open Tool"),
    ("tool.visual_switcher", "Open Tool"),
    ("tool.file_locksmith", "Open Tool"),
    ("tool.menubar_organizer", "Open Tool"),
    ("tool.menubar_monitor", "Toggle"),
    ("tool.voice_note", "Open Tool"),
    ("tool.read_aloud", "Read Aloud"),
    ("tool.snap_zones", "Open Tool"),
    ("tool.focus_dim", "Toggle"),
    ("tool.break_curtain", "Open Tool"),
    ("tool.floating_timer", "Open Tool"),
    ("tool.display_inspector", "Open Tool"),
    ("tool.mic_mute", "Toggle"),
    ("tool.color_loupe", "Open Tool"),
    ("capture.copy", "Capture Area to Clipboard"),
    ("notes.daily", "Open Daily Note"),
    ("windows.save_layout", "Save Current Layout"),
    ("apps.auto_quit", "Open Auto-Quit Settings"),
    ("dictation.dictate", "Start Dictation"),
    ("dictation.to_note", "Dictate to Note"),
    ("dictation.history", "Show Dictation History"),
    ("dictation.vocabulary", "Run Command"),
    ("ai.quick", "Ask AI"),
    ("ai.chat", "Open AI Chat"),
    ("ai.commands", "Open AI Commands"),
    ("ai.quick_fix", "Run Quick Fix"),
    ("ai.models", "Open AI Settings"),
    ("ai.dictate", "Dictate to AI"),
    ("ai.improve_writing", "Run Command"),
    ("ai.summarize", "Run Command"),
    ("ai.explain", "Run Command"),
    ("ai.find_bugs", "Run Command"),
    ("mcp.hub", "Open MCP Hub"),
    ("mcp.toggle_gateway", "Run Command"),
    ("mcp.sync_clients", "Open Client Sync"),
    ("mcp.watch", "Open Live Watch"),
    ("mcp.acl", "Open Access Control"),
    ("mcp.doctor", "Run MCP Doctor"),
    ("mcp.add_server", "Add MCP Server"),
    ("mcp.settings", "Open MCP Settings"),
    ("browser.extension_settings", "Open Settings"),
    ("browser.copy_active_tab_url", "Copy URL"),
    ("browser.copy_active_tab_markdown", "Copy Markdown"),
    ("browser.ask_ai_about_tab", "Ask Flash AI"),
    ("browser.install_native_host", "Run Command"),
    ("studio.theme_studio", "Open Theme Studio"),
    ("studio.widgets", "Open Widgets Settings"),
    ("studio.e2ee_settings", "Open Encryption Settings"),
    ("migrator.open", "Open Migrator"),
    ("ai.translate", "Run Command"),
    ("ai.professional_tone", "Run Command"),
    ("ai.friendly_tone", "Run Command"),
    ("ai.make_concise", "Run Command"),
    ("ai.selection_palette", "Open Selection AI"),
];

pub(crate) fn verbs(is_mac: bool) -> Vec<(&'static str, &'static str)> {
    let mut verbs: Vec<_> = MAC_VERBS
        .iter()
        .copied()
        .filter(|(id, _)| {
            is_mac
                || !matches!(
                    *id,
                    "capture.window"
                        | "capture.screen"
                        | "capture.text"
                        | "tool.scroll_stitcher"
                        | "contacts.search"
                        | "reminders.search"
                        | "reminders.add"
                )
        })
        .collect();
    // Windows appended Capture Area right before Capture Copy, where the Mac table had it earlier.
    if !is_mac
        && let Some(at) = verbs.iter().position(|(id, _)| *id == "capture.area")
        && let Some(copy_at) = verbs.iter().position(|(id, _)| *id == "capture.copy")
    {
        let area = verbs.remove(at);
        let insert_at = if at < copy_at { copy_at - 1 } else { copy_at };
        verbs.insert(insert_at, area);
    }
    if !is_mac {
        if let Some(at) = verbs.iter().position(|(id, _)| *id == "migrator.open") {
            let pos = at + 1;
            verbs.splice(pos..pos, WINDOWS_ONLY_VERBS);
        } else {
            verbs.extend(WINDOWS_ONLY_VERBS);
        }
    }
    verbs
}

/// Commands only the Windows table has, appended after the shared rows.
const WINDOWS_ONLY_VERBS: [(&str, &str); 6] = [
    ("tool.screen_ocr", "Open Tool"),
    ("tool.game_mode_guard", "Toggle"),
    ("tool.space_quick_look", "Toggle"),
    ("tool.flash_island", "Toggle"),
    ("tool.flash_top_bar", "Toggle"),
    ("tool.flash_dock", "Toggle"),
];

pub(crate) fn every_list() -> Vec<(String, Vec<E>)> {
    every_raw_list()
        .into_iter()
        .map(|(name, list)| (name, plain(&list)))
        .collect()
}

pub(crate) fn every_raw_list() -> Vec<(String, Vec<RowAction>)> {
    let mut all = Vec::new();
    for_each_place(|place, pinned, at| {
        for is_dir in [false, true] {
            all.push((
                format!("files mac dir={is_dir} {at}"),
                raw_files(&files::MAC_ACTIONS, is_dir, place, pinned),
            ));
            all.push((
                format!("files windows dir={is_dir} {at}"),
                raw_files(&files::WINDOWS_ACTIONS, is_dir, place, pinned),
            ));
        }
        for (os, reveal, _) in REVEALS {
            for has_file in [true, false] {
                all.push((
                    format!("apps {os} file={has_file} {at}"),
                    raw_app(reveal, has_file, place, pinned),
                ));
            }
        }
        let tables: [(&str, &[ActionSpec]); 16] = [
            ("quicklinks", crate::plugins::quicklinks::ACTIONS),
            ("calculator", crate::plugins::calculator::ACTIONS),
            ("snippets", crate::plugins::snippets::ACTIONS),
            ("clipboard", crate::plugins::clipboard::ACTIONS),
            ("emoji", &crate::plugins::emoji::ACTIONS),
            ("browsers", crate::plugins::browsers::BROWSER_ROW_ACTIONS),
            (
                "browsers access",
                &crate::plugins::browsers::tail::ACCESS_ACTIONS,
            ),
            ("projects mac", &crate::plugins::projects::MAC_ACTIONS),
            (
                "projects windows",
                &crate::plugins::projects::WINDOWS_ACTIONS,
            ),
            (
                "obsidian note mac",
                &crate::plugins::obsidian::MAC_NOTE_ACTIONS,
            ),
            (
                "obsidian note windows",
                &crate::plugins::obsidian::WINDOWS_NOTE_ACTIONS,
            ),
            (
                "obsidian vault mac",
                &crate::plugins::obsidian::MAC_VAULT_ACTIONS,
            ),
            (
                "obsidian vault windows",
                &crate::plugins::obsidian::WINDOWS_VAULT_ACTIONS,
            ),
            ("obsidian daily", &crate::plugins::obsidian::DAILY_ACTIONS),
            ("obsidian create", &crate::plugins::obsidian::CREATE_ACTIONS),
            ("obsidian access", &crate::plugins::obsidian::ACCESS_ACTIONS),
        ];
        for (name, table) in tables {
            all.push((format!("{name} {at}"), raw_table(table, place, pinned)));
        }
        for (name, table) in [
            (
                "screenshots mac",
                &crate::plugins::screenshots::MAC_ACTIONS[..],
            ),
            (
                "screenshots windows",
                &crate::plugins::screenshots::WINDOWS_ACTIONS[..],
            ),
        ] {
            all.push((format!("{name} {at}"), raw_table(table, place, pinned)));
        }
        for (os, table) in [
            ("mac", MAC_COMMANDS.as_slice()),
            ("windows", WINDOWS_COMMANDS.as_slice()),
        ] {
            for c in table {
                all.push((
                    format!("{} {os} {at}", c.stable_id),
                    raw_command(c, place, pinned),
                ));
            }
        }
    });
    all
}

pub(crate) struct RowActionsFixture {
    pub(crate) core: Core,
    pub(crate) rx: Receiver<Got>,
    pub(crate) dir: PathBuf,
}

pub(crate) fn start(name: &str) -> RowActionsFixture {
    let dir = temp_dir_in("flash-core-row-actions", name);
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
        app("com.apple.Notes", "Notes"),
    ])
    .unwrap();
    RowActionsFixture { core, rx, dir }
}

impl RowActionsFixture {
    pub(crate) fn kinds(&self, query_no: u64, block_no: u64, row: u32) -> Vec<K> {
        self.core
            .row_actions(query_no, block_no, row)
            .unwrap()
            .into_iter()
            .map(|a| a.kind)
            .collect()
    }

    pub(crate) fn row_of(&self, query_no: u64, block_no: u64, key: &str) -> u32 {
        (0_u32..64)
            .find(|&row| self.core.row_item_key(query_no, block_no, row).unwrap() == key)
            .unwrap()
    }
}

pub(crate) fn list_text_at(b: &[u8], at: usize) -> String {
    let base = u32_at(b, 16) as usize;
    let (off, len) = (u32_at(b, at) as usize, u32_at(b, at + 4) as usize);
    assert!(base + off + len <= u32_at(b, 20) as usize);
    String::from_utf8(b[base + off..base + off + len].to_vec()).unwrap()
}

/// `(item_key, title, icon_key, accessory)` of each record in a command list block.
pub(crate) fn command_records(block: &[u8]) -> Vec<[String; 4]> {
    assert_eq!(u32_at(block, 0), 1, "layout version");
    assert_eq!(u32_at(block, 12), 7, "list kind");
    let size = u32_at(block, 8) as usize;
    assert_eq!(size, crate::lists::COMMAND_RECORD_LEN);
    (0..u32_at(block, 4) as usize)
        .map(|i| {
            let r = crate::lists::LIST_HEADER_LEN + size * i;
            [0, 8, 16, 24].map(|at| list_text_at(block, r + at))
        })
        .collect()
}

/// `(key, modifiers, combo)` of a shortcut list block.
pub(crate) fn shortcut_records(block: &[u8]) -> Vec<(u32, u32, String)> {
    assert_eq!(u32_at(block, 12), crate::lists::ListKind::Shortcuts as u32);
    let size = u32_at(block, 8) as usize;
    assert_eq!(size, crate::lists::SHORTCUT_RECORD_LEN);
    (0..u32_at(block, 4) as usize)
        .map(|i| {
            let r = crate::lists::LIST_HEADER_LEN + size * i;
            (
                u32_at(block, r),
                u32_at(block, r + 4),
                list_text_at(block, r + 8),
            )
        })
        .collect()
}

/// Whether a list from `every_raw_list` is one this build's tables produce: the shared tables,
/// and the per-OS ones of this system only.
pub(crate) fn of_this_os(name: &str) -> bool {
    let other = if cfg!(target_os = "windows") {
        " mac "
    } else {
        " windows "
    };
    !format!(" {name} ").contains(other)
}

pub(crate) fn all_commands_config(
    dir: &std::path::Path,
    clock: &std::sync::Arc<crate::clock::CoreClock>,
) -> crate::core::CoreConfig {
    let mut cfg = crate::test_support::start::config(dir, None, clock);
    cfg.media_commands = true;
    cfg.app_commands = true;
    cfg.hidden_files_command = true;
    cfg.dark_mode_command = true;
    cfg.processes = true;
    cfg.audio_devices = true;
    cfg.timers = true;
    cfg.selected_text = true;
    cfg.dev_tools = true;
    cfg.color_picker = true;
    cfg.open_windows = true;
    cfg.menu_items = true;
    cfg.calc_history = true;
    cfg.integrations = true;
    cfg.shell = true;
    cfg.text_records = true;
    cfg.clip_tools = true;
    cfg.qr_codes = true;
    cfg.monitor = true;
    cfg.ip_addresses = true;
    cfg.bluetooth = true;
    cfg.wifi = true;
    cfg.rates = true;
    cfg.store = true;
    cfg.file_selection = true;
    cfg.create_plugin = true;
    cfg.front_tab = true;
    cfg.now_playing = true;
    cfg.browsers = true;
    cfg.browser_tabs = cfg!(target_os = "macos");
    cfg.web_panel = true;
    cfg.screenshots = true;
    cfg.calendar = true;
    cfg.capture = cfg!(any(target_os = "macos", target_os = "windows"));
    cfg.contacts = cfg!(target_os = "macos");
    cfg.reminders = cfg!(target_os = "macos");
    cfg.app_notes = true;
    cfg.app_note_create = true;
    cfg.emoji = true;
    cfg.small_wins = true;
    cfg.notes = true;
    cfg.pack16_a = true;
    cfg.pack16_b = true;
    cfg.pack16_c = true;
    cfg.pack16_d = true;
    cfg.pack16_e = true;
    cfg.pack16_f = true;
    cfg.pack16_g = true;
    cfg.pack36_a = true;
    cfg.pack36_b = true;
    cfg.pack36_c = true;
    cfg.pack30_a = true;
    cfg.pack36_d = true;
    cfg.pack36_e = true;
    cfg.pack30_b = true;
    cfg.pack36_f = true;
    cfg.pack30_c = true;
    cfg.pack30_d = true;
    cfg.host_tools = true;
    cfg.random_key = Some([0x42; 32]);
    cfg
}

/// Turns on every optional command section so `command_list` lists the entire command table.
pub(crate) fn enable_all_optional_commands(core: &Core) {
    for key in [
        "projects.enabled",
        "obsidian.enabled",
        "browsers.enabled",
        "contacts.enabled",
        "calendar.enabled",
        "reminders.enabled",
        "app_notes.enabled",
    ] {
        core.setting_set(key, "true").unwrap();
    }
}
