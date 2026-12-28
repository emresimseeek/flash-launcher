//! Floating webcam-aligned Teleprompter HUD (`TeleprompterOverlay.swift`, `TeleprompterModel.swift`).
//! Smooth auto-scroll timer runs strictly while playing. Never logs script contents.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, Overlay,
    PolicyType, ScrolledWindow, Window, WrapMode,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// `TeleprompterMetrics.swift`.
const PANEL_W: i32 = 560;
const PANEL_H: i32 = 224;
const TOP_MARGIN: i32 = 8;
const PADDING: i32 = 12;
const FOCUS_TOP: i32 = 44;
const FOCUS_H: i32 = 34;
const MIN_SPEED: f64 = 20.0;
const MAX_SPEED: f64 = 200.0;
const DEFAULT_SPEED: f64 = 56.0;
const SPEED_STEP: f64 = 12.0;
const MIN_FONT: f64 = 14.0;
const MAX_FONT: f64 = 32.0;
const DEFAULT_FONT: f64 = 20.0;
const FONT_STEP: f64 = 2.0;
const MIN_OPACITY: f64 = 0.65;
const MAX_OPACITY: f64 = 0.98;
const DEFAULT_OPACITY: f64 = 0.92;
const TICK_INTERVAL: Duration = Duration::from_millis(16);
const ESTIMATED_WPM: f64 = 140.0;

pub fn format_time(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

pub struct TeleprompterWindow {
    window: Window,
    scroll: ScrolledWindow,
    text_view: gtk4::TextView,
    play_btn: Button,
    meta_label: Label,
    playing: Cell<bool>,
    speed: Cell<f64>,
    font_size: Cell<f64>,
    opacity: Cell<f64>,
    last_tick: RefCell<Option<Instant>>,
    timer: RefCell<Option<glib::SourceId>>,
    font_provider: gtk4::CssProvider,
}

impl TeleprompterWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = Window::builder()
            .application(app)
            .title("Teleprompter")
            .decorated(false)
            .resizable(false)
            .default_width(PANEL_W)
            .default_height(PANEL_H)
            .css_classes(["flash-tool-window"])
            .build();
        window.init_layer_shell();
        window.set_layer(Layer::Top);
        window.set_namespace(Some("flash-teleprompter"));
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        window.set_anchor(Edge::Top, true);
        window.set_margin(Edge::Top, TOP_MARGIN);
        window.set_exclusive_zone(0);
        window.set_opacity(DEFAULT_OPACITY);

        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6) // TeleprompterMetrics.controlGap
            .width_request(PANEL_W)
            .height_request(PANEL_H)
            .css_classes(["flash-tool-shell"])
            .build();
        shell.set_margin_top(PADDING);
        shell.set_margin_bottom(PADDING);
        shell.set_margin_start(PADDING);
        shell.set_margin_end(PADDING);

        let bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .valign(Align::Center)
            .build();
        let play_btn = Button::builder()
            .label("Play")
            .width_request(54) // TeleprompterMetrics.playButtonWidth
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        let slow_btn = Button::builder()
            .label("−")
            .width_request(30) // TeleprompterMetrics.smallButtonWidth
            .tooltip_text("Slower")
            .css_classes(["flash-tool-btn"])
            .build();
        let fast_btn = Button::builder()
            .label("+")
            .width_request(30)
            .tooltip_text("Faster")
            .css_classes(["flash-tool-btn"])
            .build();
        let font_dn = Button::builder()
            .label("A−")
            .width_request(30)
            .tooltip_text("Smaller text")
            .css_classes(["flash-tool-btn"])
            .build();
        let font_up = Button::builder()
            .label("A+")
            .width_request(30)
            .tooltip_text("Larger text")
            .css_classes(["flash-tool-btn"])
            .build();
        let reset_btn = Button::builder()
            .label("Reset")
            .width_request(46) // TeleprompterMetrics.resetButtonWidth
            .css_classes(["flash-tool-btn"])
            .build();
        let paste_btn = Button::builder()
            .label("Paste Script")
            .width_request(76) // TeleprompterMetrics.pasteButtonWidth
            .css_classes(["flash-tool-btn"])
            .build();
        let meta_label = Label::builder()
            .label("56 pt/s · 00:00")
            .xalign(1.0)
            .hexpand(true)
            .css_classes(["flash-tool-mono"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .tooltip_text("Close (Esc)")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        for w in [
            play_btn.upcast_ref::<gtk4::Widget>(),
            slow_btn.upcast_ref(),
            fast_btn.upcast_ref(),
            font_dn.upcast_ref(),
            font_up.upcast_ref(),
            reset_btn.upcast_ref(),
            paste_btn.upcast_ref(),
            meta_label.upcast_ref(),
            close_btn.upcast_ref(),
        ] {
            bar.append(w);
        }
        shell.append(&bar);

        let overlay = Overlay::builder().vexpand(true).hexpand(true).build();
        let text_view = gtk4::TextView::builder()
            .wrap_mode(WrapMode::WordChar)
            .left_margin(16) // TeleprompterMetrics.textInsetX
            .right_margin(16)
            .top_margin(32) // TeleprompterMetrics.textInsetY
            .bottom_margin(64)
            .css_classes(["flash-prompter-text"])
            .build();
        text_view
            .buffer()
            .set_text("Paste a script or type directly here, then press Play to scroll smoothly.");
        let font_provider = gtk4::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &font_provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&text_view)
            .build();
        overlay.set_child(Some(&scroll));

        let band = GtkBox::builder()
            .height_request(FOCUS_H)
            .halign(Align::Fill)
            .valign(Align::Start)
            .margin_top(FOCUS_TOP - 32)
            .can_target(false)
            .css_classes(["flash-tool-prompter-band"])
            .build();
        overlay.add_overlay(&band);
        shell.append(&overlay);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            scroll,
            text_view,
            play_btn,
            meta_label,
            playing: Cell::new(false),
            speed: Cell::new(DEFAULT_SPEED),
            font_size: Cell::new(DEFAULT_FONT),
            opacity: Cell::new(DEFAULT_OPACITY),
            last_tick: RefCell::new(None),
            timer: RefCell::new(None),
            font_provider,
        });
        st.apply_font();
        st.update_meta();

        let st_p = st.clone();
        st.play_btn.connect_clicked(move |_| st_p.toggle_play());
        let st_s = st.clone();
        slow_btn.connect_clicked(move |_| st_s.adjust_speed(-SPEED_STEP));
        let st_f = st.clone();
        fast_btn.connect_clicked(move |_| st_f.adjust_speed(SPEED_STEP));
        let st_fd = st.clone();
        font_dn.connect_clicked(move |_| st_fd.adjust_font(-FONT_STEP));
        let st_fu = st.clone();
        font_up.connect_clicked(move |_| st_fu.adjust_font(FONT_STEP));
        let st_r = st.clone();
        reset_btn.connect_clicked(move |_| st_r.reset_scroll());

        let st_paste = st.clone();
        paste_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                let weak = Rc::downgrade(&st_paste);
                display
                    .clipboard()
                    .read_text_async(gtk4::gio::Cancellable::NONE, move |res| {
                        if let Ok(Some(text)) = res
                            && let Some(st) = weak.upgrade()
                        {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                st.text_view.buffer().set_text(trimmed);
                                st.reset_scroll();
                            }
                        }
                    });
            }
        });

        let st_close = st.clone();
        close_btn.connect_clicked(move |_| st_close.close());

        let st_buf = st.clone();
        st.text_view.buffer().connect_changed(move |_| {
            st_buf.update_meta();
        });

        let st_key = st.clone();
        let key = EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                st_key.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        let st_destroy = st.clone();
        window.connect_close_request(move |_| {
            st_destroy.stop_timer();
            st_destroy.remove_font_provider();
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    fn apply_font(&self) {
        let size = self.font_size.get().clamp(MIN_FONT, MAX_FONT);
        self.font_provider.load_from_string(&format!(
            ".flash-prompter-text {{ font-size: {size:.0}px; font-weight: 500; background: transparent; }}"
        ));
    }

    fn adjust_speed(&self, delta: f64) {
        self.speed
            .set((self.speed.get() + delta).clamp(MIN_SPEED, MAX_SPEED));
        self.update_meta();
    }

    fn adjust_font(&self, delta: f64) {
        self.font_size
            .set((self.font_size.get() + delta).clamp(MIN_FONT, MAX_FONT));
        self.apply_font();
    }

    #[allow(dead_code)]
    pub fn set_opacity(&self, opacity: f64) {
        let clamped = opacity.clamp(MIN_OPACITY, MAX_OPACITY);
        self.opacity.set(clamped);
        self.window.set_opacity(clamped);
    }

    fn reset_scroll(&self) {
        self.pause();
        self.scroll.vadjustment().set_value(0.0);
        self.update_meta();
    }

    fn toggle_play(self: &Rc<Self>) {
        if self.playing.get() {
            self.pause();
        } else {
            let adj = self.scroll.vadjustment();
            let max_off = (adj.upper() - adj.page_size()).max(0.0);
            if max_off > 0.0 && adj.value() >= max_off - 1.0 {
                adj.set_value(0.0);
            }
            self.playing.set(true);
            *self.last_tick.borrow_mut() = Some(Instant::now());
            self.play_btn.set_label("Pause");
            let weak = Rc::downgrade(self);
            let id = glib::timeout_add_local(TICK_INTERVAL, move || {
                let Some(st) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                if !st.tick() {
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
            *self.timer.borrow_mut() = Some(id);
        }
    }

    fn pause(&self) {
        self.playing.set(false);
        self.play_btn.set_label("Play");
        self.stop_timer();
    }

    fn stop_timer(&self) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
        *self.last_tick.borrow_mut() = None;
    }

    fn remove_font_provider(&self) {
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_remove_provider_for_display(&display, &self.font_provider);
        }
    }

    fn tick(&self) -> bool {
        if !self.playing.get() {
            return false;
        }
        let now = Instant::now();
        let dt = self
            .last_tick
            .borrow_mut()
            .replace(now)
            .map(|prev| (now - prev).as_secs_f64().min(0.25))
            .unwrap_or(0.0);
        let adj = self.scroll.vadjustment();
        let max_off = (adj.upper() - adj.page_size()).max(0.0);
        let next = (adj.value() + self.speed.get() * dt).min(max_off);
        adj.set_value(next);
        self.update_meta();
        if max_off > 0.0 && next >= max_off {
            self.pause();
            false
        } else {
            true
        }
    }

    fn update_meta(&self) {
        let adj = self.scroll.vadjustment();
        let max_off = (adj.upper() - adj.page_size()).max(0.0);
        let speed = self.speed.get();
        let rem_secs = if max_off > 0.0 && speed > 0.0 {
            ((max_off - adj.value()).max(0.0) / speed).ceil() as u64
        } else {
            let buf = self.text_view.buffer();
            let txt = buf.text(&buf.start_iter(), &buf.end_iter(), false);
            let words = txt.split_whitespace().count();
            if words == 0 {
                0
            } else {
                ((words as f64 * 60.0) / ESTIMATED_WPM).ceil().max(1.0) as u64
            }
        };
        self.meta_label
            .set_text(&format!("{speed:.0} pt/s · {}", format_time(rem_secs)));
    }

    pub fn close(&self) {
        self.pause();
        self.window.close();
    }
}
