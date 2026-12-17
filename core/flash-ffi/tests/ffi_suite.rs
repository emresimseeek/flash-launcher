//! Combined integration test binary for stateless `flash-ffi` test modules so Cargo links
//! `flash-ffi` once instead of once per file (nextest still runs each test in its own process).

#[expect(
    dead_code,
    reason = "common helpers are shared with log and scenario test binaries"
)]
mod common;

mod abi;
mod account;
mod actions;
mod agents;
mod app_notes;
mod apps;
mod browsers;
mod calc_history;
mod calendar;
mod capture;
mod clipboard;
mod commands;
mod contacts;
mod devtools;
mod exports_args;
mod exports_header;
mod exports_lifecycle;
mod fallbacks;
mod files;
mod front_app;
mod home;
mod image_text;
mod links;
mod locale;
mod lookups;
mod monitor;
mod navigation;
mod notes;
mod passwords;
mod plugin_commands;
mod plugin_core_caps;
mod plugin_menu_input_create;
mod plugin_oauth;
mod plugin_query_cap;
mod plugin_rich_ui;
mod plugin_trust_settings;
mod plugins;
mod programs;
mod rates;
mod reminders;
mod roots;
mod search;
mod settings;
mod snippets;
mod storage;
mod sys;
mod text;
mod text_tools;
mod web;
mod windows;
