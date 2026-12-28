//! Coordinates Browsers, Flash Focus, Primary Selection, Passwords (`op`/`bw`), Migrator,
//! Web History fallback, and Package details inside `PanelApp` so shared files stay small.

pub mod browsers;
pub mod focus;
pub mod migrator;
pub mod packages;
pub mod passwords;
pub mod selection;
pub mod settings_page;

use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use flash_core::Event;
use gtk4::Overlay;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

use crate::actions::ActionOutcome;
use crate::input::ActiveScope;
use crate::panel::{APP_STATE, PanelApp};

use self::focus::FocusController;
use self::passwords::{PasswordTimers, PasswordUnlockOverlay};

/// Owns integration controllers and overlays attached to `PanelApp`.
pub struct IntegrationsState {
    pub focus: FocusController,
    pub unlock_overlay: PasswordUnlockOverlay,
    pub password_timers: PasswordTimers,
}

impl IntegrationsState {
    pub fn new(core: Arc<Core>, list_overlay: &Overlay) -> Self {
        let focus = FocusController::new(Arc::clone(&core));
        let unlock_overlay = PasswordUnlockOverlay::new(
            Arc::clone(&core),
            Rc::new(|| {
                APP_STATE.with(|slot| {
                    if let Some(rc) = slot.borrow().clone()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.integrations.unlock_overlay.close();
                        st.update_footer();
                        st.entry.grab_focus();
                    }
                });
            }),
        );
        list_overlay.add_overlay(&unlock_overlay.root);
        list_overlay.set_measure_overlay(&unlock_overlay.root, false);

        Self {
            focus,
            unlock_overlay,
            password_timers: PasswordTimers::default(),
        }
    }

    pub fn shutdown(&self) {
        self.focus.shutdown();
        self.password_timers.shutdown();
    }
}

/// Maps integration-specific `Action::FlashCommand("<id>")` names to `ActionOutcome`.
pub fn outcome_for_command(cmd: &str) -> Option<ActionOutcome> {
    match cmd {
        "migrator_open" => Some(ActionOutcome::OpenMigrator),
        "focus_pause" | "focus_complete" | "focus_toggle" | "focus_snooze" | "focus_extend" => {
            Some(ActionOutcome::FocusCommand(cmd.to_owned()))
        }
        "settings:integrations" => Some(ActionOutcome::OpenSettingsPage("integrations".to_owned())),
        "studio_themes" => Some(ActionOutcome::OpenSettingsPage("theme-studio".to_owned())),
        "studio_widgets" => Some(ActionOutcome::OpenSettingsPage("widgets".to_owned())),
        "studio_e2ee_settings" => Some(ActionOutcome::OpenSettingsPage("account".to_owned())),
        "windows_save_layout" | "auto_quit_settings" => Some(ActionOutcome::OpenSettingsPage(
            "window-management".to_owned(),
        )),
        other if other.starts_with("pkg_info:") => Some(ActionOutcome::PackageInfo(
            other["pkg_info:".len()..].to_owned(),
        )),
        _ => None,
    }
}

impl PanelApp {
    /// Handles integration-specific outcomes, returning `None` when consumed.
    pub(crate) fn handle_integration_outcome(
        &mut self,
        outcome: ActionOutcome,
    ) -> Option<ActionOutcome> {
        match outcome {
            ActionOutcome::CopySecret(arg) => {
                if let Err(msg) = self.integrations.unlock_overlay.fetch_secret(&arg) {
                    self.set_status(&msg);
                } else {
                    self.set_status("Fetching secret\u{2026}");
                }
                None
            }
            ActionOutcome::AskMasterPassword => {
                self.integrations.unlock_overlay.open();
                self.update_footer();
                None
            }
            ActionOutcome::OpenWebPanel(url) => {
                if !url.is_empty() {
                    let _ = self.core.web_visit(&url, "", 0);
                    if crate::actions::spawn_xdg_open_url(&url) {
                        self.hide();
                    } else {
                        self.set_status("Could not open page in browser.");
                    }
                } else {
                    self.set_status("No URL to open.");
                }
                None
            }
            ActionOutcome::OpenMigrator => {
                self.hide();
                let app = self.app.clone();
                let core = Arc::clone(&self.core);
                glib::idle_add_local_once(move || migrator::open_migrator_dialog(&app, core));
                None
            }
            ActionOutcome::FocusCommand(cmd) => {
                let res = match cmd.as_str() {
                    "focus_pause" => self.integrations.focus.pause_or_resume(),
                    "focus_complete" => self.integrations.focus.complete(),
                    "focus_toggle" => self.integrations.focus.toggle(),
                    "focus_snooze" => self.integrations.focus.snooze(5),
                    "focus_extend" => self.integrations.focus.extend(5),
                    _ => Ok(()),
                };
                if let Err(e) = res {
                    self.set_status(&e);
                }
                None
            }
            ActionOutcome::OpenSettingsPage(slug) => {
                self.hide();
                if let Some(page) = crate::settings::SettingsPage::from_slug(&slug) {
                    let target = crate::settings::SettingsTarget {
                        page,
                        item: None,
                        focus: crate::settings::SettingsFocus::None,
                    };
                    crate::settings::open_with_panel_at(&self.app, &self.core, target);
                } else {
                    self.open_settings();
                }
                None
            }
            ActionOutcome::PackageInfo(name) => {
                self.set_status("Loading package details\u{2026}");
                crate::panel::spawn_worker("flash-pkg-details", move || {
                    let res = packages::fetch_package_details(&name);
                    glib::MainContext::default().invoke(move || {
                        crate::panel::with_app_state(move |st| match res {
                            Ok(doc) => {
                                st.views.page.show_document(&doc);
                                st.update_footer();
                                st.set_status("");
                            }
                            Err(msg) => st.set_status(&msg),
                        });
                    });
                });
                None
            }
            other => Some(other),
        }
    }

    /// Handles integration-specific core events (`SecretReady`, `VaultState`, `FocusChanged`,
    /// `BrowserBridgeChanged`). Returns `true` if handled.
    pub(crate) fn on_integration_event(&mut self, event: &Event) -> bool {
        match event {
            Event::SecretReady(ready) => {
                let (ok, msg) = passwords::format_secret_outcome(ready);
                if ok && let Ok(text) = std::str::from_utf8(ready.secret.as_bytes()) {
                    self.copy_text_own(text);
                    self.integrations
                        .password_timers
                        .schedule_clipboard_clear(ready.clear_after_ms);
                }
                self.set_status(&msg);
                true
            }
            Event::VaultState(state) => {
                if let Some(msg) = self.integrations.password_timers.handle_vault_state(
                    Arc::clone(&self.core),
                    state,
                    &mut self.integrations.unlock_overlay,
                ) {
                    self.set_status(&msg);
                }
                if self.is_visible && self.scope == ActiveScope::Bitwarden {
                    self.submit_search();
                }
                true
            }
            Event::FocusChanged => {
                self.integrations.focus.core_changed();
                if self.is_visible && self.scope == ActiveScope::Root && self.query.is_empty() {
                    self.refresh_home();
                }
                true
            }
            Event::BrowserBridgeChanged => {
                if self.is_visible
                    && matches!(self.scope, ActiveScope::BrowserTabs | ActiveScope::FrontTab)
                {
                    self.submit_search();
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn handle_integration_key_pressed(
        &mut self,
        keyval: gdk::Key,
    ) -> Option<glib::Propagation> {
        if self.integrations.unlock_overlay.is_open {
            if keyval == gdk::Key::Escape {
                self.integrations.unlock_overlay.close();
                self.update_footer();
                self.entry.grab_focus();
                return Some(glib::Propagation::Stop);
            }
            return Some(glib::Propagation::Proceed);
        }
        None
    }
}
