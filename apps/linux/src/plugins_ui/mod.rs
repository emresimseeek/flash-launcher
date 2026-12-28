//! External plugins, Store, Account/Sync, pushed pages, and update-check runtime for Linux.

pub mod decoders;
pub mod pages_host;
pub mod secrets_bridge;
pub mod tray_plugins;
pub mod update_check;

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_core::abi::{PLUGIN_ACTION_ORIGIN_MENU, PluginHostCallRequest, PluginHostReplyStatus};
use flash_core::{Core, Event};
use gtk4::glib;
use gtk4::prelude::FileExt;

use crate::actions::{self, ActionOutcome};
use crate::input::ActiveScope;
use crate::panel::{PanelApp, show_status_from_worker, spawn_worker, with_app_state};
use crate::settings::{SettingsFocus, SettingsPage, SettingsTarget};

/// Per-panel runtime state for plugin views, pushed pages, and secrets coordination.
#[derive(Default)]
pub struct PluginRuntimeState {
    pub active_plugin_id: String,
    pub store_source_plugin: String,
    pub active_page: Option<pages_host::ActivePluginPage>,
    pub secrets: secrets_bridge::PluginSecretsBridge,
}

/// Locates the `flash-box` helper executable beside the running binary or under a `lib` folder.
/// Checks `FLASH_BOX_HELPER` first, then `<exe_dir>/flash-box`, `<exe_dir>/lib/flash-box`,
/// `<exe_dir>/../lib/flash-box`, and `<exe_dir>/../lib/flash/flash-box`.
pub fn find_box_helper() -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("FLASH_BOX_HELPER") {
        let p = PathBuf::from(env_path);
        if is_executable_file(&p) {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let canonical = std::fs::canonicalize(&exe).unwrap_or(exe);
    find_box_helper_from_exe(&canonical)
}

fn find_box_helper_from_exe(exe_path: &Path) -> Option<PathBuf> {
    let dir = exe_path.parent()?;
    let mut candidates = vec![dir.join("flash-box"), dir.join("lib").join("flash-box")];
    if let Some(parent) = dir.parent() {
        candidates.push(parent.join("lib").join("flash-box"));
        candidates.push(parent.join("lib").join("flash").join("flash-box"));
    }
    candidates.into_iter().find(|p| is_executable_file(p))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file() && meta.permissions().mode() & 0o111 != 0
}

/// Sends current host environment (`theme`, `locale`, `timezone`, `hourCycle`) to plugin hosts.
pub fn sync_plugin_env(core: &Core, dark: bool) {
    let theme = if dark { "dark" } else { "light" }.to_owned();
    let locale = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .ok()
        .and_then(|raw| raw.split('.').next().map(|s| s.replace('_', "-")))
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .unwrap_or_else(|| "en-US".to_owned());
    let timezone = crate::locale_feed::time_zone_id().unwrap_or_else(|| "UTC".to_owned());
    let hour_cycle = match crate::locale_feed::regional().hour_cycle {
        flash_core::HourCycle::Twelve => "12h",
        flash_core::HourCycle::TwentyFour | flash_core::HourCycle::Unknown => "24h",
    }
    .to_owned();
    if let Err(e) = core.plugin_env_set(flash_core::abi::PluginEnv {
        theme,
        locale,
        timezone,
        hour_cycle,
    }) {
        crate::panel::report_core_error("plugin_env_set", &e);
    }
}

/// The icon file of each installed plugin that has one, by plugin id.
pub(crate) fn plugin_icon_paths(core: &Core) -> HashMap<String, String> {
    let raw = match core.plugin_list() {
        Ok(raw) => raw,
        Err(err) => {
            eprintln!("flash-linux: plugin icons not read: {err}");
            return HashMap::new();
        }
    };
    decoders::decode_plugins(&raw)
        .into_iter()
        .filter(|p| !p.id.is_empty() && !p.icon_path.is_empty())
        .map(|p| (p.id, p.icon_path))
        .collect()
}

impl PanelApp {
    /// Handles plugin, store, page, and create-plugin outcomes before fallback handling.
    pub(crate) fn handle_plugin_outcome(
        &mut self,
        outcome: ActionOutcome,
    ) -> Option<ActionOutcome> {
        match outcome {
            ActionOutcome::OpenPlugin { id, query } => {
                self.plugin_state.active_plugin_id = id;
                self.enter_scope(ActiveScope::Plugin, &query);
                None
            }
            ActionOutcome::OpenPluginSettings(plugin_id) => {
                self.hide();
                let app = self.app.clone();
                let core = Arc::clone(&self.core);
                glib::idle_add_local_once(move || {
                    crate::settings::open_with_panel_at(
                        &app,
                        &core,
                        SettingsTarget {
                            page: SettingsPage::Plugins,
                            item: Some(plugin_id),
                            focus: SettingsFocus::None,
                        },
                    );
                });
                None
            }
            ActionOutcome::OpenStoreSource(plugin_id) => {
                self.plugin_state.store_source_plugin = plugin_id;
                self.enter_scope(ActiveScope::StoreSource, "");
                None
            }
            ActionOutcome::StoreTask => {
                self.set_status("Updating store\u{2026}");
                None
            }
            ActionOutcome::PublishPlugin => {
                let win = self.window.clone();
                let core = Arc::clone(&self.core);
                let dialog = gtk4::FileDialog::builder()
                    .title("Choose Plugin Folder to Publish")
                    .modal(true)
                    .build();
                dialog.select_folder(Some(&win), gtk4::gio::Cancellable::NONE, move |res| {
                    let Ok(folder) = res else {
                        return;
                    };
                    let Some(path) = folder.path() else {
                        return;
                    };
                    let path_str = path.to_string_lossy().into_owned();
                    spawn_worker("flash-store-pub-prep", move || {
                        match core.store_publish_prepare(&path_str) {
                            Ok(()) => {
                                glib::MainContext::default().invoke(|| {
                                    with_app_state(|st| {
                                        let _ = st.show(None);
                                        st.enter_scope(ActiveScope::StorePublish, "");
                                    });
                                });
                            }
                            Err(e) => show_status_from_worker(format!("Publish check failed: {e}")),
                        }
                    });
                });
                None
            }
            ActionOutcome::ShowPage { plugin, page_no } => {
                self.open_plugin_page(&plugin, page_no);
                None
            }
            ActionOutcome::SaveFile { path, suggested } => {
                let win = self.window.clone();
                let dialog = gtk4::FileDialog::builder()
                    .title("Save File")
                    .initial_name(&suggested)
                    .modal(true)
                    .build();
                dialog.save(Some(&win), gtk4::gio::Cancellable::NONE, move |res| {
                    let Ok(file) = res else {
                        return;
                    };
                    let Some(dest) = file.path() else {
                        return;
                    };
                    spawn_worker("flash-plugin-save-file", move || {
                        match std::fs::copy(&path, &dest) {
                            Ok(_) => show_status_from_worker("File saved.".to_owned()),
                            Err(e) => show_status_from_worker(format!("Could not save file: {e}")),
                        }
                    });
                });
                None
            }
            ActionOutcome::CreatePlugin { template_id, name } => {
                let core = Arc::clone(&self.core);
                self.set_status("Creating plugin\u{2026}");
                spawn_worker("flash-plugin-create", move || {
                    match core.plugin_create(&template_id, &name) {
                        Ok(action) => {
                            glib::MainContext::default().invoke(move || {
                                with_app_state(move |st| {
                                    let display = gtk4::gdk::Display::default();
                                    let next = actions::execute(action, display.as_ref());
                                    st.apply_action_outcome(next, false);
                                    st.set_status("Plugin created.");
                                });
                            });
                        }
                        Err(e) => show_status_from_worker(format!("Create plugin failed: {e}")),
                    }
                });
                None
            }
            other => Some(other),
        }
    }

    /// Handles plugin, store, account, sync, OAuth, page, toast, and host-call events.
    pub(crate) fn handle_plugin_event(&mut self, event: &Event) -> bool {
        match event {
            Event::PluginsChanged => {
                self.plugin_state.secrets.observe_plugins(&self.core);
                self.icons.set_plugin_paths(plugin_icon_paths(&self.core));
                crate::tray::bump_menu();
                crate::settings::notify_external_change("plugins");
                true
            }
            Event::PluginAction {
                plugin,
                action,
                origin,
            } => {
                let allow = *origin == PLUGIN_ACTION_ORIGIN_MENU
                    || (self.is_visible
                        && matches!(self.scope, ActiveScope::Plugin | ActiveScope::PluginPage)
                        && self.plugin_state.active_plugin_id == *plugin);
                if allow {
                    let display = gtk4::gdk::Display::default();
                    let outcome = actions::execute(action.clone(), display.as_ref());
                    self.apply_action_outcome(outcome, *origin == PLUGIN_ACTION_ORIGIN_MENU);
                }
                true
            }
            Event::PluginSecretsWanted(plugin_id) => {
                self.plugin_state
                    .secrets
                    .handle_secrets_wanted(Arc::clone(&self.core), plugin_id.clone());
                true
            }
            Event::PluginMenuChanged(_) => {
                crate::tray::bump_menu();
                true
            }
            Event::OAuthChanged(_) => {
                crate::settings::notify_external_change("plugins");
                true
            }
            Event::AccountChanged { .. } => {
                crate::settings::notify_external_change("account");
                true
            }
            Event::SyncChanged => {
                crate::settings::notify_external_change("account");
                true
            }
            Event::StoreChanged => {
                crate::settings::notify_external_change("store");
                if self.is_visible
                    && matches!(
                        self.scope,
                        ActiveScope::Store | ActiveScope::StoreSource | ActiveScope::StorePublish
                    )
                {
                    self.submit_search();
                }
                true
            }
            Event::StoreNotice(notice) => {
                self.set_status(&format!("{}: {}", notice.title, notice.body));
                crate::settings::notify_external_change("store");
                true
            }
            Event::PageState { plugin, page_no } => {
                self.refresh_plugin_page_state(plugin, *page_no);
                true
            }
            Event::PluginToast(toast) => {
                if toast.is_hud {
                    if let Err(e) = crate::notifications::send_notification(
                        0,
                        &toast.title,
                        &toast.message,
                        crate::notifications::EXPIRE_SERVER_DEFAULT,
                    ) {
                        eprintln!("flash-linux: plugin toast: {e}");
                    }
                } else if !toast.message.is_empty() {
                    self.set_status(&format!("{}: {}", toast.title, toast.message));
                } else {
                    self.set_status(&toast.title);
                }
                true
            }
            Event::PluginHostCall(req) => {
                self.handle_plugin_host_call(req);
                true
            }
            _ => false,
        }
    }

    fn handle_plugin_host_call(&self, req: &PluginHostCallRequest) {
        let core = Arc::clone(&self.core);
        let req_id = req.req_id;
        let op = req.op;
        let payload = req.payload.clone();
        spawn_worker("flash-plugin-host-rpc", move || {
            use flash_core::abi::PluginHostOp;
            let (status, body) = match op {
                PluginHostOp::NotifySend => {
                    let parsed: serde_json::Value =
                        serde_json::from_str(&payload).unwrap_or_default();
                    let title = parsed
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("Flash");
                    let body = parsed
                        .get("body")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    match crate::notifications::send_notification(
                        0,
                        title,
                        body,
                        crate::notifications::EXPIRE_SERVER_DEFAULT,
                    ) {
                        Ok(_) => (PluginHostReplyStatus::Ok, "{}".to_owned()),
                        Err(err) => (
                            PluginHostReplyStatus::Unavailable,
                            serde_json::json!({ "error": err }).to_string(),
                        ),
                    }
                }
                PluginHostOp::WindowsList => {
                    let clients = crate::hypr_windows::query_clients();
                    let list: Vec<serde_json::Value> = clients
                        .into_iter()
                        .filter(|c| c.mapped && !c.hidden)
                        .map(|c| {
                            serde_json::json!({
                                "token": c.address,
                                "title": c.title,
                                "app": c.class,
                                "workspace": c.workspace_name,
                                "bounds": { "x": c.x, "y": c.y, "width": c.width, "height": c.height }
                            })
                        })
                        .collect();
                    (
                        PluginHostReplyStatus::Ok,
                        serde_json::json!({ "windows": list }).to_string(),
                    )
                }
                PluginHostOp::WindowsFocus => {
                    let parsed: serde_json::Value =
                        serde_json::from_str(&payload).unwrap_or_default();
                    let token = parsed
                        .get("token")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    match crate::hypr_windows::focus_window(token) {
                        Ok(()) => (PluginHostReplyStatus::Ok, "{}".to_owned()),
                        Err(err) => (
                            PluginHostReplyStatus::Error,
                            serde_json::json!({ "error": err }).to_string(),
                        ),
                    }
                }
                PluginHostOp::AudioList | PluginHostOp::AudioSet => {
                    match crate::audio::AudioService::sync_core(&core) {
                        Ok(_) => (PluginHostReplyStatus::Ok, "{}".to_owned()),
                        Err(err) => (
                            PluginHostReplyStatus::Unavailable,
                            serde_json::json!({ "error": err }).to_string(),
                        ),
                    }
                }
                _ => (PluginHostReplyStatus::Unavailable, "{}".to_owned()),
            };
            let _ = core.plugin_host_reply(req_id, status, &body);
        });
    }

    pub(crate) fn active_plugin_scope_name(&self) -> &str {
        match self.scope {
            ActiveScope::Plugin | ActiveScope::PluginPage => &self.plugin_state.active_plugin_id,
            ActiveScope::StoreSource => &self.plugin_state.store_source_plugin,
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_box_helper_beside_exe_and_in_lib_dirs() {
        let base = std::env::temp_dir().join(format!("flash-box-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin_dir = base.join("bin");
        let lib_dir = base.join("lib").join("flash");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::create_dir_all(&lib_dir).unwrap();
        let exe = bin_dir.join("flash-linux");
        std::fs::write(&exe, b"bin").unwrap();
        assert_eq!(find_box_helper_from_exe(&exe), None);

        let lib_box = lib_dir.join("flash-box");
        std::fs::write(&lib_box, b"box").unwrap();
        let mut perms = std::fs::metadata(&lib_box).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&lib_box, perms).unwrap();
        assert_eq!(find_box_helper_from_exe(&exe), Some(lib_box));

        let sibling_box = bin_dir.join("flash-box");
        std::fs::write(&sibling_box, b"box").unwrap();
        let mut perms = std::fs::metadata(&sibling_box).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&sibling_box, perms).unwrap();
        assert_eq!(find_box_helper_from_exe(&exe), Some(sibling_box));

        let _ = std::fs::remove_dir_all(&base);
    }
}
