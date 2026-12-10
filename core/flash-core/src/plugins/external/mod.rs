//! Local plugins: folders installed from this machine whose process speaks the plugin protocol.
//! The root list holds one entry row per plugin; its rows appear only in its own scope, where
//! every keystroke goes to the plugin and the search never waits for it.
//!
//! - `config`: the `[plugins]` section;
//! - `hash`: the folder hash an install pins and the check before each spawn;
//! - `installed`: the installed set with each plugin's state and words;
//! - `entries` and `scope`: the two registry entries, root and plugin scope;
//! - `rows`: each plugin's numbered reply snapshots;
//! - `service`, `loader` and `events`: install and remove, the manifest loader, the host's events;
//! - `wiring`: what the host is built from.

pub mod approval;
mod box_actions;
mod capabilities;
pub mod commands_meta;
pub mod config;
mod core_caps;
pub(crate) mod data_caps;
mod data_caps_util;
pub mod dev_watch;
pub mod entries;
mod events;
pub mod git;
pub mod hash;
mod host_gate;
pub(crate) mod host_rpc;
pub mod images;
pub mod install_ops;
pub mod installed;
pub mod layout;
mod layout_visuals;
mod loader;
pub mod menu;
mod menu_input_create;
pub mod oauth;
pub mod pages;
pub mod pages_rows;
mod pages_service;
pub(crate) mod permission_text;
pub mod review;
pub mod rows;
pub mod scope;
pub mod scripts;
pub mod secrets;
mod service;
pub mod settings;
mod store_bridge;
mod trust_service;
pub mod wiring;

pub(crate) use capabilities::ProxyResolver;
pub(crate) use commands_meta::CommandCapsRefs;
pub(crate) use core_caps::CoreCapsRefs;
pub(crate) use data_caps::{DataCapsRefs, DataWriteBudget, SyncCommitFn};
pub use entries::ExternalEntries;
pub use pages_rows::ExternalPageRows;
pub use scope::ExternalRows;
pub use service::{ExternalDeps, ExternalPlugins};

/// Wiring inputs supplied once when `Core` attaches external plugins to runtime services.
#[expect(
    clippy::struct_excessive_bools,
    reason = "feature flags forwarded from CoreConfig"
)]
pub(crate) struct Attach {
    /// The search thread's shared state: notices and stale marks.
    pub(crate) search: std::sync::Arc<crate::search::Shared>,
    /// The settings, for in-place edits of `[plugins]`.
    pub(crate) settings: std::sync::Weak<crate::settings::SettingsService>,
    /// The dangling-shortcut counts, recounted when the installed set changes.
    pub(crate) dangling: std::sync::Weak<crate::dangling::Dangling>,
    /// The core's data folder.
    pub(crate) data_dir: std::path::PathBuf,
    /// Path to the `flash-box` helper executable, or `None` when unavailable.
    pub(crate) box_helper: Option<std::path::PathBuf>,
    /// For log lines.
    pub(crate) core_id: u64,
    /// The core's clock.
    pub(crate) clock: std::sync::Arc<crate::clock::CoreClock>,
    /// Optional proxy resolver for box-plugin HTTP requests.
    pub(crate) proxy_resolver: Option<ProxyResolver>,
    /// `[plugins]` at start.
    pub(crate) start: Option<crate::settings::Table>,
    pub(crate) secrets_enabled: bool,
    pub(crate) views_enabled: bool,
    pub(crate) menu_bar_enabled: bool,
    pub(crate) create_plugin_enabled: bool,
    pub(crate) web_panel_enabled: bool,
    pub(crate) plugin_oauth_enabled: bool,
    pub(crate) plugin_core_caps_enabled: bool,
    pub(crate) plugin_commands_enabled: bool,
    pub(crate) plugin_rich_ui_enabled: bool,
    pub(crate) plugin_visuals_enabled: bool,
    /// Shared core OAuth service for `auth.token`, `NeedsSetup` evaluation, and grant cleanup.
    pub(crate) oauth: Option<std::sync::Arc<crate::oauth::OAuthService>>,
}

#[cfg(test)]
mod box_tests;
#[cfg(test)]
mod commands_meta_tests;
#[cfg(test)]
mod data_caps_quicklink_tests;
#[cfg(test)]
mod data_caps_tests;
#[cfg(test)]
mod hash_tests;
#[cfg(test)]
mod images_tests;
#[cfg(test)]
mod pages_tests;
#[cfg(test)]
mod query_cap_tests;
#[cfg(test)]
mod rich_ui_tests;
#[cfg(test)]
mod script_commands_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trust_settings_tests;

#[cfg(test)]
pub(crate) fn box_actions_resolve_test(
    action: &flash_plugin_protocol::row::Action,
    is_box: bool,
    web_panel: bool,
) -> Result<crate::action::Action, crate::error::Error> {
    box_actions::resolve_row_action(action, is_box, "me/test", None, web_panel)
}

#[cfg(test)]
pub(crate) fn box_follow_up_test(
    follow_up: flash_plugin_protocol::row::FollowUp,
    is_box: bool,
    web_panel: bool,
) -> Option<crate::action::Action> {
    let dir = std::env::temp_dir();
    box_actions::resolve_follow_up(follow_up, is_box, "me/test", &dir, web_panel)
}
