//! Floating Timer & Stopwatch Pill HUD (`FloatingTimerOverlay.swift`).
//! Zero background timers while idle, paused, completed, or hidden.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Image, Label, Orientation,
    Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::floating::css;
use crate::monitor;
use crate::theme;

const DEFAULT_COUNTDOWN_MS: i64 = 1_500_000;
const TICK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerMode {
    Countdown,
    Stopwatch,
}

pub struct FloatingTimerState {
    pub window: Window,
    body_slot: GtkBox,
    pub mode: Cell<TimerMode>,
    pub running: Cell<bool>,
    pub total_ms: Cell<i64>,
    pub remaining_ms: Cell<i64>,
    pub elapsed_ms: Cell<i64>,
    pub laps: Cell<u32>,
    tick_gen: Cell<u64>,
}

pub fn build_window(
    app: &Application,
    monitor_name: Option<&str>,
    layer_host: bool,
) -> Result<Rc<FloatingTimerState>, String> {
    let window = Window::builder()
        .application(app)
        .title("Floating Timer")
        .decorated(false)
        .resizable(false)
        .default_width(css::FT_WIDTH)
        .default_height(css::FT_HEIGHT)
        .css_classes(["flash-float-window"])
        .build();

    if layer_host {
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-timer-host"));
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);
        window.set_exclusive_zone(-1);
        if let (Some(display), Some(mon)) = (gdk::Display::default(), monitor_name) {
            let info = monitor::resolve_monitor(&display, Some(mon))?;
            window.set_monitor(Some(&info.monitor));
            window.set_default_size(info.out_width, info.out_height);
        }
    }

    let shell = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .width_request(css::FT_WIDTH)
        .height_request(css::FT_HEIGHT)
        .css_classes(["flash-float-shell", "flash-ft-pill"])
        .build();
    let body_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .vexpand(true)
        .build();
    shell.append(&body_slot);

    if layer_host {
        shell.set_halign(Align::Center);
        shell.set_valign(Align::Center);
        let holder = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        holder.append(&shell);
        window.set_child(Some(&holder));
    } else {
        window.set_child(Some(&shell));
    }

    let st = Rc::new(FloatingTimerState {
        window: window.clone(),
        body_slot,
        mode: Cell::new(TimerMode::Countdown),
        running: Cell::new(false),
        total_ms: Cell::new(DEFAULT_COUNTDOWN_MS),
        remaining_ms: Cell::new(DEFAULT_COUNTDOWN_MS),
        elapsed_ms: Cell::new(0),
        laps: Cell::new(0),
        tick_gen: Cell::new(0),
    });
    st.render();

    let keys = EventControllerKey::new();
    let w = window.clone();
    keys.connect_key_pressed(move |_, k, _, _| {
        if k == gdk::Key::Escape {
            w.close();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);

    {
        let st_c = st.clone();
        window.connect_close_request(move |_| {
            st_c.running.set(false);
            st_c.tick_gen.set(st_c.tick_gen.get().wrapping_add(1));
            glib::Propagation::Proceed
        });
    }

    Ok(st)
}

impl FloatingTimerState {
    pub fn render(self: &Rc<Self>) {
        while let Some(c) = self.body_slot.first_child() {
            self.body_slot.remove(&c);
        }
        let p = theme::current_palette();
        let mode = self.mode.get();
        let running = self.running.get();
        let completed = mode == TimerMode::Countdown && self.remaining_ms.get() <= 0;

        let (clock_str, sub_str, frac) = match mode {
            TimerMode::Countdown => {
                let rem_s = (self.remaining_ms.get().max(0) + 999) / 1000;
                let h = rem_s / 3600;
                let m = (rem_s % 3600) / 60;
                let s = rem_s % 60;
                let clk = if h > 0 {
                    format!("{h:02}:{m:02}:{s:02}")
                } else {
                    format!("{m:02}:{s:02}")
                };
                let tot_m = self.total_ms.get() / 60_000;
                let sub = if completed {
                    "Done".to_owned()
                } else if running {
                    format!("Focus {tot_m}m")
                } else {
                    format!("Paused \u{00B7} {tot_m}m")
                };
                let f = if self.total_ms.get() > 0 {
                    1.0 - (self.remaining_ms.get().max(0) as f64 / self.total_ms.get() as f64)
                } else {
                    0.0
                };
                (clk, sub, f.clamp(0.0, 1.0))
            }
            TimerMode::Stopwatch => {
                let el = self.elapsed_ms.get().max(0);
                let s = (el / 1000) % 60;
                let m = el / 60_000;
                let t = (el % 1000) / 100;
                let clk = format!("{m:02}:{s:02}.{t}");
                let laps = self.laps.get();
                let sub = if laps == 0 {
                    "Stopwatch".to_owned()
                } else {
                    format!("{laps} laps")
                };
                let f = (el % 60_000) as f64 / 60_000.0;
                (clk, sub, f)
            }
        };

        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::FT_ITEM_GAP as i32)
            .valign(Align::Center)
            .vexpand(true)
            .build();

        let readout = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(0)
            .width_request(86)
            .valign(Align::Center)
            .build();
        readout.append(
            &Label::builder()
                .label(clock_str)
                .xalign(0.0)
                .css_classes(["flash-ft-clock"])
                .build(),
        );
        readout.append(
            &Label::builder()
                .label(sub_str)
                .xalign(0.0)
                .css_classes(["flash-ft-sub"])
                .build(),
        );
        row.append(
            &WindowHandle::builder()
                .child(&readout)
                .hexpand(true)
                .build(),
        );

        let play_btn = Button::builder()
            .label(if running { "\u{23F8}" } else { "\u{25B6}" })
            .valign(Align::Center)
            .css_classes(["flash-ft-icon"])
            .build();
        {
            let st_c = self.clone();
            play_btn.connect_clicked(move |_| st_c.toggle_run());
        }
        row.append(&play_btn);

        let reset_btn = Button::builder()
            .label("\u{21BA}")
            .valign(Align::Center)
            .css_classes(["flash-ft-icon"])
            .build();
        {
            let st_c = self.clone();
            reset_btn.connect_clicked(move |_| st_c.reset());
        }
        row.append(&reset_btn);

        if mode == TimerMode::Countdown {
            for (lbl, secs) in [("+1m", 60i64), ("+5m", 300i64)] {
                let b = Button::builder()
                    .label(lbl)
                    .width_request(css::FT_EXT_W as i32)
                    .valign(Align::Center)
                    .css_classes(["flash-ft-btn"])
                    .build();
                let st_c = self.clone();
                b.connect_clicked(move |_| st_c.extend(secs * 1000));
                row.append(&b);
            }
        } else {
            let lap_btn = Button::builder()
                .label("Lap")
                .width_request(css::FT_EXT_W as i32)
                .valign(Align::Center)
                .css_classes(["flash-ft-btn"])
                .build();
            let st_c = self.clone();
            lap_btn.connect_clicked(move |_| {
                st_c.laps.set((st_c.laps.get() + 1).min(20));
                st_c.render();
            });
            row.append(&lap_btn);
        }

        let mode_btn = Button::builder()
            .label(if mode == TimerMode::Countdown {
                "SW"
            } else {
                "TM"
            })
            .width_request(css::FT_MODE_W as i32)
            .valign(Align::Center)
            .css_classes(["flash-ft-btn"])
            .build();
        {
            let st_c = self.clone();
            mode_btn.connect_clicked(move |_| st_c.switch_mode());
        }
        row.append(&mode_btn);

        let close_btn = Button::builder()
            .valign(Align::Center)
            .css_classes(["flash-cl-icon-btn"])
            .tooltip_text("Hide")
            .build();
        let x_img = Image::builder()
            .pixel_size(10)
            .width_request(10)
            .height_request(10)
            .build();
        if let Some(tex) = crate::settings::icons::ui_glyph_texture("x", p.text_secondary, 1.0, 10)
        {
            x_img.set_paintable(Some(&tex));
        }
        close_btn.set_child(Some(&x_img));
        {
            let w = self.window.clone();
            close_btn.connect_clicked(move |_| w.close());
        }
        row.append(&close_btn);
        self.body_slot.append(&row);

        // Progress bar
        let track = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .height_request(css::FT_BAR_H as i32)
            .hexpand(true)
            .css_classes(["flash-ft-bar-track"])
            .build();
        let fill_w = ((css::FT_WIDTH as f64 - css::FT_PAD_H * 2.0) * frac).round() as i32;
        if fill_w > 0 {
            track.append(
                &GtkBox::builder()
                    .width_request(fill_w)
                    .height_request(css::FT_BAR_H as i32)
                    .css_classes(if completed {
                        vec!["flash-ft-bar-fill", "done"]
                    } else {
                        vec!["flash-ft-bar-fill"]
                    })
                    .build(),
            );
        }
        self.body_slot.append(&track);
    }

    fn toggle_run(self: &Rc<Self>) {
        let next = !self.running.get();
        self.running.set(next);
        let generation = self.tick_gen.get().wrapping_add(1);
        self.tick_gen.set(generation);
        if next {
            self.schedule_tick(generation);
        }
        self.render();
    }

    fn schedule_tick(self: &Rc<Self>, generation: u64) {
        let st_c = self.clone();
        glib::timeout_add_local_once(TICK_INTERVAL, move || {
            if st_c.tick_gen.get() != generation || !st_c.running.get() {
                return;
            }
            match st_c.mode.get() {
                TimerMode::Countdown => {
                    let rem = (st_c.remaining_ms.get() - 100).max(0);
                    st_c.remaining_ms.set(rem);
                    if rem == 0 {
                        st_c.running.set(false);
                        st_c.render();
                        return;
                    }
                }
                TimerMode::Stopwatch => {
                    st_c.elapsed_ms.set(st_c.elapsed_ms.get() + 100);
                }
            }
            st_c.render();
            st_c.schedule_tick(generation);
        });
    }

    fn reset(self: &Rc<Self>) {
        self.running.set(false);
        self.tick_gen.set(self.tick_gen.get().wrapping_add(1));
        match self.mode.get() {
            TimerMode::Countdown => self.remaining_ms.set(self.total_ms.get()),
            TimerMode::Stopwatch => {
                self.elapsed_ms.set(0);
                self.laps.set(0);
            }
        }
        self.render();
    }

    fn extend(self: &Rc<Self>, ms: i64) {
        self.total_ms
            .set((self.total_ms.get() + ms).min(28_800_000));
        self.remaining_ms
            .set((self.remaining_ms.get() + ms).min(28_800_000));
        self.render();
    }

    fn switch_mode(self: &Rc<Self>) {
        self.running.set(false);
        self.tick_gen.set(self.tick_gen.get().wrapping_add(1));
        let next = if self.mode.get() == TimerMode::Countdown {
            TimerMode::Stopwatch
        } else {
            TimerMode::Countdown
        };
        self.mode.set(next);
        self.render();
    }
}
