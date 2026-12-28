//! Calm Break Curtain with 4-4-4-2 Box Breathing ring (`BreakCurtainOverlay.swift`, `BreakCurtainModel.swift`).
//! Covers all monitors on `Layer::Overlay`; `Esc` or Skip dismisses instantly so the user is never locked in.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, DrawingArea, EventControllerKey, Label, Orientation,
    Window,
};
use gtk4_layer_shell::{KeyboardMode, Layer};

use crate::theme;
use crate::tools::helpers::configure_fullscreen_layer;

/// `BreakCurtainMetrics.swift`.
const MIN_SECS: i64 = 10;
const MAX_SECS: i64 = 600;
const EXTEND_SECS: i64 = 30;
const EYE_REST_SECS: i64 = 20;
const STRETCH_SECS: i64 = 120;
const PAUSE_SECS: i64 = 300;
const INHALE_MS: u64 = 4_000;
const HOLD_MS: u64 = 4_000;
const EXHALE_MS: u64 = 4_000;
const REST_MS: u64 = 2_000;
const CYCLE_MS: u64 = INHALE_MS + HOLD_MS + EXHALE_MS + REST_MS;
const TICK_INTERVAL: Duration = Duration::from_millis(50);
const CARD_W: i32 = 380;
const CARD_H: i32 = 336;
const RING_BOX: i32 = 132;
const RING_MIN_R: f64 = 28.0;
const RING_MAX_R: f64 = 54.0;
const RING_STROKE_W: f64 = 3.0;
const RING_HALO_W: f64 = 8.0;
const RING_FILL_ALPHA: f64 = 0.12;
const RING_HALO_ALPHA: f64 = 0.22;
const PROGRESS_W: i32 = 264;
const PROGRESS_H: i32 = 5;
const BTN_W: i32 = 118;
const BTN_H: i32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakPreset {
    EyeRest20s,
    Stretch2m,
    Pause5m,
}

impl BreakPreset {
    pub fn duration_secs(self) -> i64 {
        match self {
            Self::EyeRest20s => EYE_REST_SECS,
            Self::Stretch2m => STRETCH_SECS,
            Self::Pause5m => PAUSE_SECS,
        }
    }

    pub fn guidance(self) -> &'static str {
        match self {
            Self::EyeRest20s => "Look 20 ft away and relax your eyes",
            Self::Stretch2m => "Stand up, drop your shoulders, and stretch",
            Self::Pause5m => "Step away and follow the calm breathing rhythm",
        }
    }
}

/// Computes deterministic 4-4-4-2 Box Breathing cue and ring expansion (`0..=1`).
pub fn breathing_state(elapsed_ms: u64) -> (&'static str, f64) {
    let pos = elapsed_ms % CYCLE_MS;
    if pos < INHALE_MS {
        ("Inhale", pos as f64 / INHALE_MS as f64)
    } else if pos < INHALE_MS + HOLD_MS {
        ("Hold", 1.0)
    } else if pos < INHALE_MS + HOLD_MS + EXHALE_MS {
        let p = (pos - INHALE_MS - HOLD_MS) as f64 / EXHALE_MS as f64;
        ("Exhale", 1.0 - p)
    } else {
        ("Rest", 0.0)
    }
}

pub fn format_time_ms(remaining_ms: u64) -> String {
    let secs = remaining_ms.div_ceil(1_000);
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

pub struct BreakCurtainController {
    windows: RefCell<Vec<Window>>,
    timer: RefCell<Option<glib::SourceId>>,
    started: RefCell<Instant>,
    total_secs: Cell<i64>,
    preset: Cell<BreakPreset>,
    cue_label: RefCell<Option<Label>>,
    time_label: RefCell<Option<Label>>,
    guidance_label: RefCell<Option<Label>>,
    progress_fill: RefCell<Option<GtkBox>>,
    ring_area: RefCell<Option<DrawingArea>>,
    expansion: Rc<Cell<f64>>,
}

impl Default for BreakCurtainController {
    fn default() -> Self {
        Self {
            windows: RefCell::new(Vec::new()),
            timer: RefCell::new(None),
            started: RefCell::new(Instant::now()),
            total_secs: Cell::new(EYE_REST_SECS),
            preset: Cell::new(BreakPreset::EyeRest20s),
            cue_label: RefCell::new(None),
            time_label: RefCell::new(None),
            guidance_label: RefCell::new(None),
            progress_fill: RefCell::new(None),
            ring_area: RefCell::new(None),
            expansion: Rc::new(Cell::new(0.0)),
        }
    }
}

impl BreakCurtainController {
    pub fn is_active(&self) -> bool {
        !self.windows.borrow().is_empty()
    }

    pub fn open(&self, app: &Application, preset: BreakPreset) {
        self.stop();
        self.preset.set(preset);
        self.total_secs
            .set(preset.duration_secs().clamp(MIN_SECS, MAX_SECS));
        *self.started.borrow_mut() = Instant::now();
        self.expansion.set(0.0);

        let Some(display) = gdk::Display::default() else {
            return;
        };
        let list = display.monitors();
        let mut created = Vec::new();
        for i in 0..list.n_items() {
            let Some(obj) = list.item(i) else {
                continue;
            };
            let Ok(mon) = obj.downcast::<gdk::Monitor>() else {
                continue;
            };
            let window = Window::builder()
                .application(app)
                .decorated(false)
                .resizable(true)
                .css_classes(["flash-tool-overlay"])
                .build();
            configure_fullscreen_layer(
                &window,
                "flash-break-curtain",
                Some(&mon),
                Layer::Overlay,
                if i == 0 {
                    KeyboardMode::Exclusive
                } else {
                    KeyboardMode::None
                },
            );
            let bg = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .halign(Align::Fill)
                .valign(Align::Fill)
                .hexpand(true)
                .vexpand(true)
                .css_classes(["flash-tool-curtain-bg"])
                .build();

            if i == 0 {
                let card = self.build_card(preset);
                bg.set_valign(Align::Fill);
                let center = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .halign(Align::Center)
                    .valign(Align::Center)
                    .vexpand(true)
                    .build();
                center.append(&card);
                bg.append(&center);
            } else {
                let hint = Label::builder()
                    .label("Calm Break in progress · Press Esc to skip")
                    .halign(Align::Center)
                    .valign(Align::Center)
                    .vexpand(true)
                    .css_classes(["flash-tool-subtitle"])
                    .build();
                bg.append(&hint);
            }

            let key = EventControllerKey::new();
            key.connect_key_pressed(|_, keyval, _, _| {
                if keyval == gdk::Key::Escape {
                    crate::panel::with_app_state(|st| st.tools.break_curtain.stop());
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
            window.add_controller(key);
            window.set_child(Some(&bg));
            window.present();
            created.push(window);
        }
        *self.windows.borrow_mut() = created;

        let id = glib::timeout_add_local(TICK_INTERVAL, || {
            crate::panel::with_app_state(|st| st.tools.break_curtain.tick());
            glib::ControlFlow::Continue
        });
        *self.timer.borrow_mut() = Some(id);
        self.tick();
    }

    fn build_card(&self, preset: BreakPreset) -> GtkBox {
        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12) // BreakCurtainMetrics.rowGap
            .width_request(CARD_W)
            .height_request(CARD_H)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-tool-shell", "flash-tool-curtain-card"])
            .build();

        let preset_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .halign(Align::Center)
            .build();
        for p in [
            BreakPreset::EyeRest20s,
            BreakPreset::Stretch2m,
            BreakPreset::Pause5m,
        ] {
            let btn = Button::builder()
                .label(match p {
                    BreakPreset::EyeRest20s => "20s",
                    BreakPreset::Stretch2m => "2m",
                    BreakPreset::Pause5m => "5m",
                })
                .css_classes(if p == preset {
                    vec!["flash-tool-btn", "accent"]
                } else {
                    vec!["flash-tool-btn"]
                })
                .build();
            btn.connect_clicked(move |_| {
                crate::panel::with_app_state(move |st| {
                    st.tools.break_curtain.select_preset(p);
                });
            });
            preset_row.append(&btn);
        }
        card.append(&preset_row);

        let cue = Label::builder()
            .label("Inhale")
            .halign(Align::Center)
            .css_classes(["flash-tool-title"])
            .build();
        card.append(&cue);

        let ring = DrawingArea::builder()
            .content_width(RING_BOX)
            .content_height(RING_BOX)
            .halign(Align::Center)
            .build();
        let exp = Rc::clone(&self.expansion);
        ring.set_draw_func(move |_, cr, w, h| {
            let pal = theme::current_palette();
            let accent = pal.accent_fill;
            let r = f64::from((accent >> 16) & 0xff) / 255.0;
            let g = f64::from((accent >> 8) & 0xff) / 255.0;
            let b = f64::from(accent & 0xff) / 255.0;
            let cx = f64::from(w) / 2.0;
            let cy = f64::from(h) / 2.0;
            let rad = RING_MIN_R + (RING_MAX_R - RING_MIN_R) * exp.get().clamp(0.0, 1.0);
            let tau = std::f64::consts::TAU;
            cr.set_source_rgba(r, g, b, RING_FILL_ALPHA);
            cr.arc(cx, cy, rad, 0.0, tau);
            let _ = cr.fill();
            cr.set_source_rgba(r, g, b, RING_HALO_ALPHA);
            cr.set_line_width(RING_HALO_W);
            cr.arc(cx, cy, rad, 0.0, tau);
            let _ = cr.stroke();
            cr.set_source_rgba(r, g, b, 1.0);
            cr.set_line_width(RING_STROKE_W);
            cr.arc(cx, cy, rad, 0.0, tau);
            let _ = cr.stroke();
        });
        card.append(&ring);

        let time_label = Label::builder()
            .label(format_time_ms(self.total_secs.get() as u64 * 1_000))
            .halign(Align::Center)
            .css_classes(["flash-tool-hero"])
            .build();
        card.append(&time_label);

        let guidance = Label::builder()
            .label(preset.guidance())
            .halign(Align::Center)
            .wrap(true)
            .css_classes(["flash-tool-subtitle"])
            .build();
        card.append(&guidance);

        let track = GtkBox::builder()
            .width_request(PROGRESS_W)
            .height_request(PROGRESS_H)
            .halign(Align::Center)
            .css_classes(["flash-tool-progress-track"])
            .build();
        let fill = GtkBox::builder()
            .width_request(0)
            .height_request(PROGRESS_H)
            .halign(Align::Start)
            .css_classes(["flash-tool-progress-fill"])
            .build();
        track.append(&fill);
        card.append(&track);

        let btn_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12) // BreakCurtainMetrics.buttonGap
            .halign(Align::Center)
            .build();
        let extend_btn = Button::builder()
            .label("+30s")
            .width_request(BTN_W)
            .height_request(BTN_H)
            .css_classes(["flash-tool-btn"])
            .build();
        extend_btn.connect_clicked(|_| {
            crate::panel::with_app_state(|st| st.tools.break_curtain.extend());
        });
        let skip_btn = Button::builder()
            .label("Skip (Esc)")
            .width_request(BTN_W)
            .height_request(BTN_H)
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        skip_btn.connect_clicked(|_| {
            crate::panel::with_app_state(|st| st.tools.break_curtain.stop());
        });
        btn_row.append(&extend_btn);
        btn_row.append(&skip_btn);
        card.append(&btn_row);

        *self.cue_label.borrow_mut() = Some(cue);
        *self.time_label.borrow_mut() = Some(time_label);
        *self.guidance_label.borrow_mut() = Some(guidance);
        *self.progress_fill.borrow_mut() = Some(fill);
        *self.ring_area.borrow_mut() = Some(ring);
        card
    }

    pub fn select_preset(&self, preset: BreakPreset) {
        self.preset.set(preset);
        self.total_secs
            .set(preset.duration_secs().clamp(MIN_SECS, MAX_SECS));
        *self.started.borrow_mut() = Instant::now();
        if let Some(g) = self.guidance_label.borrow().as_ref() {
            g.set_text(preset.guidance());
        }
        self.tick();
    }

    pub fn extend(&self) {
        let next = (self.total_secs.get() + EXTEND_SECS).clamp(MIN_SECS, MAX_SECS);
        self.total_secs.set(next);
        self.tick();
    }

    fn tick(&self) {
        if !self.is_active() {
            return;
        }
        let elapsed_ms = self.started.borrow().elapsed().as_millis() as u64;
        let total_ms = (self.total_secs.get().max(MIN_SECS) as u64) * 1_000;
        if elapsed_ms >= total_ms {
            self.stop();
            return;
        }
        let rem_ms = total_ms - elapsed_ms;
        let (cue, exp) = breathing_state(elapsed_ms);
        self.expansion.set(exp);
        if let Some(lbl) = self.cue_label.borrow().as_ref() {
            lbl.set_text(cue);
        }
        if let Some(lbl) = self.time_label.borrow().as_ref() {
            lbl.set_text(&format_time_ms(rem_ms));
        }
        if let Some(fill) = self.progress_fill.borrow().as_ref() {
            let frac = (elapsed_ms as f64 / total_ms as f64).clamp(0.0, 1.0);
            fill.set_width_request((f64::from(PROGRESS_W) * frac).round() as i32);
        }
        if let Some(ring) = self.ring_area.borrow().as_ref() {
            ring.queue_draw();
        }
    }

    pub fn stop(&self) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
        *self.cue_label.borrow_mut() = None;
        *self.time_label.borrow_mut() = None;
        *self.guidance_label.borrow_mut() = None;
        *self.progress_fill.borrow_mut() = None;
        *self.ring_area.borrow_mut() = None;
        for w in self.windows.borrow_mut().drain(..) {
            w.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_breathing_follows_4_4_4_2_cycle() {
        assert_eq!(breathing_state(0), ("Inhale", 0.0));
        assert_eq!(breathing_state(2_000), ("Inhale", 0.5));
        assert_eq!(breathing_state(4_500), ("Hold", 1.0));
        assert_eq!(breathing_state(10_000), ("Exhale", 0.5));
        assert_eq!(breathing_state(12_500), ("Rest", 0.0));
        assert_eq!(format_time_ms(19_100), "00:20");
    }
}
