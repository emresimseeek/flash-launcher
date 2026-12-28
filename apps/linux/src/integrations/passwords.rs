//! Password-manager UI bridge for 1Password (`op`) and Bitwarden (`bw`).
//!
//! Keeps master passwords strictly in memory for the duration of the call, clears the GTK
//! `PasswordEntry` immediately on submit, copies fetched secrets concealed with an automatic
//! clear timer, and manages Bitwarden's idle lock deadline (`expire_passwords`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use flash_core::Core;
use flash_core::abi::{SecretOutcome, SecretReady, VaultState, VaultStatus};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, PasswordEntry};

/// Default clipboard clear delay when core sends 0 (matches macOS secret clearer intent).
const DEFAULT_CLEAR_SECS: u64 = 30;

/// In-panel Bitwarden unlock overlay (mirrors `LauncherController+Passwords.swift`).
pub struct PasswordUnlockOverlay {
    pub root: GtkBox,
    entry: PasswordEntry,
    status_lbl: Label,
    submit_btn: Button,
    pub is_open: bool,
    core: Arc<Core>,
}

impl PasswordUnlockOverlay {
    pub fn new(core: Arc<Core>, on_close: Rc<dyn Fn()>) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-overlay-scrim"])
            .build();

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12)
            .width_request(380)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-overlay-card"])
            .build();

        let eyebrow = Label::builder()
            .label("BITWARDEN VAULT")
            .xalign(0.0)
            .css_classes(["flash-overlay-eyebrow"])
            .build();
        let title = Label::builder()
            .label("Unlock Bitwarden")
            .xalign(0.0)
            .css_classes(["flash-overlay-title"])
            .build();
        let hint = Label::builder()
            .label("Your master password is sent directly to the local bw CLI and is never saved or logged.")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-overlay-hint"])
            .build();
        let entry = PasswordEntry::builder()
            .placeholder_text("Master password")
            .show_peek_icon(true)
            .css_classes(["flash-overlay-entry"])
            .build();
        let status_lbl = Label::builder()
            .label("")
            .xalign(0.0)
            .wrap(true)
            .visible(false)
            .css_classes(["flash-form-error"])
            .build();

        let buttons = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .halign(Align::End)
            .build();
        let cancel_btn = Button::builder()
            .label("Cancel")
            .css_classes(["flash-pill-btn"])
            .build();
        let submit_btn = Button::builder()
            .label("Unlock")
            .css_classes(["flash-pill-btn", "primary"])
            .build();
        buttons.append(&cancel_btn);
        buttons.append(&submit_btn);

        card.append(&eyebrow);
        card.append(&title);
        card.append(&hint);
        card.append(&entry);
        card.append(&status_lbl);
        card.append(&buttons);
        root.append(&card);

        {
            let close_cb = on_close.clone();
            cancel_btn.connect_clicked(move |_| close_cb());
        }
        {
            let core_c = Arc::clone(&core);
            let e = entry.clone();
            let s = status_lbl.clone();
            let b = submit_btn.clone();
            let submit = Rc::new(move || {
                let raw = e.text();
                let bytes = raw.as_bytes().to_vec();
                // Wipe GTK entry immediately so the password does not linger in the widget.
                e.set_text("");
                if bytes.is_empty() {
                    s.set_text("Enter your master password.");
                    s.set_visible(true);
                    return;
                }
                b.set_sensitive(false);
                s.set_text("Unlocking\u{2026}");
                s.set_visible(true);
                if let Err(err) = core_c.unlock_passwords(&bytes) {
                    b.set_sensitive(true);
                    s.set_text(&err.to_string());
                }
            });
            let sub1 = submit.clone();
            submit_btn.connect_clicked(move |_| sub1());
            let sub2 = submit;
            entry.connect_activate(move |_| sub2());
        }

        Self {
            root,
            entry,
            status_lbl,
            submit_btn,
            is_open: false,
            core,
        }
    }

    pub fn open(&mut self) {
        self.entry.set_text("");
        self.status_lbl.set_text("");
        self.status_lbl.set_visible(false);
        self.submit_btn.set_sensitive(true);
        self.is_open = true;
        self.root.set_visible(true);
        self.entry.grab_focus();
    }

    pub fn close(&mut self) {
        self.entry.set_text("");
        self.status_lbl.set_text("");
        self.status_lbl.set_visible(false);
        self.submit_btn.set_sensitive(true);
        self.is_open = false;
        self.root.set_visible(false);
    }

    pub fn show_error(&self, msg: &str) {
        self.submit_btn.set_sensitive(true);
        self.status_lbl.set_text(msg);
        self.status_lbl.set_visible(!msg.is_empty());
        self.entry.grab_focus();
    }

    pub fn fetch_secret(&self, arg: &str) -> Result<(), String> {
        self.core
            .fetch_secret(arg)
            .map(|_| ())
            .map_err(|e| format!("Could not fetch secret: {e}"))
    }
}

/// Manages Bitwarden's idle lock timer and secret clipboard clearing timer.
#[derive(Default)]
pub struct PasswordTimers {
    clear_timer: Rc<RefCell<Option<glib::SourceId>>>,
    bw_lock_timer: Rc<RefCell<Option<glib::SourceId>>>,
}

impl PasswordTimers {
    pub fn schedule_clipboard_clear(&self, clear_after_ms: u32) {
        if let Some(id) = self.clear_timer.borrow_mut().take() {
            id.remove();
        }
        let dur = if clear_after_ms > 0 {
            Duration::from_millis(u64::from(clear_after_ms))
        } else {
            Duration::from_secs(DEFAULT_CLEAR_SECS)
        };
        let slot = self.clear_timer.clone();
        let id = glib::timeout_add_local_once(dur, move || {
            slot.borrow_mut().take();
            if let Some(display) = gtk4::gdk::Display::default() {
                let _ = display
                    .clipboard()
                    .set_content(Option::<&gtk4::gdk::ContentProvider>::None);
            }
        });
        *self.clear_timer.borrow_mut() = Some(id);
    }

    pub fn handle_vault_state(
        &self,
        core: Arc<Core>,
        state: &VaultState,
        unlock_overlay: &mut PasswordUnlockOverlay,
    ) -> Option<String> {
        if let Some(id) = self.bw_lock_timer.borrow_mut().take() {
            id.remove();
        }
        match state.status {
            VaultStatus::Unlocked => {
                if unlock_overlay.is_open {
                    unlock_overlay.close();
                }
                if state.lock_after_ms > 0 {
                    let dur = Duration::from_millis(state.lock_after_ms);
                    let slot = self.bw_lock_timer.clone();
                    let id = glib::timeout_add_local_once(dur, move || {
                        slot.borrow_mut().take();
                        let _ = core.expire_passwords();
                    });
                    *self.bw_lock_timer.borrow_mut() = Some(id);
                }
                Some("Bitwarden unlocked.".to_owned())
            }
            VaultStatus::Locked => {
                if !state.message.is_empty() {
                    if unlock_overlay.is_open {
                        unlock_overlay.show_error(&state.message);
                    }
                    Some(state.message.clone())
                } else {
                    if unlock_overlay.is_open {
                        unlock_overlay.close();
                    }
                    None
                }
            }
        }
    }

    pub fn shutdown(&self) {
        if let Some(id) = self.clear_timer.borrow_mut().take() {
            id.remove();
        }
        if let Some(id) = self.bw_lock_timer.borrow_mut().take() {
            id.remove();
        }
    }
}

/// Formats a user-facing status message for a `SecretReady` outcome without leaking secrets.
pub fn format_secret_outcome(ready: &SecretReady) -> (bool, String) {
    match ready.outcome {
        SecretOutcome::Copied => {
            let secs = if ready.clear_after_ms > 0 {
                ready.clear_after_ms.div_ceil(1000)
            } else {
                DEFAULT_CLEAR_SECS as u32
            };
            (true, format!("Copied secret (clears in {secs}s)."))
        }
        SecretOutcome::Failed => {
            let msg = if ready.message.is_empty() {
                "Could not read secret from password manager.".to_owned()
            } else {
                ready.message.clone()
            };
            (false, msg)
        }
    }
}
