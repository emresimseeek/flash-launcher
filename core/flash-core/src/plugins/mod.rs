//! The built-in plugins. Each is written against the same contract an external plugin will use.

pub mod app_leftovers;
pub mod apple_shortcuts;
pub mod apps;
pub mod archive_inspector;
pub mod audio;
pub mod bangs;
pub mod bluetooth;
pub mod browsers;
pub mod calc_history;
pub mod calculator;
pub mod calendar;
pub mod capture;
#[cfg(test)]
mod capture_tests;
pub mod cert_inspector;
pub mod clipboard;
pub mod commands;
pub mod desktop_tidy;
pub mod dev_tester;
pub mod devtools;
pub mod dir_compare;
pub mod disk_cache;
pub mod docker;
pub mod duplicate_finder;
pub mod emoji;
pub mod env_diff;
pub mod env_manager;
pub mod external;
pub mod fallbacks;
pub mod file_hash;
pub mod file_selection;
pub mod files;
pub mod folder_rules;
pub mod folder_templates;
pub mod front_tab;
pub mod git_repos;
pub mod gitignore_gen;
pub mod hosts_profiles;
pub mod http_inspector;
pub mod hyperkey;
pub mod image_tools;
pub mod ip_addresses;
pub(crate) mod json_store;
pub mod lan_drop;
pub mod markdown_tools;
pub mod menu_items;
pub mod monitor;
pub(crate) mod no_clobber;
pub mod now_playing;
pub mod obsidian;
pub mod open_windows;
#[cfg(test)]
mod open_windows_tests;
pub mod otp;
#[cfg(test)]
mod pack16_a_tests;
#[cfg(test)]
mod pack16_b_tests;
#[cfg(test)]
mod pack16_c_tests;
#[cfg(test)]
mod pack16_d_tests;
#[cfg(test)]
mod pack16_e_tests;
#[cfg(test)]
mod pack16_f_tests;
#[cfg(test)]
mod pack16_g_tests;
#[cfg(test)]
mod pack30_a_tests;
#[cfg(test)]
mod pack30_b_tests;
#[cfg(test)]
mod pack30_c_tests;
#[cfg(test)]
mod pack30_d_tests;
#[cfg(test)]
mod pack36_a_tests;
#[cfg(test)]
mod pack36_b_tests;
#[cfg(test)]
mod pack36_c_tests;
#[cfg(test)]
mod pack36_d_tests;
#[cfg(test)]
mod pack36_e_tests;
#[cfg(test)]
mod pack36_f_tests;
pub mod packages;
pub mod password_audit;
pub mod passwords;
pub mod paste_stack;
pub mod personal;
pub mod processes;
pub mod projects;
pub mod public_ip;
pub mod quicklinks;
pub mod quicklinks_link;
mod quicklinks_sync;
#[cfg(test)]
mod quicklinks_tests;
mod quicklinks_view;
pub mod screenshots;
#[cfg(test)]
mod screenshots_tests;
pub mod settings_panes;
pub mod shell;
pub mod shortcut_cheatsheet;
pub mod snippets;
pub mod ssh;
pub mod startup_services;
pub mod subnet_calc;
pub mod templates;
pub mod terminals;
pub mod text;
pub mod timers;
pub(crate) mod user_items;
pub mod wifi;
pub mod windows;
pub mod workspaces;

/// Maximum characters shown in a single-line row preview for clips and snippets; keeps rows
/// compact without truncating normal one-line items.
pub(crate) const PREVIEW_CHARS: usize = 200;
