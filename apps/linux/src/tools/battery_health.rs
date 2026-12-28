//! Battery Health HUD (`BatteryHealthOverlay.swift`, `BatteryHealthModel.swift`).
//! Read-only UPower telemetry (`upower -e` / `upower -i`), with graceful AC-only desktop state.
//! Refresh timer (60s) runs strictly while the HUD is open. Never logs hardware serials or UUIDs.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Grid, Label, Orientation, Window,
};

use crate::panel::{spawn_worker, with_app_state};
use crate::tools::helpers::{
    build_tool_window, find_program, load_json, missing_program_message, run_command_bounded,
    save_json,
};

const CONFIG_FILE: &str = "battery-health.json";

/// `BatteryHealthMetrics.swift`.
const PANEL_W: i32 = 392;
const PANEL_H: i32 = 348;
const PADDING: i32 = 12;
const ROW_GAP: i32 = 9;
const ITEM_GAP: i32 = 6;
const NORMAL_HEALTH_PCT: i32 = 80;
const FAIR_HEALTH_PCT: i32 = 60;
const TARGET_HYSTERESIS_DROP: i32 = 3;
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const CHARGE_TARGETS: &[i32] = &[0, 75, 80, 85, 90];

#[derive(Debug, Clone, PartialEq)]
pub struct BatteryReading {
    pub has_battery: bool,
    pub percent: i32,
    pub state: String,
    pub health_pct: Option<i32>,
    pub energy_rate_w: Option<f64>,
    pub temp_c: Option<f64>,
    pub time_label: Option<String>,
    pub source_note: Option<String>,
}

impl BatteryReading {
    pub fn desktop_ac(note: Option<String>) -> Self {
        Self {
            has_battery: false,
            percent: 0,
            state: "AC Power".to_owned(),
            health_pct: None,
            energy_rate_w: None,
            temp_c: None,
            time_label: None,
            source_note: note,
        }
    }

    pub fn condition(&self) -> (&'static str, &'static str) {
        if !self.has_battery {
            return ("AC Power", "accent");
        }
        match self.health_pct {
            Some(h) if h >= NORMAL_HEALTH_PCT => ("Normal", "success"),
            Some(h) if h >= FAIR_HEALTH_PCT => ("Fair", "warning"),
            Some(_) => ("Service Soon", "danger"),
            None => ("Normal", "success"),
        }
    }
}

/// Parses `upower -i` output into a privacy-safe [`BatteryReading`] (drops serials/paths).
pub fn parse_upower_info(text: &str) -> BatteryReading {
    let mut present = false;
    let mut percent = 0i32;
    let mut state = String::new();
    let mut capacity: Option<f64> = None;
    let mut rate_w: Option<f64> = None;
    let mut temp_c: Option<f64> = None;
    let mut time_label: Option<String> = None;
    let mut is_battery_type = false;

    for raw in text.lines() {
        let line = raw.trim();
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "battery" | "power supply" => {}
            "present" => present = val.eq_ignore_ascii_case("yes"),
            "percentage" => {
                if let Some(n) = val
                    .strip_suffix('%')
                    .and_then(|s| s.trim().parse::<f64>().ok())
                {
                    percent = n.round().clamp(0.0, 100.0) as i32;
                }
            }
            "state" => state = val.to_owned(),
            "capacity" => {
                capacity = val
                    .strip_suffix('%')
                    .and_then(|s| s.trim().parse::<f64>().ok());
            }
            "energy-rate" => {
                rate_w = val
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok());
            }
            "temperature" => {
                temp_c = val
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok());
            }
            "time to empty" | "time to full" => {
                time_label = Some(val.to_owned());
            }
            "energy-full-design" | "energy-full" => is_battery_type = true,
            _ => {}
        }
    }

    if !present || (!is_battery_type && state.is_empty()) {
        return BatteryReading::desktop_ac(None);
    }
    BatteryReading {
        has_battery: true,
        percent,
        state: if state.is_empty() {
            "Unknown".to_owned()
        } else {
            state
        },
        health_pct: capacity.map(|c| c.round().clamp(0.0, 100.0) as i32),
        energy_rate_w: rate_w,
        temp_c,
        time_label,
        source_note: None,
    }
}

pub fn read_battery() -> BatteryReading {
    if find_program("upower").is_none() {
        return BatteryReading::desktop_ac(Some(missing_program_message(
            "Battery Health",
            "upower",
        )));
    }
    let mut enum_cmd = Command::new("upower");
    enum_cmd.arg("-e");
    let Ok(out) = run_command_bounded(&mut enum_cmd, Duration::from_secs(3), 64 * 1024) else {
        return BatteryReading::desktop_ac(Some("UPower daemon is unavailable.".to_owned()));
    };
    let text = String::from_utf8_lossy(&out);
    let bat_path = text
        .lines()
        .map(str::trim)
        .find(|l| l.contains("/battery_BAT") || l.contains("/battery_"))
        .or_else(|| {
            text.lines()
                .map(str::trim)
                .find(|l| l.ends_with("DisplayDevice"))
        });
    let Some(path) = bat_path else {
        return BatteryReading::desktop_ac(None);
    };
    let mut info_cmd = Command::new("upower");
    info_cmd.args(["-i", path]);
    let Ok(info_out) = run_command_bounded(&mut info_cmd, Duration::from_secs(3), 64 * 1024) else {
        return BatteryReading::desktop_ac(Some(
            "Could not read battery info from UPower.".to_owned(),
        ));
    };
    let info_text = String::from_utf8_lossy(&info_out);
    if !info_text.contains("present:              yes")
        && !info_text.lines().any(|l| {
            l.trim()
                .strip_prefix("present:")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("yes"))
        })
    {
        return BatteryReading::desktop_ac(None);
    }
    parse_upower_info(&info_text)
}

pub fn load_charge_target(data_dir: &Path) -> i32 {
    load_json(data_dir, CONFIG_FILE)
        .and_then(|v| v.get("charge_target")?.as_i64())
        .map(|n| n as i32)
        .filter(|t| CHARGE_TARGETS.contains(t))
        .unwrap_or(0)
}

pub fn save_charge_target(data_dir: &Path, target: i32) -> Result<(), String> {
    let valid = if CHARGE_TARGETS.contains(&target) {
        target
    } else {
        0
    };
    save_json(
        data_dir,
        CONFIG_FILE,
        &serde_json::json!({ "charge_target": valid }),
    )
}

pub struct BatteryHealthWindow {
    window: Window,
    hero_title: Label,
    hero_sub: Label,
    condition_badge: Label,
    banner: Label,
    progress_fill: GtkBox,
    progress_track: GtkBox,
    metric_vals: [Label; 4],
    target_btns: Vec<(i32, Button)>,
    target: Cell<i32>,
    alerted: Cell<bool>,
    data_dir: PathBuf,
    timer: RefCell<Option<glib::SourceId>>,
}

impl BatteryHealthWindow {
    pub fn open(app: &Application, data_dir: &Path) -> Rc<Self> {
        let window = build_tool_window(app, "Battery Health", PANEL_W, PANEL_H);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(ROW_GAP)
            .width_request(PANEL_W)
            .height_request(PANEL_H)
            .css_classes(["flash-tool-shell", "compact"])
            .build();
        shell.set_margin_top(PADDING);
        shell.set_margin_bottom(PADDING);
        shell.set_margin_start(PADDING);
        shell.set_margin_end(PADDING);

        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .build();
        header.append(
            &Label::builder()
                .label("Battery Health")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let refresh_btn = Button::builder()
            .label("\u{21BB}")
            .tooltip_text("Refresh")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&refresh_btn);
        header.append(&close_btn);
        shell.append(&header);

        let hero_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .build();
        let hero_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        let hero_title = Label::builder()
            .label("Checking…")
            .xalign(0.0)
            .css_classes(["flash-tool-hero"])
            .build();
        let hero_sub = Label::builder()
            .label("")
            .xalign(0.0)
            .css_classes(["flash-tool-subtitle"])
            .build();
        hero_col.append(&hero_title);
        hero_col.append(&hero_sub);
        let condition_badge = Label::builder()
            .label("AC Power")
            .css_classes(["flash-tool-badge", "accent"])
            .build();
        hero_row.append(&hero_col);
        hero_row.append(&condition_badge);
        shell.append(&hero_row);

        let progress_track = GtkBox::builder()
            .height_request(8) // BatteryHealthMetrics.progressHeight
            .hexpand(true)
            .css_classes(["flash-tool-progress-track"])
            .build();
        let progress_fill = GtkBox::builder()
            .width_request(0)
            .height_request(8)
            .halign(Align::Start)
            .css_classes(["flash-tool-progress-fill", "success"])
            .build();
        progress_track.append(&progress_fill);
        shell.append(&progress_track);

        let banner = Label::builder()
            .label("")
            .xalign(0.0)
            .visible(false)
            .css_classes(["flash-tool-banner"])
            .build();
        shell.append(&banner);

        let grid = Grid::builder()
            .row_spacing(ITEM_GAP)
            .column_spacing(ITEM_GAP)
            .column_homogeneous(true)
            .build();
        let titles = ["Health", "Power Draw", "Temperature", "Time"];
        let mut vals = Vec::with_capacity(4);
        for (i, t) in titles.iter().enumerate() {
            let card = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(2)
                .css_classes(["flash-tool-card"])
                .build();
            card.append(
                &Label::builder()
                    .label(*t)
                    .xalign(0.0)
                    .css_classes(["flash-tool-muted"])
                    .build(),
            );
            let vl = Label::builder()
                .label("--")
                .xalign(0.0)
                .css_classes(["flash-tool-title"])
                .build();
            card.append(&vl);
            grid.attach(&card, (i % 2) as i32, (i / 2) as i32, 1, 1);
            vals.push(vl);
        }
        shell.append(&grid);

        shell.append(
            &Label::builder()
                .label("Charge Reminder Target (read-only notification)")
                .xalign(0.0)
                .vexpand(true)
                .valign(Align::End)
                .css_classes(["flash-tool-muted"])
                .build(),
        );
        let target_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let initial_target = load_charge_target(data_dir);
        let mut target_btns = Vec::new();
        for &t in CHARGE_TARGETS {
            let label = if t == 0 {
                "Off".to_owned()
            } else {
                format!("{t}%")
            };
            let btn = Button::builder()
                .label(&label)
                .css_classes(if t == initial_target {
                    vec!["flash-tool-btn", "active"]
                } else {
                    vec!["flash-tool-btn"]
                })
                .build();
            target_row.append(&btn);
            target_btns.push((t, btn));
        }
        shell.append(&target_row);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            hero_title,
            hero_sub,
            condition_badge,
            banner,
            progress_fill,
            progress_track,
            metric_vals: vals.try_into().expect("4 labels"),
            target_btns,
            target: Cell::new(initial_target),
            alerted: Cell::new(false),
            data_dir: data_dir.to_path_buf(),
            timer: RefCell::new(None),
        });

        for (t, btn) in &st.target_btns {
            let t_c = *t;
            btn.connect_clicked(move |_| {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.battery_health.as_ref() {
                        w.set_target(t_c);
                    }
                });
            });
        }

        refresh_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.battery_health.as_ref() {
                    w.refresh();
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_battery_health());
        });

        let key = EventControllerKey::new();
        key.connect_key_pressed(|_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                with_app_state(|app_st| app_st.tools.close_battery_health());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.battery_health.take() {
                    w.stop_timer();
                }
            });
            glib::Propagation::Proceed
        });

        let id = glib::timeout_add_local(REFRESH_INTERVAL, || {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.battery_health.as_ref() {
                    w.refresh();
                }
            });
            glib::ControlFlow::Continue
        });
        *st.timer.borrow_mut() = Some(id);

        window.present();
        st.refresh();
        st
    }

    fn set_target(&self, t: i32) {
        self.target.set(t);
        self.alerted.set(false);
        for (val, btn) in &self.target_btns {
            if *val == t {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }
        crate::tools::helpers::report_save(save_charge_target(&self.data_dir, t));
        self.refresh();
    }

    pub fn refresh(&self) {
        spawn_worker("flash-bat-read", || {
            let reading = read_battery();
            glib::MainContext::default().invoke(move || {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.battery_health.as_ref() {
                        w.render(reading);
                    }
                });
            });
        });
    }

    fn render(&self, r: BatteryReading) {
        let (cond_label, cond_cls) = r.condition();
        self.condition_badge.set_text(cond_label);
        for c in ["accent", "success", "warning", "danger"] {
            self.condition_badge.remove_css_class(c);
        }
        self.condition_badge.add_css_class(cond_cls);

        if !r.has_battery {
            self.hero_title.set_text("AC Power");
            self.hero_sub.set_text(
                r.source_note
                    .as_deref()
                    .unwrap_or("No internal battery detected (desktop system)."),
            );
            self.progress_fill.set_width_request(0);
            for v in &self.metric_vals {
                v.set_text("--");
            }
            self.banner.set_visible(false);
            return;
        }
        self.hero_title.set_text(&format!("{}%", r.percent));
        self.hero_sub.set_text(&r.state);
        let tw = self.progress_track.width().max(320);
        self.progress_fill
            .set_width_request((f64::from(tw) * f64::from(r.percent) / 100.0).round() as i32);
        self.metric_vals[0].set_text(
            &r.health_pct
                .map(|h| format!("{h}%"))
                .unwrap_or_else(|| "--".to_owned()),
        );
        self.metric_vals[1].set_text(
            &r.energy_rate_w
                .map(|w| format!("{w:.1} W"))
                .unwrap_or_else(|| "--".to_owned()),
        );
        self.metric_vals[2].set_text(
            &r.temp_c
                .map(|c| format!("{c:.1} °C"))
                .unwrap_or_else(|| "--".to_owned()),
        );
        self.metric_vals[3].set_text(r.time_label.as_deref().unwrap_or("--"));

        let tgt = self.target.get();
        if tgt > 0 && r.percent >= tgt && r.state.eq_ignore_ascii_case("charging") {
            self.banner
                .set_text(&format!("Reached {tgt}% target — consider unplugging."));
            self.banner.set_visible(true);
            self.alerted.set(true);
        } else if tgt == 0 || r.percent < tgt - TARGET_HYSTERESIS_DROP {
            self.banner.set_visible(false);
            self.alerted.set(false);
        }
    }

    fn stop_timer(&self) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
    }

    pub fn close(&self) {
        self.stop_timer();
        self.window.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upower_battery_output() {
        let sample = "\
  present:              yes
  state:                discharging
  energy-full:          48.0 Wh
  energy-full-design:   56.0 Wh
  energy-rate:          11.4 W
  time to empty:        3.2 hours
  percentage:           76%
  capacity:             85.7%
";
        let r = parse_upower_info(sample);
        assert!(r.has_battery);
        assert_eq!(r.percent, 76);
        assert_eq!(r.health_pct, Some(86));
        assert_eq!(r.condition().0, "Normal");
    }
}
