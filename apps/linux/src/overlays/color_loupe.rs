//! Color Loupe & WCAG 2.1 Contrast Checker panel plus frozen-screen magnifying color picker.
//! Constants match `ColorLoupeMetrics.swift` and `ColorLoupeModel.swift`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, EventControllerKey, EventControllerMotion,
    GestureClick, Label, Orientation, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::capture::draw::{Point, Rect, Rgb, rounded_rect_path, sample_surface_rgb};
use crate::panel::with_app_state;
use crate::theme;

/// `ColorLoupeMetrics.swift`: RAM history cap and panel geometry.
pub const MAX_HISTORY: usize = 8;
pub const PANEL_WIDTH: i32 = 344;
pub const PANEL_HEIGHT: i32 = 256;
pub const SWATCH_SIZE: i32 = 44;
pub const HISTORY_DOT_SIZE: i32 = 24;

/// `ColorLoupeMetrics.swift`: W3C WCAG 2.1 luminance & ratio thresholds.
const SRGB_LINEAR_THRESHOLD: f64 = 0.04045;
const SRGB_LINEAR_DIVISOR: f64 = 12.92;
const SRGB_GAMMA_OFFSET: f64 = 0.055;
const SRGB_GAMMA_DIVISOR: f64 = 1.055;
const SRGB_GAMMA_EXPONENT: f64 = 2.4;
const LUM_WEIGHT_R: f64 = 0.2126;
const LUM_WEIGHT_G: f64 = 0.7152;
const LUM_WEIGHT_B: f64 = 0.0722;
const CONTRAST_OFFSET: f64 = 0.05;
const WCAG_AAA_MIN: f64 = 7.0;
const WCAG_AA_MIN: f64 = 4.5;
const WCAG_AA_LARGE_MIN: f64 = 3.0;

/// Magnifier loupe sampling grid (9x9 pixels zoomed 12x).
const LOUPE_GRID: i32 = 9;
const LOUPE_CELL_PX: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn from_u32(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
        }
    }

    pub const fn pack_rgba(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | 0xFF
    }

    pub fn format_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn format_rgb(self) -> String {
        format!("rgb({}, {}, {})", self.r, self.g, self.b)
    }

    pub fn format_hsl(self) -> String {
        let rf = f64::from(self.r) / 255.0;
        let gf = f64::from(self.g) / 255.0;
        let bf = f64::from(self.b) / 255.0;
        let max_c = rf.max(gf).max(bf);
        let min_c = rf.min(gf).min(bf);
        let delta = max_c - min_c;
        let l = (max_c + min_c) * 0.5;
        let mut h = 0.0;
        let mut s = 0.0;
        if delta > 1e-9 {
            s = if l > 0.5 {
                delta / (2.0 - max_c - min_c)
            } else {
                delta / (max_c + min_c)
            };
            h = if (max_c - rf).abs() < 1e-9 {
                ((gf - bf) / delta) + if gf < bf { 6.0 } else { 0.0 }
            } else if (max_c - gf).abs() < 1e-9 {
                ((bf - rf) / delta) + 2.0
            } else {
                ((rf - gf) / delta) + 4.0
            };
            h *= 60.0;
        }
        let h_int = (h.round() as i32).rem_euclid(360);
        let s_int = (s * 100.0).round() as i32;
        let l_int = (l * 100.0).round() as i32;
        format!("hsl({h_int}, {s_int}%, {l_int}%)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorFormat {
    Hex,
    Rgb,
    Hsl,
}

impl ColorFormat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
            Self::Hsl => "HSL",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Hex => Self::Rgb,
            Self::Rgb => Self::Hsl,
            Self::Hsl => Self::Hex,
        }
    }

    pub fn format(self, c: RgbColor) -> String {
        match self {
            Self::Hex => c.format_hex(),
            Self::Rgb => c.format_rgb(),
            Self::Hsl => c.format_hsl(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WcagLevel {
    Fail,
    AaLarge,
    Aa,
    Aaa,
}

impl WcagLevel {
    pub const fn badge_text(self) -> &'static str {
        match self {
            Self::Aaa => "AAA",
            Self::Aa => "AA",
            Self::AaLarge => "AA Large",
            Self::Fail => "Fail",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WcagContrast {
    pub ratio: f64,
    pub level: WcagLevel,
}

impl WcagContrast {
    pub fn format_line(self) -> String {
        format!("{:.2}:1 {}", self.ratio, self.level.badge_text())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickTarget {
    Active,
    Foreground,
    Background,
}

pub fn relative_luminance(c: RgbColor) -> f64 {
    let linear = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= SRGB_LINEAR_THRESHOLD {
            s / SRGB_LINEAR_DIVISOR
        } else {
            ((s + SRGB_GAMMA_OFFSET) / SRGB_GAMMA_DIVISOR).powf(SRGB_GAMMA_EXPONENT)
        }
    };
    LUM_WEIGHT_R * linear(c.r) + LUM_WEIGHT_G * linear(c.g) + LUM_WEIGHT_B * linear(c.b)
}

pub fn contrast_ratio(fg: RgbColor, bg: RgbColor) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    (l1.max(l2) + CONTRAST_OFFSET) / (l1.min(l2) + CONTRAST_OFFSET)
}

pub fn evaluate_wcag(fg: RgbColor, bg: RgbColor) -> WcagContrast {
    let ratio = contrast_ratio(fg, bg);
    let level = if ratio >= WCAG_AAA_MIN {
        WcagLevel::Aaa
    } else if ratio >= WCAG_AA_MIN {
        WcagLevel::Aa
    } else if ratio >= WCAG_AA_LARGE_MIN {
        WcagLevel::AaLarge
    } else {
        WcagLevel::Fail
    };
    WcagContrast { ratio, level }
}

pub struct ColorLoupeModel {
    pub format: ColorFormat,
    pub active: RgbColor,
    pub foreground: RgbColor,
    pub background: RgbColor,
    pub history: Vec<RgbColor>,
}

impl ColorLoupeModel {
    pub fn new() -> Self {
        let p = theme::current_palette();
        let fg = RgbColor::from_u32(p.text_primary);
        let bg = RgbColor::from_u32(p.bg_window);
        Self {
            format: ColorFormat::Hex,
            active: fg,
            foreground: fg,
            background: bg,
            history: Vec::new(),
        }
    }

    pub fn apply_picked(&mut self, color: RgbColor, target: PickTarget) {
        self.active = color;
        match target {
            PickTarget::Active => {}
            PickTarget::Foreground => self.foreground = color,
            PickTarget::Background => self.background = color,
        }
        self.history.retain(|&c| c != color);
        self.history.insert(0, color);
        self.history.truncate(MAX_HISTORY);
    }

    pub fn swap_pair(&mut self) {
        std::mem::swap(&mut self.foreground, &mut self.background);
    }

    pub fn formatted_active(&self) -> String {
        self.format.format(self.active)
    }

    pub fn wcag(&self) -> WcagContrast {
        evaluate_wcag(self.foreground, self.background)
    }
}

struct LoupeWidgets {
    model: ColorLoupeModel,
    swatch: DrawingArea,
    value_label: Label,
    format_btn: Button,
    preview_card: DrawingArea,
    pair_label: Label,
    badge_label: Label,
    history_btns: Vec<(Button, DrawingArea)>,
}

impl LoupeWidgets {
    fn render(&self) {
        let p = theme::current_palette();
        self.swatch.queue_draw();
        self.value_label.set_text(&self.model.formatted_active());
        self.format_btn.set_label(self.model.format.label());
        self.preview_card.queue_draw();
        self.pair_label.set_text(&format!(
            "{} on {}",
            self.model.foreground.format_hex(),
            self.model.background.format_hex()
        ));
        let wcag = self.model.wcag();
        self.badge_label.set_text(&wcag.format_line());
        self.badge_label.remove_css_class("ok");
        self.badge_label.remove_css_class("warn");
        self.badge_label.remove_css_class("fail");
        match wcag.level {
            WcagLevel::Aaa | WcagLevel::Aa => self.badge_label.add_css_class("ok"),
            WcagLevel::AaLarge => self.badge_label.add_css_class("warn"),
            WcagLevel::Fail => self.badge_label.add_css_class("fail"),
        }
        let _ = p;
        for (i, (btn, area)) in self.history_btns.iter().enumerate() {
            if i < self.model.history.len() {
                btn.set_visible(true);
                area.queue_draw();
            } else {
                btn.set_visible(false);
            }
        }
    }
}

#[derive(Clone)]
pub struct ColorLoupeHandle {
    window: Window,
    widgets: Rc<RefCell<LoupeWidgets>>,
}

impl ColorLoupeHandle {
    pub fn present(&self) {
        self.window.present();
    }

    pub fn close(&self) {
        self.window.close();
    }

    pub fn apply_picked(&self, color: RgbColor, target: PickTarget) {
        let mut w = self.widgets.borrow_mut();
        w.model.apply_picked(color, target);
        w.render();
    }
}

/// Opens the floating Space Black Matte Color Loupe & Contrast Checker panel.
pub fn open_loupe(app: &gtk4::Application) -> ColorLoupeHandle {
    let window = Window::builder()
        .application(app)
        .title("Color Loupe & Contrast")
        .default_width(PANEL_WIDTH)
        .default_height(PANEL_HEIGHT)
        .resizable(false)
        .css_classes(["flash-loupe-window"])
        .build();

    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .css_classes(["flash-loupe-panel"])
        .build();

    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .build();
    let title = Label::builder()
        .label("Color Loupe & Contrast")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-loupe-title"])
        .build();
    let close_btn = Button::builder()
        .label("\u{2715}")
        .css_classes(["flash-draw-btn"])
        .build();
    header.append(&title);
    header.append(&close_btn);
    root.append(&header);

    // Active color row.
    let active_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .build();
    let swatch = DrawingArea::builder()
        .content_width(SWATCH_SIZE)
        .content_height(SWATCH_SIZE)
        .build();
    let value_label = Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-loupe-code"])
        .build();
    let format_btn = Button::builder()
        .label("HEX")
        .css_classes(["flash-draw-btn"])
        .build();
    let copy_btn = Button::builder()
        .label("Copy")
        .css_classes(["flash-draw-btn"])
        .build();
    active_row.append(&swatch);
    active_row.append(&value_label);
    active_row.append(&format_btn);
    active_row.append(&copy_btn);
    root.append(&active_row);

    // Pick actions row.
    let pick_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .homogeneous(true)
        .build();
    let pick_active = Button::builder()
        .label("Pick")
        .css_classes(["flash-draw-btn"])
        .build();
    let pick_fg = Button::builder()
        .label("Pick FG")
        .css_classes(["flash-draw-btn"])
        .build();
    let pick_bg = Button::builder()
        .label("Pick BG")
        .css_classes(["flash-draw-btn"])
        .build();
    let swap_btn = Button::builder()
        .label("Swap")
        .css_classes(["flash-draw-btn"])
        .build();
    pick_row.append(&pick_active);
    pick_row.append(&pick_fg);
    pick_row.append(&pick_bg);
    pick_row.append(&swap_btn);
    root.append(&pick_row);

    // WCAG contrast preview card.
    let preview_card = DrawingArea::builder()
        .content_height(52)
        .hexpand(true)
        .build();
    root.append(&preview_card);

    let meta_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .build();
    let pair_label = Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-loupe-pair"])
        .build();
    let badge_label = Label::builder().css_classes(["flash-loupe-badge"]).build();
    meta_row.append(&pair_label);
    meta_row.append(&badge_label);
    root.append(&meta_row);

    // History swatches.
    let hist_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .halign(Align::Start)
        .build();
    let mut history_btns = Vec::with_capacity(MAX_HISTORY);
    for _ in 0..MAX_HISTORY {
        let dot = DrawingArea::builder()
            .content_width(HISTORY_DOT_SIZE)
            .content_height(HISTORY_DOT_SIZE)
            .build();
        let btn = Button::builder()
            .child(&dot)
            .visible(false)
            .css_classes(["flash-loupe-dot"])
            .build();
        hist_row.append(&btn);
        history_btns.push((btn, dot));
    }
    root.append(&hist_row);
    window.set_child(Some(&root));

    let widgets = Rc::new(RefCell::new(LoupeWidgets {
        model: ColorLoupeModel::new(),
        swatch: swatch.clone(),
        value_label,
        format_btn: format_btn.clone(),
        preview_card: preview_card.clone(),
        pair_label,
        badge_label,
        history_btns: history_btns.clone(),
    }));

    // Draw handlers.
    {
        let w = Rc::clone(&widgets);
        swatch.set_draw_func(move |_, cr, width, height| {
            let c = w.borrow().model.active;
            rounded_rect_path(
                cr,
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                10.0,
            );
            cr.set_source_rgb(
                f64::from(c.r) / 255.0,
                f64::from(c.g) / 255.0,
                f64::from(c.b) / 255.0,
            );
            let _ = cr.fill();
        });
    }
    {
        let w = Rc::clone(&widgets);
        preview_card.set_draw_func(move |_, cr, width, height| {
            let st = w.borrow();
            let fg = st.model.foreground;
            let bg = st.model.background;
            rounded_rect_path(
                cr,
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                10.0,
            );
            cr.set_source_rgb(
                f64::from(bg.r) / 255.0,
                f64::from(bg.g) / 255.0,
                f64::from(bg.b) / 255.0,
            );
            let _ = cr.fill();
            cr.set_source_rgb(
                f64::from(fg.r) / 255.0,
                f64::from(fg.g) / 255.0,
                f64::from(fg.b) / 255.0,
            );
            cr.select_font_face(
                "sans-serif",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Bold,
            );
            cr.set_font_size(14.0);
            cr.move_to(14.0, f64::from(height) * 0.5 + 5.0);
            let _ = cr.show_text("Aa Bb 123");
        });
    }
    for (idx, (btn, dot)) in history_btns.into_iter().enumerate() {
        let w = Rc::clone(&widgets);
        dot.set_draw_func(move |_, cr, width, height| {
            if let Some(&c) = w.borrow().model.history.get(idx) {
                rounded_rect_path(
                    cr,
                    Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                    6.0,
                );
                cr.set_source_rgb(
                    f64::from(c.r) / 255.0,
                    f64::from(c.g) / 255.0,
                    f64::from(c.b) / 255.0,
                );
                let _ = cr.fill();
            }
        });
        let w = Rc::clone(&widgets);
        btn.connect_clicked(move |_| {
            let mut st = w.borrow_mut();
            if let Some(&c) = st.model.history.get(idx) {
                st.model.active = c;
                st.render();
            }
        });
    }

    // Button handlers.
    {
        let w = Rc::clone(&widgets);
        format_btn.connect_clicked(move |_| {
            let mut st = w.borrow_mut();
            st.model.format = st.model.format.next();
            st.render();
        });
    }
    {
        let w = Rc::clone(&widgets);
        copy_btn.connect_clicked(move |_| {
            let text = w.borrow().model.formatted_active();
            with_app_state(move |app| {
                app.copy_text_own(&text);
                app.set_status(&format!("Copied {text}."));
            });
        });
    }
    {
        let w = Rc::clone(&widgets);
        swap_btn.connect_clicked(move |_| {
            let mut st = w.borrow_mut();
            st.model.swap_pair();
            st.render();
        });
    }
    for (btn, target) in [
        (pick_active, PickTarget::Active),
        (pick_fg, PickTarget::Foreground),
        (pick_bg, PickTarget::Background),
    ] {
        btn.connect_clicked(move |_| {
            with_app_state(move |app| app.start_color_picker(Some(target)));
        });
    }
    {
        let win = window.clone();
        close_btn.connect_clicked(move |_| win.close());
    }

    window.connect_close_request(|_| {
        with_app_state(|st| {
            st.capture.color_loupe = None;
        });
        glib::Propagation::Proceed
    });

    widgets.borrow().render();
    window.present();
    ColorLoupeHandle { window, widgets }
}

#[derive(Clone)]
pub struct ColorPickerHandle {
    window: Window,
}

impl ColorPickerHandle {
    pub fn close(&self) {
        self.window.close();
    }
}

/// Fullscreen frozen-screen pixel magnifier picker using `grim` (zero external picker dependency).
pub fn open_picker(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
    out_w: i32,
    out_h: i32,
    surface: cairo::ImageSurface,
    target: Option<PickTarget>,
) -> ColorPickerHandle {
    let img_w = surface.width();
    let img_h = surface.height();
    let palette = theme::current_palette();

    let window = Window::builder()
        .application(app)
        .title("Pick Color")
        .decorated(false)
        .resizable(false)
        .css_classes(["flash-capture-window"])
        .build();
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("flash-color-picker"));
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

    let surface_cell = Rc::new(RefCell::new(surface));
    let cursor = Rc::new(RefCell::new(Point::new(
        f64::from(out_w) * 0.5,
        f64::from(out_h) * 0.5,
    )));

    {
        let surf_rc = Rc::clone(&surface_cell);
        let cur_rc = Rc::clone(&cursor);
        area.set_draw_func(move |_, cr, w, h| {
            let cw = f64::from(w.max(1));
            let ch = f64::from(h.max(1));
            let sx = cw / f64::from(img_w.max(1));
            let sy = ch / f64::from(img_h.max(1));
            let cur = *cur_rc.borrow();

            let mut surf = surf_rc.borrow_mut();
            let _ = cr.save();
            cr.scale(sx, sy);
            let _ = cr.set_source_surface(&*surf, 0.0, 0.0);
            let _ = cr.paint();
            let _ = cr.restore();

            // Sample pixel under cursor.
            let ix = (cur.x / sx).floor() as i32;
            let iy = (cur.y / sy).floor() as i32;
            let half = LOUPE_GRID / 2;
            let loupe_size = f64::from(LOUPE_GRID) * LOUPE_CELL_PX;
            let lx = if cur.x + 24.0 + loupe_size > cw {
                cur.x - 24.0 - loupe_size
            } else {
                cur.x + 24.0
            };
            let ly = if cur.y + 24.0 + loupe_size + 26.0 > ch {
                cur.y - 24.0 - loupe_size - 26.0
            } else {
                cur.y + 24.0
            };

            let bg = Rgb::from_u32(palette.bg_window);
            let hi = Rgb::from_u32(palette.highlight);
            let accent = Rgb::from_u32(palette.accent_fill);

            let card = Rect::new(lx - 4.0, ly - 4.0, loupe_size + 8.0, loupe_size + 32.0);
            rounded_rect_path(cr, card, 10.0);
            cr.set_source_rgba(bg.r, bg.g, bg.b, 0.94);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(hi.r, hi.g, hi.b, 0.22);
            cr.set_line_width(1.0);
            let _ = cr.stroke();

            for gy in 0..LOUPE_GRID {
                for gx in 0..LOUPE_GRID {
                    let (r, g, b) = sample_surface_rgb(&mut surf, ix + gx - half, iy + gy - half)
                        .unwrap_or((0, 0, 0));
                    cr.set_source_rgb(
                        f64::from(r) / 255.0,
                        f64::from(g) / 255.0,
                        f64::from(b) / 255.0,
                    );
                    cr.rectangle(
                        lx + f64::from(gx) * LOUPE_CELL_PX,
                        ly + f64::from(gy) * LOUPE_CELL_PX,
                        LOUPE_CELL_PX,
                        LOUPE_CELL_PX,
                    );
                    let _ = cr.fill();
                }
            }
            // Center pixel reticle.
            cr.set_source_rgb(accent.r, accent.g, accent.b);
            cr.set_line_width(1.5);
            cr.rectangle(
                lx + f64::from(half) * LOUPE_CELL_PX,
                ly + f64::from(half) * LOUPE_CELL_PX,
                LOUPE_CELL_PX,
                LOUPE_CELL_PX,
            );
            let _ = cr.stroke();

            let (r, g, b) = sample_surface_rgb(&mut surf, ix, iy).unwrap_or((0, 0, 0));
            let hex = RgbColor::new(r, g, b).format_hex();
            cr.set_source_rgb(hi.r, hi.g, hi.b);
            cr.select_font_face(
                "monospace",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Bold,
            );
            cr.set_font_size(12.0);
            cr.move_to(lx + 6.0, ly + loupe_size + 19.0);
            let _ = cr.show_text(&hex);
        });
    }

    {
        let cur_rc = Rc::clone(&cursor);
        let a = area.clone();
        let motion = EventControllerMotion::new();
        motion.connect_motion(move |_, x, y| {
            *cur_rc.borrow_mut() = Point::new(x, y);
            a.queue_draw();
        });
        area.add_controller(motion);
    }

    {
        let surf_rc = Rc::clone(&surface_cell);
        let a = area.clone();
        let win = window.clone();
        let click = GestureClick::new();
        click.set_button(1);
        click.connect_pressed(move |_, _, x, y| {
            let cw = f64::from(a.width().max(1));
            let ch = f64::from(a.height().max(1));
            let ix = (x * f64::from(img_w) / cw).floor() as i32;
            let iy = (y * f64::from(img_h) / ch).floor() as i32;
            let sampled = sample_surface_rgb(&mut surf_rc.borrow_mut(), ix, iy)
                .map(|(r, g, b)| RgbColor::new(r, g, b));
            win.close();
            if let Some(color) = sampled {
                with_app_state(move |st| {
                    if let Some(slot) = target {
                        if let Some(ref loupe) = st.capture.color_loupe {
                            loupe.apply_picked(color, slot);
                            loupe.present();
                        }
                    } else {
                        match st.core.color_picked(color.pack_rgba()) {
                            Ok(flash_core::Action::CopyText(hex)) => {
                                st.copy_text_own(&hex);
                                st.set_status(&format!("Copied color {hex}."));
                            }
                            Ok(_) => {}
                            Err(e) => st.set_status(&format!("Color pick failed: {e}")),
                        }
                    }
                });
            }
        });
        area.add_controller(click);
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
        let key = EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                win.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(key);
    }

    window.connect_close_request(|_| {
        with_app_state(|st| {
            st.capture.color_picker = None;
        });
        glib::Propagation::Proceed
    });

    window.present();
    area.grab_focus();
    ColorPickerHandle { window }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_contrast_and_formats_match_w3c_values() {
        let white = RgbColor::new(255, 255, 255);
        let black = RgbColor::new(0, 0, 0);
        let res = evaluate_wcag(white, black);
        assert!((res.ratio - 21.0).abs() < 0.01);
        assert_eq!(res.level, WcagLevel::Aaa);
        assert_eq!(RgbColor::new(255, 0, 0).format_hex(), "#FF0000");
        assert_eq!(RgbColor::new(255, 0, 0).format_rgb(), "rgb(255, 0, 0)");
        assert_eq!(RgbColor::new(255, 0, 0).format_hsl(), "hsl(0, 100%, 50%)");
    }
}
