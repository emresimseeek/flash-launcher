//! Click-through floating LED pill shown while the microphone is muted (`MicMuteOverlay.swift` / `MicMuteMetrics`).

use gtk4::cairo;
use gtk4::gdk;
use gtk4::prelude::*;
use gtk4::{Align, Application, Box as GtkBox, Label, Orientation, Window};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::monitor;

/// `MicMuteMetrics`: pillWidth 176, pillHeight 36, screenMargin 20, ledSize 9.
pub const PILL_WIDTH: i32 = 176;
pub const PILL_HEIGHT: i32 = 36;
pub const SCREEN_MARGIN: i32 = 20;
const LED_SIZE: i32 = 9;

#[derive(Clone)]
pub struct MicMuteOverlay {
    pub window: Window,
}

impl MicMuteOverlay {
    pub fn show(
        app: &Application,
        monitor_override: Option<&str>,
        text: &str,
    ) -> Result<Self, String> {
        let window = Window::builder()
            .application(app)
            .title("Microphone Muted")
            .decorated(false)
            .resizable(false)
            .default_width(PILL_WIDTH)
            .default_height(PILL_HEIGHT)
            .css_classes(["flash-micmute-window"])
            .build();

        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-micmute"));
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Right, true);
        window.set_margin(Edge::Top, SCREEN_MARGIN);
        window.set_margin(Edge::Right, SCREEN_MARGIN);
        window.set_exclusive_zone(-1);

        if let Some(display) = gdk::Display::default()
            && let Ok(info) = monitor::resolve_monitor(&display, monitor_override)
        {
            window.set_monitor(Some(&info.monitor));
        }

        let pill = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8) // MicMuteMetrics.contentSpacing (8 pt)
            .width_request(PILL_WIDTH)
            .height_request(PILL_HEIGHT)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-micmute-pill"])
            .build();

        let led = GtkBox::builder()
            .width_request(LED_SIZE)
            .height_request(LED_SIZE)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-micmute-led"])
            .build();
        let label = Label::builder()
            .label(text)
            .valign(Align::Center)
            .css_classes(["flash-micmute-label"])
            .build();
        pill.append(&led);
        pill.append(&label);
        window.set_child(Some(&pill));

        // Make surface strictly click-through once mapped.
        window.connect_realize(|w| {
            if let Some(surface) = w.surface() {
                surface.set_input_region(Some(&cairo::Region::create()));
            }
        });
        window.present();
        Ok(Self { window })
    }

    pub fn close(&self) {
        self.window.close();
    }
}
