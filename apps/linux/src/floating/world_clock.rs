//! Floating World Clock & Team Timezone Scrubber Strip HUD (`WorldClockOverlay.swift`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Image, Label, Orientation,
    Scale, Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::floating::css;
use crate::monitor;
use crate::theme;

const WORK_START_HOUR: i32 = 9;
const WORK_END_HOUR: i32 = 18;
const MIN_SCRUB_MIN: f64 = -720.0;
const MAX_SCRUB_MIN: f64 = 720.0;
const SCRUB_STEP: f64 = 15.0;

#[derive(Debug, Clone, Copy)]
pub struct CityZone {
    pub code: &'static str,
    pub tz_id: &'static str,
}

const DEFAULT_CITIES: &[CityZone] = &[
    CityZone {
        code: "SFO",
        tz_id: "America/Los_Angeles",
    },
    CityZone {
        code: "NYC",
        tz_id: "America/New_York",
    },
    CityZone {
        code: "LON",
        tz_id: "Europe/London",
    },
    CityZone {
        code: "IST",
        tz_id: "Europe/Istanbul",
    },
    CityZone {
        code: "TYO",
        tz_id: "Asia/Tokyo",
    },
];

pub struct WorldClockState {
    pub window: Window,
    body_slot: GtkBox,
    pub scrub_minutes: Cell<i32>,
    pub use_24h: Cell<bool>,
    base_unix_s: RefCell<Option<i64>>,
}

pub fn build_window(
    app: &Application,
    monitor_name: Option<&str>,
    layer_host: bool,
    fixed_unix_s: Option<i64>,
) -> Result<Rc<WorldClockState>, String> {
    let window = Window::builder()
        .application(app)
        .title("World Clock")
        .decorated(false)
        .resizable(false)
        .default_width(css::WC_WIDTH)
        .default_height(css::WC_HEIGHT)
        .css_classes(["flash-float-window"])
        .build();

    if layer_host {
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-world-clock-host"));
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
        .width_request(css::WC_WIDTH)
        .height_request(css::WC_HEIGHT)
        .css_classes(["flash-float-shell", "flash-wc-card"])
        .build();
    let body_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::WC_ROW_GAP as i32)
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

    let st = Rc::new(WorldClockState {
        window: window.clone(),
        body_slot,
        scrub_minutes: Cell::new(0),
        use_24h: Cell::new(true),
        base_unix_s: RefCell::new(fixed_unix_s),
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

    Ok(st)
}

impl WorldClockState {
    pub fn render(self: &Rc<Self>) {
        while let Some(c) = self.body_slot.first_child() {
            self.body_slot.remove(&c);
        }
        let p = theme::current_palette();
        let scrub = self.scrub_minutes.get();
        let use_24h = self.use_24h.get();
        let base_s = self.base_unix_s.borrow().unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        });
        let target_s = base_s + i64::from(scrub) * 60;
        let utc_dt = glib::DateTime::from_unix_utc(target_s).ok();
        let local_day = utc_dt
            .as_ref()
            .and_then(|d| d.to_local().ok())
            .map(|d| d.day_of_year())
            .unwrap_or(0);

        struct CityCard {
            code: &'static str,
            time_str: String,
            offset_str: String,
            delta_str: String,
            working: bool,
        }
        let mut cards = Vec::with_capacity(DEFAULT_CITIES.len());
        let mut all_working = true;
        for city in DEFAULT_CITIES {
            let tz = glib::TimeZone::new(Some(city.tz_id));
            let dt = utc_dt.as_ref().and_then(|u| u.to_timezone(&tz).ok());
            let (hour, min, doy, off_h) = match dt {
                Some(ref d) => (
                    d.hour(),
                    d.minute(),
                    d.day_of_year(),
                    d.utc_offset().as_hours(),
                ),
                None => (0, 0, local_day, 0),
            };
            let working = (WORK_START_HOUR..WORK_END_HOUR).contains(&hour);
            if !working {
                all_working = false;
            }
            let time_str = if use_24h {
                format!("{hour:02}:{min:02}")
            } else {
                let h12 = match hour % 12 {
                    0 => 12,
                    h => h,
                };
                let ampm = if hour < 12 { "AM" } else { "PM" };
                format!("{h12}:{min:02} {ampm}")
            };
            let delta_str = if doy > local_day {
                "+1d".to_owned()
            } else if doy < local_day {
                "-1d".to_owned()
            } else {
                String::new()
            };
            cards.push(CityCard {
                code: city.code,
                time_str,
                offset_str: format!("UTC{off_h:+}"),
                delta_str,
                working,
            });
        }

        // Header
        let head = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::WC_CARD_GAP as i32)
            .height_request(css::WC_HEADER_H as i32)
            .valign(Align::Center)
            .build();
        head.append(
            &Label::builder()
                .label("World Clock")
                .css_classes(["flash-wc-title"])
                .build(),
        );
        if all_working {
            head.append(
                &Label::builder()
                    .label("All Working")
                    .valign(Align::Center)
                    .css_classes(["flash-wc-overlap"])
                    .build(),
            );
        }
        head.append(&GtkBox::builder().hexpand(true).build());
        let close = Button::builder()
            .css_classes(["flash-cl-icon-btn"])
            .tooltip_text("Close")
            .build();
        let x_img = Image::builder()
            .pixel_size(11)
            .width_request(11)
            .height_request(11)
            .build();
        if let Some(tex) = crate::settings::icons::ui_glyph_texture("x", p.text_secondary, 1.0, 11)
        {
            x_img.set_paintable(Some(&tex));
        }
        close.set_child(Some(&x_img));
        {
            let w = self.window.clone();
            close.connect_clicked(move |_| w.close());
        }
        head.append(&close);
        self.body_slot
            .append(&WindowHandle::builder().child(&head).build());

        // City cards row
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::WC_CARD_GAP as i32)
            .homogeneous(true)
            .height_request(css::WC_CARDS_H as i32)
            .build();
        let mut copy_lines = Vec::new();
        for c in &cards {
            copy_lines.push(format!("{} {}", c.code, c.time_str));
            let tile = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(4)
                .valign(Align::Fill)
                .css_classes(["flash-wc-city"])
                .build();
            let top = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .valign(Align::Center)
                .build();
            top.append(
                &Label::builder()
                    .label(c.code)
                    .hexpand(true)
                    .xalign(0.0)
                    .css_classes(["flash-wc-code"])
                    .build(),
            );
            top.append(
                &GtkBox::builder()
                    .valign(Align::Center)
                    .css_classes(if c.working {
                        vec!["flash-wc-dot", "working"]
                    } else {
                        vec!["flash-wc-dot"]
                    })
                    .build(),
            );
            tile.append(&top);
            tile.append(
                &Label::builder()
                    .label(&c.time_str)
                    .xalign(0.0)
                    .css_classes(["flash-wc-time"])
                    .build(),
            );
            let bot = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .build();
            bot.append(
                &Label::builder()
                    .label(&c.offset_str)
                    .xalign(0.0)
                    .hexpand(true)
                    .css_classes(["flash-wc-meta"])
                    .build(),
            );
            if !c.delta_str.is_empty() {
                bot.append(
                    &Label::builder()
                        .label(&c.delta_str)
                        .css_classes(["flash-wc-meta", "delta"])
                        .build(),
                );
            }
            tile.append(&bot);
            row.append(&tile);
        }
        self.body_slot.append(&row);

        // Controls row (Now | offset | scrubber slider | 24h | Copy)
        let ctrl = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .height_request(css::WC_CONTROLS_H as i32)
            .valign(Align::Center)
            .build();
        let now_btn = Button::builder()
            .label("Now")
            .width_request(40)
            .css_classes(["flash-wc-btn"])
            .build();
        {
            let st_c = self.clone();
            now_btn.connect_clicked(move |_| {
                st_c.scrub_minutes.set(0);
                st_c.render();
            });
        }
        ctrl.append(&now_btn);

        let off_str = if scrub == 0 {
            "+0:00".to_owned()
        } else {
            let sign = if scrub < 0 { "-" } else { "+" };
            let abs = scrub.unsigned_abs();
            format!("{sign}{}h{:02}m", abs / 60, abs % 60)
        };
        ctrl.append(
            &Label::builder()
                .label(off_str)
                .width_request(56)
                .css_classes(["flash-wc-meta"])
                .build(),
        );

        let slider = Scale::with_range(
            Orientation::Horizontal,
            MIN_SCRUB_MIN,
            MAX_SCRUB_MIN,
            SCRUB_STEP,
        );
        slider.set_value(f64::from(scrub));
        slider.set_draw_value(false);
        slider.set_hexpand(true);
        slider.add_css_class("flash-wc-slider");
        {
            let st_c = self.clone();
            slider.connect_value_changed(move |s| {
                let next = s.value().round() as i32;
                if next != st_c.scrub_minutes.get() {
                    st_c.scrub_minutes.set(next);
                    let st_r = st_c.clone();
                    glib::idle_add_local_once(move || st_r.render());
                }
            });
        }
        ctrl.append(&slider);

        let fmt_btn = Button::builder()
            .label(if use_24h { "24h" } else { "12h" })
            .width_request(36)
            .css_classes(["flash-wc-btn"])
            .build();
        {
            let st_c = self.clone();
            fmt_btn.connect_clicked(move |_| {
                st_c.use_24h.set(!st_c.use_24h.get());
                st_c.render();
            });
        }
        ctrl.append(&fmt_btn);

        let copy_btn = Button::builder()
            .label("Copy")
            .width_request(78)
            .css_classes(["flash-wc-btn"])
            .build();
        {
            let txt = copy_lines.join("  \u{00B7}  ");
            copy_btn.connect_clicked(move |_| {
                if let Some(d) = gdk::Display::default() {
                    d.clipboard().set_text(&txt);
                }
            });
        }
        ctrl.append(&copy_btn);
        self.body_slot.append(&ctrl);
    }
}
