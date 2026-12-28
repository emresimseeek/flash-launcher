//! Fullscreen Screen Ruler overlay with crosshair, tick marks, Shift axis lock, aspect ratio,
//! angle, saved measurements, and clipboard copy. Constants match `ScreenRulerMetrics.swift`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    DrawingArea, EventControllerKey, EventControllerMotion, GestureClick, GestureDrag, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::capture::draw::{Point, Rect, Rgb, rounded_rect_path};
use crate::panel::with_app_state;
use crate::theme;

/// `ScreenRulerMetrics.swift`: tick spacing, caps, line widths, and alphas.
pub const TICK_STEP: f64 = 10.0;
pub const MAJOR_TICK_STEP: f64 = 50.0;
pub const MINOR_TICK_LENGTH: f64 = 4.0;
pub const MAJOR_TICK_LENGTH: f64 = 9.0;
pub const MAX_SAVED: usize = 8;
pub const MIN_DRAG_DISTANCE: f64 = 1.0;
pub const CROSSHAIR_LINE_WIDTH: f64 = 1.0;
pub const MEASURE_LINE_WIDTH: f64 = 1.5;
pub const ENDPOINT_RADIUS: f64 = 3.5;
pub const DASH_PATTERN: [f64; 2] = [4.0, 4.0];
pub const BACKDROP_SCRIM_ALPHA: f64 = 0.14;
pub const CROSSHAIR_ALPHA: f64 = 0.45;
pub const SELECTION_FILL_ALPHA: f64 = 0.12;
pub const TICK_ALPHA: f64 = 0.72;
pub const SAVED_LINE_ALPHA: f64 = 0.48;
pub const HUD_BG_ALPHA: f64 = 0.94;
pub const HUD_PAD_H: f64 = 12.0;
pub const HUD_PAD_V: f64 = 8.0;
pub const HUD_OFFSET: f64 = 16.0;
pub const HINT_TOP_MARGIN: f64 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisLock {
    None,
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RulerMeasurement {
    pub start: Point,
    pub end: Point,
    pub scale: f64,
    pub lock: AxisLock,
}

impl RulerMeasurement {
    pub fn width_pt(self) -> f64 {
        (self.end.x - self.start.x).abs()
    }

    pub fn height_pt(self) -> f64 {
        (self.end.y - self.start.y).abs()
    }

    pub fn diagonal_pt(self) -> f64 {
        self.width_pt().hypot(self.height_pt())
    }

    pub fn rect(self) -> Rect {
        Rect::from_points(self.start, self.end)
    }

    pub fn angle_degrees(self) -> f64 {
        let dx = self.end.x - self.start.x;
        let dy = self.end.y - self.start.y;
        if dx == 0.0 && dy == 0.0 {
            return 0.0;
        }
        let raw = dy.atan2(dx).to_degrees();
        let norm = if raw < 0.0 { raw + 360.0 } else { raw };
        let rounded = (norm * 10.0).round() / 10.0;
        if rounded >= 360.0 { 0.0 } else { rounded }
    }

    pub fn aspect_ratio(self) -> Option<(i32, i32)> {
        let w = self.width_pt().round() as i32;
        let h = self.height_pt().round() as i32;
        if w <= 0 || h <= 0 {
            return None;
        }
        let d = gcd(w, h);
        Some((w / d, h / d))
    }

    pub fn pt_summary(self) -> String {
        format!(
            "{} \u{00D7} {} pt",
            self.width_pt().round() as i32,
            self.height_pt().round() as i32
        )
    }

    #[cfg(test)]
    pub fn px_summary(self) -> String {
        format!(
            "{} \u{00D7} {} px @{}x",
            (self.width_pt() * self.scale).round() as i32,
            (self.height_pt() * self.scale).round() as i32,
            self.scale
        )
    }

    pub fn css_summary(self) -> String {
        format!(
            "width: {}px; height: {}px;",
            self.width_pt().round() as i32,
            self.height_pt().round() as i32
        )
    }

    pub fn detail_summary(self) -> String {
        let mut parts = vec![
            format!("Diag {} pt", self.diagonal_pt().round() as i32),
            format!("{:.1}\u{00B0}", self.angle_degrees()),
        ];
        if let Some((w, h)) = self.aspect_ratio() {
            parts.push(format!("{w}:{h}"));
        }
        match self.lock {
            AxisLock::Horizontal => parts.push("H-lock".to_owned()),
            AxisLock::Vertical => parts.push("V-lock".to_owned()),
            AxisLock::None => {}
        }
        parts.join(" \u{00B7} ")
    }
}

pub fn gcd(a: i32, b: i32) -> i32 {
    let (mut x, mut y) = (a.abs(), b.abs());
    while y != 0 {
        let r = x % y;
        x = y;
        y = r;
    }
    x.max(1)
}

pub fn apply_axis_lock(start: Point, raw_end: Point, shift: bool) -> (Point, AxisLock) {
    if !shift {
        return (raw_end, AxisLock::None);
    }
    if (raw_end.x - start.x).abs() >= (raw_end.y - start.y).abs() {
        (Point::new(raw_end.x, start.y), AxisLock::Horizontal)
    } else {
        (Point::new(start.x, raw_end.y), AxisLock::Vertical)
    }
}

pub struct ScreenRulerModel {
    pub scale: f64,
    pub cursor: Point,
    pub shift_held: bool,
    pub active_start: Option<Point>,
    pub active_raw_end: Option<Point>,
    pub saved: Vec<RulerMeasurement>,
}

impl ScreenRulerModel {
    pub fn new(scale: f64) -> Self {
        Self {
            scale: if scale > 0.0 { scale } else { 1.0 },
            cursor: Point::new(0.0, 0.0),
            shift_held: false,
            active_start: None,
            active_raw_end: None,
            saved: Vec::new(),
        }
    }

    pub fn active(&self) -> Option<RulerMeasurement> {
        let start = self.active_start?;
        let raw_end = self.active_raw_end?;
        let (end, lock) = apply_axis_lock(start, raw_end, self.shift_held);
        Some(RulerMeasurement {
            start,
            end,
            scale: self.scale,
            lock,
        })
    }

    pub fn current(&self) -> Option<RulerMeasurement> {
        self.active().or_else(|| self.saved.first().copied())
    }

    pub fn finish_drag(&mut self) {
        if let Some(m) = self.active()
            && m.diagonal_pt() >= MIN_DRAG_DISTANCE
        {
            self.saved.insert(0, m);
            self.saved.truncate(MAX_SAVED);
        }
        self.active_start = None;
        self.active_raw_end = None;
    }
}

#[derive(Clone)]
pub struct ScreenRulerHandle {
    window: Window,
}

impl ScreenRulerHandle {
    pub fn close(&self) {
        self.window.close();
    }
}

pub fn open(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
    out_w: i32,
    out_h: i32,
) -> ScreenRulerHandle {
    let scale = monitor.scale();
    let palette = theme::current_palette();

    let window = Window::builder()
        .application(app)
        .title("Flash Screen Ruler")
        .decorated(false)
        .resizable(false)
        .css_classes(["flash-capture-window"])
        .build();
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("flash-screen-ruler"));
    window.set_monitor(Some(monitor));
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_exclusive_zone(-1);
    window.set_default_size(out_w.max(1), out_h.max(1));

    let area = DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .can_focus(true)
        .build();
    window.set_child(Some(&area));

    let model = Rc::new(RefCell::new(ScreenRulerModel::new(scale)));

    {
        let m = Rc::clone(&model);
        area.set_draw_func(move |_, cr, wi, hi| {
            let w = f64::from(wi.max(1));
            let h = f64::from(hi.max(1));
            let bg = Rgb::from_u32(palette.bg_window);
            let accent = Rgb::from_u32(palette.accent_fill);
            let fg = Rgb::from_u32(palette.text_primary);
            let hi_rgb = Rgb::from_u32(palette.highlight);

            // Subtle backdrop scrim.
            cr.set_source_rgba(bg.r, bg.g, bg.b, BACKDROP_SCRIM_ALPHA);
            cr.rectangle(0.0, 0.0, w, h);
            let _ = cr.fill();

            // Edge ruler ticks (10 pt minor, 50 pt major).
            cr.set_source_rgba(accent.r, accent.g, accent.b, TICK_ALPHA);
            cr.set_line_width(1.0);
            let mut x = 0.0;
            while x <= w {
                let len = if (x % MAJOR_TICK_STEP).abs() < 0.01 {
                    MAJOR_TICK_LENGTH
                } else {
                    MINOR_TICK_LENGTH
                };
                cr.move_to(x + 0.5, 0.0);
                cr.line_to(x + 0.5, len);
                x += TICK_STEP;
            }
            let mut y = 0.0;
            while y <= h {
                let len = if (y % MAJOR_TICK_STEP).abs() < 0.01 {
                    MAJOR_TICK_LENGTH
                } else {
                    MINOR_TICK_LENGTH
                };
                cr.move_to(0.0, y + 0.5);
                cr.line_to(len, y + 0.5);
                y += TICK_STEP;
            }
            let _ = cr.stroke();

            let st = m.borrow();
            // Crosshair.
            cr.set_source_rgba(accent.r, accent.g, accent.b, CROSSHAIR_ALPHA);
            cr.set_line_width(CROSSHAIR_LINE_WIDTH);
            cr.move_to(st.cursor.x + 0.5, 0.0);
            cr.line_to(st.cursor.x + 0.5, h);
            cr.move_to(0.0, st.cursor.y + 0.5);
            cr.line_to(w, st.cursor.y + 0.5);
            let _ = cr.stroke();

            // Saved measurements.
            for meas in &st.saved {
                draw_measurement(cr, *meas, accent, SAVED_LINE_ALPHA, bg, false);
            }
            // Active measurement.
            if let Some(active) = st.active() {
                let r = active.rect();
                cr.set_source_rgba(accent.r, accent.g, accent.b, SELECTION_FILL_ALPHA);
                cr.rectangle(r.x, r.y, r.width, r.height);
                let _ = cr.fill();
                draw_measurement(cr, active, fg, 1.0, bg, true);
            }

            // Floating HUD pill near cursor.
            let line1 = st.current().map_or_else(
                || format!("x:{} y:{}", st.cursor.x.round() as i32, st.cursor.y.round() as i32),
                |c| c.pt_summary(),
            );
            let line2 = st.current().map_or_else(
                || "Drag to measure".to_owned(),
                |c| c.detail_summary(),
            );
            cr.select_font_face("monospace", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            cr.set_font_size(12.0);
            let w1 = cr.text_extents(&line1).map(|e| e.width()).unwrap_or(140.0);
            cr.set_font_size(11.0);
            let w2 = cr.text_extents(&line2).map(|e| e.width()).unwrap_or(160.0);
            let box_w = w1.max(w2) + HUD_PAD_H * 2.0;
            let box_h = 44.0;
            let hx = (st.cursor.x + HUD_OFFSET).min((w - box_w - 12.0).max(12.0));
            let hy = (st.cursor.y + HUD_OFFSET).min((h - box_h - 12.0).max(12.0));
            rounded_rect_path(cr, Rect::new(hx, hy, box_w, box_h), 8.0);
            cr.set_source_rgba(bg.r, bg.g, bg.b, HUD_BG_ALPHA);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(hi_rgb.r, hi_rgb.g, hi_rgb.b, 0.16);
            cr.set_line_width(1.0);
            let _ = cr.stroke();

            cr.set_source_rgb(fg.r, fg.g, fg.b);
            cr.set_font_size(12.0);
            cr.move_to(hx + HUD_PAD_H, hy + HUD_PAD_V + 10.0);
            let _ = cr.show_text(&line1);
            cr.set_source_rgba(accent.r, accent.g, accent.b, 0.9);
            cr.set_font_size(11.0);
            cr.move_to(hx + HUD_PAD_H, hy + HUD_PAD_V + 27.0);
            let _ = cr.show_text(&line2);

            // Top hint pill.
            let hint = "Drag to measure \u{00B7} Shift lock axis \u{00B7} C copy \u{00B7} U undo \u{00B7} Esc close";
            cr.set_font_size(12.0);
            let hw = cr.text_extents(hint).map(|e| e.width()).unwrap_or(320.0) + 28.0;
            let hr = Rect::new((w - hw) * 0.5, HINT_TOP_MARGIN, hw, 28.0);
            rounded_rect_path(cr, hr, 12.0);
            cr.set_source_rgba(bg.r, bg.g, bg.b, HUD_BG_ALPHA);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(hi_rgb.r, hi_rgb.g, hi_rgb.b, 0.16);
            let _ = cr.stroke();
            cr.set_source_rgb(fg.r, fg.g, fg.b);
            cr.move_to(hr.x + 14.0, hr.y + 18.0);
            let _ = cr.show_text(hint);
        });
    }

    {
        let m = Rc::clone(&model);
        let a = area.clone();
        let motion = EventControllerMotion::new();
        motion.connect_motion(move |_, x, y| {
            m.borrow_mut().cursor = Point::new(x, y);
            a.queue_draw();
        });
        area.add_controller(motion);
    }

    {
        let m = Rc::clone(&model);
        let a = area.clone();
        let start = Rc::new(RefCell::new(Point::new(0.0, 0.0)));
        let drag = GestureDrag::new();
        drag.set_button(1);
        {
            let m = Rc::clone(&m);
            let a = a.clone();
            let s = Rc::clone(&start);
            drag.connect_drag_begin(move |_, x, y| {
                let pt = Point::new(x, y);
                *s.borrow_mut() = pt;
                let mut st = m.borrow_mut();
                st.cursor = pt;
                st.active_start = Some(pt);
                st.active_raw_end = Some(pt);
                a.queue_draw();
            });
        }
        {
            let m = Rc::clone(&m);
            let a = a.clone();
            let s = Rc::clone(&start);
            drag.connect_drag_update(move |_, dx, dy| {
                let o = *s.borrow();
                let pt = Point::new(o.x + dx, o.y + dy);
                let mut st = m.borrow_mut();
                st.cursor = pt;
                st.active_raw_end = Some(pt);
                a.queue_draw();
            });
        }
        {
            let m = Rc::clone(&m);
            let a = a.clone();
            drag.connect_drag_end(move |_, _, _| {
                m.borrow_mut().finish_drag();
                a.queue_draw();
            });
        }
        area.add_controller(drag);
    }

    {
        let win = window.clone();
        let rclick = GestureClick::new();
        rclick.set_button(3);
        rclick.connect_pressed(move |_, _, _, _| win.close());
        area.add_controller(rclick);
    }

    {
        let win = window.clone();
        let m = Rc::clone(&model);
        let a = area.clone();
        let key = EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key.connect_key_pressed(move |_, keyval, _, mods| {
            m.borrow_mut().shift_held = mods.contains(gdk::ModifierType::SHIFT_MASK);
            match keyval {
                gdk::Key::Escape => {
                    win.close();
                    glib::Propagation::Stop
                }
                gdk::Key::c | gdk::Key::C | gdk::Key::Return | gdk::Key::KP_Enter => {
                    if let Some(cur) = m.borrow().current() {
                        let text = if mods.contains(gdk::ModifierType::SHIFT_MASK) {
                            cur.css_summary()
                        } else {
                            cur.pt_summary()
                        };
                        with_app_state(move |app| {
                            app.copy_text_own(&text);
                            app.set_status(&format!("Copied {text}."));
                        });
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::u | gdk::Key::U | gdk::Key::BackSpace => {
                    if !m.borrow().saved.is_empty() {
                        m.borrow_mut().saved.remove(0);
                    }
                    a.queue_draw();
                    glib::Propagation::Stop
                }
                _ => {
                    a.queue_draw();
                    glib::Propagation::Proceed
                }
            }
        });
        key.connect_key_released({
            let m = Rc::clone(&model);
            let a = area.clone();
            move |_, _, _, mods| {
                m.borrow_mut().shift_held = mods.contains(gdk::ModifierType::SHIFT_MASK);
                a.queue_draw();
            }
        });
        window.add_controller(key);
    }

    window.connect_close_request(|_| {
        with_app_state(|st| {
            st.capture.screen_ruler = None;
        });
        glib::Propagation::Proceed
    });

    window.present();
    area.grab_focus();
    ScreenRulerHandle { window }
}

fn draw_measurement(
    cr: &cairo::Context,
    m: RulerMeasurement,
    color: Rgb,
    alpha: f64,
    core_bg: Rgb,
    dashed_rect: bool,
) {
    if dashed_rect {
        let r = m.rect();
        cr.set_source_rgba(color.r, color.g, color.b, alpha * 0.7);
        cr.set_line_width(1.0);
        cr.set_dash(&DASH_PATTERN, 0.0);
        cr.rectangle(r.x, r.y, r.width, r.height);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
    }
    cr.set_source_rgba(color.r, color.g, color.b, alpha);
    cr.set_line_width(MEASURE_LINE_WIDTH);
    cr.move_to(m.start.x, m.start.y);
    cr.line_to(m.end.x, m.end.y);
    let _ = cr.stroke();
    for pt in [m.start, m.end] {
        cr.new_path();
        cr.arc(pt.x, pt.y, ENDPOINT_RADIUS, 0.0, std::f64::consts::TAU);
        cr.set_source_rgb(core_bg.r, core_bg.g, core_bg.b);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(color.r, color.g, color.b, alpha);
        cr.set_line_width(1.5);
        let _ = cr.stroke();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_lock_and_aspect_ratio_behave_accurately() {
        let (pt, lock) = apply_axis_lock(Point::new(10.0, 20.0), Point::new(110.0, 35.0), true);
        assert_eq!(lock, AxisLock::Horizontal);
        assert_eq!(pt, Point::new(110.0, 20.0));

        let m = RulerMeasurement {
            start: Point::new(0.0, 0.0),
            end: Point::new(1920.0, 1080.0),
            scale: 2.0,
            lock: AxisLock::None,
        };
        assert_eq!(m.aspect_ratio(), Some((16, 9)));
        assert_eq!(m.px_summary(), "3840 \u{00D7} 2160 px @2x");
        assert_eq!(m.css_summary(), "width: 1920px; height: 1080px;");
    }
}
