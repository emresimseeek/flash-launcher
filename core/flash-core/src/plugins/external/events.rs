//! The core's side of the host's events. The host calls them on its own threads with none of its
//! locks held, and never after its stop began.

use std::sync::{Arc, Weak};

use flash_plugin_host::{HostEvents, PluginRows};
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::row::FollowUp;

use super::service::ExternalPlugins;
use crate::notice::Notice;

/// Forwards to the service while it lives; a host that outlives its core calls into nothing.
pub struct Events {
    service: Weak<ExternalPlugins>,
}

impl Events {
    /// Events for `service`.
    #[must_use]
    pub fn new(service: Weak<ExternalPlugins>) -> Events {
        Events { service }
    }
}

impl HostEvents for Events {
    fn rows(&self, plugin: &str, rows: Arc<PluginRows>) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        let (Some(slot), Some(wired)) = (service.slot(plugin), service.wired.get()) else {
            return;
        };
        if service.pages.update_dynamic_list(plugin, &rows) {
            wired.search.mark_stale();
            return;
        }
        if slot.publish(rows, || wired.search.latest()) {
            wired.search.mark_stale();
        }
    }

    fn follow_up(&self, plugin: &str, follow_up: Option<FollowUp>, refresh: bool) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        let Some(wired) = service.wired.get() else {
            return;
        };
        if let Some(follow_up) = follow_up {
            let is_box = service.view().by_id(plugin).is_some_and(|e| e.is_box);
            service.apply_follow_up(plugin, is_box, Some(Ok(follow_up)), None);
        }
        if refresh {
            // A number of its own, so the fresh rows answer no older query.
            let query_no = wired.search.reserve_query_no();
            wired.host.refresh(plugin, query_no);
        }
    }

    fn action_message(&self, plugin: &str, message: String) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        let Some(wired) = service.wired.get() else {
            return;
        };
        wired.search.post(Notice::PluginAction {
            plugin: plugin.to_owned(),
            action: crate::action::Action::ShowMessage(message),
            origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
        });
    }

    fn submit_done(
        &self,
        plugin: &str,
        outcome: Result<flash_plugin_protocol::decode::SubmitOutcome, ()>,
    ) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        let Some(wired) = service.wired.get() else {
            return;
        };
        let is_box = service.view().by_id(plugin).is_some_and(|e| e.is_box);
        wired.capabilities.clear_attachments(plugin);
        if let Ok(res) = outcome {
            if let Some(page_no) = service.pages.finish_submit_errors(plugin, &res.errors) {
                wired.search.post(Notice::PageState {
                    plugin: plugin.to_owned(),
                    page_no,
                });
            }
            if let Some(hud) = res.hud
                && service
                    .rich_ui_enabled
                    .load(std::sync::atomic::Ordering::Acquire)
            {
                wired
                    .search
                    .post(Notice::PluginToast(crate::core::PluginToastPayload {
                        plugin: plugin.to_owned(),
                        id: String::new(),
                        style: 0,
                        is_hud: true,
                        title: hud,
                        message: String::new(),
                        icon: String::new(),
                    }));
            }
            service.apply_follow_up(plugin, is_box, res.then, res.message);
        } else {
            let mut map = std::collections::BTreeMap::new();
            map.insert(String::new(), "The plugin could not do this.".to_owned());
            if let Some(page_no) = service.pages.finish_submit_errors(plugin, &map) {
                wired.search.post(Notice::PageState {
                    plugin: plugin.to_owned(),
                    page_no,
                });
            }
        }
    }

    fn suggest_done(
        &self,
        plugin: &str,
        view: &str,
        field: &str,
        items: Vec<flash_plugin_protocol::message::SuggestItem>,
    ) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        let Some(wired) = service.wired.get() else {
            return;
        };
        if let Some(page_no) = service.pages.set_suggestions(plugin, view, field, items) {
            wired.search.post(Notice::PageState {
                plugin: plugin.to_owned(),
                page_no,
            });
        }
    }

    fn manifest(&self, plugin: &str, manifest: Arc<Manifest>) {
        if let Some(service) = self.service.upgrade() {
            service.manifest_changed(plugin, manifest);
        }
    }

    fn states_changed(&self) {
        if let Some(service) = self.service.upgrade() {
            service.states_changed();
        }
    }

    fn reaped(&self, plugin: &str) {
        if let Some(service) = self.service.upgrade() {
            service.reaped(plugin);
        }
    }

    fn script_finished(&self, plugin: &str, file: &str, outcome: flash_plugin_host::ScriptOutcome) {
        if let Some(service) = self.service.upgrade() {
            service.script_finished(plugin, file, &outcome);
        }
    }

    fn secrets_wanted(&self, plugin: &str) {
        if let Some(service) = self.service.upgrade() {
            service.notify_secrets_wanted(plugin);
        }
    }

    fn menu(&self, plugin: &str, menu: Arc<flash_plugin_protocol::menu::CheckedMenuBar>) {
        if let Some(service) = self.service.upgrade() {
            service.on_menu_received(plugin, &menu);
        }
    }

    fn menu_failed(&self, _plugin: &str) {}

    fn menu_follow_up(&self, plugin: &str, follow_up: Option<FollowUp>, refresh: bool) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        let Some(wired) = service.wired.get() else {
            return;
        };
        if let Some(follow_up) = follow_up {
            let is_box = service.view().by_id(plugin).is_some_and(|e| e.is_box);
            service.apply_follow_up_with_origin(
                plugin,
                is_box,
                Some(Ok(follow_up)),
                None,
                crate::abi::PLUGIN_ACTION_ORIGIN_MENU,
            );
        }
        if refresh {
            wired
                .host
                .menu_refresh(plugin, flash_plugin_protocol::menu::MenuReason::Action);
        }
    }

    fn plugin_toast(&self, plugin: &str, toast: flash_plugin_host::PluginToast) {
        let Some(service) = self.service.upgrade() else {
            return;
        };
        if !service
            .rich_ui_enabled
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return;
        }
        let Some(wired) = service.wired.get() else {
            return;
        };
        wired
            .search
            .post(Notice::PluginToast(crate::core::PluginToastPayload {
                plugin: plugin.to_owned(),
                id: toast.id,
                style: toast.style,
                is_hud: toast.is_hud,
                title: toast.title,
                message: toast.message,
                icon: toast.icon,
            }));
    }
}
