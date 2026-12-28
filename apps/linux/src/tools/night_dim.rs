//! Night Warmth & Extra Dim click-through overlay (`NightDimModel.swift`, `NightDimMetrics.swift`).
//! Uses Porter-Duff compositing of amber warmth (2700..6500K) over black extra dim (0..70%) without
//! modifying compositor gamma or hardware brightness. Zero overlays and zero CPU while disabled.

use std::cell::{Cell, RefCell};
use std::path::Path;

use gtk4::gdk;
use gtk4::prelude::*;
use gtk4::{Application, DrawingArea, Window};
use gtk4_layer_shell::{KeyboardMode, Layer};

use crate::tools::helpers::{configure_fullscreen_layer, load_json, make_click_through, save_json};

const CONFIG_FILE: &str = "night-dim.json";

/// `NightDimMetrics.swift`.
pub const MIN_KELVIN: i32 = 2700;
pub const MAX_KELVIN: i32 = 6500;
pub const DEFAULT_KELVIN: i32 = 6500;
pub const WARM_KELVIN: i32 = 4500;
pub const MIN_DIM_PCT: i32 = 0;
pub const MAX_DIM_PCT: i32 = 70;
pub const DEFAULT_DIM_PCT: i32 = 0;
pub const WARM_DIM_PCT: i32 = 20;
const KELVIN_SPAN: f64 = 3800.0;
const AMBER_RED: f64 = 1.0;
const AMBER_GREEN: f64 = 0.46;
const AMBER_BLUE: f64 = 0.07;
const AMBER_MAX_ALPHA: f64 = 0.28;
const MAX_COMBINED_ALPHA: f64 = 0.78;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

pub fn clamp_kelvin(k: i32) -> i32 {
    k.clamp(MIN_KELVIN, MAX_KELVIN)
}

pub fn clamp_dim(pct: i32) -> i32 {
    pct.clamp(MIN_DIM_PCT, MAX_DIM_PCT)
}

/// Exact port of `NightDimModel.computeTint`.
pub fn compute_tint(warmth_kelvin: i32, dim_percent: i32) -> Tint {
    let k = clamp_kelvin(warmth_kelvin);
    let d = clamp_dim(dim_percent);
    let warmth_frac = f64::from(MAX_KELVIN - k) / KELVIN_SPAN;
    let dim_alpha = f64::from(d) / 100.0;
    let warmth_alpha = warmth_frac * AMBER_MAX_ALPHA;
    let raw_alpha = warmth_alpha + dim_alpha * (1.0 - warmth_alpha);
    let eff_alpha = raw_alpha.min(MAX_COMBINED_ALPHA);
    if raw_alpha <= 0.0 {
        return Tint {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
    }
    let w = warmth_alpha / raw_alpha;
    Tint {
        r: AMBER_RED * w,
        g: AMBER_GREEN * w,
        b: AMBER_BLUE * w,
        a: eff_alpha,
    }
}

pub fn tone_label(kelvin: i32) -> &'static str {
    if kelvin <= 3000 {
        "Night"
    } else if kelvin <= 3900 {
        "Amber"
    } else if kelvin <= 5600 {
        "Warm"
    } else {
        "Daylight"
    }
}

pub fn load_prefs(data_dir: &Path) -> (i32, i32) {
    let Some(v) = load_json(data_dir, CONFIG_FILE) else {
        return (DEFAULT_KELVIN, DEFAULT_DIM_PCT);
    };
    let k = v
        .get("kelvin")
        .and_then(serde_json::Value::as_i64)
        .map(|n| clamp_kelvin(n as i32))
        .unwrap_or(DEFAULT_KELVIN);
    let d = v
        .get("dim_percent")
        .and_then(serde_json::Value::as_i64)
        .map(|n| clamp_dim(n as i32))
        .unwrap_or(DEFAULT_DIM_PCT);
    (k, d)
}

pub fn save_prefs(data_dir: &Path, kelvin: i32, dim_percent: i32) -> Result<(), String> {
    save_json(
        data_dir,
        CONFIG_FILE,
        &serde_json::json!({
            "kelvin": clamp_kelvin(kelvin),
            "dim_percent": clamp_dim(dim_percent),
        }),
    )
}

pub struct NightDimController {
    overlays: RefCell<Vec<(Window, DrawingArea)>>,
    tint: Cell<Tint>,
    kelvin: Cell<i32>,
    dim_pct: Cell<i32>,
}

impl Default for NightDimController {
    fn default() -> Self {
        Self {
            overlays: RefCell::new(Vec::new()),
            tint: Cell::new(compute_tint(DEFAULT_KELVIN, DEFAULT_DIM_PCT)),
            kelvin: Cell::new(DEFAULT_KELVIN),
            dim_pct: Cell::new(DEFAULT_DIM_PCT),
        }
    }
}

impl NightDimController {
    pub fn is_active(&self) -> bool {
        !self.overlays.borrow().is_empty()
    }

    pub fn status_text(&self) -> String {
        let k = self.kelvin.get();
        let d = self.dim_pct.get();
        if self.is_active() {
            format!("{} {k}K · Dim {d}%", tone_label(k))
        } else {
            "Night Dim off.".to_owned()
        }
    }

    pub fn toggle(&self, app: &Application, data_dir: &Path) -> bool {
        if self.is_active() {
            self.stop();
            false
        } else {
            let (mut k, mut d) = load_prefs(data_dir);
            if k == DEFAULT_KELVIN && d == DEFAULT_DIM_PCT {
                k = WARM_KELVIN;
                d = WARM_DIM_PCT;
            }
            self.apply(app, k, d);
            self.is_active()
        }
    }

    pub fn apply(&self, app: &Application, kelvin: i32, dim_pct: i32) {
        let k = clamp_kelvin(kelvin);
        let d = clamp_dim(dim_pct);
        let tint = compute_tint(k, d);
        self.kelvin.set(k);
        self.dim_pct.set(d);
        self.tint.set(tint);

        if self.is_active() {
            for (w, _) in self.overlays.borrow_mut().drain(..) {
                w.close();
            }
        }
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
                .resizable(false)
                .css_classes(["flash-tool-overlay"])
                .build();
            configure_fullscreen_layer(
                &window,
                "flash-night-dim",
                Some(&mon),
                Layer::Overlay,
                KeyboardMode::None,
            );
            make_click_through(&window);
            let area = DrawingArea::builder().hexpand(true).vexpand(true).build();
            let tint_draw = tint;
            area.set_draw_func(move |_, cr, w, h| {
                cr.set_source_rgba(tint_draw.r, tint_draw.g, tint_draw.b, tint_draw.a);
                cr.rectangle(0.0, 0.0, f64::from(w), f64::from(h));
                let _ = cr.fill();
            });
            window.set_child(Some(&area));
            window.present();
            created.push((window, area));
        }
        *self.overlays.borrow_mut() = created;
    }

    pub fn update_if_active(&self, app: &Application, kelvin: i32, dim_pct: i32) {
        if self.is_active() {
            self.apply(app, kelvin, dim_pct);
        } else {
            self.kelvin.set(clamp_kelvin(kelvin));
            self.dim_pct.set(clamp_dim(dim_pct));
            self.tint.set(compute_tint(kelvin, dim_pct));
        }
    }

    pub fn stop(&self) {
        for (w, _) in self.overlays.borrow_mut().drain(..) {
            w.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_and_composites_amber_over_dim() {
        let zero = compute_tint(9000, -10);
        assert_eq!(zero.a, 0.0);
        let night = compute_tint(2000, 99);
        assert!(night.a <= MAX_COMBINED_ALPHA);
        assert!(night.r > night.g && night.g > night.b);
    }
}
