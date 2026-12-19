//! The C bridge of flash: `extern "C"` exports over `flash-core`, and nothing else.
//!
//! Every export returns a status and, on failure, an error object the caller frees with
//! `flash_error_free`. Panics never cross the boundary.
//!
//! Thread safety: every function is safe to call from any thread on the same core handle,
//! except `flash_core_free`, which must not race any other call on that handle and must not be
//! called from inside the event callback.
#![deny(missing_docs)]

pub mod account;
pub mod actions;
pub mod agents;
pub mod ai;
pub mod apps;
mod boundary;
pub mod browser_ext;
pub mod browsers;
pub mod calculator;
pub mod calendar;
pub mod capture;
pub mod clipboard;
pub mod core;
pub mod devtools;
pub mod dictation;
pub mod error;
pub mod files;
pub mod focus;
pub mod front_app;
pub mod home;
pub mod import_export;
pub mod keys;
pub mod links;
pub mod lists;
pub mod log;
pub mod lookups;
pub mod mcp;
pub mod migrator;
pub mod monitor;
pub mod navigation;
pub mod notes;
pub mod pages;
pub mod passwords;
pub mod personal;
pub mod plugin_menu;
pub mod plugin_oauth;
pub mod plugin_settings;
pub mod plugin_trust;
pub mod plugins;
pub mod programs;
pub mod qr;
pub mod quicklinks;
pub mod rates;
pub mod results;
pub mod search;
pub mod settings;
pub mod shortcuts;
pub mod snippets;
pub mod storage;
pub mod store;
pub mod string;
pub mod studio;
pub mod sync;
pub mod sys;
pub mod test_hooks;
pub mod text;
pub mod types;
pub mod version;
pub mod web;
pub mod windows;

pub use crate::account::{
    flash_account_get, flash_account_refresh, flash_account_sign_in, flash_account_sign_out,
};
pub use crate::actions::{
    flash_command_list, flash_fallback_edit, flash_fallback_list, flash_row_action_shortcuts,
    flash_row_actions,
};
pub use crate::agents::{flash_agents_command_json, flash_agents_state_json};
pub use crate::ai::{flash_ai_command_json, flash_ai_state_json};
pub use crate::apps::{flash_apps_changed, flash_apps_sync};
pub use crate::browser_ext::{flash_browser_command_json, flash_browser_state_json};
pub use crate::browsers::{
    FLASH_BROWSER_FLAG_CAN_RELOAD, FLASH_BROWSER_TAB_FLAG_ACTIVE,
    FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW, FlashBookmarkRecord, FlashBookmarkSource,
    FlashBrowserState, FlashBrowserTab, FlashBrowserTabsFeed, FlashBrowserTabsState,
    flash_address_bar_url, flash_bookmarks_supply, flash_browser_tabs_set,
};
pub use crate::calculator::{flash_calc_history_clear, flash_calc_history_delete};
pub use crate::calendar::{
    flash_calendar_account_add, flash_calendar_account_remove, flash_calendar_accounts,
    flash_calendar_event_action, flash_calendar_events, flash_calendar_list,
    flash_calendar_refresh, flash_calendar_set, flash_panel_shown, flash_test_set_calendar_source,
};
pub use crate::capture::{
    flash_image_text_recognized, flash_screenshots_latest, flash_screenshots_set,
};
pub use crate::clipboard::{
    flash_clip_clear, flash_clip_delete, flash_clip_delete_recent, flash_clip_get,
    flash_clip_recent_windows, flash_clip_set_pinned, flash_clip_set_title,
    flash_clipboard_changed,
};
pub use crate::core::{flash_core_free, flash_core_new, flash_locale_set};
pub use crate::devtools::flash_color_picked;
pub use crate::dictation::flash_dictation_command_json;
pub use crate::error::flash_error_free;
pub use crate::files::{
    flash_files_changed, flash_files_set_blocked, flash_index_roots, flash_index_scan,
    flash_index_set_priority, flash_index_status, flash_projects_supply,
};
pub use crate::focus::{flash_focus_command_json, flash_focus_state_json};
pub use crate::front_app::{
    flash_file_selection_set, flash_front_app_set, flash_front_tab_set, flash_now_playing_set,
};
pub use crate::home::{
    flash_block_sections, flash_disabled_list, flash_home, flash_item_disable, flash_item_enable,
    flash_pin_list, flash_pin_remove, flash_pin_set, flash_root_sources, flash_row_item_key,
    flash_suggestion_hide, flash_suggestion_unhide_all,
};
pub use crate::import_export::{
    flash_backup_restore, flash_export, flash_import_apply, flash_import_preview,
};
pub use crate::keys::flash_key_typed;
pub use crate::links::{flash_link_for, flash_link_item_block, flash_link_parse};
pub use crate::lists::flash_list_free;
pub use crate::log::{flash_log, flash_log_init, flash_log_shutdown};
pub use crate::lookups::{flash_lookup_answer, flash_lookup_clear};
pub use crate::mcp::{flash_mcp_command_json, flash_mcp_state_json};
pub use crate::migrator::flash_migrator_command_json;
pub use crate::monitor::{
    flash_bluetooth_devices_set, flash_ip_addresses_set, flash_monitor_clear,
    flash_monitor_sample_set, flash_wifi_networks_set,
};
pub use crate::navigation::{flash_menu_items_set, flash_open_windows_set};
pub use crate::notes::{
    flash_notes_delete, flash_notes_export_md, flash_notes_list, flash_notes_save,
    flash_tasks_delete, flash_tasks_list, flash_tasks_save, flash_tasks_toggle,
};
pub use crate::pages::{
    flash_activate_plugin_action, flash_block_layout, flash_form_submit, flash_form_suggest,
    flash_page_actions, flash_page_activate, flash_page_close, flash_page_get, flash_page_state,
    flash_plugin_help, flash_plugin_image_open, flash_plugin_row_detail,
};
pub use crate::passwords::{
    flash_passwords_expire, flash_passwords_lock, flash_passwords_unlock, flash_secret_fetch,
};
pub use crate::personal::{flash_app_notes_set, flash_contacts_set, flash_reminders_set};
pub use crate::plugin_menu::{
    FLASH_PLUGIN_MENU_ITEM_FLAG_CHECKED, FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED,
    FlashPluginMenuItemKind, FlashPluginMenuItemRecord, flash_plugin_create,
    flash_plugin_input_allow, flash_plugin_input_set, flash_plugin_menu,
    flash_plugin_menu_activate, flash_plugin_menu_opened, flash_plugin_menu_set_enabled,
};
pub use crate::plugin_oauth::{
    flash_plugin_oauth_get, flash_plugin_oauth_sign_in, flash_plugin_oauth_sign_out,
};
pub use crate::plugin_settings::{
    FLASH_PLUGIN_SETTING_FLAG_MISSING, FLASH_PLUGIN_SETTING_FLAG_REQUIRED,
    FLASH_PLUGIN_SETTING_FLAG_SECRET_PROVIDED, FLASH_PLUGIN_SETTING_FLAG_STORED,
    FLASH_PLUGIN_SETTING_FLAG_STORED_INVALID, FlashPluginEntryRecord, FlashPluginSettingKind,
    FlashPluginSettingRecord, flash_plugin_entries, flash_plugin_secret_provide,
    flash_plugin_setting_set, flash_plugin_settings,
};
pub use crate::plugin_trust::{
    FLASH_REVIEW_FLAG_ADDED, FLASH_REVIEW_FLAG_CHANGED, FLASH_REVIEW_FLAG_REMOVED,
    FLASH_REVIEW_FLAG_WARNING, FlashPluginRecordV2, FlashPluginReviewRecord, FlashReviewPart,
    flash_plugin_approve, flash_plugin_git_fetch, flash_plugin_review,
};
pub use crate::plugins::{
    FLASH_PLUGIN_ACTION_ORIGIN_MENU, FLASH_PLUGIN_ACTION_ORIGIN_SCOPE, FLASH_PLUGIN_FLAG_BOX,
    FLASH_PLUGIN_FLAG_DEV, FLASH_PLUGIN_FLAG_GIT, FLASH_PLUGIN_FLAG_INPUT_ALLOWED,
    FLASH_PLUGIN_FLAG_INPUT_CLIPBOARD, FLASH_PLUGIN_FLAG_INPUT_SELECTION,
    FLASH_PLUGIN_FLAG_INSTANT, FLASH_PLUGIN_FLAG_MENU_BAR, FLASH_PLUGIN_FLAG_MENU_BAR_ON,
    FLASH_PLUGIN_FLAG_RUNNING, FLASH_PLUGIN_FLAG_SCRIPTS, FLASH_PLUGIN_FLAG_SIGN_IN,
    FLASH_PLUGIN_FLAG_STORE, FLASH_PLUGIN_FLAG_WINDOW_BROWSER, FLASH_PLUGIN_FLAG_WINDOW_STUDIO,
    FLASH_PLUGIN_INPUT_MAX_BYTES, FlashPluginActionEvent, FlashPluginRecord, FlashPluginState,
    flash_plugin_command_run, flash_plugin_env_set, flash_plugin_host_reply, flash_plugin_install,
    flash_plugin_install_box, flash_plugin_list, flash_plugin_remove, flash_plugin_set_enabled,
    flash_scripts_install,
};
pub use crate::programs::{
    flash_apple_shortcuts_refresh, flash_program_cancel, flash_program_run, flash_scope_shown,
    flash_shell_history_clear, flash_terminal_open_action,
};
pub use crate::qr::flash_qr_encode;
pub use crate::quicklinks::{
    flash_link_target, flash_quicklink_add, flash_quicklink_list, flash_quicklink_put,
    flash_quicklink_remove, flash_quicklink_render, flash_quicklink_update,
};
pub use crate::rates::{flash_rates_key_set, flash_rates_status};
pub use crate::results::flash_results_free;
pub use crate::search::{flash_activate, flash_scope_left, flash_search};
pub use crate::settings::{flash_setting_describe, flash_setting_get, flash_setting_set};
pub use crate::shortcuts::{
    flash_alias_add, flash_alias_list, flash_alias_remove, flash_hotkey_fired, flash_hotkey_list,
    flash_hotkey_remove, flash_hotkey_set, flash_shortcuts_dangling,
};
pub use crate::snippets::{
    flash_item_arguments, flash_snippet_add, flash_snippet_list, flash_snippet_put,
    flash_snippet_remove, flash_snippet_render, flash_snippet_update,
};
pub use crate::storage::{
    flash_core_flush, flash_query_history, flash_ranking_clear, flash_ranking_forget,
};
pub use crate::store::{
    FLASH_STORE_LINE_FLAG_NEW, FlashStoreDetailLine, FlashStoreLineKind, FlashStoreNoticeEvent,
    FlashStoreNoticeKind, flash_store_detail, flash_store_publish_prepare,
    flash_test_set_store_source,
};
pub use crate::string::flash_string_free;
pub use crate::studio::{flash_studio_command_json, flash_studio_state_json};
pub use crate::sync::{
    flash_sync_conflicts, flash_sync_get, flash_sync_request, flash_sync_resolve_conflict,
};
pub use crate::sys::{
    flash_audio_devices_set, flash_processes_set, flash_timer_edit, flash_timer_list,
};
pub use crate::test_hooks::{
    flash_test_dummy_results, flash_test_fire_event, flash_test_force_error,
    flash_test_force_panic, flash_test_host_services_roundtrip,
    flash_test_set_apple_shortcuts_fake, flash_test_set_capture_fake,
    flash_test_set_clip_mirror_cap, flash_test_set_clock, flash_test_set_integration_home,
    flash_test_set_packages_fake, flash_test_set_program, flash_test_set_shell_fake,
    flash_test_set_speed_test_fake,
};
pub use crate::test_hooks::{
    flash_test_plugin_feed, flash_test_rates_seed, flash_test_set_oauth_source,
};
pub use crate::text::{flash_text_input_clear, flash_text_input_set};
pub use crate::types::*;
pub use crate::version::{
    flash_build_version, flash_store_prepare_downgrade, flash_store_schema_version, flash_version,
};
pub use crate::web::{
    flash_web_actions, flash_web_check, flash_web_history_clear, flash_web_history_delete,
    flash_web_visit,
};
pub use crate::windows::{
    flash_window_command_add, flash_window_command_list, flash_window_command_remove,
    flash_window_command_update, flash_window_layout_list, flash_window_layout_remove,
    flash_window_layout_rename, flash_window_layout_save, flash_window_place,
};
