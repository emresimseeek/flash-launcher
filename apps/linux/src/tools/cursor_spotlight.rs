//! Presentation Cursor Spotlight (`CursorSpotlightOverlay.swift`, `CursorSpotlightModel.swift`).
//! Transparent click-through layer-shell overlay reading `j/cursorpos` at ~60 Hz ONLY while active.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Application, DrawingArea, Window};
use gtk4_layer_shell::{KeyboardMode, Layer};

use crate::hyprland;
use crate::tools::helpers::{configure_fullscreen_layer, load_json, make_click_through, save_json};

const CONFIG_FILE: &str = "cursor-spotlight.json";

/// `CursorSpotlightMetrics.swift`.
pub const MIN_RADIUS: f64 = 24.0;
pub const MAX_RADIUS: f64 = 120.0;
pub const DEFAULT_RADIUS: f64 = 44.0;
const RING_STROKE_W: f64 = 4.0;
const HALO_STROKE_W: f64 = 8.0;
const RING_ALPHA: f64 = 0.90;
const HALO_ALPHA: f64 = 0.24;
const AMBER_FILL_ALPHA: f64 = 0.08;
const TRACKING_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotlightStyle {
    Champagne,
    Amber,
    Crimson,
}

impl SpotlightStyle {
    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "amber" | "amber_halo" => Self::Amber,
            "crimson" | "crimson_pointer" => Self::Crimson,
            _ => Self::Champagne,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Champagne => "champagne",
            Self::Amber => "amber",
            Self::Crimson => "crimson",
        }
    }

    /// RGB matching `CursorSpotlightMetrics.swift` presentation palette.
    fn rgb(self) -> (f64, f64, f64) {
        match self {
            Self::Champagne => (214.0 / 255.0, 207.0 / 255.0, 194.0 / 255.0),
            Self::Amber => (245.0 / 255.0, 166.0 / 255.0, 35.0 / 255.0),
            Self::Crimson => (229.0 / 255.0, 83.0 / 255.0, 75.0 / 255.0),
        }
    }
}

pub fn clamp_radius(r: f64) -> f64 {
    if !r.is_finite() {
        DEFAULT_RADIUS
    } else {
        r.round().clamp(MIN_RADIUS, MAX_RADIUS)
    }
}

pub fn load_prefs(data_dir: &std::path::Path) -> (SpotlightStyle, f64) {
    let Some(v) = load_json(data_dir, CONFIG_FILE) else {
        return (SpotlightStyle::Champagne, DEFAULT_RADIUS);
    };
    let style = v
        .get("style")
        .and_then(serde_json::Value::as_str)
        .map(SpotlightStyle::from_slug)
        .unwrap_or(SpotlightStyle::Champagne);
    let radius = v
        .get("radius")
        .and_then(serde_json::Value::as_f64)
        .map(clamp_radius)
        .unwrap_or(DEFAULT_RADIUS);
    (style, radius)
}

pub fn save_prefs(
    data_dir: &std::path::Path,
    style: SpotlightStyle,
    radius: f64,
) -> Result<(), String> {
    let val = serde_json::json!({
        "style": style.slug(),
        "radius": clamp_radius(radius),
    });
    save_json(data_dir, CONFIG_FILE, &val)
}

struct SpotlightSurface {
    window: Window,
    area: DrawingArea,
    mon_x: i32,
    mon_y: i32,
    mon_w: i32,
    mon_h: i32,
    cursor: Rc<Cell<Option<(f64, f64)>>>,
}

pub struct CursorSpotlightController {
    surfaces: RefCell<Vec<SpotlightSurface>>,
    timer: RefCell<Option<glib::SourceId>>,
    style: Cell<SpotlightStyle>,
    radius: Cell<f64>,
}

impl Default for CursorSpotlightController {
    fn default() -> Self {
        Self {
            surfaces: RefCell::new(Vec::new()),
            timer: RefCell::new(None),
            style: Cell::new(SpotlightStyle::Champagne),
            radius: Cell::new(DEFAULT_RADIUS),
        }
    }
}

impl CursorSpotlightController {
    pub fn is_active(&self) -> bool {
        !self.surfaces.borrow().is_empty()
    }

    pub fn set_prefs(&self, style: SpotlightStyle, radius: f64) {
        self.style.set(style);
        self.radius.set(clamp_radius(radius));
        for s in self.surfaces.borrow().iter() {
            s.area.queue_draw();
        }
    }

    pub fn toggle(&self, app: &Application, data_dir: &std::path::Path) -> bool {
        if self.is_active() {
            self.stop();
            false
        } else {
            let (style, radius) = load_prefs(data_dir);
            self.style.set(style);
            self.radius.set(radius);
            self.start(app);
            self.is_active()
        }
    }

    fn start(&self, app: &Application) {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let hypr_mons = hyprland::query_monitors();
        let list = display.monitors();
        let mut created = Vec::new();
        for i in 0..list.n_items() {
            let Some(obj) = list.item(i) else {
                continue;
            };
            let Ok(mon) = obj.downcast::<gdk::Monitor>() else {
                continue;
            };
            let conn = mon.connector();
            let (mx, my, mw, mh) = conn
                .as_deref()
                .and_then(|name| hypr_mons.iter().find(|m| m.name == name))
                .map(|m| {
                    let s = m.scale.max(1);
                    (m.x, m.y, m.width / s, m.height / s)
                })
                .unwrap_or_else(|| {
                    let g = mon.geometry();
                    (g.x(), g.y(), g.width(), g.height())
                });

            let window = Window::builder()
                .application(app)
                .decorated(false)
                .resizable(false)
                .css_classes(["flash-tool-overlay"])
                .build();
            configure_fullscreen_layer(
                &window,
                "flash-cursor-spotlight",
                Some(&mon),
                Layer::Overlay,
                KeyboardMode::None,
            );
            make_click_through(&window);

            let cursor = Rc::new(Cell::new(None));
            let area = DrawingArea::builder().hexpand(true).vexpand(true).build();
            let cursor_draw = Rc::clone(&cursor);
            let style = self.style.get();
            let radius = self.radius.get();
            area.set_draw_func(move |_, cr, _, _| {
                let Some((cx, cy)) = cursor_draw.get() else {
                    return;
                };
                let (r, g, b) = style.rgb();
                let tau = std::f64::consts::TAU;
                if style == SpotlightStyle::Amber {
                    cr.set_source_rgba(r, g, b, AMBER_FILL_ALPHA);
                    cr.arc(cx, cy, radius, 0.0, tau);
                    let _ = cr.fill();
                }
                cr.set_source_rgba(r, g, b, HALO_ALPHA);
                cr.set_line_width(HALO_STROKE_W);
                cr.arc(cx, cy, radius, 0.0, tau);
                let _ = cr.stroke();
                cr.set_source_rgba(r, g, b, RING_ALPHA);
                cr.set_line_width(RING_STROKE_W);
                cr.arc(cx, cy, radius, 0.0, tau);
                let _ = cr.stroke();
            });
            window.set_child(Some(&area));
            window.present();
            created.push(SpotlightSurface {
                window,
                area,
                mon_x: mx,
                mon_y: my,
                mon_w: mw,
                mon_h: mh,
                cursor,
            });
        }
        *self.surfaces.borrow_mut() = created;

        let weak_guard = Rc::new(Cell::new(true));
        let timer_id = glib::timeout_add_local(TRACKING_INTERVAL, move || {
            if !weak_guard.get() {
                return glib::ControlFlow::Break;
            }
            crate::panel::with_app_state(|st| {
                st.tools.spotlight.tick();
            });
            glib::ControlFlow::Continue
        });
        *self.timer.borrow_mut() = Some(timer_id);
        self.tick();
    }

    fn tick(&self) {
        let Some(pos) = hyprland::query_cursor_pos() else {
            return;
        };
        for s in self.surfaces.borrow().iter() {
            let inside = pos.x >= s.mon_x
                && pos.x < s.mon_x + s.mon_w
                && pos.y >= s.mon_y
                && pos.y < s.mon_y + s.mon_h;
            let next = inside.then(|| (f64::from(pos.x - s.mon_x), f64::from(pos.y - s.mon_y)));
            if s.cursor.get() != next {
                s.cursor.set(next);
                s.area.queue_draw();
            }
        }
    }

    pub fn stop(&self) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
        for s in self.surfaces.borrow_mut().drain(..) {
            s.window.close();
        }
    }
}
