//! Header contract tests: callback event docs, exported function count and panic boundary check.

/// Total `extern "C"` exports in `flash.h` (225 frozen bridge v1 functions plus 19 test hooks).
const EXPORT_COUNT: usize = 244;

const PINNED_EXPORTS: &[&str] = &[
    "flash_core_flush",
    "flash_setting_get",
    "flash_setting_set",
    "flash_setting_describe",
    "flash_test_set_clock",
    "flash_plugin_oauth_get",
    "flash_plugin_oauth_sign_in",
    "flash_plugin_oauth_sign_out",
    "flash_test_set_oauth_source",
    "flash_quicklink_add",
    "flash_quicklink_update",
    "flash_quicklink_remove",
    "flash_quicklink_list",
    "flash_alias_add",
    "flash_alias_remove",
    "flash_alias_list",
    "flash_hotkey_set",
    "flash_hotkey_remove",
    "flash_hotkey_list",
    "flash_hotkey_fired",
    "flash_list_free",
    "flash_clipboard_changed",
    "flash_clip_get",
    "flash_clip_delete",
    "flash_clip_clear",
    "flash_calc_history_delete",
    "flash_calc_history_clear",
    "flash_rates_status",
    "flash_rates_key_set",
    "flash_test_rates_seed",
    "flash_test_set_clip_mirror_cap",
    "flash_ranking_clear",
    "flash_query_history",
    "flash_shortcuts_dangling",
    "flash_snippet_add",
    "flash_snippet_update",
    "flash_snippet_remove",
    "flash_snippet_list",
    "flash_snippet_render",
    "flash_key_typed",
    "flash_index_scan",
    "flash_files_changed",
    "flash_index_status",
    "flash_bookmarks_supply",
    "flash_browser_tabs_set",
    "flash_address_bar_url",
    "flash_files_set_blocked",
    "flash_index_set_priority",
    "flash_index_roots",
    "flash_block_sections",
    "flash_fallback_list",
    "flash_fallback_edit",
    "flash_build_version",
    "flash_home",
    "flash_row_item_key",
    "flash_pin_set",
    "flash_pin_remove",
    "flash_pin_list",
    "flash_suggestion_hide",
    "flash_suggestion_unhide_all",
    "flash_command_list",
    "flash_row_actions",
    "flash_row_action_shortcuts",
    "flash_color_picked",
    "flash_front_app_set",
    "flash_file_selection_set",
    "flash_front_tab_set",
    "flash_now_playing_set",
    "flash_plugin_install",
    "flash_plugin_install_box",
    "flash_scripts_install",
    "flash_plugin_remove",
    "flash_plugin_set_enabled",
    "flash_plugin_list",
    "flash_apple_shortcuts_refresh",
    "flash_program_run",
    "flash_program_cancel",
    "flash_test_set_apple_shortcuts_fake",
    "flash_processes_set",
    "flash_audio_devices_set",
    "flash_timer_list",
    "flash_timer_edit",
    "flash_text_input_set",
    "flash_text_input_clear",
    "flash_window_place",
    "flash_window_command_list",
    "flash_window_command_add",
    "flash_window_command_update",
    "flash_window_command_remove",
    "flash_window_layout_save",
    "flash_window_layout_rename",
    "flash_window_layout_remove",
    "flash_window_layout_list",
    "flash_item_disable",
    "flash_item_enable",
    "flash_disabled_list",
    "flash_root_sources",
    "flash_ranking_forget",
    "flash_secret_fetch",
    "flash_passwords_unlock",
    "flash_passwords_lock",
    "flash_passwords_expire",
    "flash_test_set_program",
    "flash_open_windows_set",
    "flash_menu_items_set",
    "flash_locale_set",
    "flash_link_parse",
    "flash_link_item_block",
    "flash_link_for",
    "flash_lookup_answer",
    "flash_lookup_clear",
    "flash_projects_supply",
    "flash_scope_left",
    "flash_test_set_integration_home",
    "flash_scope_shown",
    "flash_shell_history_clear",
    "flash_terminal_open_action",
    "flash_test_set_shell_fake",
    "flash_test_set_packages_fake",
    "flash_snippet_put",
    "flash_quicklink_put",
    "flash_link_target",
    "flash_item_arguments",
    "flash_quicklink_render",
    "flash_clip_set_title",
    "flash_clip_recent_windows",
    "flash_clip_delete_recent",
    "flash_qr_encode",
    "flash_import_preview",
    "flash_import_apply",
    "flash_export",
    "flash_backup_restore",
    "flash_account_get",
    "flash_account_sign_in",
    "flash_account_sign_out",
    "flash_account_refresh",
    "flash_test_host_services_roundtrip",
    "flash_plugin_review",
    "flash_plugin_approve",
    "flash_plugin_git_fetch",
    "flash_plugin_settings",
    "flash_plugin_setting_set",
    "flash_plugin_secret_provide",
    "flash_plugin_entries",
    "flash_sync_get",
    "flash_sync_conflicts",
    "flash_sync_request",
    "flash_sync_resolve_conflict",
    "flash_block_layout",
    "flash_plugin_image_open",
    "flash_page_get",
    "flash_page_actions",
    "flash_page_activate",
    "flash_page_close",
    "flash_plugin_help",
    "flash_page_state",
    "flash_form_submit",
    "flash_form_suggest",
    "flash_web_check",
    "flash_web_actions",
    "flash_web_visit",
    "flash_web_history_delete",
    "flash_web_history_clear",
    "flash_screenshots_set",
    "flash_screenshots_latest",
    "flash_image_text_recognized",
    "flash_contacts_set",
    "flash_reminders_set",
    "flash_app_notes_set",
    "flash_test_plugin_feed",
    "flash_test_set_capture_fake",
    "flash_panel_shown",
    "flash_calendar_accounts",
    "flash_calendar_list",
    "flash_calendar_events",
    "flash_calendar_account_add",
    "flash_calendar_account_remove",
    "flash_calendar_set",
    "flash_calendar_refresh",
    "flash_calendar_event_action",
    "flash_test_set_calendar_source",
    "flash_notes_list",
    "flash_notes_save",
    "flash_notes_delete",
    "flash_notes_export_md",
    "flash_tasks_list",
    "flash_tasks_save",
    "flash_tasks_toggle",
    "flash_tasks_delete",
    "flash_plugin_host_reply",
    "flash_plugin_env_set",
    "flash_plugin_command_run",
    "flash_plugin_row_detail",
    "flash_activate_plugin_action",
    "flash_focus_state_json",
    "flash_focus_command_json",
    "flash_dictation_command_json",
    "flash_ai_state_json",
    "flash_ai_command_json",
    "flash_mcp_state_json",
    "flash_mcp_command_json",
    "flash_browser_state_json",
    "flash_browser_command_json",
    "flash_studio_state_json",
    "flash_studio_command_json",
    "flash_agents_state_json",
    "flash_agents_command_json",
    "flash_migrator_command_json",
    "flash_store_schema_version",
    "flash_store_prepare_downgrade",
];

// The callback doc is the frozen header's one place that says what `payload` is per kind; a
// kind described only on its enum value leaves wrapper authors reading the callback without it.
#[test]
fn the_callback_doc_describes_every_event_kind() {
    let header = include_str!("../include/flash.h");
    let enum_at = header
        .find("enum FlashEventKind")
        .expect("the event kind enum");
    let enum_end = enum_at + header[enum_at..].find("};").expect("the enum's end");
    let kinds: Vec<&str> = header[enum_at..enum_end]
        .lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix("FLASH_EVENT_KIND_"))
        .filter_map(|l| l.split_once(' ').map(|(name, _)| name))
        .collect();
    assert!(kinds.len() >= 6, "{kinds:?}");
    let typedef_at = header
        .find("typedef void (*FlashEventCallback)")
        .expect("the callback typedef");
    let doc_at = header[..typedef_at].rfind("/**").expect("the callback doc");
    let doc = &header[doc_at..typedef_at];
    for kind in kinds {
        assert!(
            doc.contains(&format!("`FLASH_EVENT_KIND_{kind}`: ")),
            "the FlashEventCallback doc does not describe FLASH_EVENT_KIND_{kind}"
        );
    }
}

#[test]
fn exports_count_matches_pinned_total() {
    let header = include_str!("../include/flash.h");
    let mut names: Vec<&str> = header
        .lines()
        .filter(|l| !l.starts_with([' ', '*', '/', '#', '}', '\t']))
        .filter_map(|l| {
            let at = l.find(" flash_")? + 1;
            let name = &l[at..];
            let end = name.find('(')?;
            Some(&name[..end])
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), EXPORT_COUNT, "{names:?}");
    for expected in PINNED_EXPORTS {
        assert!(names.contains(expected), "{expected} missing");
    }
}

/// A panic must never cross into the app, so every export that returns a status runs its body
/// through `boundary` (which turns a panic into INTERNAL), directly or through a helper that
/// does; the one forced-panic test then stands for all of them. The free functions, which return
/// nothing, use `boundary_void`.
#[test]
fn every_export_runs_inside_the_panic_boundary() {
    fn export_bodies() -> Vec<(String, String, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut out = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for part in text.split("extern \"C\" fn ").skip(1) {
                let name: String = part
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                let end = part.find("\n}\n").unwrap_or(part.len());
                out.push((name, part[..end].to_owned(), text.clone()));
            }
        }
        out
    }

    let exports = export_bodies();
    assert_eq!(
        exports.len(),
        EXPORT_COUNT,
        "every export, test hooks included"
    );
    let mut outside = Vec::new();
    for (name, body, file) in &exports {
        let (signature, _) = body.split_once('{').unwrap_or((body, ""));
        let guarded = if signature.contains("-> FlashStatus") {
            body.contains("boundary(")
                || body.contains("boundary_with_reset(")
                || body.contains("list_export(")
                || body
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .any(|word| {
                        !word.is_empty()
                            && file.contains(&format!("unsafe fn {word}("))
                            && file
                                .split(&format!("unsafe fn {word}("))
                                .nth(1)
                                .and_then(|rest| rest.split("\n}\n").next())
                                .is_some_and(|helper| {
                                    helper.contains("boundary(out_err")
                                        || helper.contains("boundary_with_reset(out_err")
                                })
                    })
        } else {
            body.contains("boundary_void(")
        };
        if !guarded {
            outside.push(name.clone());
        }
    }
    assert!(
        outside.is_empty(),
        "exports outside the panic boundary: {outside:?}"
    );
}
