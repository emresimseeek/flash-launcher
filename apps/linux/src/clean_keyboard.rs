//! Fullscreen exclusive layer-shell overlay for Clean Keyboard (`Action::CleanKeyboard`),
//! matching `apps/mac/Flash/Sources/FlashKit/CleanKeyboard/CleanKeyboardController.swift`.
//! Blocks keyboard input while keeping the pointer free to click Unlock; `Ctrl+Super+U` unlocks,
//! and a safety timer unlocks automatically.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Image, Label, Orientation,
    Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::tokens;

/// Safety auto-unlock timeout (10 minutes), matching a cleaning session limit.
const AUTO_UNLOCK_SECS: u64 = 600;

/// Holds the active Clean Keyboard overlay window while locked.
pub struct CleanKeyboard {
    window: Rc<RefCell<Option<Window>>>,
    timeout_id: Rc<RefCell<Option<glib::SourceId>>>,
}

impl CleanKeyboard {
    pub fn new() -> Self {
        Self {
            window: Rc::new(RefCell::new(None)),
            timeout_id: Rc::new(RefCell::new(None)),
        }
    }

    pub fn activate(&self, app: &Application) {
        if self.window.borrow().is_some() {
            return;
        }
        let win = Window::builder()
            .application(app)
            .title("Clean Keyboard")
            .decorated(false)
            .css_classes(["flash-window"])
            .build();
        win.init_layer_shell();
        win.set_layer(Layer::Overlay);
        win.set_namespace(Some("flash-clean-keyboard"));
        win.set_keyboard_mode(KeyboardMode::Exclusive);
        win.set_anchor(Edge::Top, true);
        win.set_anchor(Edge::Bottom, true);
        win.set_anchor(Edge::Left, true);
        win.set_anchor(Edge::Right, true);
        win.set_exclusive_zone(-1);

        let backdrop = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .css_classes(["flash-clean-kb-backdrop"])
            .build();

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(tokens::clean_keyboard::WIDTH as i32)
            .spacing(tokens::clean_keyboard::GAP as i32)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-clean-kb-card"])
            .build();

        let icon = Image::builder()
            .icon_name("input-keyboard-symbolic")
            .pixel_size(tokens::clean_keyboard::ICON_SIZE as i32)
            .halign(Align::Center)
            .build();
        let title = Label::builder()
            .label("Keyboard Locked")
            .halign(Align::Center)
            .css_classes(["flash-confirm-title"])
            .build();
        let subtitle = Label::builder()
            .label("Wipe your keyboard safely. Click Unlock or press Ctrl+Super+U.")
            .wrap(true)
            .justify(gtk4::Justification::Center)
            .halign(Align::Center)
            .css_classes(["flash-confirm-body"])
            .build();
        let unlock_btn = Button::builder()
            .label("Unlock")
            .halign(Align::Center)
            .css_classes(["flash-pill-btn", "primary"])
            .build();

        card.append(&icon);
        card.append(&title);
        card.append(&subtitle);
        card.append(&unlock_btn);
        let spacer_top = GtkBox::builder().vexpand(true).build();
        let spacer_bot = GtkBox::builder().vexpand(true).build();
        backdrop.append(&spacer_top);
        backdrop.append(&card);
        backdrop.append(&spacer_bot);
        win.set_child(Some(&backdrop));

        let win_slot = self.window.clone();
        let timer_slot = self.timeout_id.clone();
        let close_fn = Rc::new(move || {
            if let Some(id) = timer_slot.borrow_mut().take() {
                id.remove();
            }
            if let Some(w) = win_slot.borrow_mut().take() {
                w.set_visible(false);
                w.close();
            }
        });

        let c_btn = close_fn.clone();
        unlock_btn.connect_clicked(move |_| {
            let c = c_btn.clone();
            glib::idle_add_local_once(move || c());
        });

        let key_ctrl = EventControllerKey::new();
        key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let c_key = close_fn.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let super_key = mods.contains(gdk::ModifierType::SUPER_MASK);
            if ctrl && super_key && (keyval == gdk::Key::u || keyval == gdk::Key::U) {
                let c = c_key.clone();
                glib::idle_add_local_once(move || c());
            }
            // Swallow every keystroke while locked.
            glib::Propagation::Stop
        });
        win.add_controller(key_ctrl);

        let c_timeout = close_fn;
        let id = glib::timeout_add_local_once(Duration::from_secs(AUTO_UNLOCK_SECS), move || {
            c_timeout();
        });
        *self.timeout_id.borrow_mut() = Some(id);
        *self.window.borrow_mut() = Some(win.clone());
        win.present();
    }

    pub fn stop(&self) {
        if let Some(id) = self.timeout_id.borrow_mut().take() {
            id.remove();
        }
        if let Some(w) = self.window.borrow_mut().take() {
            w.set_visible(false);
            w.close();
        }
    }
}
