//! Non-activating floating dictation pill (`DictationOverlayPanel.swift` / `DictationMetrics.swift`).
//!
//! Uses `gtk4-layer-shell` with `KeyboardMode::None` so the focused application keeps its cursor
//! while recording. Timers run only while the pill is visible (zero idle CPU cost).

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::cairo::Context;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Application, Box as GtkBox, Button, DrawingArea, Label, Orientation, Window};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::theme::{self, ResolvedPalette, rgba};
use crate::tokens;

use super::audio::LEVEL_SMOOTHING;
use super::{DictationStyle, DictationTarget};

/// `DictationMetrics.swift`: `pillWidth`, `pillHeight`, `pillCornerRadius`.
pub const PILL_WIDTH: i32 = tokens::dictation::PILL_WIDTH as i32;
pub const PILL_HEIGHT: i32 = tokens::dictation::PILL_HEIGHT as i32;
pub const PILL_CORNER_RADIUS: f64 = tokens::dictation::PILL_CORNER_RADIUS;
/// `DictationMetrics.swift`: `pillPadding = 14`, `pillGap = 10`, `pillCompactGap = 6`, `pillBottomInset = 96`.
pub const PILL_PADDING: f64 = 14.0;
pub const PILL_GAP: i32 = 10;
pub const PILL_COMPACT_GAP: i32 = 6;
pub const PILL_BOTTOM_INSET: i32 = 96;
/// `DictationMetrics.swift`: `barCount`, `barWidth`, `barGap`, `barMinHeight`, `barMaxHeight`.
pub const BAR_COUNT: usize = tokens::dictation::BAR_COUNT as usize;
pub const BAR_WIDTH: f64 = tokens::dictation::BAR_WIDTH;
pub const BAR_GAP: f64 = tokens::dictation::BAR_GAP;
pub const BAR_MIN_HEIGHT: f64 = tokens::dictation::BAR_MIN_HEIGHT;
pub const BAR_MAX_HEIGHT: f64 = tokens::dictation::BAR_MAX_HEIGHT;
/// `DictationMetrics.swift`: `waveformWidth = barCount * barWidth + (barCount - 1) * barGap`.
pub const WAVEFORM_WIDTH: i32 =
    (BAR_COUNT as f64 * BAR_WIDTH + (BAR_COUNT.saturating_sub(1) as f64) * BAR_GAP) as i32;
/// `DictationMetrics.swift`: `buttonSize = 28`, `statusDotSize = 7`.
pub const CONTROL_BUTTON_SIZE: i32 = tokens::dictation::CONTROL_BUTTON_SIZE as i32;
pub const STATUS_DOT_SIZE: i32 = tokens::dictation::STATUS_DOT_SIZE as i32;
/// `DictationMetrics.swift`: `badgePadH = 6`, `badgePadV = 2`.
pub const BADGE_PAD_H: f64 = 6.0;
pub const BADGE_PAD_V: f64 = 2.0;
/// `DictationMetrics.swift`: waveform and pulse animation constants.
const BAR_SHAPE_FLOOR: f64 = 0.35;
const TRANSCRIBING_WAVE_MIN: f64 = 0.22;
const TRANSCRIBING_WAVE_SPAN: f64 = 0.38;
const TRANSCRIBING_WAVE_SPEED: f64 = 4.2;
const TRANSCRIBING_WAVE_PHASE_STEP: f64 = 0.45;
const PULSE_OPACITY_LOW: f64 = 0.35;
const PULSE_OPACITY_HIGH: f64 = 1.0;
const PULSE_PERIOD: f64 = 1.1;
const ANIM_TICK_MS: u64 = 40; // ~25 fps while visible; zero when hidden.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillPhase {
    Listening,
    Transcribing,
}

#[derive(Debug, Clone)]
pub struct PillState {
    pub phase: PillPhase,
    pub style: DictationStyle,
    pub language_badge: String,
    pub target: DictationTarget,
    pub partial: String,
}

impl Default for PillState {
    fn default() -> Self {
        Self {
            phase: PillPhase::Listening,
            style: DictationStyle::Raw,
            language_badge: "EN".to_owned(),
            target: DictationTarget::Cursor { app_id: None },
            partial: String::new(),
        }
    }
}

struct PillShared {
    phase: Cell<PillPhase>,
    levels: RefCell<[f64; BAR_COUNT]>,
    started: Instant,
}

/// Floating Liquid Glass dictation capsule owned on the GTK main thread.
pub struct DictationPill {
    window: Option<Window>,
    status_label: Option<Label>,
    hint_label: Option<Label>,
    lang_label: Option<Label>,
    style_label: Option<Label>,
    waveform: Option<DrawingArea>,
    dot: Option<DrawingArea>,
    shared: Rc<PillShared>,
    anim_source: Option<glib::SourceId>,
    on_stop: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
}

impl DictationPill {
    pub fn new(on_stop: impl Fn() + 'static, on_cancel: impl Fn() + 'static) -> Self {
        Self {
            window: None,
            status_label: None,
            hint_label: None,
            lang_label: None,
            style_label: None,
            waveform: None,
            dot: None,
            shared: Rc::new(PillShared {
                phase: Cell::new(PillPhase::Listening),
                levels: RefCell::new([0.0; BAR_COUNT]),
                started: Instant::now(),
            }),
            anim_source: None,
            on_stop: Rc::new(on_stop),
            on_cancel: Rc::new(on_cancel),
        }
    }

    pub fn present(&mut self, app: &Application, state: &PillState) {
        self.shared.phase.set(state.phase);
        *self.shared.levels.borrow_mut() = [0.0; BAR_COUNT];

        if self.window.is_none() {
            self.build_window(app);
        }
        self.apply_state(state);
        if let Some(ref win) = self.window {
            win.present();
        }
        self.start_anim();
    }

    pub fn update(&mut self, state: &PillState) {
        self.shared.phase.set(state.phase);
        self.apply_state(state);
        if let Some(ref wf) = self.waveform {
            wf.queue_draw();
        }
        if let Some(ref dot) = self.dot {
            dot.queue_draw();
        }
    }

    pub fn push_level(&self, level: f64) {
        let mut levels = self.shared.levels.borrow_mut();
        let prev = levels[BAR_COUNT - 1];
        let smoothed = prev * LEVEL_SMOOTHING + level.clamp(0.0, 1.0) * (1.0 - LEVEL_SMOOTHING);
        levels.rotate_left(1);
        levels[BAR_COUNT - 1] = smoothed;
    }

    pub fn dismiss(&mut self) {
        if let Some(src) = self.anim_source.take() {
            src.remove();
        }
        if let Some(win) = self.window.take() {
            win.close();
        }
        self.status_label = None;
        self.hint_label = None;
        self.lang_label = None;
        self.style_label = None;
        self.waveform = None;
        self.dot = None;
        *self.shared.levels.borrow_mut() = [0.0; BAR_COUNT];
    }

    fn start_anim(&mut self) {
        if self.anim_source.is_some() {
            return;
        }
        let Some(wf) = self.waveform.clone() else {
            return;
        };
        let Some(dot) = self.dot.clone() else {
            return;
        };
        let id = glib::timeout_add_local(Duration::from_millis(ANIM_TICK_MS), move || {
            wf.queue_draw();
            dot.queue_draw();
            glib::ControlFlow::Continue
        });
        self.anim_source = Some(id);
    }

    fn apply_state(&self, state: &PillState) {
        if let Some(ref lbl) = self.status_label {
            lbl.set_text(match state.phase {
                PillPhase::Listening => "Listening",
                PillPhase::Transcribing => "Transcribing\u{2026}",
            });
        }
        if let Some(ref lbl) = self.hint_label {
            let text = if !state.partial.is_empty() {
                state.partial.as_str()
            } else if state.target == DictationTarget::Note {
                "Speaking into Flash Notes"
            } else {
                "Speak now \u{00B7} click \u{00D7} to cancel"
            };
            lbl.set_text(text);
        }
        if let Some(ref lbl) = self.lang_label {
            lbl.set_text(&state.language_badge);
        }
        if let Some(ref lbl) = self.style_label {
            lbl.set_text(state.style.title());
        }
    }

    fn build_window(&mut self, app: &Application) {
        let win = Window::builder()
            .application(app)
            .title("Dictation")
            .decorated(false)
            .resizable(false)
            .default_width(PILL_WIDTH)
            .default_height(PILL_HEIGHT)
            .css_classes(["flash-dictation-window"])
            .build();
        win.init_layer_shell();
        win.set_layer(Layer::Overlay);
        win.set_namespace(Some("flash-dictation-pill"));
        win.set_keyboard_mode(KeyboardMode::None);
        win.set_anchor(Edge::Bottom, true);
        win.set_margin(Edge::Bottom, PILL_BOTTOM_INSET);
        win.set_exclusive_zone(-1);

        let root = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(PILL_GAP)
            .width_request(PILL_WIDTH)
            .height_request(PILL_HEIGHT)
            .valign(Align::Center)
            .halign(Align::Center)
            .css_classes(["flash-dictation-pill"])
            .build();

        let wf = DrawingArea::builder()
            .content_width(WAVEFORM_WIDTH)
            .content_height(BAR_MAX_HEIGHT as i32)
            .valign(Align::Center)
            .build();
        {
            let shared = Rc::clone(&self.shared);
            wf.set_draw_func(move |_, cr, width, height| {
                draw_waveform(cr, width as f64, height as f64, &shared);
            });
        }

        let center = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(BADGE_PAD_V as i32)
            .hexpand(true)
            .valign(Align::Center)
            .build();

        let top_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(PILL_COMPACT_GAP)
            .valign(Align::Center)
            .build();

        let dot = DrawingArea::builder()
            .content_width(STATUS_DOT_SIZE)
            .content_height(STATUS_DOT_SIZE)
            .valign(Align::Center)
            .build();
        {
            let shared = Rc::clone(&self.shared);
            dot.set_draw_func(move |_, cr, width, height| {
                draw_status_dot(cr, width as f64, height as f64, &shared);
            });
        }

        let status_label = Label::builder()
            .label("Listening")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-dictation-status"])
            .build();
        let lang_label = Label::builder()
            .label("EN")
            .css_classes(["flash-dictation-badge"])
            .build();
        let style_label = Label::builder()
            .label("Raw")
            .css_classes(["flash-dictation-style-badge"])
            .build();

        top_row.append(&dot);
        top_row.append(&status_label);
        top_row.append(&lang_label);
        top_row.append(&style_label);

        let hint_label = Label::builder()
            .label("Speak now \u{00B7} click \u{00D7} to cancel")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::Start)
            .css_classes(["flash-dictation-hint"])
            .build();

        center.append(&top_row);
        center.append(&hint_label);

        let controls = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(PILL_COMPACT_GAP)
            .valign(Align::Center)
            .build();

        let stop_btn = Button::builder()
            .label("\u{2713}")
            .tooltip_text("Stop and transcribe")
            .width_request(CONTROL_BUTTON_SIZE)
            .height_request(CONTROL_BUTTON_SIZE)
            .can_focus(false)
            .css_classes(["flash-dictation-btn-done"])
            .build();
        {
            let cb = Rc::clone(&self.on_stop);
            stop_btn.connect_clicked(move |_| cb());
        }

        let cancel_btn = Button::builder()
            .label("\u{00D7}")
            .tooltip_text("Cancel dictation")
            .width_request(CONTROL_BUTTON_SIZE)
            .height_request(CONTROL_BUTTON_SIZE)
            .can_focus(false)
            .css_classes(["flash-dictation-btn-cancel"])
            .build();
        {
            let cb = Rc::clone(&self.on_cancel);
            cancel_btn.connect_clicked(move |_| cb());
        }

        controls.append(&stop_btn);
        controls.append(&cancel_btn);

        root.append(&wf);
        root.append(&center);
        root.append(&controls);
        win.set_child(Some(&root));

        self.window = Some(win);
        self.status_label = Some(status_label);
        self.hint_label = Some(hint_label);
        self.lang_label = Some(lang_label);
        self.style_label = Some(style_label);
        self.waveform = Some(wf);
        self.dot = Some(dot);
    }
}

fn draw_status_dot(cr: &Context, width: f64, height: f64, shared: &PillShared) {
    let p = theme::current_palette();
    let phase = shared.phase.get();
    let t = shared.started.elapsed().as_secs_f64();
    let (rgb, alpha) = match phase {
        PillPhase::Transcribing => (p.accent_text, PULSE_OPACITY_HIGH),
        PillPhase::Listening => {
            let wave = ((t * (2.0 * PI / PULSE_PERIOD)).sin() + 1.0) / 2.0;
            let a = PULSE_OPACITY_LOW + wave * (PULSE_OPACITY_HIGH - PULSE_OPACITY_LOW);
            (p.status_danger, a)
        }
    };
    let r = (rgb >> 16 & 0xFF) as f64 / 255.0;
    let g = (rgb >> 8 & 0xFF) as f64 / 255.0;
    let b = (rgb & 0xFF) as f64 / 255.0;
    let radius = width.min(height) / 2.0;
    cr.arc(width / 2.0, height / 2.0, radius, 0.0, 2.0 * PI);
    cr.set_source_rgba(r, g, b, alpha);
    let _ = cr.fill();
}

fn draw_waveform(cr: &Context, _width: f64, height: f64, shared: &PillShared) {
    let p = theme::current_palette();
    let phase = shared.phase.get();
    let rgb = match phase {
        PillPhase::Listening => p.accent_fill,
        PillPhase::Transcribing => p.accent_text,
    };
    let r = (rgb >> 16 & 0xFF) as f64 / 255.0;
    let g = (rgb >> 8 & 0xFF) as f64 / 255.0;
    let b = (rgb & 0xFF) as f64 / 255.0;
    cr.set_source_rgba(r, g, b, 1.0);

    let levels = shared.levels.borrow();
    let t = shared.started.elapsed().as_secs_f64();
    let count = BAR_COUNT as f64;
    let span = BAR_MAX_HEIGHT - BAR_MIN_HEIGHT;
    let bar_radius = BAR_WIDTH / 2.0;

    for i in 0..BAR_COUNT {
        let level = match phase {
            PillPhase::Listening => levels[i],
            PillPhase::Transcribing => {
                let wave =
                    ((t * TRANSCRIBING_WAVE_SPEED + i as f64 * TRANSCRIBING_WAVE_PHASE_STEP).sin()
                        + 1.0)
                        / 2.0;
                TRANSCRIBING_WAVE_MIN + wave * TRANSCRIBING_WAVE_SPAN
            }
        };
        let from_middle = ((i as f64) - (count - 1.0) / 2.0).abs() / (count / 2.0).max(1.0);
        let shape = 1.0 - from_middle * (1.0 - BAR_SHAPE_FLOOR);
        let h = BAR_MIN_HEIGHT + span * (level * shape).clamp(0.0, 1.0);
        let x = i as f64 * (BAR_WIDTH + BAR_GAP);
        let y = (height - h) / 2.0;
        rounded_bar(cr, x, y, BAR_WIDTH, h, bar_radius);
        let _ = cr.fill();
    }
}

fn rounded_bar(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let rad = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - rad, y + rad, rad, -PI / 2.0, 0.0);
    cr.arc(x + w - rad, y + h - rad, rad, 0.0, PI / 2.0);
    cr.arc(x + rad, y + h - rad, rad, PI / 2.0, PI);
    cr.arc(x + rad, y + rad, rad, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

/// Builds dictation pill and Voice Note HUD CSS strictly from `ResolvedPalette` and tokens.
pub fn build_dictation_css(p: &ResolvedPalette, blurred: bool) -> String {
    let pill_alpha = if blurred {
        if p.dark { 0.72 } else { 0.86 } // DictationMetrics.pillFill
    } else {
        0.96 // UNBLURRED_FILL_ALPHA
    };
    let pill_bg = rgba(p.bg_window, pill_alpha);
    let pill_border = if p.dark {
        rgba(p.highlight, 0.16) // DictationMetrics.pillBorder(dark: true)
    } else {
        rgba(p.stroke_overlay, 0.80) // DictationMetrics.pillBorder(dark: false)
    };
    let badge_bg = if p.dark {
        rgba(p.highlight, 0.09) // DictationMetrics.quietBadgeFill(dark: true)
    } else {
        rgba(p.fill_control, 0.85) // DictationMetrics.quietBadgeFill(dark: false)
    };
    let accent_tint = rgba(p.accent_fill, if p.dark { 0.20 } else { 0.14 });
    let done_bg = rgba(p.accent_fill, if p.dark { 0.22 } else { 0.16 });
    let done_hover = rgba(p.accent_fill, if p.dark { 0.34 } else { 0.24 });
    let cancel_bg = if p.dark {
        rgba(p.highlight, 0.08)
    } else {
        rgba(p.fill_control, 0.75)
    };
    let cancel_hover = if p.dark {
        rgba(p.highlight, 0.16)
    } else {
        rgba(p.fill_control, 0.95)
    };
    let primary = rgba(p.text_primary, 1.0);
    let secondary = rgba(p.text_secondary, 1.0);
    let tertiary = rgba(p.text_tertiary, 1.0);
    let accent_text = rgba(p.accent_text, 1.0);
    let warning = rgba(p.status_warning, 1.0);
    let danger = rgba(p.status_danger, 1.0);
    let success = rgba(p.status_success, 1.0);

    let vn_bg = rgba(p.bg_window, 0.96); // VoiceNoteMetrics.panelBackgroundAlpha
    let vn_surface = rgba(p.text_primary, 0.06); // VoiceNoteMetrics.surfaceAlpha
    let vn_btn = rgba(p.text_primary, 0.10); // VoiceNoteMetrics.buttonAlpha
    let vn_accent = rgba(p.accent_fill, 0.24); // VoiceNoteMetrics.selectedFillAlpha
    let vn_listening = rgba(p.status_danger, 0.28); // VoiceNoteMetrics.listeningFillAlpha
    let vn_warning = rgba(p.status_warning, 0.22); // VoiceNoteMetrics.warningFillAlpha

    format!(
        r#"
window.flash-dictation-window {{
    background: transparent;
}}

.flash-dictation-pill {{
    background: {pill_bg};
    border: 1px solid {pill_border};
    border-radius: {PILL_CORNER_RADIUS}px;
    padding: 0 {PILL_PADDING}px;
}}

.flash-dictation-status {{
    font-size: 11px;
    font-weight: 500;
    color: {primary};
}}

.flash-dictation-hint {{
    font-size: 11px;
    color: {secondary};
}}

.flash-dictation-badge {{
    font-family: monospace;
    font-size: 10px;
    font-weight: 600;
    color: {primary};
    background: {badge_bg};
    border-radius: 999px;
    padding: {BADGE_PAD_V}px {BADGE_PAD_H}px;
}}

.flash-dictation-style-badge {{
    font-size: 10px;
    font-weight: 600;
    color: {accent_text};
    background: {accent_tint};
    border-radius: 999px;
    padding: {BADGE_PAD_V}px {BADGE_PAD_H}px;
}}

.flash-dictation-btn-done,
.flash-dictation-btn-cancel {{
    min-width: {CONTROL_BUTTON_SIZE}px;
    min-height: {CONTROL_BUTTON_SIZE}px;
    padding: 0;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
}}

.flash-dictation-btn-done {{
    background: {done_bg};
    color: {accent_text};
}}

.flash-dictation-btn-done:hover {{
    background: {done_hover};
}}

.flash-dictation-btn-cancel {{
    background: {cancel_bg};
    color: {secondary};
}}

.flash-dictation-btn-cancel:hover {{
    background: {cancel_hover};
}}

.flash-voicenote-window {{
    background: transparent;
}}

.flash-voicenote-panel {{
    background: {vn_bg};
    border: 1px solid {pill_border};
    border-radius: 16px;
    padding: 16px;
}}

.flash-voicenote-header {{
    font-size: 14px;
    font-weight: 600;
    color: {primary};
}}

.flash-voicenote-section {{
    font-size: 11px;
    font-weight: 600;
    color: {secondary};
}}

.flash-voicenote-pill {{
    font-family: monospace;
    font-size: 10px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 10px;
    background: {vn_btn};
    color: {secondary};
}}

.flash-voicenote-pill.listening {{
    background: {vn_listening};
    color: {danger};
}}

.flash-voicenote-pill.warning {{
    background: {vn_warning};
    color: {warning};
}}

.flash-voicenote-cta {{
    background: {vn_accent};
    color: {accent_text};
    border: none;
    box-shadow: none;
    border-radius: 8px;
    min-height: 32px;
    font-size: 12px;
    font-weight: 600;
}}

.flash-voicenote-cta.listening {{
    background: {vn_listening};
    color: {danger};
}}

.flash-voicenote-btn {{
    background: {vn_btn};
    color: {primary};
    border: none;
    box-shadow: none;
    border-radius: 7px;
    min-height: 26px;
    padding: 0 10px;
    font-size: 11px;
    font-weight: 500;
}}

.flash-voicenote-btn:disabled {{
    opacity: 0.45;
}}

.flash-voicenote-transcript {{
    background: {vn_surface};
    border-radius: 10px;
    padding: 8px;
}}

.flash-voicenote-transcript textview,
.flash-voicenote-transcript textview text {{
    background: transparent;
    color: {primary};
    font-size: 13px;
}}

.flash-voicenote-row {{
    background: {vn_surface};
    border-radius: 8px;
    padding: 6px 8px;
}}

.flash-voicenote-note-text {{
    font-size: 12px;
    color: {primary};
}}

.flash-voicenote-note-time {{
    font-family: monospace;
    font-size: 10px;
    color: {tertiary};
}}

.flash-voicenote-footer {{
    font-size: 11px;
    color: {tertiary};
}}

.flash-dict-pill-badge {{
    font-size: 10px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 6px;
}}

.flash-dict-pill-badge.success {{
    color: {success};
    background: {badge_bg};
}}

.flash-dict-pill-badge.accent {{
    color: {accent_text};
    background: {accent_tint};
}}

.flash-dict-pill-badge.warning {{
    color: {warning};
    background: {vn_warning};
}}

.flash-dict-pill-badge.muted {{
    color: {secondary};
    background: {badge_bg};
}}

.flash-dict-progress-track {{
    background: {badge_bg};
    border-radius: 4px;
    min-height: 6px;
}}

.flash-dict-progress-fill {{
    background: {accent_text};
    border-radius: 4px;
    min-height: 6px;
}}
"#
    )
}
