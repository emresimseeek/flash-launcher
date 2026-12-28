//! Per-Display Monitor Brightness HUD (`MonitorBrightnessOverlay.swift`, `MonitorBrightnessModel.swift`).
//! Uses `brightnessctl` for built-in displays and `ddcutil` for external displays when installed;
//! otherwise applies click-through software dimmer overlays strictly clamped to 25%..100%.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, DrawingArea, EventControllerKey, Label, Orientation,
    Scale, ScrolledWindow, Window,
};
use gtk4_layer_shell::{KeyboardMode, Layer};

use crate::hyprland;
use crate::panel::{spawn_worker, with_app_state};
use crate::tools::helpers::{
    build_tool_window, configure_fullscreen_layer, find_program, load_json, make_click_through,
    save_json,
};

const CONFIG_FILE: &str = "monitor-brightness.json";

/// `MonitorBrightnessMetrics.swift`.
const PANEL_W: i32 = 568;
const PANEL_H: i32 = 456;
const PADDING: i32 = 16;
const SECTION_GAP: i32 = 12;
const ITEM_GAP: i32 = 8;
pub const MIN_PCT: i32 = 25;
pub const MAX_PCT: i32 = 100;
const MAX_DIMMER_ALPHA: f64 = 0.75;

#[derive(Debug, Clone)]
pub struct DisplayEntry {
    pub slot_key: String,
    pub connector: String,
    pub label: String,
    pub is_builtin: bool,
    pub brightness: i32,
}

pub fn clamp_brightness(pct: i32) -> i32 {
    pct.clamp(MIN_PCT, MAX_PCT)
}

pub fn dimmer_alpha(pct: i32) -> f64 {
    let clamped = clamp_brightness(pct);
    ((MAX_PCT - clamped) as f64 / 100.0).clamp(0.0, MAX_DIMMER_ALPHA)
}

pub fn load_config(data_dir: &Path) -> (bool, HashMap<String, i32>) {
    let Some(v) = load_json(data_dir, CONFIG_FILE) else {
        return (false, HashMap::new());
    };
    let sync = v
        .get("sync_all")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let mut map = HashMap::new();
    if let Some(obj) = v.get("levels").and_then(serde_json::Value::as_object) {
        for (k, val) in obj {
            if let Some(n) = val.as_i64() {
                map.insert(k.clone(), clamp_brightness(n as i32));
            }
        }
    }
    (sync, map)
}

pub fn save_config(
    data_dir: &Path,
    sync_all: bool,
    levels: &HashMap<String, i32>,
) -> Result<(), String> {
    let sanitized: serde_json::Map<String, serde_json::Value> = levels
        .iter()
        .map(|(k, v)| (k.clone(), serde_json::json!(clamp_brightness(*v))))
        .collect();
    save_json(
        data_dir,
        CONFIG_FILE,
        &serde_json::json!({ "sync_all": sync_all, "levels": sanitized }),
    )
}

pub fn enumerate_displays(saved: &HashMap<String, i32>) -> Vec<DisplayEntry> {
    let mons = hyprland::query_monitors();
    let mut out = Vec::with_capacity(mons.len());
    for (idx, m) in mons.into_iter().enumerate() {
        let is_builtin = m.name.starts_with("eDP") || m.name.starts_with("LVDS");
        let slot_key = format!(
            "{}-{}",
            if is_builtin { "builtin" } else { "external" },
            idx + 1
        );
        let brightness = saved.get(&slot_key).copied().unwrap_or(MAX_PCT);
        out.push(DisplayEntry {
            slot_key,
            label: format!("Display {} · {}", idx + 1, m.name),
            connector: m.name,
            is_builtin,
            brightness,
        });
    }
    out
}

/// Applies brightness via `brightnessctl` or `ddcutil` if installed; returns true if hardware used.
fn try_apply_hardware(is_builtin: bool, pct: i32) -> bool {
    let clamped = clamp_brightness(pct);
    if is_builtin && find_program("brightnessctl").is_some() {
        return Command::new("brightnessctl")
            .args(["set", &format!("{clamped}%")])
            .status()
            .is_ok_and(|s| s.success());
    }
    if !is_builtin && find_program("ddcutil").is_some() {
        return Command::new("ddcutil")
            .args(["setvcp", "10", &clamped.to_string()])
            .status()
            .is_ok_and(|s| s.success());
    }
    false
}

pub struct MonitorBrightnessWindow {
    window: Window,
    list_box: GtkBox,
    status_label: Label,
    sync_btn: Button,
    sync_all: Cell<bool>,
    entries: RefCell<Vec<DisplayEntry>>,
    dimmers: RefCell<HashMap<String, Window>>,
    data_dir: PathBuf,
}

impl MonitorBrightnessWindow {
    pub fn open(app: &Application, data_dir: &Path) -> Rc<Self> {
        let (sync_all, saved) = load_config(data_dir);
        let entries = enumerate_displays(&saved);
        let has_hw = find_program("brightnessctl").is_some() || find_program("ddcutil").is_some();

        let window = build_tool_window(app, "Monitor Brightness", PANEL_W, PANEL_H);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(SECTION_GAP)
            .width_request(PANEL_W)
            .height_request(PANEL_H)
            .css_classes(["flash-tool-shell"])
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
                .label("Monitor Brightness")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let sync_btn = Button::builder()
            .label("Sync All")
            .css_classes(if sync_all {
                vec!["flash-tool-btn", "active"]
            } else {
                vec!["flash-tool-btn"]
            })
            .build();
        let reset_btn = Button::builder()
            .label("Reset 100%")
            .css_classes(["flash-tool-btn"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&sync_btn);
        header.append(&reset_btn);
        header.append(&close_btn);
        shell.append(&header);

        let preset_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        for (pct, label) in [
            (100, "Day 100%"),
            (80, "Studio 80%"),
            (60, "Evening 60%"),
            (35, "Night 35%"),
        ] {
            let btn = Button::builder()
                .label(label)
                .css_classes(["flash-tool-btn"])
                .build();
            btn.connect_clicked(move |_| {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.monitor_brightness.as_ref() {
                        w.apply_all_preset(pct);
                    }
                });
            });
            preset_row.append(&btn);
        }
        shell.append(&preset_row);

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(ITEM_GAP)
            .vexpand(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .vexpand(true)
            .child(&list_box)
            .build();
        shell.append(&scroll);

        let note = if has_hw {
            "Hardware control available via brightnessctl / ddcutil."
        } else {
            "Software dimmer mode active. Install ddcutil or brightnessctl for hardware control."
        };
        let status_label = Label::builder()
            .label(note)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-tool-muted"])
            .build();
        shell.append(&status_label);
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            list_box,
            status_label,
            sync_btn,
            sync_all: Cell::new(sync_all),
            entries: RefCell::new(entries),
            dimmers: RefCell::new(HashMap::new()),
            data_dir: data_dir.to_path_buf(),
        });
        st.render();

        st.sync_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.monitor_brightness.as_ref() {
                    let next = !w.sync_all.get();
                    w.sync_all.set(next);
                    if next {
                        w.sync_btn.add_css_class("active");
                    } else {
                        w.sync_btn.remove_css_class("active");
                    }
                    w.persist();
                }
            });
        });

        reset_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.monitor_brightness.as_ref() {
                    w.apply_all_preset(MAX_PCT);
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_monitor_brightness());
        });

        let key = EventControllerKey::new();
        key.connect_key_pressed(|_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                with_app_state(|app_st| app_st.tools.close_monitor_brightness());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.monitor_brightness.take() {
                    w.clear_dimmers();
                }
            });
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    fn apply_all_preset(&self, pct: i32) {
        let clamped = clamp_brightness(pct);
        {
            let mut entries = self.entries.borrow_mut();
            for e in entries.iter_mut() {
                e.brightness = clamped;
            }
        }
        self.apply_dimmers_and_hw();
        self.render();
        self.persist();
    }

    fn set_entry_level(&self, idx: usize, pct: i32) {
        let clamped = clamp_brightness(pct);
        let sync = self.sync_all.get();
        let target_opt = {
            let mut entries = self.entries.borrow_mut();
            if sync {
                for e in entries.iter_mut() {
                    e.brightness = clamped;
                }
                None
            } else if let Some(e) = entries.get_mut(idx) {
                e.brightness = clamped;
                Some((e.connector.clone(), e.is_builtin))
            } else {
                return;
            }
        };
        if let Some((conn, is_builtin)) = target_opt {
            self.update_dimmer(&conn, clamped, is_builtin);
        } else {
            self.apply_dimmers_and_hw();
        }
        self.persist();
    }

    fn apply_dimmers_and_hw(&self) {
        let list = self.entries.borrow().clone();
        for e in list {
            self.update_dimmer(&e.connector, e.brightness, e.is_builtin);
        }
    }

    fn update_dimmer(&self, connector: &str, pct: i32, is_builtin: bool) {
        let conn = connector.to_owned();
        let has_hw = if is_builtin {
            find_program("brightnessctl").is_some()
        } else {
            find_program("ddcutil").is_some()
        };
        if has_hw {
            spawn_worker("flash-bright-hw", move || {
                if !try_apply_hardware(is_builtin, pct) {
                    glib::MainContext::default().invoke(move || {
                        with_app_state(move |app_st| {
                            if let Some(w) = app_st.tools.monitor_brightness.as_ref() {
                                w.status_label
                                    .set_text("Hardware brightness command failed.");
                            }
                        });
                    });
                }
            });
            return;
        }
        let alpha = dimmer_alpha(pct);
        let mut dimmers = self.dimmers.borrow_mut();
        if let Some(old) = dimmers.remove(&conn) {
            old.close();
        }
        if alpha <= 0.0 {
            return;
        }
        let (Some(app), Some(display)) = (self.window.application(), gdk::Display::default())
        else {
            return;
        };
        let list = display.monitors();
        let mut target_mon = None;
        for i in 0..list.n_items() {
            if let Some(obj) = list.item(i)
                && let Ok(mon) = obj.downcast::<gdk::Monitor>()
                && mon.connector().as_deref() == Some(conn.as_str())
            {
                target_mon = Some(mon);
                break;
            }
        }
        let Some(mon) = target_mon else {
            return;
        };
        let w = Window::builder()
            .application(&app)
            .decorated(false)
            .resizable(false)
            .css_classes(["flash-tool-overlay"])
            .build();
        configure_fullscreen_layer(
            &w,
            "flash-monitor-dim",
            Some(&mon),
            Layer::Overlay,
            KeyboardMode::None,
        );
        make_click_through(&w);
        let area = DrawingArea::builder().hexpand(true).vexpand(true).build();
        area.set_draw_func(move |_, cr, width, height| {
            cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
            cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
            let _ = cr.fill();
        });
        w.set_child(Some(&area));
        w.present();
        dimmers.insert(conn, w);
    }

    fn persist(&self) {
        let levels: HashMap<String, i32> = self
            .entries
            .borrow()
            .iter()
            .map(|e| (e.slot_key.clone(), e.brightness))
            .collect();
        crate::tools::helpers::report_save(save_config(
            &self.data_dir,
            self.sync_all.get(),
            &levels,
        ));
    }

    fn render(&self) {
        while let Some(c) = self.list_box.first_child() {
            self.list_box.remove(&c);
        }
        let entries = self.entries.borrow().clone();
        if entries.is_empty() {
            self.list_box.append(
                &Label::builder()
                    .label("No displays detected.")
                    .xalign(0.5)
                    .vexpand(true)
                    .css_classes(["flash-tool-muted"])
                    .build(),
            );
            return;
        }
        let has_brightctl = find_program("brightnessctl").is_some();
        let has_ddcutil = find_program("ddcutil").is_some();
        for (idx, e) in entries.iter().enumerate() {
            let hw = if e.is_builtin {
                has_brightctl
            } else {
                has_ddcutil
            };
            let row = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(6)
                .css_classes(["flash-tool-row"])
                .build();
            let top = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(ITEM_GAP)
                .build();
            top.append(
                &Label::builder()
                    .label(&e.label)
                    .xalign(0.0)
                    .hexpand(true)
                    .css_classes(["flash-tool-title"])
                    .build(),
            );
            top.append(
                &Label::builder()
                    .label(if hw { "Hardware" } else { "Dimmer" })
                    .css_classes(if hw {
                        vec!["flash-tool-badge", "success"]
                    } else {
                        vec!["flash-tool-badge"]
                    })
                    .build(),
            );
            let pct_lbl = Label::builder()
                .label(format!("{}%", e.brightness))
                .width_request(42) // MonitorBrightnessMetrics.percentLabelWidth
                .xalign(1.0)
                .css_classes(["flash-tool-mono"])
                .build();
            top.append(&pct_lbl);
            row.append(&top);

            let scale = Scale::with_range(
                Orientation::Horizontal,
                f64::from(MIN_PCT),
                f64::from(MAX_PCT),
                1.0,
            );
            scale.set_draw_value(false);
            scale.set_value(f64::from(e.brightness));
            let pct_c = pct_lbl.clone();
            scale.connect_value_changed(move |s| {
                let v = s.value().round() as i32;
                pct_c.set_text(&format!("{v}%"));
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.monitor_brightness.as_ref() {
                        w.set_entry_level(idx, v);
                    }
                });
            });
            row.append(&scale);
            self.list_box.append(&row);
        }
    }

    pub fn clear_dimmers(&self) {
        for (_, w) in self.dimmers.borrow_mut().drain() {
            w.close();
        }
    }

    pub fn close(&self) {
        self.clear_dimmers();
        self.window.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_blackout_floor_and_dimmer_alpha_cap() {
        assert_eq!(clamp_brightness(0), MIN_PCT);
        assert_eq!(clamp_brightness(140), MAX_PCT);
        assert!((dimmer_alpha(25) - 0.75).abs() < 1e-6);
        assert_eq!(dimmer_alpha(100), 0.0);
    }
}
