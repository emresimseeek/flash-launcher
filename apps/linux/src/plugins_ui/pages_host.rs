//! Connects pushed plugin pages (`List`, `Detail`, `Reading`, `Form`) and `help.md` to the
//! existing launcher `PageView` and `FormView`.

use std::collections::BTreeMap;

use flash_core::abi_pages::PageKind;
use gtk4::prelude::WidgetExt;

use crate::input::ActiveScope;
use crate::panel::PanelApp;
use crate::plugins_ui::decoders::{decode_page_document, decode_page_form, decode_page_state};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivePluginPage {
    pub plugin: String,
    pub page_no: u32,
    pub kind: PageKind,
}

impl PanelApp {
    pub(crate) fn open_plugin_page(&mut self, plugin: &str, page_no: u32) {
        if page_no == 0 {
            self.close_active_plugin_page();
            return;
        }
        let Ok((info, raw)) = self.core.page_get(plugin, page_no) else {
            self.set_status("Could not load plugin page.");
            return;
        };
        match info.kind {
            PageKind::List => {
                self.views.form.close();
                self.views.page.close();
                self.plugin_state.active_page = Some(ActivePluginPage {
                    plugin: plugin.to_owned(),
                    page_no,
                    kind: PageKind::List,
                });
                self.plugin_state.active_plugin_id = plugin.to_owned();
                self.enter_scope(ActiveScope::PluginPage, "");
            }
            PageKind::Detail | PageKind::Reading => {
                let doc = decode_page_document(&raw);
                self.views.form.close();
                self.views.page.show_document(&doc);
                self.plugin_state.active_page = Some(ActivePluginPage {
                    plugin: plugin.to_owned(),
                    page_no,
                    kind: info.kind,
                });
                self.update_footer();
            }
            PageKind::Form => {
                let Some(form) = decode_page_form(&raw) else {
                    self.set_status("Could not decode plugin form.");
                    return;
                };
                self.views.page.close();
                self.views.form.show_form(&form);
                self.plugin_state.active_page = Some(ActivePluginPage {
                    plugin: plugin.to_owned(),
                    page_no,
                    kind: PageKind::Form,
                });
                self.refresh_plugin_page_state(plugin, page_no);
                self.update_footer();
            }
        }
    }

    pub(crate) fn refresh_plugin_page_state(&mut self, plugin: &str, page_no: u32) {
        let is_active = self.plugin_state.active_page.as_ref().is_some_and(|p| {
            p.plugin == plugin && p.page_no == page_no && p.kind == PageKind::Form
        });
        if !is_active {
            return;
        }
        if let Ok(raw) = self.core.page_state(plugin, page_no) {
            let state = decode_page_state(&raw);
            self.views.form.set_errors(&state.errors);
        }
    }

    pub(crate) fn submit_active_plugin_form(&mut self, values: BTreeMap<String, String>) -> bool {
        let Some(active) = self.plugin_state.active_page.clone() else {
            return false;
        };
        if active.kind != PageKind::Form {
            return false;
        }
        match self
            .core
            .form_submit(&active.plugin, active.page_no, &values)
        {
            Ok(()) => {
                self.refresh_plugin_page_state(&active.plugin, active.page_no);
                self.set_status("Submitting\u{2026}");
            }
            Err(e) => {
                self.set_status(&format!("Form submit failed: {e}"));
            }
        }
        true
    }

    pub(crate) fn close_active_plugin_page(&mut self) {
        if let Some(active) = self.plugin_state.active_page.take() {
            let _ = self.core.page_close(&active.plugin, active.page_no);
        }
        self.views.form.close();
        self.views.page.close();
        if self.scope == ActiveScope::PluginPage {
            self.enter_scope(ActiveScope::Root, "");
        } else {
            self.update_footer();
            self.entry.grab_focus();
        }
    }
}
