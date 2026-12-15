//! Tests for `flash://` deeplinks, linkable plugins, command link verdicts, and Copy Link.

use std::sync::Arc;

use flash_testkit::Scratch;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::home::{HomeRequest, NEVER_LINKED, NEVER_SUGGESTED};
use crate::links::{LinkKind, MAX_LINK_BYTES, MAX_LINK_TEXT_BYTES, ParsedLink};
use crate::plugins::apps::{self, AppRecord};
use crate::plugins::commands::{MAC_COMMANDS, WINDOWS_COMMANDS};
use crate::row_actions::{
    ActionsOut, MAX_ROW_ACTIONS, RowActionFinish, RowActionKind, RowPlace, ShortcutOs,
};
use crate::search::BlockSections;
use crate::test_support::block::read_block;
use crate::test_support::events::channel_sink;
use crate::test_support::query::search;
use crate::test_support::wait::FLUSH_WAIT;

fn test_core(dir: &std::path::Path, link_entries: bool) -> Core {
    Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        clock: Some(Arc::new(CoreClock::fixed(1_700_000_000_000))),
        row_controls: true,
        link_entries,
        app_commands: true,
        media_commands: true,
        hidden_files_command: true,
        dark_mode_command: true,
        processes: true,
        audio_devices: true,
        timers: true,
        selected_text: true,
        windows: true,
        window_layouts: true,
        dev_tools: true,
        color_picker: true,
        open_windows: true,
        random_key: Some([7u8; 32]),
        ..CoreConfig::default()
    })
    .unwrap()
}

#[test]
fn link_grammar() {
    let dir = Scratch::new("links", "grammar");
    let core = test_core(dir.path(), true);

    assert_eq!(
        core.link_parse("flash://item/commands%3Asystem.lock")
            .unwrap(),
        ParsedLink {
            kind: LinkKind::Item,
            scope: Scope::Root,
            text: String::new(),
            item_key: "commands:system.lock".to_owned(),
        }
    );
    assert_eq!(
        core.link_parse("FLASH://ITEM/commands%3Asystem.lock?text=a+b%20c&ignored=1")
            .unwrap(),
        ParsedLink {
            kind: LinkKind::Item,
            scope: Scope::Root,
            text: "a+b c".to_owned(),
            item_key: "commands:system.lock".to_owned(),
        }
    );
    assert_eq!(
        core.link_parse("flash://search").unwrap(),
        ParsedLink {
            kind: LinkKind::Search,
            scope: Scope::Root,
            text: String::new(),
            item_key: String::new(),
        }
    );
    assert_eq!(
        core.link_parse("FlAsH://SeArCh?text=budget+2026%2520x&scope=files&extra=ok")
            .unwrap(),
        ParsedLink {
            kind: LinkKind::Search,
            scope: Scope::Files,
            text: "budget+2026%20x".to_owned(),
            item_key: String::new(),
        }
    );
    assert_eq!(
        core.link_parse("flash://search?scope=root&text=hello")
            .unwrap(),
        ParsedLink {
            kind: LinkKind::Search,
            scope: Scope::Root,
            text: "hello".to_owned(),
            item_key: String::new(),
        }
    );

    // Double percent-encoding decodes once, so `%253A` becomes `%3A` (no colon -> invalid key).
    assert_eq!(
        core.link_parse("flash://item/commands%253Asystem.lock")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );

    for bad in [
        "",
        "https://example.com",
        "flash://other/commands%3Asystem.lock",
        "flash://item",
        "flash://item/",
        "flash://search/extra",
        "flash://search?scope=clipboard",
        "flash://search?scope=unknown",
        "flash://search?text=a&text=b",
        "flash://search?scope=root&scope=files",
        "flash://item/commands%3Asystem.lock?text=a&text=b",
        "flash://search?text=%FF",
        "flash://item/%FF",
        "flash://item/commands%3Asystem.lock#frag",
        "flash://search?text=a#frag",
        "flash://item/commands%3Asystem.lock/extra",
        "flash://item/commands%3Asystem.lock?text=a%00b",
        "flash://search?text=a%00b",
        "flash://search?text=a\0b",
        "flash://item/commands%3Asystem.lock\0",
    ] {
        assert_eq!(
            core.link_parse(bad).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "expected InvalidArgument for {bad:?}"
        );
    }
    assert_eq!(
        core.link_item_block("commands:system.lock", "a\0b")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn link_grammar_length_bounds() {
    let dir = Scratch::new("links", "grammar-bounds");
    let core = test_core(dir.path(), true);

    let prefix = "flash://search?text=";
    let text_4096 = "a".repeat(MAX_LINK_TEXT_BYTES);
    assert_eq!(
        core.link_parse(&format!("{prefix}{text_4096}"))
            .unwrap()
            .text
            .len(),
        MAX_LINK_TEXT_BYTES
    );
    let text_4097 = "a".repeat(MAX_LINK_TEXT_BYTES + 1);
    assert_eq!(
        core.link_parse(&format!("{prefix}{text_4097}"))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );

    let pad_prefix = "flash://search?pad=";
    let url_8192 = format!(
        "{pad_prefix}{}",
        "x".repeat(MAX_LINK_BYTES - pad_prefix.len())
    );
    assert_eq!(url_8192.len(), MAX_LINK_BYTES);
    assert!(core.link_parse(&url_8192).is_ok());
    let url_8193 = format!("{url_8192}x");
    assert_eq!(url_8193.len(), MAX_LINK_BYTES + 1);
    assert_eq!(
        core.link_parse(&url_8193).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn links_refuse_files_and_session_commands() {
    let dir = Scratch::new("links", "refuse");
    let core = test_core(dir.path(), true);

    for key in NEVER_SUGGESTED.iter().chain(NEVER_LINKED.iter()) {
        assert_eq!(
            core.link_for(key).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "link_for should refuse {key}"
        );
        let url = format!("flash://item/{}", key.replace(':', "%3A"));
        assert_eq!(
            core.link_parse(&url).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "link_parse should refuse {key}"
        );
        assert_eq!(
            core.link_item_block(key, "").unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "link_item_block should refuse {key}"
        );
    }

    assert_eq!(
        core.link_for("files:/tmp/secret.txt").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.link_parse("flash://item/files%3A%2Ftmp%2Fsecret.txt")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
}

const LINKABLE_COMMANDS: &[&str] = &[
    "system.lock",
    "system.sleep",
    "clipboard.history",
    "system.screen_saver",
    "system.sleep_displays",
    "flash.settings",
    "flash.reload_apps",
    "files.search",
    "system.volume_up",
    "system.volume_down",
    "system.toggle_mute",
    "system.play_pause",
    "system.next_track",
    "system.previous_track",
    "system.show_desktop",
    "system.unhide_all_apps",
    "system.toggle_hidden_files",
    "processes.kill",
    "audio.output",
    "audio.input",
    "timers.show",
    "text.selection",
    "dev.uuid",
    "dev.uuid_v7",
    "color.pick",
    "navigation.switch_windows",
    "navigation.menu_items",
    "calculator.history",
    "projects.search",
    "obsidian.search",
    "shell.run",
    "snippets.search",
    "quicklinks.search",
    "clipboard.paste_sequentially",
    "clipboard.reset_paste_sequence",
    "text.qr_code",
    "system.monitor",
    "network.ip",
    "bluetooth.devices",
    "wifi.networks",
    "wifi.toggle",
    "system.toggle_dark_mode",
    "store.open",
    "store.check",
    "store.publish",
    "network.public_ip",
    "plugins.create",
    "media.now_playing",
    "browsers.history",
    "browsers.bookmarks",
    "web.history",
    "browsers.tabs",
    "screenshots.search",
    "screenshots.paste_latest",
    "screenshots.copy_latest",
    "capture.area",
    "capture.window",
    "capture.screen",
    "capture.text",
    "contacts.search",
    "calendar.schedule",
    "calendar.window",
    "calendar.join_next",
    "reminders.search",
    "reminders.add",
    "calendar.create",
    "app_notes.search",
    "app_notes.create",
    "emoji.search",
    "files.downloads",
    "files.recent",
    "system.clean_keyboard",
    "notes.open",
    "notes.window",
    "tasks.open",
    "files.browse",
    "files.large",
    "dev.git_repos",
    "dev.ssh",
    "dev.tester",
    "dev.regex",
    "files.buffer",
    "files.batch_rename",
    "dev.docker",
    "clipboard.paste_stack",
    "clipboard.paste_stack_next",
    "workspaces.open",
    "hyper.key",
    "navigation.shortcut_cheatsheet",
    "security.otp",
    "files.image_tools",
    "files.disk_cache",
    "files.hash",
    "files.folder_rules",
    "network.lan_drop",
    "network.hosts",
    "dev.env_manager",
    "files.duplicate_finder",
    "files.desktop_tidy",
    "system.startup_services",
    "files.archive_inspector",
    "files.app_leftovers",
    "security.cert_inspector",
    "files.folder_templates",
    "security.password_audit",
    "files.dir_compare",
    "dev.gitignore_gen",
    "dev.markdown_tools",
    "net.subnet_calc",
    "dev.env_diff",
    "net.http_inspector",
    "tool.screen_recorder",
    "tool.screen_ruler",
    "tool.screen_draw",
    "tool.pin_overlay",
    "tool.scroll_stitcher",
    "tool.camera_mirror",
    "tool.file_shelf",
    "tool.audio_mixer",
    "tool.monitor_brightness",
    "tool.night_dim",
    "tool.bluetooth_hud",
    "tool.battery_health",
    "tool.video_tools",
    "tool.cursor_spotlight",
    "tool.key_visualizer",
    "tool.teleprompter",
    "tool.ambient_noise",
    "tool.world_clock",
    "tool.quick_checklist",
    "tool.auto_theme",
    "tool.visual_switcher",
    "tool.file_locksmith",
    "tool.menubar_organizer",
    "tool.menubar_monitor",
    "tool.voice_note",
    "tool.read_aloud",
    "tool.snap_zones",
    "tool.focus_dim",
    "tool.break_curtain",
    "tool.floating_timer",
    "tool.display_inspector",
    "tool.mic_mute",
    "tool.color_loupe",
    "tool.screen_ocr",
    "tool.game_mode_guard",
    "tool.space_quick_look",
    "tool.flash_island",
    "tool.flash_top_bar",
    "tool.flash_dock",
    "capture.copy",
    "notes.daily",
    "windows.save_layout",
    "apps.auto_quit",
    "dictation.dictate",
    "dictation.to_note",
    "dictation.history",
    "dictation.vocabulary",
    "ai.quick",
    "ai.chat",
    "ai.commands",
    "ai.quick_fix",
    "ai.models",
    "ai.dictate",
    "ai.improve_writing",
    "ai.summarize",
    "ai.explain",
    "ai.find_bugs",
    "ai.translate",
    "ai.professional_tone",
    "ai.friendly_tone",
    "ai.make_concise",
    "ai.selection_palette",
    "mcp.hub",
    "mcp.toggle_gateway",
    "mcp.sync_clients",
    "mcp.watch",
    "mcp.acl",
    "mcp.doctor",
    "mcp.add_server",
    "mcp.settings",
    "browser.extension_settings",
    "browser.copy_active_tab_url",
    "browser.copy_active_tab_markdown",
    "browser.ask_ai_about_tab",
    "browser.install_native_host",
    "studio.theme_studio",
    "studio.widgets",
    "studio.e2ee_settings",
    "migrator.open",
];

const REFUSED_COMMANDS: &[&str] = &[
    "system.restart",
    "system.shut_down",
    "system.log_out",
    "system.empty_trash",
    "system.eject_all",
    "flash.quit",
    "flash.whats_new",
    "system.quit_all_apps",
    "files.selection",
    "browser.current_tab",
];

#[test]
fn every_command_has_a_link_verdict() {
    let dir = Scratch::new("links", "cmd-verdicts");
    let core = test_core(dir.path(), true);

    for table in [MAC_COMMANDS.as_slice(), WINDOWS_COMMANDS.as_slice()] {
        for cmd in table {
            let key = format!("commands:{}", cmd.stable_id);
            let is_allowed = LINKABLE_COMMANDS.contains(&cmd.stable_id);
            let is_refused = REFUSED_COMMANDS.contains(&cmd.stable_id);
            assert!(
                is_allowed ^ is_refused,
                "command {} must appear in exactly one verdict list",
                cmd.stable_id
            );
            assert_eq!(
                core.link_for(&key).is_ok(),
                is_allowed,
                "unexpected link verdict for {key}"
            );
        }
    }
}

#[test]
fn linkable_plugins_are_these() {
    let dir = Scratch::new("links", "plugins");
    let core = test_core(dir.path(), true);

    let mut linkable: Vec<&str> = core
        .plugins
        .iter()
        .filter(|p| p.linkable())
        .map(|p| p.name())
        .collect();
    linkable.sort_unstable();
    assert_eq!(
        linkable,
        vec!["apps", "commands", "plugins", "quicklinks", "snippets"]
    );

    // Non-linkable plugins are refused even if they learn.
    for key in [
        "files:/a",
        "clipboard:deadbeef",
        "calculator:1",
        "settings_panes:general",
        "windows:left_half",
        "timers:start",
        "devtools:color",
        "open_windows:1",
        "menu_items:1",
    ] {
        assert_eq!(
            core.link_for(key).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "non-linkable key should be refused: {key}"
        );
    }
}

#[test]
fn the_longest_list_fits_the_cap_with_copy_link() {
    for (os, tables) in [
        (ShortcutOs::Mac, &apps::MAC_TABLES),
        (ShortcutOs::Windows, &apps::WINDOWS_TABLES),
    ] {
        let mut out = ActionsOut::new(RowPlace::Pinned, true);
        apps::app_actions(tables, true, true, &mut out);
        let list = out.finish_with(RowActionFinish {
            row_controls: true,
            disable_able: true,
            learns: true,
            tertiary_key: true,
            link_entries: true,
            linkable: true,
        });
        assert!(
            list.len() <= MAX_ROW_ACTIONS,
            "{os:?} pinned running app list len {} exceeds cap {MAX_ROW_ACTIONS}",
            list.len()
        );
        if os == ShortcutOs::Mac {
            assert_eq!(list.len(), 19);
        }
    }
}

#[test]
fn the_link_block_resolves_like_home() {
    let dir = Scratch::new("links", "block-resolve");
    let core = test_core(dir.path(), true);

    // Disable Lock Screen and verify an item link still builds its confirmation block.
    core.item_disable("commands:system.lock").unwrap();

    let raw = core.link_item_block("commands:system.lock", "").unwrap();
    let block = read_block(&raw);
    assert_eq!(block.rows.len(), 1);
    assert_eq!(
        block.rows[0].title,
        if cfg!(windows) { "Lock" } else { "Lock Screen" }
    );
    assert_eq!(
        core.block_sections(block.query_no, block.block_no).unwrap(),
        BlockSections {
            results: 1,
            files: 0,
            fallbacks: 0,
            pinned: 0,
        }
    );
    assert_eq!(
        core.row_item_key(block.query_no, block.block_no, 0)
            .unwrap(),
        "commands:system.lock"
    );
    let actions = core.row_actions(block.query_no, block.block_no, 0).unwrap();
    assert!(actions.iter().any(|a| a.kind == RowActionKind::CopyLink));

    let action = core
        .activate(block.query_no, block.block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(action, Action::System("lock".to_owned()));
    // Activation from a link block adds nothing to query history.
    assert_eq!(core.query_history().unwrap(), Vec::<String>::new());

    // A newer home block makes the link block NotFound.
    let _ = core.home(&HomeRequest::default()).unwrap();
    assert_eq!(
        core.activate(block.query_no, block.block_no, 0, Pick::Primary)
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );

    // Missing item returns NotFound.
    assert_eq!(
        core.link_item_block("apps:com.example.missing", "")
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
    core.flush(FLUSH_WAIT).unwrap();
}

#[test]
fn a_link_carries_its_text_to_a_query_quicklink() {
    let dir = Scratch::new("links", "quicklink-arg");
    let core = test_core(dir.path(), true);

    let qid = core
        .quicklink_add("Docs", "https://docs.example.com/?q={query}")
        .unwrap();
    let static_id = core.quicklink_add("Home", "https://example.com/").unwrap();

    let raw = core
        .link_item_block(&format!("quicklinks:{qid}"), "rust lang")
        .unwrap();
    let block = read_block(&raw);
    assert_eq!(block.rows.len(), 1);
    assert_eq!(block.rows[0].title, "Docs");
    assert_eq!(block.rows[0].accessory, "rust lang");
    let action = core
        .activate(block.query_no, block.block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(
        action,
        Action::OpenUrl("https://docs.example.com/?q=rust%20lang".to_owned())
    );

    // A quicklink without `{query}` ignores the link's text.
    let raw_static = core
        .link_item_block(&format!("quicklinks:{static_id}"), "ignored")
        .unwrap();
    let block_static = read_block(&raw_static);
    assert_eq!(block_static.rows[0].accessory, "");
    let action_static = core
        .activate(
            block_static.query_no,
            block_static.block_no,
            0,
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(
        action_static,
        Action::OpenUrl("https://example.com/".to_owned())
    );
}

#[test]
fn link_for_round_trips() {
    let dir = Scratch::new("links", "round-trip");
    let core = test_core(dir.path(), true);
    core.apps_sync(&[AppRecord {
        launch: "/Applications/Test.app".into(),
        stable_id: "com.example/App:1".into(),
        name: "Test".into(),
        alt_names: Vec::new(),
        icon_key: String::new(),
        modified_ms: 0,
        reveal_path: "/Applications/Test.app".into(),
    }])
    .unwrap();
    let qid = core
        .quicklink_add("Search", "https://example.com/?q={query}")
        .unwrap();
    let sid = core.snippet_add("Sig", ";sig", "Best,").unwrap();

    let keys = [
        "apps:com.example/App:1".to_owned(),
        "commands:system.lock".to_owned(),
        format!("quicklinks:{qid}"),
        format!("snippets:{sid}"),
        "plugins:com.example.ext/cmd".to_owned(),
    ];
    for key in &keys {
        let link = core.link_for(key).unwrap();
        assert!(link.is_ascii(), "link must be ASCII: {link}");
        assert!(link.starts_with("flash://item/"));
        let parsed = core.link_parse(&link).unwrap();
        assert_eq!(parsed.kind, LinkKind::Item);
        assert_eq!(parsed.item_key, *key);
        assert_eq!(parsed.text, "");
    }
}

#[test]
fn copy_link_entry_follows_the_flag() {
    let dir_off = Scratch::new("links", "flag-off");
    let core_off = test_core(dir_off.path(), false);
    let (raw_off, _) = core_off
        .home(&HomeRequest {
            fill_rows: 8,
            ..HomeRequest::default()
        })
        .unwrap();
    let block_off = read_block(&raw_off);
    let actions_off = core_off
        .row_actions(block_off.query_no, block_off.block_no, 0)
        .unwrap();
    assert!(
        !actions_off
            .iter()
            .any(|a| a.kind == RowActionKind::CopyLink)
    );

    let dir_on = Scratch::new("links", "flag-on");
    let core_on = test_core(dir_on.path(), true);
    let (raw_on, _) = core_on
        .home(&HomeRequest {
            fill_rows: 8,
            ..HomeRequest::default()
        })
        .unwrap();
    let block_on = read_block(&raw_on);
    let actions_on = core_on
        .row_actions(block_on.query_no, block_on.block_no, 0)
        .unwrap();
    assert!(actions_on.iter().any(|a| a.kind == RowActionKind::CopyLink));

    // A refused command like Restart does not list Copy Link.
    let (sink, rx) = channel_sink();
    let dir_cmd = Scratch::new("links", "flag-refused");
    let core_cmd = Core::new(CoreConfig {
        data_dir: dir_cmd.path().to_path_buf(),
        events: Some(sink),
        link_entries: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let (shown, titles) = search(&core_cmd, &rx, "Restart");
    let row_idx = titles.iter().position(|t| t == "Restart").unwrap();
    let restart_actions = core_cmd
        .row_actions(
            shown.query_no,
            shown.block_no,
            u32::try_from(row_idx).unwrap(),
        )
        .unwrap();
    assert!(
        !restart_actions
            .iter()
            .any(|a| a.kind == RowActionKind::CopyLink)
    );
}
