use super::{
    CommandAction, CommandGroups, CommandsPlugin, MAC_COMMANDS, MAC_COUNT, WINDOWS_COMMANDS,
    WINDOWS_COUNT,
};
use crate::abi::Pick;
use crate::action::Action;
use crate::error::{Error, ErrorKind};
use crate::plugin::{Plugin, RowScratch};

#[test]
fn every_command_returns_its_system_action_for_both_picks() {
    let p = CommandsPlugin::new();
    for (id, system) in [
        ("system.lock", "lock"),
        ("system.sleep", "sleep"),
        ("system.empty_trash", "empty_trash"),
    ] {
        for pick in [Pick::Primary, Pick::Alternate] {
            assert_eq!(
                p.activate(id, "", pick).unwrap(),
                Action::System(system.into())
            );
        }
    }
}

#[test]
fn clipboard_history_shows_the_clipboard_list() {
    let p = CommandsPlugin::new();
    for pick in [Pick::Primary, Pick::Alternate] {
        assert_eq!(
            p.activate("clipboard.history", "", pick).unwrap(),
            Action::ShowList("clipboard".into())
        );
    }
}

#[test]
fn unknown_command_returns_not_found() {
    let p = CommandsPlugin::new();
    assert_eq!(
        p.activate("system.reboot", "", Pick::Primary)
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn system_rows_answer_their_names() {
    let p = CommandsPlugin::new();
    for (id, name) in [
        ("system.restart", "restart"),
        ("system.shut_down", "shut_down"),
        ("system.log_out", "log_out"),
        ("system.screen_saver", "screen_saver"),
        ("system.sleep_displays", "sleep_displays"),
        ("system.eject_all", "eject_all"),
    ] {
        for pick in [Pick::Primary, Pick::Alternate] {
            assert_eq!(
                p.activate(id, "", pick).unwrap(),
                Action::System(name.into()),
                "{id}"
            );
        }
    }
}

#[test]
fn flash_rows_answer_flash_command() {
    let p = CommandsPlugin::new();
    for (id, name) in [
        ("flash.settings", "settings"),
        ("flash.whats_new", "whats_new"),
        ("flash.quit", "quit"),
        ("flash.reload_apps", "reload_apps"),
    ] {
        for pick in [Pick::Primary, Pick::Alternate] {
            assert_eq!(
                p.activate(id, "", pick).unwrap(),
                Action::FlashCommand(name.into()),
                "{id}"
            );
        }
    }
}

#[test]
fn search_files_shows_the_files_list() {
    let p = CommandsPlugin::new();
    for pick in [Pick::Primary, Pick::Alternate] {
        assert_eq!(
            p.activate("files.search", "", pick).unwrap(),
            Action::ShowList("files".into())
        );
    }
    for table in [MAC_COMMANDS.as_slice(), WINDOWS_COMMANDS.as_slice()] {
        let row = table
            .iter()
            .find(|c| c.stable_id == "files.search")
            .unwrap();
        assert_eq!(row.title, "Search Files");
        assert_eq!(row.list_title, "Search Files");
        assert_eq!(row.alt_names, &["Find Files"]);
        assert_eq!(row.verb, "Search Files");
    }
}

#[test]
fn whats_new_title_carries_the_version() {
    let p = CommandsPlugin::new();
    let view = p.view();
    let slot = view.slot_of("flash.whats_new").unwrap();
    let mut scratch = RowScratch::default();
    let row = view.item_row(slot, &mut scratch).unwrap();
    assert_eq!(
        row.title,
        format!("What's New in Flash {}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(row.accessory, "Release notes");
    let settings = view.slot_of("flash.settings").unwrap();
    assert_eq!(view.item_row(settings, &mut scratch).unwrap().accessory, "");
}

#[test]
fn existing_command_slots_keep_their_numbers() {
    let p = CommandsPlugin::new();
    let view = p.view();
    assert_eq!(view.slot_of("system.lock"), Some(0));
    assert_eq!(view.slot_of("system.sleep"), Some(1));
    assert_eq!(view.slot_of("system.empty_trash"), Some(2));
    assert_eq!(view.slot_of("clipboard.history"), Some(3));
    assert_eq!(view.slot_of("system.restart"), Some(4));
    assert_eq!(view.slot_of("flash.reload_apps"), Some(13));
    assert_eq!(view.slot_of("files.search"), Some(14));
    assert_eq!(view.slot_of("lock"), None);
}

#[test]
fn commands_view_is_reused_and_learns() {
    let p = CommandsPlugin::new();
    let view = p.view();
    assert!(std::sync::Arc::ptr_eq(&view, &p.view()));
    assert!(p.learns());
}

// Contacts and Reminders need macOS frameworks; of the capture rows only area and copy have a
// Windows editor.
fn is_mac_only(stable_id: &str) -> bool {
    matches!(
        stable_id,
        "capture.window"
            | "capture.screen"
            | "capture.text"
            | "contacts.search"
            | "reminders.search"
            | "reminders.add"
    )
}

/// Commands only Windows has: they drive Windows-only APIs (the system text recognizer, the shell's
/// notification state, the file manager's selection, the desktop shell windows).
fn is_windows_only(stable_id: &str) -> bool {
    matches!(
        stable_id,
        "tool.screen_ocr"
            | "tool.game_mode_guard"
            | "tool.space_quick_look"
            | "tool.flash_island"
            | "tool.flash_top_bar"
            | "tool.flash_dock"
    )
}

#[test]
fn windows_titles_cover_every_id() {
    assert_eq!(MAC_COMMANDS.len(), MAC_COUNT);
    assert_eq!(WINDOWS_COMMANDS.len(), WINDOWS_COUNT);
    // Each table only ever appends, so a row both share can sit at different slots in each; the ids
    // are what has to match.
    let mut mac_shared: Vec<&str> = MAC_COMMANDS
        .iter()
        .map(|c| c.stable_id)
        .filter(|id| !is_mac_only(id))
        .collect();
    let mut windows_ids: Vec<&str> = WINDOWS_COMMANDS
        .iter()
        .map(|c| c.stable_id)
        .filter(|id| !is_windows_only(id))
        .collect();
    mac_shared.sort_unstable();
    windows_ids.sort_unstable();
    assert_eq!(mac_shared, windows_ids);
    for win in &WINDOWS_COMMANDS {
        assert_ne!(win.title, "");
        if is_windows_only(win.stable_id) {
            assert!(
                MAC_COMMANDS.iter().all(|c| c.stable_id != win.stable_id),
                "{} is Windows-only",
                win.stable_id
            );
            continue;
        }
        let mac = MAC_COMMANDS
            .iter()
            .find(|c| c.stable_id == win.stable_id)
            .unwrap_or_else(|| panic!("missing mac counterpart for {}", win.stable_id));
        assert_eq!(mac.action, win.action, "{}", win.stable_id);
        assert_ne!(win.title, "");
    }
    for mac in &MAC_COMMANDS {
        assert_eq!(
            WINDOWS_COMMANDS
                .iter()
                .any(|w| w.stable_id == mac.stable_id),
            !is_mac_only(mac.stable_id),
            "{}",
            mac.stable_id
        );
    }
    let titles = |id: &str| {
        let win = WINDOWS_COMMANDS.iter().find(|c| c.stable_id == id).unwrap();
        (win.title, win.alt_names)
    };
    assert_eq!(titles("system.lock"), ("Lock", &[][..]));
    assert_eq!(
        titles("system.empty_trash"),
        ("Empty Recycle Bin", &["Empty Trash"][..])
    );
    assert_eq!(titles("system.log_out"), ("Sign Out", &["Log Out"][..]));
    assert_eq!(
        titles("system.sleep_displays"),
        ("Turn Off Display", &["Sleep Displays"][..])
    );
}

#[test]
fn mac_settings_command_keeps_preferences_alias() {
    assert!(matches!(
        MAC_COMMANDS[10].action,
        CommandAction::Flash("settings")
    ));
    assert_eq!(MAC_COMMANDS[10].alt_names, &["Preferences"]);
}

#[test]
fn dark_mode_needs_its_bit() {
    let without = CommandsPlugin::new();
    assert!(without.view().slot_of("system.toggle_dark_mode").is_none());
    assert!(matches!(
        without.activate("system.toggle_dark_mode", "", Pick::Primary),
        Err(Error::NotFound { .. })
    ));

    let with = CommandsPlugin::with_groups(CommandGroups {
        dark_mode: true,
        ..CommandGroups::default()
    });
    let view = with.view();
    let slot = view.slot_of("system.toggle_dark_mode").unwrap();
    let mut scratch = RowScratch::default();
    assert_eq!(
        view.item_row(slot, &mut scratch).unwrap().title,
        "Toggle Dark Mode"
    );
    assert_eq!(
        with.activate("system.toggle_dark_mode", "", Pick::Primary)
            .unwrap(),
        Action::System("toggle_dark_mode".into())
    );
}

#[test]
fn small_wins_commands_require_their_bit_and_return_actions() {
    let without = CommandsPlugin::new();
    for id in ["files.downloads", "files.recent", "system.clean_keyboard"] {
        assert!(without.view().slot_of(id).is_none(), "{id}");
        assert!(matches!(
            without.activate(id, "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
    }

    let with = CommandsPlugin::with_groups(CommandGroups {
        small_wins: true,
        ..CommandGroups::default()
    });
    assert_eq!(
        with.activate("files.downloads", "", Pick::Primary).unwrap(),
        Action::ShowList("downloads".into())
    );
    assert_eq!(
        with.activate("files.recent", "", Pick::Primary).unwrap(),
        Action::ShowList("recent_files".into())
    );
    assert_eq!(
        with.activate("system.clean_keyboard", "", Pick::Primary)
            .unwrap(),
        Action::CleanKeyboard
    );
}

#[test]
fn pack16_a_commands_require_their_bit_and_return_actions() {
    let without = CommandsPlugin::new();
    let cases = [
        ("files.browse", "folder_browse"),
        ("files.large", "large_files"),
        ("dev.git_repos", "git_repos"),
        ("dev.ssh", "ssh_hosts"),
        ("dev.tester", "dev_tester"),
        ("dev.regex", "dev_tester"),
    ];
    for (id, _) in cases {
        assert!(without.view().slot_of(id).is_none(), "{id}");
        assert!(matches!(
            without.activate(id, "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
    }

    let with = CommandsPlugin::with_groups(CommandGroups {
        pack16_a: true,
        ..CommandGroups::default()
    });
    for (id, list) in cases {
        if cfg!(target_os = "linux") && id == "navigation.shortcut_cheatsheet" {
            assert!(matches!(
                with.activate(id, "", Pick::Primary),
                Err(Error::NotFound { .. })
            ));
        } else {
            assert_eq!(
                with.activate(id, "", Pick::Primary).unwrap(),
                Action::ShowList(list.into()),
                "{id}"
            );
        }
    }
}

#[test]
fn pack16_b_commands_require_their_bit_and_return_actions() {
    let without = CommandsPlugin::new();
    let cases = [
        ("files.buffer", "file_buffer"),
        ("files.batch_rename", "batch_rename"),
    ];
    for (id, _) in cases {
        assert!(without.view().slot_of(id).is_none(), "{id}");
        assert!(matches!(
            without.activate(id, "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
    }

    let with = CommandsPlugin::with_groups(CommandGroups {
        pack16_b: true,
        ..CommandGroups::default()
    });
    for (id, list) in cases {
        if cfg!(target_os = "linux") && id == "navigation.shortcut_cheatsheet" {
            assert!(matches!(
                with.activate(id, "", Pick::Primary),
                Err(Error::NotFound { .. })
            ));
        } else {
            assert_eq!(
                with.activate(id, "", Pick::Primary).unwrap(),
                Action::ShowList(list.into()),
                "{id}"
            );
        }
    }
}

#[test]
fn pack16_e_commands_require_their_bit_and_return_actions() {
    let without = CommandsPlugin::new();
    let cases = [
        ("navigation.shortcut_cheatsheet", "shortcut_cheatsheet"),
        ("security.otp", "otp"),
    ];
    for (id, _) in cases {
        assert!(without.view().slot_of(id).is_none(), "{id}");
        assert!(matches!(
            without.activate(id, "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
    }

    let with = CommandsPlugin::with_groups(CommandGroups {
        pack16_e: true,
        ..CommandGroups::default()
    });
    for (id, list) in cases {
        if cfg!(target_os = "linux") && id == "navigation.shortcut_cheatsheet" {
            assert!(matches!(
                with.activate(id, "", Pick::Primary),
                Err(Error::NotFound { .. })
            ));
        } else {
            assert_eq!(
                with.activate(id, "", Pick::Primary).unwrap(),
                Action::ShowList(list.into()),
                "{id}"
            );
        }
    }
}

#[test]
fn pack16_g_command_requires_its_bit_and_returns_action() {
    let without = CommandsPlugin::new();
    assert!(without.view().slot_of("files.image_tools").is_none());
    assert!(matches!(
        without.activate("files.image_tools", "", Pick::Primary),
        Err(Error::NotFound { .. })
    ));

    let with = CommandsPlugin::with_groups(CommandGroups {
        pack16_g: true,
        ..CommandGroups::default()
    });
    assert_eq!(
        with.activate("files.image_tools", "", Pick::Primary)
            .unwrap(),
        Action::ShowList("image_tools".into())
    );
}

#[test]
fn host_tools_commands_require_bit_and_dispatch_flash_command() {
    let without = CommandsPlugin::new();
    assert!(without.view().slot_of("tool.screen_recorder").is_none());
    assert!(without.view().slot_of("tool.file_shelf").is_none());
    assert!(matches!(
        without.activate("tool.screen_recorder", "", Pick::Primary),
        Err(Error::NotFound { .. })
    ));

    let with = CommandsPlugin::with_groups(CommandGroups {
        host_tools: true,
        ..CommandGroups::default()
    });
    for (id, cmd) in [
        ("tool.screen_recorder", "screen_recorder"),
        ("tool.screen_ruler", "screen_ruler"),
        ("tool.screen_draw", "screen_draw"),
        ("tool.pin_overlay", "pin_overlay"),
        ("tool.camera_mirror", "camera_mirror"),
        ("tool.file_shelf", "file_shelf"),
        ("tool.audio_mixer", "audio_mixer"),
        ("tool.night_dim", "night_dim"),
        ("tool.menubar_organizer", "menubar_organizer"),
        ("tool.color_loupe", "color_loupe"),
    ] {
        // The compositor and its bar own this surface on Linux.
        if cfg!(target_os = "linux") && id == "tool.menubar_organizer" {
            assert!(with.view().slot_of(id).is_none(), "{id}");
            continue;
        }
        assert_eq!(
            with.activate(id, "", Pick::Primary).unwrap(),
            Action::FlashCommand(cmd.into()),
            "{id}"
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn windows_has_no_scroll_capture() {
    let with = CommandsPlugin::with_groups(CommandGroups {
        host_tools: true,
        ..CommandGroups::default()
    });
    assert!(with.view().slot_of("tool.scroll_stitcher").is_none());
}

#[cfg(target_os = "windows")]
#[test]
fn windows_only_host_tools_dispatch_flash_command() {
    let with = CommandsPlugin::with_groups(CommandGroups {
        host_tools: true,
        ..CommandGroups::default()
    });
    for (id, cmd) in [
        ("tool.screen_ocr", "screen_ocr"),
        ("tool.game_mode_guard", "game_mode_guard"),
        ("tool.space_quick_look", "space_quick_look"),
        ("tool.flash_island", "flash_island"),
        ("tool.flash_top_bar", "flash_top_bar"),
        ("tool.flash_dock", "flash_dock"),
    ] {
        assert_eq!(
            with.activate(id, "", Pick::Primary).unwrap(),
            Action::FlashCommand(cmd.into()),
            "{id}"
        );
    }
}

#[test]
fn hidden_integration_commands_are_discoverable_when_bit_is_on_and_route_to_integrations() {
    let p = CommandsPlugin::with_groups(CommandGroups {
        calendar: true,
        browsers: true,
        ..CommandGroups::default()
    });
    let view = p.view();
    let slot = view
        .slot_of("calendar.window")
        .expect("discoverable Open Calendar");
    let mut scratch = RowScratch::default();
    let row = view.item_row(slot, &mut scratch).unwrap();
    assert_eq!(row.subtitle, "Turn on in Settings -> Integrations");
    assert_eq!(
        p.activate("calendar.window", "", Pick::Primary).unwrap(),
        Action::FlashCommand("settings:integrations".into())
    );
    assert_eq!(
        p.activate("browsers.history", "", Pick::Primary).unwrap(),
        Action::FlashCommand("settings:integrations".into())
    );

    p.set_calendar_enabled(true);
    assert_eq!(
        p.activate("calendar.window", "", Pick::Primary).unwrap(),
        Action::OpenCalendarWindow(String::new())
    );
}

#[test]
fn retired_scroll_capture_browser_extension_and_outlook_commands_are_absent() {
    let removed_ids = [
        "tool.scroll_stitcher",
        "browser.extension_settings",
        "browser.copy_active_tab_url",
        "browser.copy_active_tab_markdown",
        "browser.ask_ai_about_tab",
        "browser.install_native_host",
    ];
    for table in [MAC_COMMANDS.as_slice(), WINDOWS_COMMANDS.as_slice()] {
        for cmd in table {
            assert!(
                !removed_ids.contains(&cmd.stable_id),
                "retired command still in table: {}",
                cmd.stable_id
            );
            let lower_title = cmd.title.to_ascii_lowercase();
            assert!(
                !lower_title.contains("scroll capture")
                    && !lower_title.contains("scroll stitcher")
                    && !lower_title.contains("browser extension")
                    && !lower_title.contains("outlook"),
                "retired feature title still in table: {} ({})",
                cmd.stable_id,
                cmd.title
            );
        }
    }

    let plugin = CommandsPlugin::with_groups(CommandGroups {
        host_tools: true,
        small_wins: true,
        calendar: true,
        ..CommandGroups::default()
    });
    let view = plugin.view();
    for id in removed_ids {
        assert!(
            view.slot_of(id).is_none(),
            "retired command visible in view: {id}"
        );
        assert!(
            matches!(
                plugin.activate(id, "", Pick::Primary),
                Err(Error::NotFound { .. })
            ),
            "retired command activated: {id}"
        );
    }
}
