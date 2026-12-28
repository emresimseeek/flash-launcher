//! Auto Day/Night Theme & Wallpaper Scheduler (`AutoThemeOverlay.swift`, `SolarCalculator.swift`).
//! Uses `gsettings set org.gnome.desktop.interface color-scheme` ONLY on explicit action or when
//! the user enables scheduling. Wallpaper changes only through an already-running daemon (`awww-daemon`
//! or `hyprpaper`). Never kills or replaces a running wallpaper daemon, and never logs paths.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, FileDialog, Label, Orientation,
    Window,
};

use crate::panel::with_app_state;
use crate::tools::helpers::{
    build_tool_window, find_program, is_process_running, load_json, missing_program_message,
    save_json,
};

/// `swww` was renamed to `awww`; older systems still have the first name.
const AWWW_NAMES: [&str; 2] = ["awww", "swww"];
const CONFIG_FILE: &str = "auto-theme.json";

/// `AutoThemeMetrics.swift`.
const PANEL_W: i32 = 372;
const PANEL_H: i32 = 304;
const PADDING: i32 = 12;
const ROW_GAP: i32 = 9;
const ITEM_GAP: i32 = 6;
const MINUTES_PER_DAY: i32 = 1440;
const DEFAULT_LIGHT_MIN: i32 = 420; // 07:00
const DEFAULT_DARK_MIN: i32 = 1140; // 19:00

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleMode {
    Solar,
    Fixed,
    Off,
}

impl ScheduleMode {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Solar => "solar",
            Self::Fixed => "fixed",
            Self::Off => "off",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "solar" => Self::Solar,
            "fixed" => Self::Fixed,
            _ => Self::Off,
        }
    }
}

/// Cities from `SolarCalculator.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CityPreset {
    Istanbul,
    London,
    NewYork,
    SanFrancisco,
    Berlin,
    Tokyo,
    Sydney,
    Singapore,
}

impl CityPreset {
    pub const ALL: &[Self] = &[
        Self::Istanbul,
        Self::London,
        Self::NewYork,
        Self::SanFrancisco,
        Self::Berlin,
        Self::Tokyo,
        Self::Sydney,
        Self::Singapore,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Istanbul => "istanbul",
            Self::London => "london",
            Self::NewYork => "new_york",
            Self::SanFrancisco => "san_francisco",
            Self::Berlin => "berlin",
            Self::Tokyo => "tokyo",
            Self::Sydney => "sydney",
            Self::Singapore => "singapore",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.slug() == s.trim().to_ascii_lowercase())
            .unwrap_or(Self::Istanbul)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Istanbul => "Istanbul",
            Self::London => "London",
            Self::NewYork => "New York",
            Self::SanFrancisco => "San Francisco",
            Self::Berlin => "Berlin",
            Self::Tokyo => "Tokyo",
            Self::Sydney => "Sydney",
            Self::Singapore => "Singapore",
        }
    }

    fn coords(self) -> [f64; 3] {
        // Latitude, longitude and standard UTC offset in hours.
        match self {
            Self::Istanbul => [41.0082, 28.9784, 3.0],
            Self::London => [51.5074, -0.1278, 0.0],
            Self::NewYork => [40.7128, -74.0060, -5.0],
            Self::SanFrancisco => [37.7749, -122.4194, -8.0],
            Self::Berlin => [52.5200, 13.4050, 1.0],
            Self::Tokyo => [35.6762, 139.6503, 9.0],
            Self::Sydney => [-33.8688, 151.2093, 10.0],
            Self::Singapore => [1.3521, 103.8198, 8.0],
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone)]
pub struct AutoThemeConfig {
    pub mode: ScheduleMode,
    pub city: CityPreset,
    pub light_min: i32,
    pub dark_min: i32,
    pub light_wallpaper: Option<String>,
    pub dark_wallpaper: Option<String>,
}

impl Default for AutoThemeConfig {
    fn default() -> Self {
        Self {
            mode: ScheduleMode::Off,
            city: CityPreset::Istanbul,
            light_min: DEFAULT_LIGHT_MIN,
            dark_min: DEFAULT_DARK_MIN,
            light_wallpaper: None,
            dark_wallpaper: None,
        }
    }
}

pub fn load_config(data_dir: &Path) -> AutoThemeConfig {
    let Some(v) = load_json(data_dir, CONFIG_FILE) else {
        return AutoThemeConfig::default();
    };
    AutoThemeConfig {
        mode: v
            .get("mode")
            .and_then(serde_json::Value::as_str)
            .map(ScheduleMode::from_slug)
            .unwrap_or(ScheduleMode::Off),
        city: v
            .get("city")
            .and_then(serde_json::Value::as_str)
            .map(CityPreset::from_slug)
            .unwrap_or(CityPreset::Istanbul),
        light_min: v
            .get("light_min")
            .and_then(serde_json::Value::as_i64)
            .map(|n| wrap_min(n as i32))
            .unwrap_or(DEFAULT_LIGHT_MIN),
        dark_min: v
            .get("dark_min")
            .and_then(serde_json::Value::as_i64)
            .map(|n| wrap_min(n as i32))
            .unwrap_or(DEFAULT_DARK_MIN),
        light_wallpaper: v
            .get("light_wallpaper")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        dark_wallpaper: v
            .get("dark_wallpaper")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    }
}

pub fn save_config(data_dir: &Path, cfg: &AutoThemeConfig) -> Result<(), String> {
    save_json(
        data_dir,
        CONFIG_FILE,
        &serde_json::json!({
            "mode": cfg.mode.slug(),
            "city": cfg.city.slug(),
            "light_min": wrap_min(cfg.light_min),
            "dark_min": wrap_min(cfg.dark_min),
            "light_wallpaper": cfg.light_wallpaper,
            "dark_wallpaper": cfg.dark_wallpaper,
        }),
    )
}

pub fn wrap_min(m: i32) -> i32 {
    m.rem_euclid(MINUTES_PER_DAY)
}

pub fn format_min(m: i32) -> String {
    let w = wrap_min(m);
    format!("{:02}:{:02}", w / 60, w % 60)
}

/// NOAA solar sunrise/sunset in local minutes past midnight (`SolarCalculator.swift`).
pub fn solar_times(day_of_year: u32, city: CityPreset) -> (i32, i32) {
    let [lat, lon, tz_hours] = city.coords();
    let deg = std::f64::consts::PI / 180.0;
    let rad = 180.0 / std::f64::consts::PI;
    let gamma = (2.0 * std::f64::consts::PI / 365.0) * f64::from(day_of_year.saturating_sub(1));
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let lat_rad = lat * deg;
    let denom = lat_rad.cos() * decl.cos();
    let raw = if denom == 0.0 {
        0.0
    } else {
        ((90.833 * deg).cos() / denom) - (lat_rad.tan() * decl.tan())
    };
    let ha = raw.clamp(-1.0, 1.0).acos() * rad;
    let tz_min = tz_hours * 60.0;
    let sunrise = (720.0 - 4.0 * (lon + ha) - eqtime + tz_min).round() as i32;
    let sunset = (720.0 - 4.0 * (lon - ha) - eqtime + tz_min).round() as i32;
    (wrap_min(sunrise), wrap_min(sunset))
}

/// Applies colour scheme via `gsettings` and wallpaper only through an already-running daemon.
pub fn apply_appearance(dark: bool, wallpaper: Option<&str>) -> String {
    let mut notes = Vec::new();
    if find_program("gsettings").is_none() {
        return missing_program_message("Auto Theme", "glib2 (gsettings)");
    }
    let scheme = if dark { "prefer-dark" } else { "default" };
    let ok = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "color-scheme", scheme])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        notes.push(if dark {
            "Applied Dark scheme."
        } else {
            "Applied Light scheme."
        });
    } else {
        notes.push("gsettings failed to change color-scheme.");
    }

    if let Some(path) = wallpaper {
        if !Path::new(path).is_file() {
            notes.push("Wallpaper file is missing.");
        } else if let Some(program) = AWWW_NAMES.into_iter().find(|name| {
            is_process_running(&format!("{name}-daemon")) && find_program(name).is_some()
        }) {
            let wp_ok = Command::new(program)
                .args(["img", path])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            notes.push(if wp_ok {
                "Updated the wallpaper."
            } else {
                "The wallpaper program refused the picture."
            });
        } else if is_process_running("hyprpaper") && find_program("hyprctl").is_some() {
            let _ = Command::new("hyprctl")
                .args(["hyprpaper", "preload", path])
                .status();
            let wp_ok = Command::new("hyprctl")
                .args(["hyprpaper", "wallpaper", &format!(",{path}")])
                .status()
                .is_ok_and(|s| s.success());
            notes.push(if wp_ok {
                "Updated hyprpaper wallpaper."
            } else {
                "hyprpaper failed to update wallpaper."
            });
        } else {
            notes.push("No live wallpaper daemon (awww-daemon or hyprpaper) is running.");
        }
    }
    notes.join(" ")
}

fn current_day_of_year() -> u32 {
    glib::DateTime::now_local()
        .map(|dt| dt.day_of_year() as u32)
        .unwrap_or(172)
}

pub struct AutoThemeWindow {
    window: Window,
    schedule_label: Label,
    status_label: Label,
    city_btn: Button,
    mode_btns: Vec<(ScheduleMode, Button)>,
    cfg: RefCell<AutoThemeConfig>,
    data_dir: PathBuf,
}

impl AutoThemeWindow {
    pub fn open(app: &Application, data_dir: &Path) -> Rc<Self> {
        let cfg = load_config(data_dir);
        let window = build_tool_window(app, "Auto Theme Scheduler", PANEL_W, PANEL_H);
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
                .label("Auto Theme Scheduler")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&close_btn);
        shell.append(&header);

        let mode_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let mut mode_btns = Vec::new();
        for (m, label) in [
            (ScheduleMode::Solar, "Solar"),
            (ScheduleMode::Fixed, "Fixed"),
            (ScheduleMode::Off, "Off"),
        ] {
            let b = Button::builder()
                .label(label)
                .css_classes(if m == cfg.mode {
                    vec!["flash-tool-btn", "active"]
                } else {
                    vec!["flash-tool-btn"]
                })
                .build();
            mode_row.append(&b);
            mode_btns.push((m, b));
        }
        shell.append(&mode_row);

        let city_btn = Button::builder()
            .label(format!("City: {}", cfg.city.title()))
            .css_classes(["flash-tool-btn"])
            .build();
        shell.append(&city_btn);

        let schedule_label = Label::builder()
            .label("")
            .xalign(0.0)
            .css_classes(["flash-tool-mono"])
            .build();
        shell.append(&schedule_label);

        let bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(2)
            .height_request(10) // AutoThemeMetrics.timelineHeight
            .build();
        bar.append(
            &GtkBox::builder()
                .hexpand(true)
                .css_classes(["flash-tool-timeline-night"])
                .build(),
        );
        bar.append(
            &GtkBox::builder()
                .hexpand(true)
                .css_classes(["flash-tool-timeline-day"])
                .build(),
        );
        bar.append(
            &GtkBox::builder()
                .hexpand(true)
                .css_classes(["flash-tool-timeline-night"])
                .build(),
        );
        shell.append(&bar);

        let wp_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let light_wp_btn = Button::builder()
            .label("Day Wallpaper")
            .css_classes(["flash-tool-btn"])
            .build();
        let dark_wp_btn = Button::builder()
            .label("Night Wallpaper")
            .css_classes(["flash-tool-btn"])
            .build();
        wp_row.append(&light_wp_btn);
        wp_row.append(&dark_wp_btn);
        shell.append(&wp_row);

        let apply_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let apply_day = Button::builder()
            .label("Apply Day Now")
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        let apply_night = Button::builder()
            .label("Apply Night Now")
            .css_classes(["flash-tool-btn"])
            .build();
        apply_row.append(&apply_day);
        apply_row.append(&apply_night);
        shell.append(&apply_row);

        let status_label = Label::builder()
            .label("Uses gsettings; wallpaper switches only via a running daemon.")
            .xalign(0.0)
            .wrap(true)
            .vexpand(true)
            .valign(Align::End)
            .css_classes(["flash-tool-muted"])
            .build();
        shell.append(&status_label);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            schedule_label,
            status_label,
            city_btn,
            mode_btns,
            cfg: RefCell::new(cfg),
            data_dir: data_dir.to_path_buf(),
        });
        st.update_schedule_label();

        for (m, b) in &st.mode_btns {
            let m_c = *m;
            b.connect_clicked(move |_| {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.auto_theme.as_ref() {
                        w.set_mode(m_c);
                    }
                });
            });
        }

        st.city_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.auto_theme.as_ref() {
                    let next = w.cfg.borrow().city.next();
                    w.cfg.borrow_mut().city = next;
                    w.city_btn.set_label(&format!("City: {}", next.title()));
                    crate::tools::helpers::report_save(save_config(&w.data_dir, &w.cfg.borrow()));
                    w.update_schedule_label();
                }
            });
        });

        let w_lw = window.clone();
        light_wp_btn.connect_clicked(move |_| pick_wallpaper(&w_lw, false));
        let w_dw = window.clone();
        dark_wp_btn.connect_clicked(move |_| pick_wallpaper(&w_dw, true));

        apply_day.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.auto_theme.as_ref() {
                    let wp = w.cfg.borrow().light_wallpaper.clone();
                    w.status_label
                        .set_text(&apply_appearance(false, wp.as_deref()));
                }
            });
        });
        apply_night.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.auto_theme.as_ref() {
                    let wp = w.cfg.borrow().dark_wallpaper.clone();
                    w.status_label
                        .set_text(&apply_appearance(true, wp.as_deref()));
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_auto_theme());
        });

        let key = EventControllerKey::new();
        key.connect_key_pressed(|_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                with_app_state(|app_st| app_st.tools.close_auto_theme());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                app_st.tools.auto_theme = None;
            });
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    fn set_mode(&self, mode: ScheduleMode) {
        self.cfg.borrow_mut().mode = mode;
        for (m, b) in &self.mode_btns {
            if *m == mode {
                b.add_css_class("active");
            } else {
                b.remove_css_class("active");
            }
        }
        crate::tools::helpers::report_save(save_config(&self.data_dir, &self.cfg.borrow()));
        self.update_schedule_label();
    }

    fn update_schedule_label(&self) {
        let cfg = self.cfg.borrow();
        let (light_m, dark_m) = match cfg.mode {
            ScheduleMode::Solar => solar_times(current_day_of_year(), cfg.city),
            ScheduleMode::Fixed | ScheduleMode::Off => (cfg.light_min, cfg.dark_min),
        };
        let label = match cfg.mode {
            ScheduleMode::Off => "Schedule paused · manual mode".to_owned(),
            ScheduleMode::Solar => format!(
                "Solar ({}) · Day {} · Night {}",
                cfg.city.title(),
                format_min(light_m),
                format_min(dark_m)
            ),
            ScheduleMode::Fixed => format!(
                "Fixed · Day {} · Night {}",
                format_min(light_m),
                format_min(dark_m)
            ),
        };
        self.schedule_label.set_text(&label);
    }

    pub fn close(&self) {
        self.window.close();
    }
}

fn pick_wallpaper(parent: &Window, dark: bool) {
    let dlg = FileDialog::builder()
        .title(if dark {
            "Select Night Wallpaper"
        } else {
            "Select Day Wallpaper"
        })
        .build();
    dlg.open(Some(parent), gtk4::gio::Cancellable::NONE, move |res| {
        if let Ok(file) = res
            && let Some(path) = file.path()
        {
            let p_str = path.to_string_lossy().into_owned();
            with_app_state(move |app_st| {
                if let Some(w) = app_st.tools.auto_theme.as_ref() {
                    if dark {
                        w.cfg.borrow_mut().dark_wallpaper = Some(p_str);
                        w.status_label.set_text("Night wallpaper saved.");
                    } else {
                        w.cfg.borrow_mut().light_wallpaper = Some(p_str);
                        w.status_label.set_text("Day wallpaper saved.");
                    }
                    crate::tools::helpers::report_save(save_config(&w.data_dir, &w.cfg.borrow()));
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_calculator_gives_sane_istanbul_times() {
        let (rise, set) = solar_times(172, CityPreset::Istanbul);
        assert!((300..420).contains(&rise), "sunrise {rise}");
        assert!((1170..1320).contains(&set), "sunset {set}");
    }
}
