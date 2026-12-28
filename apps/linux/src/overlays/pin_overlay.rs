//! Floating pinned image overlays with FIFO cap, zoom, opacity, copy, and close controls.
//! Constants match `PinOverlayMetrics.swift` and `PinOverlayModel.swift`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, ContentFit, EventControllerKey, EventControllerMotion,
    EventControllerScroll, EventControllerScrollFlags, Label, Orientation, Overlay, Picture,
    Window,
};

use crate::panel::with_app_state;

/// `PinOverlayMetrics.swift`: caps, scale/opacity bounds, and sizing.
pub const MAX_COUNT: usize = 8;
pub const MIN_SCALE: f64 = 0.25;
pub const MAX_SCALE: f64 = 4.0;
pub const DEFAULT_SCALE: f64 = 1.0;
pub const SCALE_STEP: f64 = 0.15;
pub const MIN_OPACITY: f64 = 0.25;
pub const MAX_OPACITY: f64 = 1.0;
pub const DEFAULT_OPACITY: f64 = 1.0;
pub const OPACITY_STEP: f64 = 0.10;
pub const MIN_EDGE: f64 = 140.0;
pub const DEFAULT_MAX_EDGE: f64 = 640.0;
pub const FALLBACK_WIDTH: f64 = 320.0;
pub const FALLBACK_HEIGHT: f64 = 240.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinItemState {
    pub id: u64,
    pub base_w: f64,
    pub base_h: f64,
    pub scale: f64,
    pub opacity: f64,
}

impl PinItemState {
    pub fn initial_content_size(raw_w: f64, raw_h: f64) -> (f64, f64) {
        if !raw_w.is_finite() || !raw_h.is_finite() || raw_w <= 0.0 || raw_h <= 0.0 {
            return (FALLBACK_WIDTH, FALLBACK_HEIGHT);
        }
        let mut w = raw_w;
        let mut h = raw_h;
        let longest = w.max(h);
        if longest > DEFAULT_MAX_EDGE {
            let ratio = DEFAULT_MAX_EDGE / longest;
            w *= ratio;
            h *= ratio;
        }
        let shortest = w.min(h);
        if shortest < MIN_EDGE {
            let ratio = MIN_EDGE / shortest;
            let sw = w * ratio;
            let sh = h * ratio;
            if sw.max(sh) <= DEFAULT_MAX_EDGE {
                w = sw;
                h = sh;
            } else {
                w = w.max(MIN_EDGE);
                h = h.max(MIN_EDGE);
            }
        }
        (w.round(), h.round())
    }

    pub fn scaled_size(self) -> (i32, i32) {
        (
            (self.base_w * self.scale).round().max(MIN_EDGE) as i32,
            (self.base_h * self.scale).round().max(MIN_EDGE) as i32,
        )
    }

    pub fn hud_badge_text(self) -> String {
        let scale_pct = (self.scale * 100.0).round() as i32;
        let opacity_pct = (self.opacity * 100.0).round() as i32;
        if opacity_pct >= 100 {
            format!("{scale_pct}%")
        } else {
            format!("{scale_pct}% \u{00B7} {opacity_pct}%")
        }
    }

    pub fn zoom(&mut self, delta: f64) {
        self.scale = (self.scale + delta).clamp(MIN_SCALE, MAX_SCALE);
    }

    pub fn adjust_opacity(&mut self, delta: f64) {
        self.opacity = (self.opacity + delta).clamp(MIN_OPACITY, MAX_OPACITY);
    }
}

/// Manages up to `MAX_COUNT` simultaneous pinned image windows (FIFO eviction).
pub struct PinOverlayManager {
    next_id: u64,
    windows: Vec<(u64, Window)>,
}

impl PinOverlayManager {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            windows: Vec::new(),
        }
    }

    pub fn pin_png_bytes(&mut self, app: &gtk4::Application, png: &[u8]) -> Result<(), String> {
        let gbytes = glib::Bytes::from(png);
        let texture = gdk::Texture::from_bytes(&gbytes)
            .map_err(|e| format!("Could not decode image: {e}"))?;
        let (base_w, base_h) = PinItemState::initial_content_size(
            f64::from(texture.width()),
            f64::from(texture.height()),
        );
        // FIFO eviction once at cap.
        while self.windows.len() >= MAX_COUNT {
            let (_, oldest) = self.windows.remove(0);
            oldest.close();
        }
        let id = self.next_id;
        self.next_id += 1;

        let state = Rc::new(RefCell::new(PinItemState {
            id,
            base_w,
            base_h,
            scale: DEFAULT_SCALE,
            opacity: DEFAULT_OPACITY,
        }));

        let window = Window::builder()
            .application(app)
            .title("Pinned Image")
            .decorated(false)
            .resizable(true)
            .default_width(base_w as i32)
            .default_height(base_h as i32)
            .css_classes(["flash-pin-window"])
            .build();

        let overlay = Overlay::new();
        let picture = Picture::builder()
            .paintable(&texture)
            .content_fit(ContentFit::Contain)
            .hexpand(true)
            .vexpand(true)
            .build();
        overlay.set_child(Some(&picture));

        let hud = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(4)
            .halign(Align::Center)
            .valign(Align::End)
            .margin_bottom(8)
            .visible(false)
            .css_classes(["flash-pin-hud"])
            .build();
        let badge = Label::builder()
            .label("100%")
            .css_classes(["flash-pin-badge"])
            .build();
        let zoom_out = Button::builder()
            .label("\u{2212}")
            .css_classes(["flash-draw-btn"])
            .build();
        let zoom_in = Button::builder()
            .label("+")
            .css_classes(["flash-draw-btn"])
            .build();
        let dim_btn = Button::builder()
            .label("\u{25D0}")
            .tooltip_text("Toggle opacity")
            .css_classes(["flash-draw-btn"])
            .build();
        let copy_btn = Button::builder()
            .label("Copy")
            .css_classes(["flash-draw-btn"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-draw-btn"])
            .build();
        for w in [
            badge.upcast_ref::<gtk4::Widget>(),
            zoom_out.upcast_ref(),
            zoom_in.upcast_ref(),
            dim_btn.upcast_ref(),
            copy_btn.upcast_ref(),
            close_btn.upcast_ref(),
        ] {
            hud.append(w);
        }
        overlay.add_overlay(&hud);
        overlay.set_measure_overlay(&hud, false);
        window.set_child(Some(&overlay));

        let apply_visuals = {
            let st = Rc::clone(&state);
            let win = window.clone();
            let b = badge.clone();
            Rc::new(move || {
                let s = *st.borrow();
                let (w, h) = s.scaled_size();
                win.set_default_size(w, h);
                win.set_opacity(s.opacity);
                b.set_text(&s.hud_badge_text());
            })
        };

        // Show HUD on hover.
        {
            let h = hud.clone();
            let motion = EventControllerMotion::new();
            motion.connect_enter(move |_, _, _| h.set_visible(true));
            let h2 = hud.clone();
            motion.connect_leave(move |_| h2.set_visible(false));
            overlay.add_controller(motion);
        }

        // Scroll wheel zooms.
        {
            let st = Rc::clone(&state);
            let apply = Rc::clone(&apply_visuals);
            let scroll = EventControllerScroll::new(EventControllerScrollFlags::VERTICAL);
            scroll.connect_scroll(move |_, _, dy| {
                st.borrow_mut()
                    .zoom(if dy < 0.0 { SCALE_STEP } else { -SCALE_STEP });
                apply();
                glib::Propagation::Stop
            });
            overlay.add_controller(scroll);
        }

        {
            let st = Rc::clone(&state);
            let apply = Rc::clone(&apply_visuals);
            zoom_out.connect_clicked(move |_| {
                st.borrow_mut().zoom(-SCALE_STEP);
                apply();
            });
        }
        {
            let st = Rc::clone(&state);
            let apply = Rc::clone(&apply_visuals);
            zoom_in.connect_clicked(move |_| {
                st.borrow_mut().zoom(SCALE_STEP);
                apply();
            });
        }
        {
            let st = Rc::clone(&state);
            let apply = Rc::clone(&apply_visuals);
            dim_btn.connect_clicked(move |_| {
                let mut s = st.borrow_mut();
                if s.opacity <= 0.65 {
                    s.opacity = DEFAULT_OPACITY;
                } else {
                    s.adjust_opacity(-OPACITY_STEP * 3.0);
                }
                drop(s);
                apply();
            });
        }
        {
            let png_owned = gbytes;
            copy_btn.connect_clicked(move |_| {
                let bytes = png_owned.clone();
                with_app_state(move |app| {
                    app.copy_png_own(bytes);
                    app.set_status("Pinned image copied.");
                });
            });
        }
        {
            let win = window.clone();
            close_btn.connect_clicked(move |_| win.close());
        }
        {
            let win = window.clone();
            let key = EventControllerKey::new();
            key.connect_key_pressed(move |_, keyval, _, _| {
                if keyval == gdk::Key::Escape {
                    win.close();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            window.add_controller(key);
        }

        window.connect_close_request(move |_| {
            with_app_state(move |st| {
                st.capture.pins.remove(id);
            });
            glib::Propagation::Proceed
        });

        window.present();
        self.windows.push((id, window));
        Ok(())
    }

    pub fn remove(&mut self, id: u64) {
        self.windows.retain(|(wid, _)| *wid != id);
    }

    pub fn close_all(&mut self) {
        for (_, win) in self.windows.drain(..) {
            win.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_and_clamps_pin_dimensions_and_hud_text() {
        let halved = PinItemState::initial_content_size(1280.0, 720.0);
        assert_eq!([halved.0, halved.1], [640.0, 360.0]);
        let enlarged = PinItemState::initial_content_size(50.0, 50.0);
        assert_eq!([enlarged.0, enlarged.1], [140.0, 140.0]);
        assert_eq!(
            PinItemState::initial_content_size(0.0, -5.0),
            (FALLBACK_WIDTH, FALLBACK_HEIGHT)
        );

        let mut item = PinItemState {
            id: 1,
            base_w: 320.0,
            base_h: 240.0,
            scale: 1.0,
            opacity: 1.0,
        };
        assert_eq!(item.hud_badge_text(), "100%");
        item.adjust_opacity(-0.2);
        assert_eq!(item.hud_badge_text(), "100% \u{00B7} 80%");
        item.zoom(10.0);
        assert_eq!(item.scale, MAX_SCALE);
        item.adjust_opacity(-10.0);
        assert_eq!(item.opacity, MIN_OPACITY);
    }
}
