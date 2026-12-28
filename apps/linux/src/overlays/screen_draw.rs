//! Live transparent Screen Draw overlay and floating top-center toolbar.
//! Reuses `crate::capture::draw` for Cairo vector primitives.
//! Constants match `ScreenDrawMetrics.swift` and `ScreenDrawModel.swift`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, EventControllerKey, GestureDrag, Orientation,
    Overlay, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::capture::draw::{Point, Rect, Rgb, draw_arrow, rounded_rect_path, trace_smooth_path};
use crate::panel::with_app_state;
use crate::settings::palette::ResolvedPalette;
use crate::theme;

/// `ScreenDrawMetrics.swift`: stroke thickness bounds and step (`2...12 pt`, default `4 pt`, step `2`).
pub const MIN_THICKNESS_PT: f64 = 2.0;
pub const MAX_THICKNESS_PT: f64 = 12.0;
pub const DEFAULT_THICKNESS_PT: f64 = 4.0;
pub const THICKNESS_STEP_PT: f64 = 2.0;

/// `ScreenDrawMetrics.swift`: memory caps.
pub const MAX_STROKES: usize = 200;
pub const MAX_POINTS_PER_STROKE: usize = 2_000;

/// `ScreenDrawMetrics.swift`: arrowhead & highlight geometry.
pub const ARROW_HEAD_BASE_LEN: f64 = 12.0;
pub const ARROW_HEAD_THICKNESS_FACTOR: f64 = 2.6;
pub const ARROW_WING_ANGLE_RAD: f64 = 0.46;
pub const MIN_ARROW_VECTOR_LEN: f64 = 0.001;
pub const HIGHLIGHT_ALPHA: f64 = 0.34;
pub const HIGHLIGHT_WIDTH_MULT: f64 = 3.2;
pub const RECT_CORNER_RADIUS: f64 = 4.0;
/// `ScreenDrawMetrics.swift`: `toolbarTopMargin` (20 pt).
pub const TOOLBAR_TOP_MARGIN: i32 = 20;
/// `ScreenDrawMetrics.swift`: `canvasCaptureAlpha` so pointer events hit transparent layer.
pub const CANVAS_CAPTURE_ALPHA: f64 = 0.004;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawTool {
    Freehand,
    Arrow,
    Rectangle,
    Highlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawInk {
    Champagne,
    Amber,
    Crimson,
    Emerald,
}

impl DrawInk {
    pub const ALL: [Self; 4] = [Self::Champagne, Self::Amber, Self::Crimson, Self::Emerald];

    /// Maps `ScreenDrawMetrics.inkColor(for:)` directly to `ResolvedPalette` tokens.
    pub fn rgb(self, p: &ResolvedPalette) -> Rgb {
        let raw = match self {
            Self::Champagne => p.accent_fill,
            Self::Amber => p.status_warning,
            Self::Crimson => p.status_danger,
            Self::Emerald => p.status_success,
        };
        Rgb::from_u32(raw)
    }

    pub const fn css_class(self) -> &'static str {
        match self {
            Self::Champagne => "champagne",
            Self::Amber => "amber",
            Self::Crimson => "crimson",
            Self::Emerald => "emerald",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawStroke {
    pub tool: DrawTool,
    pub ink: DrawInk,
    pub thickness: f64,
    pub points: Vec<Point>,
}

impl DrawStroke {
    pub fn shape_rect(&self) -> Rect {
        match (self.points.first(), self.points.last()) {
            (Some(&a), Some(&b)) => Rect::from_points(a, b),
            _ => Rect::ZERO,
        }
    }
}

pub struct ScreenDrawModel {
    pub tool: DrawTool,
    pub ink: DrawInk,
    pub thickness: f64,
    pub strokes: Vec<DrawStroke>,
    pub active_stroke: Option<DrawStroke>,
}

impl ScreenDrawModel {
    pub fn new() -> Self {
        Self {
            tool: DrawTool::Freehand,
            ink: DrawInk::Champagne,
            thickness: DEFAULT_THICKNESS_PT,
            strokes: Vec::new(),
            active_stroke: None,
        }
    }

    pub fn clamp_thickness(val: f64) -> f64 {
        if val.is_finite() {
            val.clamp(MIN_THICKNESS_PT, MAX_THICKNESS_PT)
        } else {
            DEFAULT_THICKNESS_PT
        }
    }

    pub fn adjust_thickness(&mut self, delta: f64) {
        self.thickness = Self::clamp_thickness(self.thickness + delta);
    }

    pub fn begin_stroke(&mut self, pt: Point) {
        self.active_stroke = Some(DrawStroke {
            tool: self.tool,
            ink: self.ink,
            thickness: self.thickness,
            points: vec![pt],
        });
    }

    pub fn continue_stroke(&mut self, pt: Point) {
        let Some(stroke) = self.active_stroke.as_mut() else {
            return;
        };
        match stroke.tool {
            DrawTool::Freehand | DrawTool::Highlight => {
                if stroke.points.len() < MAX_POINTS_PER_STROKE {
                    stroke.points.push(pt);
                }
            }
            DrawTool::Arrow | DrawTool::Rectangle => {
                if stroke.points.len() == 1 {
                    stroke.points.push(pt);
                } else if let Some(last) = stroke.points.last_mut() {
                    *last = pt;
                }
            }
        }
    }

    pub fn end_stroke(&mut self) {
        let Some(stroke) = self.active_stroke.take() else {
            return;
        };
        if self.strokes.len() >= MAX_STROKES {
            self.strokes.remove(0);
        }
        self.strokes.push(stroke);
    }

    pub fn undo(&mut self) {
        self.strokes.pop();
    }

    pub fn clear(&mut self) {
        self.strokes.clear();
        self.active_stroke = None;
    }
}

#[derive(Clone)]
pub struct ScreenDrawHandle {
    window: Window,
}

impl ScreenDrawHandle {
    pub fn close(&self) {
        self.window.close();
    }
}

pub fn open(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
    out_w: i32,
    out_h: i32,
) -> ScreenDrawHandle {
    let window = Window::builder()
        .application(app)
        .title("Flash Screen Draw")
        .decorated(false)
        .resizable(false)
        .css_classes(["flash-capture-window"])
        .build();
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("flash-screen-draw"));
    window.set_monitor(Some(monitor));
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_exclusive_zone(-1);
    window.set_default_size(out_w.max(1), out_h.max(1));

    let overlay = Overlay::new();
    let area = DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .can_focus(true)
        .build();
    overlay.set_child(Some(&area));

    // Top-center Space Black Matte floating toolbar (`ScreenDrawMetrics.toolbarWidth/Height`).
    let toolbar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .halign(Align::Center)
        .valign(Align::Start)
        .margin_top(TOOLBAR_TOP_MARGIN)
        .css_classes(["flash-draw-toolbar"])
        .build();

    let model = Rc::new(RefCell::new(ScreenDrawModel::new()));
    let palette = theme::current_palette();

    let mut tool_buttons: Vec<(DrawTool, Button)> = Vec::new();
    for (tool, label) in [
        (DrawTool::Freehand, "Pen"),
        (DrawTool::Arrow, "Arrow"),
        (DrawTool::Rectangle, "Box"),
        (DrawTool::Highlight, "Highlight"),
    ] {
        let btn = Button::builder()
            .label(label)
            .css_classes(["flash-draw-btn"])
            .build();
        toolbar.append(&btn);
        tool_buttons.push((tool, btn));
    }

    let mut ink_buttons: Vec<(DrawInk, Button)> = Vec::new();
    for ink in DrawInk::ALL {
        let btn = Button::builder()
            .css_classes(["flash-draw-ink", ink.css_class()])
            .build();
        toolbar.append(&btn);
        ink_buttons.push((ink, btn));
    }

    let undo_btn = Button::builder()
        .label("Undo")
        .css_classes(["flash-draw-btn"])
        .build();
    let clear_btn = Button::builder()
        .label("Clear")
        .css_classes(["flash-draw-btn"])
        .build();
    let done_btn = Button::builder()
        .label("Done (Esc)")
        .css_classes(["flash-draw-btn"])
        .build();
    toolbar.append(&undo_btn);
    toolbar.append(&clear_btn);
    toolbar.append(&done_btn);

    overlay.add_overlay(&toolbar);
    overlay.set_measure_overlay(&toolbar, false);
    window.set_child(Some(&overlay));

    let tool_btns_rc = Rc::new(tool_buttons);
    let ink_btns_rc = Rc::new(ink_buttons);
    let sync_toolbar = {
        let m = Rc::clone(&model);
        let tbtns = Rc::clone(&tool_btns_rc);
        let ibtns = Rc::clone(&ink_btns_rc);
        Rc::new(move || {
            let st = m.borrow();
            for (tool, btn) in tbtns.iter() {
                if st.tool == *tool {
                    btn.add_css_class("active");
                } else {
                    btn.remove_css_class("active");
                }
            }
            for (ink, btn) in ibtns.iter() {
                if st.ink == *ink {
                    btn.add_css_class("active");
                } else {
                    btn.remove_css_class("active");
                }
            }
        })
    };
    sync_toolbar();

    for (tool, btn) in tool_btns_rc.iter() {
        let tool = *tool;
        let m = Rc::clone(&model);
        let sync = Rc::clone(&sync_toolbar);
        btn.connect_clicked(move |_| {
            m.borrow_mut().tool = tool;
            sync();
        });
    }
    for (ink, btn) in ink_btns_rc.iter() {
        let ink = *ink;
        let m = Rc::clone(&model);
        let sync = Rc::clone(&sync_toolbar);
        btn.connect_clicked(move |_| {
            m.borrow_mut().ink = ink;
            sync();
        });
    }
    {
        let m = Rc::clone(&model);
        let a = area.clone();
        undo_btn.connect_clicked(move |_| {
            m.borrow_mut().undo();
            a.queue_draw();
        });
    }
    {
        let m = Rc::clone(&model);
        let a = area.clone();
        clear_btn.connect_clicked(move |_| {
            m.borrow_mut().clear();
            a.queue_draw();
        });
    }
    {
        let w = window.clone();
        done_btn.connect_clicked(move |_| w.close());
    }

    // Canvas rendering.
    {
        let m = Rc::clone(&model);
        area.set_draw_func(move |_, cr, w, h| {
            let bg = Rgb::from_u32(palette.bg_window);
            cr.set_source_rgba(bg.r, bg.g, bg.b, CANVAS_CAPTURE_ALPHA);
            cr.rectangle(0.0, 0.0, f64::from(w), f64::from(h));
            let _ = cr.fill();

            let st = m.borrow();
            for stroke in st.strokes.iter().chain(st.active_stroke.iter()) {
                draw_stroke(cr, stroke, &palette);
            }
        });
    }

    // Drag gesture for drawing.
    {
        let m = Rc::clone(&model);
        let a = area.clone();
        let drag = GestureDrag::new();
        drag.set_button(1);
        let start_pt = Rc::new(RefCell::new(Point::new(0.0, 0.0)));
        {
            let m = Rc::clone(&m);
            let a = a.clone();
            let sp = Rc::clone(&start_pt);
            drag.connect_drag_begin(move |_, x, y| {
                let pt = Point::new(x, y);
                *sp.borrow_mut() = pt;
                m.borrow_mut().begin_stroke(pt);
                a.queue_draw();
            });
        }
        {
            let m = Rc::clone(&m);
            let a = a.clone();
            let sp = Rc::clone(&start_pt);
            drag.connect_drag_update(move |_, dx, dy| {
                let origin = *sp.borrow();
                m.borrow_mut()
                    .continue_stroke(Point::new(origin.x + dx, origin.y + dy));
                a.queue_draw();
            });
        }
        {
            let m = Rc::clone(&m);
            let a = a.clone();
            drag.connect_drag_end(move |_, _, _| {
                m.borrow_mut().end_stroke();
                a.queue_draw();
            });
        }
        area.add_controller(drag);
    }

    // Keyboard shortcuts: Esc, Ctrl+Z, 1..4, C, [, ].
    {
        let w = window.clone();
        let m = Rc::clone(&model);
        let a = area.clone();
        let sync = Rc::clone(&sync_toolbar);
        let key = EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key.connect_key_pressed(move |_, keyval, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK)
                || mods.contains(gdk::ModifierType::SUPER_MASK);
            if keyval == gdk::Key::Escape {
                w.close();
                return glib::Propagation::Stop;
            }
            if ctrl && matches!(keyval, gdk::Key::z | gdk::Key::Z) {
                m.borrow_mut().undo();
                a.queue_draw();
                return glib::Propagation::Stop;
            }
            if !ctrl {
                let handled = match keyval {
                    gdk::Key::_1 => {
                        m.borrow_mut().tool = DrawTool::Freehand;
                        sync();
                        true
                    }
                    gdk::Key::_2 => {
                        m.borrow_mut().tool = DrawTool::Arrow;
                        sync();
                        true
                    }
                    gdk::Key::_3 => {
                        m.borrow_mut().tool = DrawTool::Rectangle;
                        sync();
                        true
                    }
                    gdk::Key::_4 => {
                        m.borrow_mut().tool = DrawTool::Highlight;
                        sync();
                        true
                    }
                    gdk::Key::c | gdk::Key::C => {
                        m.borrow_mut().clear();
                        a.queue_draw();
                        true
                    }
                    gdk::Key::bracketleft => {
                        m.borrow_mut().adjust_thickness(-THICKNESS_STEP_PT);
                        true
                    }
                    gdk::Key::bracketright => {
                        m.borrow_mut().adjust_thickness(THICKNESS_STEP_PT);
                        true
                    }
                    _ => false,
                };
                if handled {
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        window.add_controller(key);
    }

    window.connect_close_request(|_| {
        with_app_state(|st| {
            st.capture.screen_draw = None;
        });
        glib::Propagation::Proceed
    });

    window.present();
    area.grab_focus();
    ScreenDrawHandle { window }
}

fn draw_stroke(cr: &cairo::Context, stroke: &DrawStroke, p: &ResolvedPalette) {
    let color = stroke.ink.rgb(p);
    let _ = cr.save();
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    match stroke.tool {
        DrawTool::Freehand => {
            cr.set_source_rgb(color.r, color.g, color.b);
            cr.set_line_width(stroke.thickness);
            trace_smooth_path(cr, &stroke.points);
            let _ = cr.stroke();
        }
        DrawTool::Highlight => {
            cr.set_source_rgba(color.r, color.g, color.b, HIGHLIGHT_ALPHA);
            cr.set_line_width(stroke.thickness * HIGHLIGHT_WIDTH_MULT);
            cr.set_line_cap(cairo::LineCap::Square);
            trace_smooth_path(cr, &stroke.points);
            let _ = cr.stroke();
        }
        DrawTool::Arrow => {
            if let (Some(&start), Some(&end)) = (stroke.points.first(), stroke.points.last()) {
                let head_len = ARROW_HEAD_BASE_LEN + stroke.thickness * ARROW_HEAD_THICKNESS_FACTOR;
                draw_arrow(
                    cr,
                    start,
                    end,
                    color,
                    1.0,
                    stroke.thickness,
                    head_len,
                    ARROW_WING_ANGLE_RAD,
                    MIN_ARROW_VECTOR_LEN,
                );
            }
        }
        DrawTool::Rectangle => {
            let r = stroke.shape_rect();
            if r.width >= 1.0 && r.height >= 1.0 {
                cr.set_source_rgb(color.r, color.g, color.b);
                cr.set_line_width(stroke.thickness);
                rounded_rect_path(cr, r, RECT_CORNER_RADIUS);
                let _ = cr.stroke();
            }
        }
    }
    let _ = cr.restore();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_thickness_and_caps_strokes() {
        assert_eq!(ScreenDrawModel::clamp_thickness(0.5), MIN_THICKNESS_PT);
        assert_eq!(ScreenDrawModel::clamp_thickness(99.0), MAX_THICKNESS_PT);
        assert_eq!(
            ScreenDrawModel::clamp_thickness(f64::NAN),
            DEFAULT_THICKNESS_PT
        );

        let mut model = ScreenDrawModel::new();
        for i in 0..(MAX_STROKES + 10) {
            model.begin_stroke(Point::new(i as f64, 0.0));
            model.end_stroke();
        }
        assert_eq!(model.strokes.len(), MAX_STROKES);
    }
}
