//! In-panel confirmation overlay for destructive actions (`ROW_ACTION_FLAG_DESTRUCTIVE`),
//! matching macOS confirmation alerts: Cancel is the safe default (`Esc`), Confirm executes.

use std::cell::RefCell;
use std::rc::Rc;

use flash_core::row_actions::RowAction;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation};

use crate::tokens;

/// Width matching `CleanKeyboard` / `QRCodeView` compact cards (`StitchClipArgsMetrics.standaloneCardWidth`).
const CONFIRM_CARD_WIDTH: i32 = 340;

#[derive(Clone)]
pub struct ConfirmCallbacks {
    pub on_confirm: Rc<dyn Fn(RowAction)>,
    pub on_cancel: Rc<dyn Fn()>,
}

/// Modal overlay asking the user to confirm a destructive action before running it.
pub struct ConfirmDialog {
    pub root: GtkBox,
    title_label: Label,
    body_label: Label,
    confirm_btn: Button,
    pending: Rc<RefCell<Option<RowAction>>>,
    pub is_open: bool,
    callbacks: ConfirmCallbacks,
}

impl ConfirmDialog {
    pub fn new(callbacks: ConfirmCallbacks) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .visible(false)
            .css_classes(["flash-overlay-scrim"])
            .build();

        let center = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .vexpand(true)
            .build();

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(CONFIRM_CARD_WIDTH)
            .spacing(tokens::space::M as i32)
            .css_classes(["flash-confirm-card"])
            .build();

        let title_label = Label::builder()
            .label("")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-confirm-title"])
            .build();
        let body_label = Label::builder()
            .label("")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-confirm-body"])
            .build();

        let buttons = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::End)
            .spacing(tokens::space::S as i32)
            .build();
        let cancel_btn = Button::builder()
            .label("Cancel")
            .css_classes(["flash-pill-btn"])
            .build();
        let confirm_btn = Button::builder()
            .label("Confirm")
            .css_classes(["flash-pill-btn", "danger"])
            .build();
        buttons.append(&cancel_btn);
        buttons.append(&confirm_btn);

        card.append(&title_label);
        card.append(&body_label);
        card.append(&buttons);
        center.append(&card);
        root.append(&center);

        let pending: Rc<RefCell<Option<RowAction>>> = Rc::new(RefCell::new(None));

        let cb_cancel = callbacks.on_cancel.clone();
        cancel_btn.connect_clicked(move |_| {
            let cb = cb_cancel.clone();
            glib::idle_add_local_once(move || cb());
        });

        let pending_confirm = pending.clone();
        let cb_confirm = callbacks.on_confirm.clone();
        confirm_btn.connect_clicked(move |_| {
            let act = pending_confirm.borrow_mut().take();
            if let Some(action) = act {
                let cb = cb_confirm.clone();
                glib::idle_add_local_once(move || cb(action));
            }
        });

        let click_bg = gtk4::GestureClick::new();
        let cb_bg = callbacks.on_cancel.clone();
        click_bg.connect_pressed(move |_, _, _, _| {
            let cb = cb_bg.clone();
            glib::idle_add_local_once(move || cb());
        });
        root.add_controller(click_bg);

        let card_click = gtk4::GestureClick::new();
        card_click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
        card_click.connect_pressed(|g, _, _, _| {
            g.set_state(gtk4::EventSequenceState::Claimed);
        });
        card.add_controller(card_click);

        Self {
            root,
            title_label,
            body_label,
            confirm_btn,
            pending,
            is_open: false,
            callbacks,
        }
    }

    pub fn ask(&mut self, action: RowAction, item_title: &str) {
        self.title_label.set_label(&format!("{}?", action.title));
        self.body_label.set_label(&format!(
            "\"{item_title}\" will be affected by this action. This cannot be undone."
        ));
        self.confirm_btn.set_label(action.title.as_ref());
        *self.pending.borrow_mut() = Some(action);
        self.root.set_visible(true);
        self.is_open = true;
    }

    pub fn confirm_now(&mut self) {
        let act = self.pending.borrow_mut().take();
        self.close();
        if let Some(action) = act {
            let cb = self.callbacks.on_confirm.clone();
            glib::idle_add_local_once(move || cb(action));
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.pending.borrow_mut().take();
        self.root.set_visible(false);
    }
}
